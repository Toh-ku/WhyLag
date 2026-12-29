//! Dimension A sustained bottleneck assessment (`D0`–`D8`) using multi-factor evidence
//! and cross-validation. Supports concurrent primary + secondary findings with confidence.

use std::collections::HashMap;

use whylag_schema::{
    BottleneckFinding, BottleneckKind, Confidence, GpuAdapterInfo, MetricValue, ReportLocale,
    SeverityLight,
};

use crate::cleaner::CleanedSession;
use crate::config::EngineThresholds;
use crate::metrics::{SessionMetrics, median, quantile};

/// Result of Dimension A sustained bottleneck analysis.
#[derive(Debug, Clone)]
pub struct DimensionAResult {
    /// Primary sustained bottleneck finding.
    pub primary: BottleneckFinding,
    /// Optional concurrent secondary bottleneck finding (e.g., `VramSpill` + `GpuBound`).
    pub secondary: Option<BottleneckFinding>,
    /// Overall traffic-light severity status.
    pub severity: SeverityLight,
}

#[derive(Debug, Default)]
struct TelemetrySummary<'a> {
    active_gpu: Option<&'a GpuAdapterInfo>,
    active_gpu_bus_id: Option<String>,
    gpu_temp_limited_ratio: Option<f64>,
    gpu_temp_median_c: Option<f64>,
    cpu_thermal_throttled: bool,
    cpu_temp_median_c: Option<f64>,
    cpu_tjmax_c: Option<f64>,
    dedicated_vram_ratio: Option<f64>,
    dedicated_vram_peak_gb: Option<f64>,
    total_vram_gb: Option<f64>,
    shared_vram_delta_mb: Option<f64>,
    shared_vram_median_mb: Option<f64>,
    ram_used_ratio: Option<f64>,
    page_reads_median: Option<f64>,
    gpu_freq_ratio_median: Option<f64>,
    gpu_power_ratio_median: Option<f64>,
    gpu_power_limited_ratio: Option<f64>,
    cpu_max_core_median: Option<f64>,
}

/// Evaluates Dimension A (`D0`–`D8`) in the default Simplified Chinese locale.
#[must_use]
pub fn evaluate_dimension_a(
    session: &CleanedSession<'_>,
    metrics: &SessionMetrics,
    config: &EngineThresholds,
) -> DimensionAResult {
    evaluate_dimension_a_localized(session, metrics, config, ReportLocale::ZhCn)
}

/// Evaluates Dimension A (`D0`–`D8`) over a cleaned session in the requested [`ReportLocale`].
#[must_use]
pub fn evaluate_dimension_a_localized(
    session: &CleanedSession<'_>,
    metrics: &SessionMetrics,
    config: &EngineThresholds,
    locale: ReportLocale,
) -> DimensionAResult {
    let summary = summarize_telemetry(session, config);

    // D0: Discrete GPU present, but target game is rendering on an integrated GPU.
    if let Some(d0) = detect_igpu_fallback(session, &summary, locale) {
        return DimensionAResult {
            primary: d0,
            secondary: None,
            severity: SeverityLight::Red,
        };
    }

    let (gpu_boosted, gpu_downclocked, has_gpu_clock_or_power) =
        classify_gpu_clock_state(&summary, config);
    let cpu_saturated = is_cpu_saturated(&summary, metrics, config);
    let gpu_ratio = metrics.gpu_bound_ratio.as_option().copied();

    let mut findings: Vec<BottleneckFinding> = Vec::new();

    // D2: Explicit thermal throttling (never triggered by power limit or PL2->PL1 clock drops).
    if let Some(d2) = detect_thermal_throttling(&summary, config, locale) {
        findings.push(d2);
    }

    // D3: VRAM spill (strictly exempted on UMA iGPU / handheld APU architectures).
    let d3_detected = if let Some(d3) = detect_vram_spill(&summary, config, locale) {
        findings.push(d3);
        true
    } else {
        false
    };

    // D4: Physical RAM paging (discounted when only mild collateral of D3 VRAM spill).
    if let Some(d4) = detect_ram_paging(&summary, config, d3_detected, locale) {
        findings.push(d4);
    }

    // D1: Frame-rate cap / VSync / G-Sync + Reflex (checked when no hardware fault D2..D4).
    if findings.is_empty()
        && let Some(d1) =
            detect_fps_cap(session, metrics, config, gpu_boosted, cpu_saturated, locale)
    {
        return DimensionAResult {
            primary: d1,
            secondary: None,
            severity: SeverityLight::Green,
        };
    }

    // D5: Sustained GPU compute bottleneck (cross-validated against GPU downclocking).
    if let Some(d5) = detect_gpu_bound(
        gpu_ratio,
        &summary,
        config,
        gpu_boosted,
        gpu_downclocked,
        has_gpu_clock_or_power,
        locale,
    ) {
        findings.push(d5);
    }

    // D6: Sustained CPU / memory subsystem bottleneck (cross-validated against CPU saturation).
    if let Some(d6) = detect_cpu_bound(
        gpu_ratio,
        metrics,
        &summary,
        config,
        gpu_downclocked,
        locale,
    ) {
        findings.push(d6);
    }

    // Select primary and optional concurrent secondary finding.
    if !findings.is_empty() {
        let primary = findings.remove(0);
        let secondary = findings.into_iter().next();
        let severity = severity_for_finding(&primary, secondary.as_ref());
        return DimensionAResult {
            primary,
            secondary,
            severity,
        };
    }

    build_balanced_or_underutilized_result(gpu_ratio, &summary, config, locale)
}

