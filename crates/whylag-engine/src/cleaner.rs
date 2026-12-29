//! Dirty-segment filtering pipeline removing hotkey transitions, focus loss,
//! mode/resolution switches, and prolonged static menus or loading screens.

use std::num::NonZeroU64;

use whylag_schema::{
    FrameSample, MarkerEvent, QpcTick, SessionMarker, TelemetrySample, TraceArchive,
    validate_archive,
};

use crate::config::EngineThresholds;
use crate::error::EngineError;

/// Closed-open monotonic `QPC` tick interval `[start, end)`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TickInterval {
    /// Inclusive start tick.
    pub start: QpcTick,
    /// Exclusive end tick.
    pub end: QpcTick,
}

impl TickInterval {
    /// Returns `true` when `tick` falls inside `[start, end)`.
    #[must_use]
    pub const fn contains(self, tick: QpcTick) -> bool {
        tick.0 >= self.start.0 && tick.0 < self.end.0
    }
}

/// Per-category breakdown of raw recording duration and excluded dirty segments.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct CleaningBreakdown {
    /// Total raw frame samples present in the archive before cleaning.
    pub total_frames: usize,
    /// Total raw recording duration in seconds (`last_frame - first_frame`).
    pub total_duration_secs: f64,
    /// Union of all excluded dirty segments in seconds.
    pub filtered_dirty_secs: f64,
    /// Duration excluded by leading and trailing hotkey transition trims in seconds.
    pub trim_secs: f64,
    /// Duration excluded due to foreground focus loss (`FocusLost` / `FocusGained`) in seconds.
    pub focus_loss_secs: f64,
    /// Duration excluded around resolution or present-mode switches in seconds.
    pub mode_switch_secs: f64,
    /// Duration excluded as prolonged low-FPS static menu or loading screens in seconds.
    pub static_menu_secs: f64,
    /// Duration excluded as prolonged empty-bucket frame-stream stalls in seconds.
    pub frame_gap_secs: f64,
}

/// Output of the dirty-segment filtering pipeline ready for metrics and diagnosis.
#[derive(Debug, Clone)]
pub struct CleanedSession<'a> {
    /// Original validated archive reference.
    pub archive: &'a TraceArchive,
    /// Effective gameplay frames sorted chronologically by `QPC` tick.
    pub frames: Vec<&'a FrameSample>,
    /// Effective telemetry samples sorted chronologically by `QPC` tick.
    pub telemetry: Vec<&'a TelemetrySample>,
    /// Total raw recording duration in seconds.
    pub total_duration_secs: f64,
    /// Duration excluded as dirty segments (transitions, Alt+Tab, static menus) in seconds.
    pub filtered_dirty_secs: f64,
    /// Remaining effective gameplay duration in seconds.
    pub effective_duration_secs: f64,
    /// Per-category breakdown of excluded dirty durations.
    pub breakdown: CleaningBreakdown,
    /// Merged dirty `QPC` tick intervals excluded from analysis.
    pub dirty_intervals: Vec<TickInterval>,
}

/// Converts seconds to `QPC` ticks (clamping negative or non-finite inputs to `0`).
#[must_use]
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    clippy::cast_precision_loss
)]
pub(crate) fn secs_to_ticks(secs: f64, qpc_freq_hz: NonZeroU64) -> u64 {
    if !secs.is_finite() || secs <= 0.0 {
        return 0;
    }
    (secs * (qpc_freq_hz.get() as f64)).round() as u64
}

/// Converts `QPC` ticks to seconds.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub(crate) fn ticks_to_secs(ticks: u64, qpc_freq_hz: NonZeroU64) -> f64 {
    (ticks as f64) / (qpc_freq_hz.get() as f64)
}

/// Returns the preferred display interval in milliseconds for a single frame.
#[must_use]
pub(crate) fn display_interval_ms(frame: &FrameSample) -> f64 {
    frame
        .ms_between_display_change
        .unwrap_or(frame.ms_between_presents)
}

