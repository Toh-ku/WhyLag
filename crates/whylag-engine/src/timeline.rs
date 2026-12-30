//! Downsampled pro timeline builder (`Frametime` / `GPU Busy` / `GPU Frequency` + stutter markers)
//! adhering to `ADR-0006`.

use std::collections::BTreeMap;

use whylag_schema::{MetricValue, ReportTimeline, TimelinePoint, TimelineStutterMarker};

use crate::cleaner::{CleanedSession, display_interval_ms, ticks_to_secs};
use crate::dimension_b::DimensionBResult;
use crate::metrics::median;

/// Maximum number of downsampled buckets retained in a [`ReportTimeline`].
pub const MAX_TIMELINE_BUCKETS: usize = 300;

/// Maximum number of stutter markers retained in a [`ReportTimeline`].
pub const MAX_TIMELINE_STUTTERS: usize = 120;

#[derive(Default)]
struct BucketAccumulator {
    display_ms: Vec<f64>,
    gpu_busy_ms: Vec<f64>,
    gpu_freq_mhz: Vec<f64>,
}

/// Builds a downsampled [`ReportTimeline`] from cleaned frames, telemetry, and Dimension B
/// stutter events. Returns `None` if fewer than 2 buckets contain valid frame samples.
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub fn build_report_timeline(
    session: &CleanedSession<'_>,
    dim_b: &DimensionBResult,
) -> Option<ReportTimeline> {
    let first_tick = session.frames.first()?.qpc_tick;
    let last_tick = session.frames.last()?.qpc_tick;
    let qpc_freq = session.archive.header.qpc_frequency_hz;

    let span_secs = ticks_to_secs(last_tick.raw().saturating_sub(first_tick.raw()), qpc_freq);
    if !span_secs.is_finite() || span_secs <= 0.0 {
        return None;
    }

    let bucket_secs = (span_secs / (MAX_TIMELINE_BUCKETS as f64)).ceil().max(1.0);
    let mut buckets: BTreeMap<usize, BucketAccumulator> = BTreeMap::new();

    for frame in &session.frames {
        if frame.dropped {
            continue;
        }
        let disp = display_interval_ms(frame);
        if !disp.is_finite() || disp <= 0.0 {
            continue;
        }
        let rel = ticks_to_secs(
            frame.qpc_tick.raw().saturating_sub(first_tick.raw()),
            qpc_freq,
        );
        let idx = (rel / bucket_secs).floor().max(0.0) as usize;
        let bucket = buckets.entry(idx).or_default();
        bucket.display_ms.push(disp);
        if let Some(gpu_ms) = frame.ms_gpu_busy
            && gpu_ms.is_finite()
            && gpu_ms >= 0.0
        {
            bucket.gpu_busy_ms.push(gpu_ms);
        }
    }

    for sample in &session.telemetry {
        if sample.qpc_tick.raw() < first_tick.raw() {
            continue;
        }
        let Some(gpu) = &sample.gpu else {
            continue;
        };
        let MetricValue::Available(freq) = gpu.effective_frequency_mhz else {
            continue;
        };
        if !freq.is_finite() || freq <= 0.0 {
            continue;
        }
        let rel = ticks_to_secs(
            sample.qpc_tick.raw().saturating_sub(first_tick.raw()),
            qpc_freq,
        );
        let idx = (rel / bucket_secs).floor().max(0.0) as usize;
        if let Some(bucket) = buckets.get_mut(&idx) {
            bucket.gpu_freq_mhz.push(freq);
        }
    }

    let points: Vec<TimelinePoint> = buckets
        .into_iter()
        .filter_map(|(idx, acc)| {
            let display_ms = median(&acc.display_ms)?;
            let gpu_busy_ms = median(&acc.gpu_busy_ms).map(round_2);
            let gpu_freq_mhz = median(&acc.gpu_freq_mhz).map(round_1);
            let t_secs = round_1(((idx as f64) + 0.5) * bucket_secs).min(round_1(span_secs));
            Some(TimelinePoint {
                t_secs,
                display_ms: round_2(display_ms),
                gpu_busy_ms,
                gpu_freq_mhz,
            })
        })
        .collect();

    if points.len() < 2 {
        return None;
    }

    let mut stutters: Vec<TimelineStutterMarker> = dim_b
        .events
        .iter()
        .map(|ev| {
            let rel = ticks_to_secs(ev.qpc_tick.raw().saturating_sub(first_tick.raw()), qpc_freq);
            TimelineStutterMarker {
                t_secs: round_2(rel),
                display_ms: round_1(ev.display_ms),
                cause: ev.cause,
            }
        })
        .collect();

    // If an extreme session has > 120 stutters, retain the most severe spikes while preserving
    // chronological order so JSON payloads stay compact.
    if stutters.len() > MAX_TIMELINE_STUTTERS {
        stutters.sort_by(|a, b| b.display_ms.total_cmp(&a.display_ms));
        stutters.truncate(MAX_TIMELINE_STUTTERS);
        stutters.sort_by(|a, b| a.t_secs.total_cmp(&b.t_secs));
    }

    Some(ReportTimeline {
        bucket_secs,
        span_secs: round_1(span_secs),
        points,
        stutters,
    })
}