fn build_balanced_or_underutilized_result(
    gpu_ratio: Option<f64>,
    summary: &TelemetrySummary<'_>,
    config: &EngineThresholds,
    locale: ReportLocale,
) -> DimensionAResult {
    let en = locale.is_english();

    // D8: Balanced workload when GPU_Bound_Ratio sits cleanly in (low, high).
    if let Some(ratio) = gpu_ratio
        && ratio > config.gpu_bound_ratio_low
        && ratio < config.gpu_bound_ratio_high
    {
        return DimensionAResult {
            primary: BottleneckFinding {
                kind: BottleneckKind::Balanced,
                confidence: Confidence::Medium,
                label: if en {
                    "Balanced Hardware Load"
                } else {
                    "硬件负载基本均衡"
                }
                .to_owned(),
                summary: if en {
                    "CPU and GPU load are reasonably balanced with no dominant single-component hardware bottleneck observed."
                } else {
                    "当前 CPU 与显卡匹配较为均衡，未观测到明显的单一硬件短板。"
                }
                .to_owned(),
                evidence: vec![if en {
                    format!("Median GPU Busy ratio {:.0}%", ratio * 100.0)
                } else {
                    format!("显卡干活比例中位数 {:.0}%", ratio * 100.0)
                }],
            },
            secondary: None,
            severity: SeverityLight::Green,
        };
    }

    // D7: Honest low-confidence fallback when hardware is underutilized or evidence is missing.
    let mut evidence = Vec::new();
    if let Some(ratio) = gpu_ratio {
        evidence.push(if en {
            format!(
                "Median GPU Busy ratio {:.0}% (underutilized)",
                ratio * 100.0
            )
        } else {
            format!("显卡干活比例中位数 {:.0}%（未吃满）", ratio * 100.0)
        });
    } else {
        evidence.push(
            if en {
                "Missing valid msGPUBusy frame timing data"
            } else {
                "缺少有效的 msGPUBusy 帧数据"
            }
            .to_owned(),
        );
    }
    if let Some(core) = summary.cpu_max_core_median {
        evidence.push(if en {
            format!("Median peak CPU core load {core:.0}% (underutilized)")
        } else {
            format!("CPU 单核最高负载中位数 {core:.0}%（未吃满）")
        });
    }

    DimensionAResult {
        primary: BottleneckFinding {
            kind: BottleneckKind::UnderutilizedHardware,
            confidence: Confidence::Low,
            label: if en {
                "Hardware Underutilized (Likely Non-Hardware Limit)"
            } else {
                "硬件均未跑满（疑似非硬件瓶颈）"
            }
            .to_owned(),
            summary: if en {
                "Neither CPU nor GPU is saturated and no thermal or memory fault was observed. Do not blindly upgrade hardware; check engine caps, Windows power plan, drivers, or network sync."
            } else {
                "CPU 与显卡均未满载且无明显温控/内存瓶颈，不建议盲目升级硬件；请优先排查游戏引擎上限、电源模式、驱动或网络同步。"
            }
            .to_owned(),
            evidence,
        },
        secondary: None,
        severity: SeverityLight::GrayUncertain,
    }
}