/// Runs schema validation and dirty-segment cleaning over a [`TraceArchive`].
///
/// # Errors
///
/// Returns [`EngineError::InvalidArchive`], [`EngineError::NoValidFrames`], or
/// [`EngineError::InsufficientEffectiveDuration`].
pub fn clean_archive<'a>(
    archive: &'a TraceArchive,
    config: &EngineThresholds,
) -> Result<CleanedSession<'a>, EngineError> {
    validate_archive(archive)?;
    if archive.frames.is_empty() {
        return Err(EngineError::NoValidFrames);
    }

    let qpc_freq = archive.header.qpc_frequency_hz;

    let mut sorted_frames: Vec<&FrameSample> = archive.frames.iter().collect();
    sorted_frames.sort_by_key(|f| f.qpc_tick);

    let mut sorted_telemetry: Vec<&TelemetrySample> = archive.telemetry.iter().collect();
    sorted_telemetry.sort_by_key(|t| t.qpc_tick);

    let mut sorted_markers: Vec<&SessionMarker> = archive.markers.iter().collect();
    sorted_markers.sort_by_key(|m| m.qpc_tick);

    let total_frames = sorted_frames.len();
    let session_start = sorted_frames[0].qpc_tick;
    let session_end = sorted_frames[total_frames - 1].qpc_tick;
    let total_ticks = session_end.0.saturating_sub(session_start.0);
    if total_ticks == 0 {
        return Err(EngineError::InsufficientEffectiveDuration {
            effective_secs: 0.0,
            min_required_secs: config.min_effective_duration_secs,
            breakdown: CleaningBreakdown {
                total_frames,
                ..CleaningBreakdown::default()
            },
        });
    }

    let (dirty_intervals, breakdown) = build_dirty_intervals_and_breakdown(
        &sorted_frames,
        &sorted_markers,
        session_start,
        session_end,
        total_ticks,
        qpc_freq,
        config,
    );

    let total_duration_secs = breakdown.total_duration_secs;
    let filtered_dirty_secs = breakdown.filtered_dirty_secs;
    let effective_duration_secs = (total_duration_secs - filtered_dirty_secs).max(0.0);

    let frames: Vec<&FrameSample> = sorted_frames
        .into_iter()
        .filter(|f| !is_tick_dirty(f.qpc_tick, &dirty_intervals))
        .collect();

    let telemetry: Vec<&TelemetrySample> = sorted_telemetry
        .into_iter()
        .filter(|t| !is_tick_dirty(t.qpc_tick, &dirty_intervals))
        .collect();

    if effective_duration_secs < config.min_effective_duration_secs {
        return Err(EngineError::InsufficientEffectiveDuration {
            effective_secs: effective_duration_secs,
            min_required_secs: config.min_effective_duration_secs,
            breakdown,
        });
    }

    if frames.is_empty() {
        return Err(EngineError::NoValidFrames);
    }

    Ok(CleanedSession {
        archive,
        frames,
        telemetry,
        total_duration_secs,
        filtered_dirty_secs,
        effective_duration_secs,
        breakdown,
        dirty_intervals,
    })
}

fn build_dirty_intervals_and_breakdown(
    sorted_frames: &[&FrameSample],
    sorted_markers: &[&SessionMarker],
    session_start: QpcTick,
    session_end: QpcTick,
    total_ticks: u64,
    qpc_freq: NonZeroU64,
    config: &EngineThresholds,
) -> (Vec<TickInterval>, CleaningBreakdown) {
    let mut trim_raw = Vec::new();
    let mut focus_raw = Vec::new();
    let mut mode_switch_raw = Vec::new();
    let mut static_menu_raw = Vec::new();
    let mut frame_gap_raw = Vec::new();

    // 1. Leading and trailing hotkey transition trims.
    let trim_start = secs_to_ticks(config.trim_start_secs, qpc_freq);
    if trim_start > 0 {
        trim_raw.push(TickInterval {
            start: session_start,
            end: QpcTick::new(
                session_start
                    .0
                    .saturating_add(trim_start)
                    .min(session_end.0),
            ),
        });
    }

    let trim_end = secs_to_ticks(config.trim_end_secs, qpc_freq);
    if trim_end > 0 {
        trim_raw.push(TickInterval {
            start: QpcTick::new(session_end.0.saturating_sub(trim_end).max(session_start.0)),
            end: QpcTick::new(session_end.0.saturating_add(1)),
        });
    }

    // 2. Focus loss and resolution / present-mode transition windows.
    collect_marker_dirty_intervals(
        sorted_markers,
        session_start,
        session_end,
        secs_to_ticks(config.marker_padding_secs, qpc_freq),
        &mut focus_raw,
        &mut mode_switch_raw,
    );

    // 3. Conservative static-menu / loading and frame-stall segments (> static_menu_min_secs).
    collect_static_menu_intervals(
        sorted_frames,
        session_start,
        session_end,
        qpc_freq,
        config,
        &mut static_menu_raw,
        &mut frame_gap_raw,
    );

    let measure = |ivs: &[TickInterval]| {
        merged_duration_secs(ivs, session_start, session_end, total_ticks, qpc_freq)
    };
    let trim_secs = measure(&trim_raw);
    let focus_loss_secs = measure(&focus_raw);
    let mode_switch_secs = measure(&mode_switch_raw);
    let static_menu_secs = measure(&static_menu_raw);
    let frame_gap_secs = measure(&frame_gap_raw);

    let mut raw_dirty = Vec::new();
    raw_dirty.extend(trim_raw);
    raw_dirty.extend(focus_raw);
    raw_dirty.extend(mode_switch_raw);
    raw_dirty.extend(static_menu_raw);
    raw_dirty.extend(frame_gap_raw);

    let dirty_intervals = merge_intervals(raw_dirty, session_start, session_end);
    let dirty_ticks: u64 = dirty_intervals
        .iter()
        .map(|iv| {
            iv.end
                .0
                .min(session_end.0)
                .saturating_sub(iv.start.0.min(session_end.0))
        })
        .sum();

    let total_duration_secs = ticks_to_secs(total_ticks, qpc_freq);
    let filtered_dirty_secs = ticks_to_secs(dirty_ticks.min(total_ticks), qpc_freq);
    let breakdown = CleaningBreakdown {
        total_frames: sorted_frames.len(),
        total_duration_secs,
        filtered_dirty_secs,
        trim_secs,
        focus_loss_secs,
        mode_switch_secs,
        static_menu_secs,
        frame_gap_secs,
    };

    (dirty_intervals, breakdown)
}

