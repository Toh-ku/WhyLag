//! Fluency indicators, rolling baselines, frame-generation alignment, and pro metrics aggregation.

use std::collections::VecDeque;

use whylag_schema::{FrameSample, FrameType, MetricValue, ProMetricsSummary};

use crate::cleaner::{CleanedSession, display_interval_ms, secs_to_ticks};
use crate::config::EngineThresholds;
use crate::error::EngineError;

/// Aggregated timing and telemetry metrics computed over a [`CleanedSession`].
#[derive(Debug, Clone)]
pub struct SessionMetrics {
    /// Effective average FPS computed from display intervals.
    pub avg_fps: f64,
    /// `1% Low` FPS computed from the average of the slowest 1% of display intervals.
    pub one_percent_low_fps: f64,
    /// Mean display interval in milliseconds.
    pub mean_display_ms: f64,
    /// Median display interval in milliseconds.
    pub median_display_ms: f64,
    /// Coefficient of variation (`stddev / mean`) of display intervals.
    pub frame_time_cv: f64,
    /// Whether synthetic frame generation (`FrameType::Interpolated`) was detected.
    pub frame_gen_detected: bool,
    /// Median `msGPUBusy / EffectiveFrameInterval` (`0.0..` clamped cleanly).
    pub gpu_bound_ratio: MetricValue<f64>,
    /// Median `msCPUBusy / EffectiveFrameInterval`.
    pub cpu_busy_ratio: MetricValue<f64>,
    /// Trailing 1-second rolling median display interval (ms) aligned to each effective frame.
    pub rolling_display_medians_ms: Vec<f64>,
    /// Trailing 1-second rolling median `msGPUBusy` (ms) aligned to each effective frame.
    pub rolling_gpu_busy_medians_ms: Vec<Option<f64>>,
    /// Collapsible pro-level hardware telemetry summary.
    pub pro_metrics: ProMetricsSummary,
}

/// Computes the exact median of a slice of finite `f64` values.
#[must_use]
pub(crate) fn median(values: &[f64]) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let mid = sorted.len() / 2;
    if sorted.len().is_multiple_of(2) {
        Some(f64::midpoint(sorted[mid - 1], sorted[mid]))
    } else {
        Some(sorted[mid])
    }
}

/// Computes a quantile `q` in `0.0..=1.0` using nearest-rank indexing.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub(crate) fn quantile(values: &[f64], q: f64) -> Option<f64> {
    if values.is_empty() {
        return None;
    }
    let mut sorted = values.to_vec();
    sorted.sort_by(f64::total_cmp);
    let clamped = q.clamp(0.0, 1.0);
    let idx = ((sorted.len() - 1) as f64 * clamped).round() as usize;
    Some(sorted[idx])
}

/// Computes core fluency metrics, rolling stutter baselines, and pro hardware summary.
///
/// # Errors
///
/// Returns [`EngineError::NoValidFrames`] if no positive-interval display frames exist.
#[allow(clippy::cast_precision_loss)]
pub fn compute_metrics(
    session: &CleanedSession<'_>,
    config: &EngineThresholds,
) -> Result<SessionMetrics, EngineError> {
    let display_intervals: Vec<f64> = session
        .frames
        .iter()
        .filter(|f| !f.dropped)
        .map(|f| display_interval_ms(f))
        .filter(|ms| *ms > 0.0 && ms.is_finite())
        .collect();

    if display_intervals.is_empty() {
        return Err(EngineError::NoValidFrames);
    }

    let count_f = display_intervals.len() as f64;
    let mean_display_ms = display_intervals.iter().sum::<f64>() / count_f;
    let median_display_ms = median(&display_intervals).unwrap_or(mean_display_ms);
    let avg_fps = 1_000.0 / mean_display_ms;

    // 1% Low FPS: mean of the slowest 1% of display intervals (at least 1 frame).
    let mut sorted_desc = display_intervals.clone();
    sorted_desc.sort_by(|a, b| b.total_cmp(a));
    let tail_count = (sorted_desc.len() / 100).max(1);
    let mean_worst_1pct_ms = sorted_desc[..tail_count].iter().sum::<f64>() / (tail_count as f64);
    let one_percent_low_fps = 1_000.0 / mean_worst_1pct_ms;

    let variance = display_intervals
        .iter()
        .map(|ms| {
            let diff = ms - mean_display_ms;
            diff * diff
        })
        .sum::<f64>()
        / count_f;
    let frame_time_cv = variance.sqrt() / mean_display_ms;

    let interpolated_count = session
        .frames
        .iter()
        .filter(|f| f.frame_type == FrameType::Interpolated)
        .count();
    let frame_gen_detected =
        interpolated_count * 20 >= session.frames.len() && interpolated_count > 0;

    let (gpu_bound_ratio, cpu_busy_ratio) =
        compute_busy_ratios(&session.frames, frame_gen_detected);

    let (rolling_display_medians_ms, rolling_gpu_busy_medians_ms) = compute_rolling_baselines(
        &session.frames,
        secs_to_ticks(
            config.stutter_rolling_window_secs,
            session.archive.header.qpc_frequency_hz,
        ),
    );

    let pro_metrics = compute_pro_metrics(session, gpu_bound_ratio);

    Ok(SessionMetrics {
        avg_fps,
        one_percent_low_fps,
        mean_display_ms,
        median_display_ms,
        frame_time_cv,
        frame_gen_detected,
        gpu_bound_ratio,
        cpu_busy_ratio,
        rolling_display_medians_ms,
        rolling_gpu_busy_medians_ms,
        pro_metrics,
    })
}