#[derive(Default)]
struct TelemetryAccumulator<'a> {
    bus_counts: HashMap<&'a str, usize>,
    gpu_temp_limited_true: usize,
    gpu_temp_limited_total: usize,
    gpu_temps: Vec<f64>,
    cpu_temps: Vec<f64>,
    cpu_tjmaxes: Vec<f64>,
    cpu_near_tjmax: usize,
    cpu_temp_total: usize,
    dedicated_ratios: Vec<f64>,
    dedicated_mbs: Vec<f64>,
    total_vram_mbs: Vec<f64>,
    shared_mbs: Vec<f64>,
    ram_ratios: Vec<f64>,
    page_reads: Vec<f64>,
    gpu_freq_ratios: Vec<f64>,
    gpu_power_ratios: Vec<f64>,
    gpu_power_limited_true: usize,
    gpu_power_limited_total: usize,
    cpu_max_cores: Vec<f64>,
}

impl<'a> TelemetryAccumulator<'a> {
    fn ingest_gpu(&mut self, gpu: &'a whylag_schema::GpuTelemetry) {
        if let Some(bus_id) = &gpu.pci_bus_id {
            *self.bus_counts.entry(bus_id.as_str()).or_insert(0) += 1;
        }
        if let MetricValue::Available(limited) = gpu.temperature_limited {
            self.gpu_temp_limited_total += 1;
            if limited {
                self.gpu_temp_limited_true += 1;
            }
        }
        if let MetricValue::Available(t) = gpu.temperature_c {
            self.gpu_temps.push(t);
        }
        if let (MetricValue::Available(eff), MetricValue::Available(nom)) =
            (gpu.effective_frequency_mhz, gpu.nominal_frequency_mhz)
            && nom > 0.0
        {
            self.gpu_freq_ratios.push(eff / nom);
        }
        if let (MetricValue::Available(pwr), MetricValue::Available(limit)) =
            (gpu.power_w, gpu.sustained_power_limit_w)
            && limit > 0.0
        {
            self.gpu_power_ratios.push(pwr / limit);
        }
        if let MetricValue::Available(limited) = gpu.power_limited {
            self.gpu_power_limited_total += 1;
            if limited {
                self.gpu_power_limited_true += 1;
            }
        }

        let vram_total = gpu.vram_size_mb.as_option().copied();
        if let Some(sz) = vram_total {
            self.total_vram_mbs.push(sz);
        }
        let ded = gpu
            .wddm_dedicated_mb
            .as_option()
            .copied()
            .or_else(|| gpu.vram_used_mb.as_option().copied());
        if let Some(d) = ded {
            self.dedicated_mbs.push(d);
            if let Some(total) = vram_total
                && total > 0.0
            {
                self.dedicated_ratios.push(d / total);
            }
        }
        if let MetricValue::Available(shared) = gpu.wddm_shared_mb {
            self.shared_mbs.push(shared);
        }
    }

    fn ingest_cpu(&mut self, cpu: &whylag_schema::CpuTelemetry, config: &EngineThresholds) {
        if let MetricValue::Available(core) = cpu.max_core_utilization_pct {
            self.cpu_max_cores.push(core);
        }
        if let MetricValue::Available(t) = cpu.temperature_c {
            self.cpu_temps.push(t);
            if let MetricValue::Available(tj) = cpu.tjmax_c {
                self.cpu_tjmaxes.push(tj);
                self.cpu_temp_total += 1;
                if tj - t <= config.cpu_tjmax_margin_c {
                    self.cpu_near_tjmax += 1;
                }
            }
        }
    }

    fn ingest_memory(&mut self, mem: &whylag_schema::MemoryTelemetry, fallback_total_ram_mb: f64) {
        let total_ram = mem
            .ram_total_mb
            .as_option()
            .copied()
            .unwrap_or(fallback_total_ram_mb);
        if let MetricValue::Available(used) = mem.ram_used_mb
            && total_ram > 0.0
        {
            self.ram_ratios.push(used / total_ram);
        }
        if let MetricValue::Available(pr) = mem.page_reads_per_sec {
            self.page_reads.push(pr);
        }
    }

    #[allow(clippy::cast_precision_loss)]
    fn finalize(
        mut self,
        session: &CleanedSession<'a>,
        config: &EngineThresholds,
    ) -> TelemetrySummary<'a> {
        let dominant_bus = self
            .bus_counts
            .into_iter()
            .max_by_key(|&(_, count)| count)
            .map(|(bus, _)| bus.to_owned());

        let active_gpu = dominant_bus
            .as_deref()
            .and_then(|bus| {
                session
                    .archive
                    .header
                    .hardware
                    .gpus
                    .iter()
                    .find(|g| g.pci_bus_id.eq_ignore_ascii_case(bus))
            })
            .or_else(|| {
                session
                    .archive
                    .header
                    .hardware
                    .gpus
                    .iter()
                    .find(|g| g.is_discrete)
                    .or_else(|| session.archive.header.hardware.gpus.first())
            });

