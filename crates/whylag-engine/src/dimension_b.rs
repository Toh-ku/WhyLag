//! Dimension B transient stutter detection and 6-tier causal absorption attribution.

use std::collections::HashMap;

use whylag_schema::{
    FrameSample, KernelStutterEvent, MetricValue, QpcTick, ReportLocale, StutterCategorySummary,
    StutterCause, TelemetrySample,
};

use crate::cleaner::{CleanedSession, display_interval_ms, secs_to_ticks};
use crate::config::EngineThresholds;
use crate::metrics::SessionMetrics;

/// One detected transient stutter event with its absorbed root cause.
#[derive(Debug, Clone, PartialEq)]
pub struct StutterEvent {
    /// Monotonic `QPC` timestamp of the stuttering frame.
    pub qpc_tick: QpcTick,
    /// Actual display interval (ms) of the stuttering frame.
    pub display_ms: f64,
    /// Trailing 1-second rolling median display interval (ms) immediately prior to the stutter.
    pub baseline_ms: f64,
    /// Single absorbed root cause according to Dimension B causal priority.
    pub cause: StutterCause,
    /// Optional offending process name (e.g., for `BackgroundProcess` attribution).
    pub offending_process: Option<String>,
}

/// Aggregated result of Dimension B stutter analysis.
#[derive(Debug, Clone)]
pub struct DimensionBResult {
    /// Individual detected stutter events in chronological order.
    pub events: Vec<StutterEvent>,
    /// Total count of detected stutters across effective gameplay.
    pub total_stutters: u32,
    /// Detected stutters per minute of effective gameplay.
    pub stutters_per_min: f64,
    /// Aggregated stutter breakdown sorted by frequency then causal priority.
    pub breakdown: Vec<StutterCategorySummary>,
}

/// Detects transient stutters and attributes each event using the causal absorption chain
/// in the default Simplified Chinese locale.
#[must_use]
pub fn evaluate_dimension_b(
    session: &CleanedSession<'_>,
    metrics: &SessionMetrics,
    config: &EngineThresholds,
) -> DimensionBResult {
    evaluate_dimension_b_localized(session, metrics, config, ReportLocale::ZhCn)
}

/// Detects transient stutters and attributes each event using the causal absorption chain
/// in the requested [`ReportLocale`].
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn evaluate_dimension_b_localized(
    session: &CleanedSession<'_>,
    metrics: &SessionMetrics,
    config: &EngineThresholds,
    locale: ReportLocale,
) -> DimensionBResult {
    let qpc_freq = session.archive.header.qpc_frequency_hz;
    let etw_pre = secs_to_ticks(config.stutter_etw_pre_ms / 1_000.0, qpc_freq);
    let etw_post = secs_to_ticks(config.stutter_etw_post_ms / 1_000.0, qpc_freq);
    let state_half = secs_to_ticks(config.stutter_state_window_ms / 1_000.0, qpc_freq);
    let pre_baseline_lookback = secs_to_ticks(1.5, qpc_freq);

    let is_uma = session
        .archive
        .header
        .hardware
        .gpus
        .iter()
        .all(|g| g.is_uma);

    let mut events = Vec::new();

    for (idx, frame) in session.frames.iter().enumerate() {
        if frame.dropped {
            continue;
        }
        let display_ms = display_interval_ms(frame);
        let baseline_ms = metrics
            .rolling_display_medians_ms
            .get(idx)
            .copied()
            .unwrap_or(metrics.median_display_ms);
        let threshold_ms = config
            .stutter_abs_min_ms
            .max(config.stutter_rolling_multiplier * baseline_ms);

        if display_ms <= threshold_ms {
            continue;
        }

        let rolling_gpu_busy = metrics
            .rolling_gpu_busy_medians_ms
            .get(idx)
            .copied()
            .flatten();

        let (cause, offending_process) = attribute_stutter(
            frame,
            rolling_gpu_busy,
            &session.telemetry,
            session.archive.header.hardware.total_ram_mb as f64,
            is_uma,
            WindowTicks {
                etw_pre,
                etw_post,
                state_half,
                pre_baseline_lookback,
            },
            config,
        );

        events.push(StutterEvent {
            qpc_tick: frame.qpc_tick,
            display_ms,
            baseline_ms,
            cause,
            offending_process,
        });
    }

    let total_stutters = u32::try_from(events.len()).unwrap_or(u32::MAX);
    let stutters_per_min = if session.effective_duration_secs > 0.0 {
        f64::from(total_stutters) / (session.effective_duration_secs / 60.0)
    } else {
        0.0
    };

    let breakdown = summarize_breakdown(&events, locale);

    DimensionBResult {
        events,
        total_stutters,
        stutters_per_min,
        breakdown,
    }
}