/// Computes `GPU_Bound_Ratio` and `CPU_Busy_Ratio`.
///
/// Under frame generation (`frame_gen_detected == true`), uses native `Rendered` frames'
/// `msBetweenPresents` as `EffectiveFrameInterval` (pending `Q03` empirical calibration on
/// real DLSS/FSR FG captures) so interpolated display pacing does not distort the denominator.
fn compute_busy_ratios(
    frames: &[&FrameSample],
    frame_gen_detected: bool,
) -> (MetricValue<f64>, MetricValue<f64>) {
    let mut gpu_ratios = Vec::new();
    let mut cpu_ratios = Vec::new();

    for frame in frames {
        if frame.dropped {
            continue;
        }
        let effective_interval = if frame_gen_detected {
            if frame.frame_type != FrameType::Rendered || frame.ms_between_presents <= 0.0 {
                continue;
            }
            frame.ms_between_presents
        } else {
            let interval = display_interval_ms(frame);
            if interval <= 0.0 {
                continue;
            }
            interval
        };

        if let Some(gpu_busy) = frame.ms_gpu_busy {
            gpu_ratios.push((gpu_busy / effective_interval).clamp(0.0, 2.0));
        }
        if let Some(cpu_busy) = frame.ms_cpu_busy {
            cpu_ratios.push((cpu_busy / effective_interval).clamp(0.0, 2.0));
        }
    }

    (
        MetricValue::from_option(median(&gpu_ratios)),
        MetricValue::from_option(median(&cpu_ratios)),
    )
}

fn compute_rolling_baselines(
    frames: &[&FrameSample],
    window_ticks: u64,
) -> (Vec<f64>, Vec<Option<f64>>) {
    let mut display_medians = Vec::with_capacity(frames.len());
    let mut gpu_medians = Vec::with_capacity(frames.len());

    let mut window_display: VecDeque<(u64, f64)> = VecDeque::new();
    let mut window_gpu: VecDeque<(u64, f64)> = VecDeque::new();

    for frame in frames {
        let now = frame.qpc_tick.0;
        let cutoff = now.saturating_sub(window_ticks);

        while let Some(&(t, _)) = window_display.front() {
            if t < cutoff {
                window_display.pop_front();
            } else {
                break;
            }
        }
        while let Some(&(t, _)) = window_gpu.front() {
            if t < cutoff {
                window_gpu.pop_front();
            } else {
                break;
            }
        }

        let current_display = display_interval_ms(frame);
        let disp_vals: Vec<f64> = window_display.iter().map(|&(_, v)| v).collect();
        let baseline_disp = median(&disp_vals).unwrap_or(current_display);
        display_medians.push(baseline_disp);

        let gpu_vals: Vec<f64> = window_gpu.iter().map(|&(_, v)| v).collect();
        gpu_medians.push(median(&gpu_vals));

        if !frame.dropped && current_display > 0.0 {
            window_display.push_back((now, current_display));
        }
        if let Some(gpu_busy) = frame.ms_gpu_busy {
            window_gpu.push_back((now, gpu_busy));
        }
    }

    (display_medians, gpu_medians)
}