        if self.dedicated_ratios.is_empty()
            && !self.dedicated_mbs.is_empty()
            && let Some(gpu) = active_gpu
            && gpu.vram_mb > 0
        {
            let total = gpu.vram_mb as f64;
            self.dedicated_ratios = self.dedicated_mbs.iter().map(|d| d / total).collect();
        }

        let shared_vram_delta_mb = if self.shared_mbs.len() >= 2 {
            let baseline = quantile(&self.shared_mbs, 0.10).unwrap_or(self.shared_mbs[0]);
            let peak = self
                .shared_mbs
                .iter()
                .copied()
                .max_by(f64::total_cmp)
                .unwrap_or(baseline);
            Some((peak - baseline).max(0.0))
        } else {
            None
        };

        TelemetrySummary {
            active_gpu,
            active_gpu_bus_id: dominant_bus,
            gpu_temp_limited_ratio: ratio_of(
                self.gpu_temp_limited_true,
                self.gpu_temp_limited_total,
            ),
            gpu_temp_median_c: median(&self.gpu_temps),
            cpu_thermal_throttled: ratio_of(self.cpu_near_tjmax, self.cpu_temp_total)
                .is_some_and(|r| r >= config.thermal_limited_min_ratio),
            cpu_temp_median_c: median(&self.cpu_temps),
            cpu_tjmax_c: median(&self.cpu_tjmaxes),
            dedicated_vram_ratio: median(&self.dedicated_ratios),
            dedicated_vram_peak_gb: self
                .dedicated_mbs
                .iter()
                .copied()
                .max_by(f64::total_cmp)
                .map(|mb| mb / 1024.0),
            total_vram_gb: median(&self.total_vram_mbs)
                .or_else(|| active_gpu.map(|g| g.vram_mb as f64))
                .map(|mb| mb / 1024.0),
            shared_vram_delta_mb,
            shared_vram_median_mb: median(&self.shared_mbs),
            ram_used_ratio: median(&self.ram_ratios),
            page_reads_median: median(&self.page_reads),
            gpu_freq_ratio_median: median(&self.gpu_freq_ratios),
            gpu_power_ratio_median: median(&self.gpu_power_ratios),
            gpu_power_limited_ratio: ratio_of(
                self.gpu_power_limited_true,
                self.gpu_power_limited_total,
            ),
            cpu_max_core_median: median(&self.cpu_max_cores),
        }
    }
}

#[allow(clippy::cast_precision_loss)]
fn ratio_of(part: usize, total: usize) -> Option<f64> {
    if total == 0 {
        None
    } else {
        Some(part as f64 / total as f64)
    }
}

#[allow(clippy::cast_precision_loss)]
fn summarize_telemetry<'a>(
    session: &CleanedSession<'a>,
    config: &EngineThresholds,
) -> TelemetrySummary<'a> {
    let mut acc = TelemetryAccumulator::default();
    let fallback_ram = session.archive.header.hardware.total_ram_mb as f64;
    for sample in &session.telemetry {
        if let Some(gpu) = &sample.gpu {
            acc.ingest_gpu(gpu);
        }
        if let Some(cpu) = &sample.cpu {
            acc.ingest_cpu(cpu, config);
        }
        if let Some(mem) = &sample.memory {
            acc.ingest_memory(mem, fallback_ram);
        }
    }
    acc.finalize(session, config)
}

fn detect_igpu_fallback(
    session: &CleanedSession<'_>,
    summary: &TelemetrySummary<'_>,
    locale: ReportLocale,
) -> Option<BottleneckFinding> {
    let en = locale.is_english();
    let discrete_gpu = session
        .archive
        .header
        .hardware
        .gpus
        .iter()
        .find(|g| g.is_discrete)?;
    let active_bus = summary.active_gpu_bus_id.as_deref()?;
    let active_gpu = session
        .archive
        .header
        .hardware
        .gpus
        .iter()
        .find(|g| g.pci_bus_id.eq_ignore_ascii_case(active_bus))?;

    if !active_gpu.is_discrete {
        return Some(BottleneckFinding {
            kind: BottleneckKind::IgpuFallback,
            confidence: Confidence::High,
            label: if en {
                "Running on Integrated GPU"
            } else {
                "游戏误跑在核显上"
            }
            .to_owned(),
            summary: if en {
                format!(
                    "Detected discrete GPU {}, but the game is actively rendering on integrated GPU {}. Assign this game to High Performance in Windows Graphics settings.",
                    discrete_gpu.name, active_gpu.name
                )
            } else {
                format!(
                    "检测到本机配备独立显卡 {}，但当前游戏实际运行在集成核显 {} 上，请在系统图形设置中切换至高性能独显。",
                    discrete_gpu.name, active_gpu.name
                )
            },
            evidence: vec![
                if en {
                    format!(
                        "Active render GPU: {} (PCI {})",
                        active_gpu.name, active_gpu.pci_bus_id
                    )
                } else {
                    format!(
                        "活跃渲染设备：{} (PCI {})",
                        active_gpu.name, active_gpu.pci_bus_id
                    )
                },
                if en {
                    format!(
                        "Idle discrete GPU: {} (PCI {})",
                        discrete_gpu.name, discrete_gpu.pci_bus_id
                    )
                } else {
                    format!(
                        "闲置独立显卡：{} (PCI {})",
                        discrete_gpu.name, discrete_gpu.pci_bus_id
                    )
                },
            ],
        });
    }
    None
}