#[derive(Clone, Copy)]
struct WindowTicks {
    etw_pre: u64,
    etw_post: u64,
    state_half: u64,
    pre_baseline_lookback: u64,
}

fn slice_telemetry_window<'a>(
    telemetry: &'a [&'a TelemetrySample],
    start: u64,
    end: u64,
) -> &'a [&'a TelemetrySample] {
    let lo = telemetry.partition_point(|t| t.qpc_tick.0 < start);
    let hi = telemetry.partition_point(|t| t.qpc_tick.0 <= end);
    &telemetry[lo..hi]
}

fn attribute_stutter(
    frame: &FrameSample,
    rolling_gpu_busy: Option<f64>,
    telemetry: &[&TelemetrySample],
    fallback_total_ram_mb: f64,
    is_uma: bool,
    windows: WindowTicks,
    config: &EngineThresholds,
) -> (StutterCause, Option<String>) {
    let tick = frame.qpc_tick.0;

    let etw_slice = slice_telemetry_window(
        telemetry,
        tick.saturating_sub(windows.etw_pre),
        tick.saturating_add(windows.etw_post),
    );
    let state_slice = slice_telemetry_window(
        telemetry,
        tick.saturating_sub(windows.state_half),
        tick.saturating_add(windows.state_half),
    );
    let pre_slice = slice_telemetry_window(
        telemetry,
        tick.saturating_sub(windows.pre_baseline_lookback),
        tick.saturating_sub(windows.state_half).saturating_sub(1),
    );

    // Priority 1: WDDM shared VRAM spill jump (absorbs downstream paging and disk symptoms).
    if !is_uma && has_shared_vram_jump(pre_slice, state_slice, config.stutter_shared_vram_jump_mb) {
        return (StutterCause::VramSpill, None);
    }

    // Priority 2: Physical RAM exhaustion paired with ETW HardFault burst or high page reads.
    if has_ram_paging_burst(etw_slice, state_slice, fallback_total_ram_mb, config) {
        return (StutterCause::RamPaging, None);
    }

    // Priority 3: High-latency physical disk read belonging to the target game process.
    if has_target_disk_read_spike(etw_slice, config.stutter_disk_latency_min_ms) {
        return (StutterCause::DiskReadLatency, None);
    }

    // Priority 4: Non-game background process CPU or disk I/O contention.
    if let Some(proc_name) = find_background_contender(etw_slice, state_slice, config) {
        return (StutterCause::BackgroundProcess, Some(proc_name));
    }

    // Priority 5: Target CPU spike paired with sharp msGPUBusy drop (e.g., shader compilation).
    if has_cpu_spike_with_gpu_drop(frame, rolling_gpu_busy, state_slice, config) {
        return (StutterCause::CpuSpikeOrShaderCompile, None);
    }

    // Priority 6: Honest fallback when all observed hardware signals remain calm.
    (StutterCause::NoHardwareAnomaly, None)
}