fn merged_duration_secs(
    intervals: &[TickInterval],
    session_start: QpcTick,
    session_end: QpcTick,
    total_ticks: u64,
    qpc_freq: NonZeroU64,
) -> f64 {
    if intervals.is_empty() {
        return 0.0;
    }
    let merged = merge_intervals(intervals.to_vec(), session_start, session_end);
    let ticks: u64 = merged
        .iter()
        .map(|iv| {
            iv.end
                .0
                .min(session_end.0)
                .saturating_sub(iv.start.0.min(session_end.0))
        })
        .sum();
    ticks_to_secs(ticks.min(total_ticks), qpc_freq)
}

fn collect_marker_dirty_intervals(
    markers: &[&SessionMarker],
    session_start: QpcTick,
    session_end: QpcTick,
    pad_ticks: u64,
    focus_out: &mut Vec<TickInterval>,
    mode_switch_out: &mut Vec<TickInterval>,
) {
    let mut focus_lost_at: Option<QpcTick> = None;

    for marker in markers {
        match marker.event {
            MarkerEvent::FocusLost => {
                if focus_lost_at.is_none() {
                    focus_lost_at = Some(marker.qpc_tick);
                }
            }
            MarkerEvent::FocusGained => {
                let start_raw = focus_lost_at.take().unwrap_or(session_start);
                focus_out.push(TickInterval {
                    start: QpcTick::new(start_raw.0.saturating_sub(pad_ticks).max(session_start.0)),
                    end: QpcTick::new(
                        marker
                            .qpc_tick
                            .0
                            .saturating_add(pad_ticks)
                            .min(session_end.0),
                    ),
                });
            }
            MarkerEvent::ResolutionChanged { .. } | MarkerEvent::PresentModeChanged { .. } => {
                mode_switch_out.push(TickInterval {
                    start: QpcTick::new(
                        marker
                            .qpc_tick
                            .0
                            .saturating_sub(pad_ticks)
                            .max(session_start.0),
                    ),
                    end: QpcTick::new(
                        marker
                            .qpc_tick
                            .0
                            .saturating_add(pad_ticks)
                            .min(session_end.0),
                    ),
                });
            }
            MarkerEvent::RecordingStarted | MarkerEvent::RecordingStopped => {}
        }
    }

    // If focus was lost and never regained before recording stopped, mark through session end.
    if let Some(lost_at) = focus_lost_at {
        focus_out.push(TickInterval {
            start: QpcTick::new(lost_at.0.saturating_sub(pad_ticks).max(session_start.0)),
            end: QpcTick::new(session_end.0.saturating_add(1)),
        });
    }
}