fn classify_gpu_clock_state(
    summary: &TelemetrySummary<'_>,
    config: &EngineThresholds,
) -> (bool, bool, bool) {
    let has_clock = summary.gpu_freq_ratio_median.is_some();
    let has_power =
        summary.gpu_power_ratio_median.is_some() || summary.gpu_power_limited_ratio.is_some();

    if !has_clock && !has_power {
        return (true, false, false);
    }

    let freq_high = summary
        .gpu_freq_ratio_median
        .is_some_and(|r| r >= config.gpu_freq_nominal_min_ratio);
    let power_high = summary
        .gpu_power_ratio_median
        .is_some_and(|p| p >= config.gpu_power_limit_min_ratio)
        || summary.gpu_power_limited_ratio.is_some_and(|pl| pl >= 0.20);

    let boosted = freq_high || power_high;
    let downclocked = has_clock && !freq_high && !power_high;
    (boosted, downclocked, true)
}

fn is_cpu_saturated(
    summary: &TelemetrySummary<'_>,
    metrics: &SessionMetrics,
    config: &EngineThresholds,
) -> bool {
    summary
        .cpu_max_core_median
        .is_some_and(|c| c >= config.cpu_max_core_bound_pct)
        || metrics
            .cpu_busy_ratio
            .as_option()
            .is_some_and(|r| *r >= config.cpu_busy_ratio_min)
}

fn detect_fps_cap(
    session: &CleanedSession<'_>,
    metrics: &SessionMetrics,
    config: &EngineThresholds,
    gpu_boosted: bool,
    cpu_saturated: bool,
    locale: ReportLocale,
) -> Option<BottleneckFinding> {
    let en = locale.is_english();
    if metrics.frame_time_cv > config.fps_cap_max_cv {
        return None;
    }

    let gpu_saturated = metrics
        .gpu_bound_ratio
        .as_option()
        .is_some_and(|r| *r >= config.gpu_bound_ratio_high)
        && gpu_boosted;
    if gpu_saturated || cpu_saturated {
        return None;
    }

    let fps = metrics.avg_fps;
    let mut matched_reason: Option<String> = None;

    if let Some(refresh) = session.archive.header.hardware.display_refresh_hz {
        let refresh_f = f64::from(refresh);
        if (fps - refresh_f).abs() / refresh_f <= config.fps_cap_tolerance_ratio {
            matched_reason = Some(if en {
                format!("Matches display refresh rate ({refresh} Hz)")
            } else {
                format!("贴合显示器刷新率 {refresh} Hz")
            });
        } else {
            let offset = refresh_f - fps;
            let margin = 0.5;
            if offset >= config.gsync_reflex_offset_min_fps - margin
                && offset <= config.gsync_reflex_offset_max_fps + margin
            {
                matched_reason = Some(if en {
                    format!(
                        "Matches {refresh} Hz G-Sync/FreeSync + Reflex auto-cap band (~{fps:.0} FPS)"
                    )
                } else {
                    format!(
                        "贴合 {refresh} Hz 显示器 G-Sync/FreeSync + Reflex 自动锁帧区间（约 {fps:.0} FPS）"
                    )
                });
            }
        }
    }

    if matched_reason.is_none() {
        const COMMON_CAPS: [f64; 6] = [30.0, 60.0, 120.0, 144.0, 165.0, 240.0];
        for cap in COMMON_CAPS {
            if (fps - cap).abs() / cap <= config.fps_cap_tolerance_ratio {
                matched_reason = Some(if en {
                    format!("Matches common integer FPS cap ({cap:.0} FPS)")
                } else {
                    format!("贴合常见锁帧上限 {cap:.0} FPS")
                });
                break;
            }
        }
    }

    let reason = matched_reason?;
    Some(BottleneckFinding {
        kind: BottleneckKind::FrameRateCapped,
        confidence: Confidence::High,
        label: if en {
            "Frame Rate Capped / VSync Active"
        } else {
            "已开启锁帧或垂直同步"
        }
        .to_owned(),
        summary: if en {
            "Frame pacing is locked smoothly to a cap with hardware headroom remaining; no hardware upgrade is needed."
        } else {
            "帧率稳定贴合上限且硬件留有余量，当前运行平稳，无需升级硬件。"
        }
        .to_owned(),
        evidence: vec![
            reason,
            if en {
                format!(
                    "Effective Avg FPS {fps:.1}, frame-time CV {:.1}%",
                    metrics.frame_time_cv * 100.0
                )
            } else {
                format!(
                    "有效平均帧 {fps:.1} FPS，帧时间变异系数 {:.1}%",
                    metrics.frame_time_cv * 100.0
                )
            },
        ],
    })
}