fn has_shared_vram_jump(
    pre_slice: &[&TelemetrySample],
    state_slice: &[&TelemetrySample],
    min_jump_mb: f64,
) -> bool {
    let window_max = state_slice
        .iter()
        .filter_map(|t| t.gpu.as_ref())
        .filter_map(|g| g.wddm_shared_mb.as_option().copied())
        .max_by(f64::total_cmp);

    let Some(peak) = window_max else {
        return false;
    };

    let pre_min = pre_slice
        .iter()
        .filter_map(|t| t.gpu.as_ref())
        .filter_map(|g| g.wddm_shared_mb.as_option().copied())
        .min_by(f64::total_cmp)
        .or_else(|| {
            state_slice
                .iter()
                .filter_map(|t| t.gpu.as_ref())
                .filter_map(|g| g.wddm_shared_mb.as_option().copied())
                .min_by(f64::total_cmp)
        });

    pre_min.is_some_and(|base| (peak - base) >= min_jump_mb)
}

fn has_ram_paging_burst(
    etw_slice: &[&TelemetrySample],
    state_slice: &[&TelemetrySample],
    fallback_total_ram_mb: f64,
    config: &EngineThresholds,
) -> bool {
    let ram_high = state_slice
        .iter()
        .filter_map(|t| t.memory.as_ref())
        .any(|m| {
            let total = m
                .ram_total_mb
                .as_option()
                .copied()
                .unwrap_or(fallback_total_ram_mb);
            matches!(m.ram_used_mb, MetricValue::Available(used) if total > 0.0 && (used / total) >= config.ram_used_ratio_min)
        });

    let target_hard_faults: u32 = etw_slice
        .iter()
        .flat_map(|t| t.kernel_events.iter())
        .filter_map(|ev| match ev {
            KernelStutterEvent::HardFault {
                count,
                is_target_process: true,
                ..
            } => Some(*count),
            _ => None,
        })
        .sum();

    let high_page_reads = state_slice
        .iter()
        .filter_map(|t| t.memory.as_ref())
        .any(|m| {
            matches!(
                m.page_reads_per_sec,
                MetricValue::Available(pr) if pr >= config.ram_page_reads_min_per_sec
            )
        });

    let has_ram_telemetry = state_slice.iter().any(|t| {
        t.memory
            .as_ref()
            .is_some_and(|m| m.ram_used_mb.is_available())
    });

    let paging_signal =
        target_hard_faults >= config.stutter_hard_fault_min_count || high_page_reads;
    paging_signal
        && (ram_high
            || (!has_ram_telemetry && target_hard_faults >= config.stutter_hard_fault_min_count))
}

fn has_target_disk_read_spike(etw_slice: &[&TelemetrySample], min_latency_ms: f64) -> bool {
    etw_slice
        .iter()
        .flat_map(|t| t.kernel_events.iter())
        .any(|ev| {
            matches!(
                ev,
                KernelStutterEvent::DiskIo {
                    latency_ms,
                    is_target_process: true,
                    ..
                } if *latency_ms >= min_latency_ms
            )
        })
}

fn find_background_contender(
    etw_slice: &[&TelemetrySample],
    state_slice: &[&TelemetrySample],
    config: &EngineThresholds,
) -> Option<String> {
    // Check periodic background process CPU/disk bursts first.
    let mut best_proc: Option<(&str, f64)> = None;
    for sample in state_slice {
        for spike in &sample.background_spikes {
            let cpu_trigger = spike.cpu_pct >= config.stutter_bg_cpu_min_pct;
            let disk_trigger = matches!(
                spike.disk_read_bytes_per_sec,
                MetricValue::Available(bps) if bps >= config.stutter_bg_disk_min_bytes_per_sec
            );
            if cpu_trigger || disk_trigger {
                let score = spike.cpu_pct + if disk_trigger { 50.0 } else { 0.0 };
                if best_proc.is_none_or(|(_, best)| score > best) {
                    best_proc = Some((spike.process_name.as_str(), score));
                }
            }
        }
    }
    if let Some((name, _)) = best_proc {
        return Some(name.to_owned());
    }

    // Fallback to non-target high-latency ETW DiskIo events.
    for sample in etw_slice {
        for ev in &sample.kernel_events {
            if let KernelStutterEvent::DiskIo {
                latency_ms,
                is_target_process: false,
                process_name,
                ..
            } = ev
                && *latency_ms >= config.stutter_disk_latency_min_ms
            {
                return Some(process_name.clone());
            }
        }
    }

    None
}