#[allow(clippy::cast_precision_loss)]
fn collect_static_menu_intervals(
    frames: &[&FrameSample],
    session_start: QpcTick,
    session_end: QpcTick,
    qpc_freq: NonZeroU64,
    config: &EngineThresholds,
    static_out: &mut Vec<TickInterval>,
    gap_out: &mut Vec<TickInterval>,
) {
    let one_sec_ticks = qpc_freq.get();
    let total_ticks = session_end.0.saturating_sub(session_start.0);
    let bucket_count = usize::try_from(total_ticks / one_sec_ticks).unwrap_or(0);
    if bucket_count == 0 {
        return;
    }

    let mut bucket_frames: Vec<Vec<&FrameSample>> = vec![Vec::new(); bucket_count];
    for frame in frames {
        let rel = frame.qpc_tick.0.saturating_sub(session_start.0);
        let idx = usize::try_from(rel / one_sec_ticks).unwrap_or(bucket_count);
        if idx < bucket_count {
            bucket_frames[idx].push(frame);
        }
    }

    let max_display_ms = if config.static_menu_max_fps > 0.0 {
        1_000.0 / config.static_menu_max_fps
    } else {
        f64::INFINITY
    };

    let mut is_gap = vec![false; bucket_count];
    let mut is_static_menu = vec![false; bucket_count];
    for (idx, bucket) in bucket_frames.iter().enumerate() {
        if bucket.is_empty() {
            // Complete frame-stream stall or black-screen loading gap.
            is_gap[idx] = true;
            continue;
        }

        let bucket_len = f64::from(u32::try_from(bucket.len()).unwrap_or(u32::MAX));
        let avg_display_ms =
            bucket.iter().map(|f| display_interval_ms(f)).sum::<f64>() / bucket_len;

        let mut gpu_busies: Vec<f64> = bucket.iter().filter_map(|f| f.ms_gpu_busy).collect();
        let median_gpu_busy = if gpu_busies.is_empty() {
            None
        } else {
            gpu_busies.sort_by(f64::total_cmp);
            Some(gpu_busies[gpu_busies.len() / 2])
        };

        let low_fps = avg_display_ms >= max_display_ms;
        let idle_gpu = median_gpu_busy.is_some_and(|g| g <= config.static_menu_max_gpu_busy_ms);

        // Conservative static-menu / loading filter (ADR-0004):
        // require genuinely low FPS paired with idle GPU (or absent `msGPUBusy`).
        // Never discard normal-FPS lightweight gameplay solely due to low `msGPUBusy`.
        if low_fps && (idle_gpu || median_gpu_busy.is_none()) {
            is_static_menu[idx] = true;
        }
    }

    let mut run_start: Option<usize> = None;
    for idx in 0..=bucket_count {
        let flagged = idx < bucket_count && (is_gap[idx] || is_static_menu[idx]);
        match (run_start, flagged) {
            (None, true) => run_start = Some(idx),
            (Some(start_idx), false) => {
                let run_secs = (idx.saturating_sub(start_idx)) as f64;
                if run_secs > config.static_menu_min_secs {
                    for (bucket_idx, &is_gap_bucket) in
                        is_gap.iter().enumerate().take(idx).skip(start_idx)
                    {
                        let iv =
                            TickInterval {
                                start: QpcTick::new(session_start.0.saturating_add(
                                    (bucket_idx as u64).saturating_mul(one_sec_ticks),
                                )),
                                end: QpcTick::new(session_start.0.saturating_add(
                                    ((bucket_idx + 1) as u64).saturating_mul(one_sec_ticks),
                                )),
                            };
                        if is_gap_bucket {
                            gap_out.push(iv);
                        } else {
                            static_out.push(iv);
                        }
                    }
                }
                run_start = None;
            }
            _ => {}
        }
    }
}

fn merge_intervals(
    mut intervals: Vec<TickInterval>,
    session_start: QpcTick,
    session_end: QpcTick,
) -> Vec<TickInterval> {
    let end_limit = session_end.0.saturating_add(1);
    intervals.retain(|iv| iv.end.0 > iv.start.0);
    for iv in &mut intervals {
        iv.start = QpcTick::new(iv.start.0.clamp(session_start.0, end_limit));
        iv.end = QpcTick::new(iv.end.0.clamp(session_start.0, end_limit));
    }
    intervals.retain(|iv| iv.end.0 > iv.start.0);
    intervals.sort_by_key(|iv| (iv.start.0, iv.end.0));

    let mut merged: Vec<TickInterval> = Vec::new();
    for iv in intervals {
        if let Some(last) = merged.last_mut()
            && iv.start.0 <= last.end.0
        {
            if iv.end.0 > last.end.0 {
                last.end = iv.end;
            }
            continue;
        }
        merged.push(iv);
    }
    merged
}