fn detect_thermal_throttling(
    summary: &TelemetrySummary<'_>,
    config: &EngineThresholds,
    locale: ReportLocale,
) -> Option<BottleneckFinding> {
    let en = locale.is_english();
    let gpu_throttled = summary
        .gpu_temp_limited_ratio
        .is_some_and(|r| r >= config.thermal_limited_min_ratio);
    let cpu_throttled = summary.cpu_thermal_throttled;

    if !gpu_throttled && !cpu_throttled {
        return None;
    }

    let mut evidence = Vec::new();
    if gpu_throttled && let Some(ratio) = summary.gpu_temp_limited_ratio {
        if en {
            let temp_note = summary
                .gpu_temp_median_c
                .map_or_else(String::new, |t| format!(", median {t:.0}°C"));
            evidence.push(format!(
                "GPU hit thermal limit (GPUTemperatureLimited) {:.0}% of time{temp_note}",
                ratio * 100.0
            ));
        } else {
            let temp_note = summary
                .gpu_temp_median_c
                .map_or_else(String::new, |t| format!("，中位温度 {t:.0}°C"));
            evidence.push(format!(
                "显卡触发温度墙（GPUTemperatureLimited）占比 {:.0}%{temp_note}",
                ratio * 100.0
            ));
        }
    }
    if cpu_throttled && let (Some(t), Some(tj)) = (summary.cpu_temp_median_c, summary.cpu_tjmax_c) {
        evidence.push(if en {
            format!("Median CPU temp {t:.0}°C, sustained near TJMax ({tj:.0}°C)")
        } else {
            format!("CPU 温度中位数 {t:.0}°C，持续逼近 TJMax ({tj:.0}°C)")
        });
    }

    Some(BottleneckFinding {
        kind: BottleneckKind::ThermalThrottling,
        confidence: Confidence::High,
        label: if en {
            "Thermal Throttling"
        } else {
            "撞温度墙降频"
        }
        .to_owned(),
        summary: if en {
            "Hardware explicitly hit thermal limits and throttled clocks. Clean dust, repaste, or boost cooling before buying new parts."
        } else {
            "明确观测到硬件触及温度上限并触发保护性降频，建议先清灰、换硅脂或调高散热模式，不要急着换配件。"
        }
        .to_owned(),
        evidence,
    })
}