#[allow(clippy::cast_precision_loss)]
fn compute_pro_metrics(
    session: &CleanedSession<'_>,
    gpu_bound_ratio: MetricValue<f64>,
) -> ProMetricsSummary {
    let mut eff_freqs = Vec::new();
    let mut freq_ratios = Vec::new();
    let mut temps = Vec::new();
    let mut temp_limited_samples = 0usize;
    let mut temp_limited_total = 0usize;
    let mut dedicated_mbs = Vec::new();
    let mut total_vram_mbs = Vec::new();
    let mut shared_mbs = Vec::new();

    for sample in &session.telemetry {
        let Some(gpu) = &sample.gpu else {
            continue;
        };
        if let MetricValue::Available(f) = gpu.effective_frequency_mhz {
            eff_freqs.push(f);
            if let MetricValue::Available(nom) = gpu.nominal_frequency_mhz
                && nom > 0.0
            {
                freq_ratios.push((f / nom) * 100.0);
            }
        }
        if let MetricValue::Available(t) = gpu.temperature_c {
            temps.push(t);
        }
        if let MetricValue::Available(limited) = gpu.temperature_limited {
            temp_limited_total += 1;
            if limited {
                temp_limited_samples += 1;
            }
        }
        if let MetricValue::Available(ded) = gpu.wddm_dedicated_mb {
            dedicated_mbs.push(ded);
        } else if let MetricValue::Available(used) = gpu.vram_used_mb {
            dedicated_mbs.push(used);
        }
        if let MetricValue::Available(size) = gpu.vram_size_mb {
            total_vram_mbs.push(size);
        }
        if let MetricValue::Available(shared) = gpu.wddm_shared_mb {
            shared_mbs.push(shared);
        }
    }

    let temp_limited_pct = if temp_limited_total > 0 {
        MetricValue::Available((temp_limited_samples as f64 / temp_limited_total as f64) * 100.0)
    } else {
        MetricValue::Unavailable
    };

    let peak_dedicated_gb = dedicated_mbs
        .iter()
        .copied()
        .max_by(f64::total_cmp)
        .map(|mb| mb / 1024.0);

    let total_vram_gb = median(&total_vram_mbs)
        .or_else(|| {
            session
                .archive
                .header
                .hardware
                .gpus
                .iter()
                .find(|g| g.is_discrete)
                .or_else(|| session.archive.header.hardware.gpus.first())
                .map(|g| g.vram_mb as f64)
        })
        .map(|mb| mb / 1024.0);

    let shared_peak_delta_gb = if shared_mbs.len() >= 2 {
        let baseline = quantile(&shared_mbs, 0.10).unwrap_or(shared_mbs[0]);
        let peak = shared_mbs
            .iter()
            .copied()
            .max_by(f64::total_cmp)
            .unwrap_or(baseline);
        Some(((peak - baseline).max(0.0)) / 1024.0)
    } else {
        None
    };

    ProMetricsSummary {
        gpu_bound_ratio_pct: gpu_bound_ratio.map(|r| (r * 100.0).min(100.0)),
        gpu_effective_freq_mhz: MetricValue::from_option(median(&eff_freqs)),
        gpu_freq_ratio_to_nominal_pct: MetricValue::from_option(median(&freq_ratios)),
        gpu_temp_c: MetricValue::from_option(median(&temps)),
        gpu_temp_limited_pct: temp_limited_pct,
        vram_dedicated_gb: MetricValue::from_option(peak_dedicated_gb),
        vram_total_gb: MetricValue::from_option(total_vram_gb),
        vram_shared_peak_delta_gb: MetricValue::from_option(shared_peak_delta_gb),
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use whylag_schema::{
        DiskType, GpuAdapterInfo, HardwareProfile, PresentMode, QpcTick, SCHEMA_VERSION,
        TargetProcessInfo, TraceArchive, TraceHeader,
    };

    use super::*;
    use crate::cleaner::clean_archive;

    const QPC_HZ: u64 = 10_000_000;

    fn base_header() -> TraceHeader {
        TraceHeader {
            schema_version: SCHEMA_VERSION,
            collector_version: "0.1.0".to_owned(),
            presentmon_version: Some("2.6.1".to_owned()),
            qpc_frequency_hz: NonZeroU64::new(QPC_HZ).expect("non-zero"),
            hardware: HardwareProfile {
                cpu_model: "Test CPU".to_owned(),
                physical_cores: 6,
                logical_cores: 12,
                total_ram_mb: 16_384,
                gpus: vec![GpuAdapterInfo {
                    name: "Test GPU".to_owned(),
                    pci_bus_id: "0000:01:00.0".to_owned(),
                    vram_mb: 8_192,
                    is_uma: false,
                    is_discrete: true,
                }],
                display_refresh_hz: Some(144),
                display_width: Some(2560),
                display_height: Some(1440),
                game_disk_type: DiskType::NvmeSsd,
            },
            target: TargetProcessInfo {
                pid: 100,
                process_name: "game.exe".to_owned(),
                display_name: None,
            },
        }
    }

    #[test]
    fn computes_avg_fps_and_one_percent_low() {
        let mut frames = Vec::new();
        let fps = 60u64;
        let step = QPC_HZ / fps;
        // 25s @ 60 FPS with 2% slow frames at 40ms.
        for i in 0..=(25 * fps) {
            let is_slow = i % 50 == 0 && i > 150;
            let ms = if is_slow { 40.0 } else { 16.0 };
            frames.push(FrameSample {
                qpc_tick: QpcTick::new(1_000_000 + i * step),
                process_id: 100,
                ms_between_presents: ms,
                ms_between_display_change: Some(ms),
                ms_gpu_busy: Some(14.4),
                ms_cpu_busy: Some(5.0),
                ms_cpu_wait: Some(11.0),
                dropped: false,
                present_mode: PresentMode::HardwareIndependentFlip,
                frame_type: FrameType::Rendered,
            });
        }
        let archive = TraceArchive {
            header: base_header(),
            frames,
            telemetry: Vec::new(),
            markers: Vec::new(),
        };
        let cfg = EngineThresholds::default();
        let cleaned = clean_archive(&archive, &cfg).expect("cleaned");
        let metrics = compute_metrics(&cleaned, &cfg).expect("metrics");

        assert!(!metrics.frame_gen_detected);
        assert!(metrics.avg_fps > 58.0 && metrics.avg_fps < 63.0);
        // Slowest 1% are all 40ms -> 25 FPS.
        assert!((metrics.one_percent_low_fps - 25.0).abs() < 0.5);
        assert!(
            (metrics
                .gpu_bound_ratio
                .as_option()
                .copied()
                .expect("gpu ratio")
                - 0.90)
                .abs()
                < 0.02
        );
    }

    #[test]
    fn frame_gen_uses_display_change_for_fps_and_native_presents_for_gpu_ratio() {
        let mut frames = Vec::new();
        let display_fps = 120u64;
        let step = QPC_HZ / display_fps;
        // 25s @ 120 displayed FPS (60 native rendered + 60 interpolated).
        for i in 0..=(25 * display_fps) {
            let is_interp = i % 2 == 1;
            frames.push(FrameSample {
                qpc_tick: QpcTick::new(1_000_000 + i * step),
                process_id: 100,
                ms_between_presents: if is_interp { 0.0 } else { 16.667 },
                ms_between_display_change: Some(8.333),
                ms_gpu_busy: Some(14.5),
                ms_cpu_busy: Some(5.0),
                ms_cpu_wait: Some(11.0),
                dropped: false,
                present_mode: PresentMode::HardwareIndependentFlip,
                frame_type: if is_interp {
                    FrameType::Interpolated
                } else {
                    FrameType::Rendered
                },
            });
        }
        let archive = TraceArchive {
            header: base_header(),
            frames,
            telemetry: Vec::new(),
            markers: Vec::new(),
        };
        let cfg = EngineThresholds::default();
        let cleaned = clean_archive(&archive, &cfg).expect("cleaned");
        let metrics = compute_metrics(&cleaned, &cfg).expect("metrics");

        assert!(metrics.frame_gen_detected);
        assert!((metrics.avg_fps - 120.0).abs() < 1.0);
        // Native ratio: 14.5 / 16.667 ≈ 0.87 (NOT distorted by 8.333ms interpolated interval).
        let ratio = metrics
            .gpu_bound_ratio
            .as_option()
            .copied()
            .expect("gpu ratio");
        assert!((ratio - 0.87).abs() < 0.02);
    }
}