fn is_tick_dirty(tick: QpcTick, dirty: &[TickInterval]) -> bool {
    dirty.iter().any(|iv| iv.contains(tick))
}

#[cfg(test)]
mod tests {
    use super::*;
    use whylag_schema::{
        DiskType, FrameType, GpuAdapterInfo, HardwareProfile, PresentMode, SCHEMA_VERSION,
        TargetProcessInfo, TraceHeader,
    };

    const QPC_HZ: u64 = 10_000_000;

    fn make_archive(duration_secs: u64, fps: u32) -> TraceArchive {
        let qpc_freq = NonZeroU64::new(QPC_HZ).expect("non-zero");
        let fps_u64 = u64::from(fps);
        let step_ticks = QPC_HZ / fps_u64;
        let ms = 1_000.0 / f64::from(fps);
        let total_frames = duration_secs * fps_u64;

        let frames = (0..=total_frames)
            .map(|i| FrameSample {
                qpc_tick: QpcTick::new(1_000_000 + i * step_ticks),
                process_id: 100,
                ms_between_presents: ms,
                ms_between_display_change: Some(ms),
                ms_gpu_busy: Some(ms * 0.8),
                ms_cpu_busy: Some(ms * 0.4),
                ms_cpu_wait: Some(ms * 0.6),
                dropped: false,
                present_mode: PresentMode::HardwareIndependentFlip,
                frame_type: FrameType::Rendered,
            })
            .collect();

        TraceArchive {
            header: TraceHeader {
                schema_version: SCHEMA_VERSION,
                collector_version: "0.1.0".to_owned(),
                presentmon_version: Some("2.6.1".to_owned()),
                qpc_frequency_hz: qpc_freq,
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
            },
            frames,
            telemetry: Vec::new(),
            markers: Vec::new(),
        }
    }

    #[test]
    fn trims_start_and_end_transitions() {
        let archive = make_archive(30, 60);
        let cleaned = clean_archive(&archive, &EngineThresholds::default()).expect("valid session");
        assert!((cleaned.total_duration_secs - 30.0).abs() < 0.05);
        assert!((cleaned.filtered_dirty_secs - 3.0).abs() < 0.05);
        assert!((cleaned.effective_duration_secs - 27.0).abs() < 0.05);
    }

    #[test]
    fn rejects_sessions_shorter_than_minimum_effective_duration() {
        // 16s total minus 3s start/end trim = 13s < 15s minimum.
        let archive = make_archive(16, 60);
        let err = clean_archive(&archive, &EngineThresholds::default()).unwrap_err();
        assert!(matches!(
            err,
            EngineError::InsufficientEffectiveDuration { .. }
        ));
    }

    #[test]
    fn filters_focus_loss_and_resolution_change_markers() {
        let mut archive = make_archive(40, 60);
        let base = archive.frames[0].qpc_tick.0;
        archive.markers.push(SessionMarker {
            qpc_tick: QpcTick::new(base + 10 * QPC_HZ),
            event: MarkerEvent::FocusLost,
        });
        archive.markers.push(SessionMarker {
            qpc_tick: QpcTick::new(base + 15 * QPC_HZ),
            event: MarkerEvent::FocusGained,
        });
        archive.markers.push(SessionMarker {
            qpc_tick: QpcTick::new(base + 25 * QPC_HZ),
            event: MarkerEvent::ResolutionChanged {
                width: 1920,
                height: 1080,
            },
        });

        let cleaned = clean_archive(&archive, &EngineThresholds::default()).expect("cleaned ok");
        // Expected dirty: 3s trim + (5s focus + 2s padding) + 2s res change = 12s.
        assert!((cleaned.filtered_dirty_secs - 12.0).abs() < 0.1);
        assert!((cleaned.effective_duration_secs - 28.0).abs() < 0.1);
    }