fn detect_vram_spill(
    summary: &TelemetrySummary<'_>,
    config: &EngineThresholds,
    locale: ReportLocale,
) -> Option<BottleneckFinding> {
    let en = locale.is_english();
    // Exempt UMA integrated GPUs / handheld APUs where GPU memory is unified with system RAM.
    if summary.active_gpu.is_some_and(|g| g.is_uma) {
        return None;
    }

    let dedicated_ratio = summary.dedicated_vram_ratio?;
    if dedicated_ratio < config.vram_dedicated_ratio_min {
        return None;
    }

    let delta_mb = summary.shared_vram_delta_mb.unwrap_or(0.0);
    let median_shared_mb = summary.shared_vram_median_mb.unwrap_or(0.0);
    let spilled = delta_mb >= config.vram_shared_delta_min_mb
        || median_shared_mb >= config.vram_shared_delta_min_mb * 2.0;

    if !spilled {
        return None;
    }

    let mut evidence = vec![if en {
        format!(
            "Median dedicated VRAM usage {:.0}%",
            dedicated_ratio * 100.0
        )
    } else {
        format!("专用显存占比中位数 {:.0}%", dedicated_ratio * 100.0)
    }];
    if let (Some(peak), Some(total)) = (summary.dedicated_vram_peak_gb, summary.total_vram_gb) {
        evidence.push(if en {
            format!("Peak dedicated VRAM {peak:.1} / {total:.1} GB")
        } else {
            format!("专用显存峰值 {peak:.1} / {total:.1} GB")
        });
    }
    if delta_mb >= config.vram_shared_delta_min_mb {
        evidence.push(if en {
            format!(
                "WDDM shared VRAM surged +{:.2} GB over baseline",
                delta_mb / 1024.0
            )
        } else {
            format!("WDDM 共享显存较基线跃升 +{:.2} GB", delta_mb / 1024.0)
        });
    } else {
        evidence.push(if en {
            format!(
                "WDDM shared VRAM remained elevated (median {:.2} GB)",
                median_shared_mb / 1024.0
            )
        } else {
            format!(
                "WDDM 共享显存持续高位（中位数 {:.2} GB）",
                median_shared_mb / 1024.0
            )
        });
    }

    Some(BottleneckFinding {
        kind: BottleneckKind::VramSpill,
        confidence: Confidence::High,
        label: if en {
            "VRAM Exhausted (Shared Memory Spill)"
        } else {
            "爆显存（借用系统内存）"
        }
        .to_owned(),
        summary: if en {
            "Dedicated VRAM is near capacity and spilling into slow shared system memory. Lower texture quality and VRAM-heavy effects first."
        } else {
            "专用显存已接近上限并持续溢出至慢速系统共享内存，优先调低贴图质量与高耗显存特效。"
        }
        .to_owned(),
        evidence,
    })
}

fn detect_ram_paging(
    summary: &TelemetrySummary<'_>,
    config: &EngineThresholds,
    d3_detected: bool,
    locale: ReportLocale,
) -> Option<BottleneckFinding> {
    let en = locale.is_english();
    let ram_ratio = summary.ram_used_ratio?;
    let page_reads = summary.page_reads_median?;

    let min_page_reads = if d3_detected {
        // When VRAM spill is already active, require markedly stronger paging to avoid double blame.
        config.ram_page_reads_min_per_sec * 1.5
    } else {
        config.ram_page_reads_min_per_sec
    };

    if ram_ratio < config.ram_used_ratio_min || page_reads < min_page_reads {
        return None;
    }

    Some(BottleneckFinding {
        kind: BottleneckKind::RamPaging,
        confidence: Confidence::High,
        label: if en {
            "System RAM Exhausted (Disk Paging)"
        } else {
            "系统内存不足（触发虚拟内存换页）"
        }
        .to_owned(),
        summary: if en {
            "Physical RAM pressure is triggering sustained hard page faults from disk. Close background browsers/apps first, or upgrade RAM capacity."
        } else {
            "物理内存占用持续超载并引发频繁硬分页读盘，建议关闭后台浏览器/软件，必要时扩充内存容量。"
        }
        .to_owned(),
        evidence: vec![
            if en {
                format!("Median physical RAM usage {:.0}%", ram_ratio * 100.0)
            } else {
                format!("物理内存占用中位数 {:.0}%", ram_ratio * 100.0)
            },
            if en {
                format!("Median hard page reads {page_reads:.0} /sec")
            } else {
                format!("硬分页读盘中位数 {page_reads:.0} 次/秒")
            },
        ],
    })
}

fn detect_gpu_bound(
    gpu_ratio: Option<f64>,
    summary: &TelemetrySummary<'_>,
    config: &EngineThresholds,
    gpu_boosted: bool,
    gpu_downclocked: bool,
    has_clock_or_power: bool,
    locale: ReportLocale,
) -> Option<BottleneckFinding> {
    let en = locale.is_english();
    let ratio = gpu_ratio?;
    if ratio < config.gpu_bound_ratio_high {
        return None;
    }
    // Critical cross-validation: reject GPU-bound when GPU downclocked under CPU starvation.
    if gpu_downclocked || !gpu_boosted {
        return None;
    }

    let confidence = if has_clock_or_power {
        Confidence::High
    } else {
        Confidence::Medium
    };

    let mut evidence = vec![if en {
        format!("Median GPU Busy ratio {:.0}%", ratio * 100.0)
    } else {
        format!("显卡干活比例（GPU Busy）中位数 {:.0}%", ratio * 100.0)
    }];
    if let Some(freq_ratio) = summary.gpu_freq_ratio_median {
        evidence.push(if en {
            format!(
                "GPU effective clock held at {:.0}% of nominal (no idle downclocking)",
                freq_ratio * 100.0
            )
        } else {
            format!(
                "显卡有效频率维持标称 {:.0}%（未节能降频）",
                freq_ratio * 100.0
            )
        });
    } else if let Some(pwr_ratio) = summary.gpu_power_ratio_median {
        evidence.push(if en {
            format!(
                "GPU power reached {:.0}% of sustained limit",
                pwr_ratio * 100.0
            )
        } else {
            format!("显卡功耗达功耗上限 {:.0}%", pwr_ratio * 100.0)
        });
    } else {
        evidence.push(
            if en {
                "GPU clock/power cross-check sensors unavailable (confidence downgraded)"
            } else {
                "未获取到显卡频率/功耗交叉验证数据（置信度已下调）"
            }
            .to_owned(),
        );
    }

    Some(BottleneckFinding {
        kind: BottleneckKind::GpuBound,
        confidence,
        label: if en {
            "GPU Compute Bottleneck"
        } else {
            "显卡算力瓶颈"
        }
        .to_owned(),
        summary: if en {
            "The GPU is continuously saturated at active boost clocks; frame rate is primarily limited by GPU rendering throughput."
        } else {
            "显卡持续满载工作且频率正常发挥，当前帧率主要受显卡渲染算力限制。"
        }
        .to_owned(),
        evidence,
    })
}