fn has_cpu_spike_with_gpu_drop(
    frame: &FrameSample,
    rolling_gpu_busy: Option<f64>,
    state_slice: &[&TelemetrySample],
    config: &EngineThresholds,
) -> bool {
    let cpu_spiked = state_slice.iter().filter_map(|t| t.cpu.as_ref()).any(|c| {
        matches!(
            c.max_core_utilization_pct,
            MetricValue::Available(pct) if pct >= config.stutter_cpu_spike_min_pct
        )
    });

    if !cpu_spiked {
        return false;
    }

    match (frame.ms_gpu_busy, rolling_gpu_busy) {
        (Some(cur), Some(baseline)) if baseline > 0.0 => {
            cur <= baseline * config.stutter_gpu_drop_ratio_max
        }
        _ => false,
    }
}

fn summarize_breakdown(
    events: &[StutterEvent],
    locale: ReportLocale,
) -> Vec<StutterCategorySummary> {
    let mut counts: HashMap<StutterCause, u32> = HashMap::new();
    let mut bg_procs: HashMap<&str, u32> = HashMap::new();
    let en = locale.is_english();

    for ev in events {
        *counts.entry(ev.cause).or_insert(0) += 1;
        if ev.cause == StutterCause::BackgroundProcess
            && let Some(proc_name) = ev.offending_process.as_deref()
        {
            *bg_procs.entry(proc_name).or_insert(0) += 1;
        }
    }

    let mut entries: Vec<(StutterCause, u32)> = counts.into_iter().collect();
    entries.sort_by(|(cause_a, count_a), (cause_b, count_b)| {
        count_b.cmp(count_a).then_with(|| cause_a.cmp(cause_b))
    });

    entries
        .into_iter()
        .map(|(cause, count)| {
            let detail = match cause {
                StutterCause::VramSpill => if en {
                    "VRAM spill into shared system RAM (absorbs downstream paging/disk jitter)"
                } else {
                    "显存溢出换页（共享显存跃升，并吸收其连带内存/磁盘抖动）"
                }
                .to_owned(),
                StutterCause::RamPaging => if en {
                    "Physical RAM exhaustion triggering hard page faults from disk"
                } else {
                    "内存吃紧并触发虚拟内存硬分页读盘"
                }
                .to_owned(),
                StutterCause::DiskReadLatency => if en {
                    "High-latency physical disk reads stalling asset streaming"
                } else {
                    "硬盘物理读取高延迟（游戏流式加载受阻）"
                }
                .to_owned(),
                StutterCause::BackgroundProcess => {
                    let top_proc = bg_procs
                        .iter()
                        .max_by_key(|&(_, c)| *c)
                        .map(|(&name, _)| name);
                    match (en, top_proc) {
                        (true, Some(name)) => {
                            format!("Background process contention (top contender: {name})")
                        }
                        (true, None) => {
                            "Non-game background process CPU or disk I/O contention".to_owned()
                        }
                        (false, Some(name)) => format!("后台进程抢占资源（主要关联进程：{name}）"),
                        (false, None) => "后台非游戏进程瞬时抢占 CPU 或磁盘资源".to_owned(),
                    }
                }
                StutterCause::CpuSpikeOrShaderCompile => if en {
                    "Transient CPU spike with GPU idle wait (typical shader compile or area load)"
                } else {
                    "CPU 瞬时冲顶且显卡空等（典型着色器编译或新区域逻辑加载）"
                }
                .to_owned(),
                StutterCause::NoHardwareAnomaly => if en {
                    "No hardware anomaly observed (likely engine limit, network sync, or driver wait)"
                } else {
                    "未观测到明显硬件异常（可能为游戏引擎、网络同步或驱动等待）"
                }
                .to_owned(),
            };
            StutterCategorySummary {
                cause,
                count,
                detail,
            }
        })
        .collect()
}