    #[test]
    fn filters_prolonged_static_menu_segments() {
        let mut archive = make_archive(40, 60);
        let base = archive.frames[0].qpc_tick.0;
        // Turn seconds 15..21 (6 seconds > 3s threshold) into a genuine low-FPS idle loading screen
        // (~5 FPS, 200ms display interval, 0.5ms GPU busy).
        archive.frames.retain(|frame| {
            let rel_s = (frame.qpc_tick.0 - base) / QPC_HZ;
            if (15..21).contains(&rel_s) {
                let sub_tick = (frame.qpc_tick.0 - base) % QPC_HZ;
                sub_tick % (QPC_HZ / 5) < (QPC_HZ / 60)
            } else {
                true
            }
        });
        for frame in &mut archive.frames {
            let rel_s = (frame.qpc_tick.0 - base) / QPC_HZ;
            if (15..21).contains(&rel_s) {
                frame.ms_between_presents = 200.0;
                frame.ms_between_display_change = Some(200.0);
                frame.ms_gpu_busy = Some(0.5);
            }
        }

        let cleaned = clean_archive(&archive, &EngineThresholds::default()).expect("cleaned ok");
        // Expected dirty: 3s trim + 6s static menu = 9s.
        assert!((cleaned.filtered_dirty_secs - 9.0).abs() < 0.2);
        assert!((cleaned.effective_duration_secs - 31.0).abs() < 0.2);
        assert!((cleaned.breakdown.static_menu_secs - 6.0).abs() < 0.2);
        assert!(cleaned.breakdown.frame_gap_secs < 0.05);
    }

    #[test]
    fn retains_lightweight_high_fps_gameplay_with_low_gpu_busy() {
        // ADR-0004: lightweight 120 FPS gameplay with 0.5ms GPU busy must NOT be discarded.
        let mut archive = make_archive(30, 120);
        for frame in &mut archive.frames {
            frame.ms_gpu_busy = Some(0.5);
        }

        let cleaned = clean_archive(&archive, &EngineThresholds::default()).expect("cleaned ok");
        assert!((cleaned.effective_duration_secs - 27.0).abs() < 0.1);
        assert!((cleaned.breakdown.trim_secs - 3.0).abs() < 0.1);
        assert!(cleaned.breakdown.static_menu_secs < 0.05);
    }

    #[test]
    fn retains_gameplay_with_zero_gpu_busy_telemetry() {
        // ADR-0004: 60 FPS gameplay where driver/API reports 0.0ms GPU busy must NOT be discarded.
        let mut archive = make_archive(25, 60);
        for frame in &mut archive.frames {
            frame.ms_gpu_busy = Some(0.0);
        }

        let cleaned = clean_archive(&archive, &EngineThresholds::default()).expect("cleaned ok");
        assert!((cleaned.effective_duration_secs - 22.0).abs() < 0.1);
        assert!(cleaned.breakdown.static_menu_secs < 0.05);
    }

    #[test]
    fn filters_prolonged_frame_stream_gaps() {
        let mut archive = make_archive(40, 60);
        let base = archive.frames[0].qpc_tick.0;
        // Remove all frames during seconds 12..18 (6s complete frame-stream stall).
        archive.frames.retain(|frame| {
            let rel_s = (frame.qpc_tick.0 - base) / QPC_HZ;
            !(12..18).contains(&rel_s)
        });

        let cleaned = clean_archive(&archive, &EngineThresholds::default()).expect("cleaned ok");
        assert!((cleaned.breakdown.frame_gap_secs - 6.0).abs() < 0.2);
        assert!(cleaned.breakdown.static_menu_secs < 0.05);
        assert!((cleaned.effective_duration_secs - 31.0).abs() < 0.2);
    }

    #[test]
    fn insufficient_duration_error_includes_cleaning_breakdown() {
        let mut archive = make_archive(25, 60);
        let base = archive.frames[0].qpc_tick.0;
        // Focus lost from t=4s until session end leaves < 15s effective duration.
        archive.markers.push(SessionMarker {
            qpc_tick: QpcTick::new(base + 4 * QPC_HZ),
            event: MarkerEvent::FocusLost,
        });

        let err = clean_archive(&archive, &EngineThresholds::default()).unwrap_err();
        match err {
            EngineError::InsufficientEffectiveDuration {
                effective_secs,
                min_required_secs,
                breakdown,
            } => {
                assert!(effective_secs < min_required_secs);
                assert!((breakdown.total_duration_secs - 25.0).abs() < 0.1);
                assert_eq!(breakdown.total_frames, archive.frames.len());
                assert!((breakdown.trim_secs - 3.0).abs() < 0.1);
                assert!((breakdown.focus_loss_secs - 22.0).abs() < 0.2);
                assert!(breakdown.static_menu_secs < 0.05);
            }
            other => panic!("expected InsufficientEffectiveDuration, got {other:?}"),
        }
    }
}