fn detect_cpu_bound(
    gpu_ratio: Option<f64>,
    metrics: &SessionMetrics,
    summary: &TelemetrySummary<'_>,
    config: &EngineThresholds,
    gpu_downclocked: bool,
    locale: ReportLocale,
) -> Option<BottleneckFinding> {
    let en = locale.is_english();
    let gpu_waiting = gpu_ratio.is_some_and(|r| r <= config.gpu_bound_ratio_low) || gpu_downclocked;
    if !gpu_waiting || !is_cpu_saturated(summary, metrics, config) {
        return None;
    }

    let mut evidence = Vec::new();
    if gpu_downclocked && let Some(freq_ratio) = summary.gpu_freq_ratio_median {
        evidence.push(if en {
            format!(
                "GPU downclocked while waiting on CPU (effective clock only {:.0}% of nominal)",
                freq_ratio * 100.0
            )
        } else {
            format!(
                "显卡因等待前端出现明显节能降频（有效频率仅标称 {:.0}%）",
                freq_ratio * 100.0
            )
        });
    } else if let Some(ratio) = gpu_ratio {
        evidence.push(if en {
            format!(
                "Median GPU Busy ratio only {:.0}% (GPU frequently waiting on CPU)",
                ratio * 100.0
            )
        } else {
            format!("显卡干活比例仅 {:.0}%（大量时间在等 CPU）", ratio * 100.0)
        });
    }
    if let Some(core) = summary.cpu_max_core_median {
        evidence.push(if en {
            format!("Median peak CPU core load {core:.0}%")
        } else {
            format!("CPU 单核最高负载中位数 {core:.0}%")
        });
    }
    if let MetricValue::Available(cpu_ratio) = metrics.cpu_busy_ratio {
        evidence.push(if en {
            format!("CPU frame busy ratio {:.0}%", cpu_ratio * 100.0)
        } else {
            format!("CPU 帧处理耗时占比 {:.0}%", cpu_ratio * 100.0)
        });
    }

    Some(BottleneckFinding {
        kind: BottleneckKind::CpuOrMemoryBound,
        confidence: Confidence::High,
        label: if en {
            "CPU / Memory Subsystem Bottleneck"
        } else {
            "CPU / 内存子系统瓶颈"
        }
        .to_owned(),
        summary: if en {
            "The GPU is idling or downclocking while CPU cores are heavily loaded. Lowering GPU settings helps little; check RAM XMP/dual-channel or lower crowd/view distance."
        } else {
            "显卡频繁空等或降频且 CPU 核心持续吃紧，降低常规画质往往收益极低，优先排查内存双通道/XMP 或降低人群/视距。"
        }
        .to_owned(),
        evidence,
    })
}

fn severity_for_finding(
    primary: &BottleneckFinding,
    secondary: Option<&BottleneckFinding>,
) -> SeverityLight {
    match primary.kind {
        BottleneckKind::IgpuFallback
        | BottleneckKind::ThermalThrottling
        | BottleneckKind::VramSpill
        | BottleneckKind::RamPaging => SeverityLight::Red,
        BottleneckKind::GpuBound | BottleneckKind::CpuOrMemoryBound => {
            if secondary.is_some() {
                SeverityLight::Red
            } else {
                SeverityLight::Yellow
            }
        }
        BottleneckKind::FrameRateCapped | BottleneckKind::Balanced => SeverityLight::Green,
        BottleneckKind::UnderutilizedHardware => SeverityLight::GrayUncertain,
    }
}