fn round_1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round_2(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU64;

    use whylag_schema::{
        DiskType, FrameSample, FrameType, GpuAdapterInfo, GpuTelemetry, HardwareProfile,
        MetricValue, PresentMode, QpcTick, SCHEMA_VERSION, StutterCause, TargetProcessInfo,
        TelemetrySample, TraceArchive, TraceHeader,
    };

    use crate::analyze_archive_default;

    fn make_archive(duration_secs: u64, fps: u32, with_freq: bool) -> TraceArchive {
        let qpc_hz = 10_000_000u64;
        let step = qpc_hz / u64::from(fps);
        let disp_ms = 1_000.0 / f64::from(fps);
        let base = 1_000_000u64;

        let frames = (0..=(duration_secs * u64::from(fps)))
            .map(|i| {
                let is_spike = i == 10 * u64::from(fps);
                FrameSample {
                    qpc_tick: QpcTick::new(base + i * step),
                    process_id: 4242,
                    ms_between_presents: if is_spike { 95.0 } else { disp_ms },
                    ms_between_display_change: Some(if is_spike { 95.0 } else { disp_ms }),
                    ms_gpu_busy: Some(disp_ms * 0.8),
                    ms_cpu_busy: Some(disp_ms * 0.4),
                    ms_cpu_wait: Some(disp_ms * 0.6),
                    dropped: false,
                    present_mode: PresentMode::HardwareIndependentFlip,
                    frame_type: FrameType::Rendered,
                }
            })
            .collect();

        let telemetry = (0..=duration_secs)
            .map(|sec| TelemetrySample {
                qpc_tick: QpcTick::new(base + sec * qpc_hz),
                gpu: Some(GpuTelemetry {
                    pci_bus_id: Some("0000:01:00.0".to_owned()),
                    effective_frequency_mhz: if with_freq {
                        MetricValue::Available(2400.0)
                    } else {
                        MetricValue::Unavailable
                    },
                    ..GpuTelemetry::default()
                }),
                cpu: None,
                memory: None,
                background_spikes: Vec::new(),
                kernel_events: Vec::new(),
            })
            .collect();

        TraceArchive {
            header: TraceHeader {
                schema_version: SCHEMA_VERSION,
                collector_version: "0.1.0".to_owned(),
                presentmon_version: Some("2.6.1".to_owned()),
                qpc_frequency_hz: NonZeroU64::new(qpc_hz).expect("non-zero"),
                hardware: HardwareProfile {
                    cpu_model: "Test CPU".to_owned(),
                    physical_cores: 8,
                    logical_cores: 16,
                    total_ram_mb: 16_384,
                    gpus: vec![GpuAdapterInfo {
                        name: "Test GPU".to_owned(),
                        pci_bus_id: "0000:01:00.0".to_owned(),
                        vram_mb: 8_192,
                        is_uma: false,
                        is_discrete: true,
                    }],
                    display_refresh_hz: Some(144),
                    display_width: Some(1920),
                    display_height: Some(1080),
                    game_disk_type: DiskType::NvmeSsd,
                },
                target: TargetProcessInfo {
                    pid: 4242,
                    process_name: "game.exe".to_owned(),
                    display_name: None,
                },
            },
            frames,
            telemetry,
            markers: Vec::new(),
        }
    }

    #[test]
    fn builds_one_hz_timeline_with_gpu_clock_and_stutter_marker() {
        let archive = make_archive(30, 60, true);
        let report = analyze_archive_default(&archive).expect("diagnosis succeeds");
        let timeline = report.timeline.expect("timeline populated");

        assert!((timeline.bucket_secs - 1.0).abs() < 1e-6);
        assert!(timeline.points.len() >= 25 && timeline.points.len() <= 30);
        assert!(timeline.points.iter().all(|p| p.display_ms > 10.0));
        assert!(timeline.points.iter().all(|p| p.gpu_busy_ms.is_some()));
        assert!(
            timeline
                .points
                .iter()
                .any(|p| p.gpu_freq_mhz == Some(2400.0))
        );
        assert_eq!(timeline.stutters.len(), 1);
        assert_eq!(timeline.stutters[0].cause, StutterCause::NoHardwareAnomaly);
    }

    #[test]
    fn scales_bucket_size_for_long_captures_and_handles_missing_gpu_clock() {
        let archive = make_archive(420, 30, false);
        let report = analyze_archive_default(&archive).expect("diagnosis succeeds");
        let timeline = report.timeline.expect("timeline populated");

        assert!(timeline.bucket_secs >= 2.0);
        assert!(timeline.points.len() <= super::MAX_TIMELINE_BUCKETS + 1);
        assert!(timeline.points.iter().all(|p| p.gpu_freq_mhz.is_none()));
    }
}
