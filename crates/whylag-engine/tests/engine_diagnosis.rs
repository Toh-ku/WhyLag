//! End-to-end diagnosis and counterexample regression tests for `whylag-engine`.
//!
//! Covers Dimension A (`D0`–`D8`), Dimension B causal absorption chain, frame generation,
//! and critical anti-false-positive counterexamples (GPU downclocking, PL2->PL1 laptop
//! power limits, UMA handhelds, and underutilized hardware).

use std::num::NonZeroU64;

use whylag_engine::{EngineError, analyze_archive_default};
use whylag_schema::{
    ActionPriority, BackgroundProcessSpike, BottleneckKind, Confidence, CpuTelemetry, DiskType,
    FrameSample, FrameType, GpuAdapterInfo, GpuTelemetry, HardwareProfile, KernelStutterEvent,
    MemoryTelemetry, MetricValue, PresentMode, QpcTick, SCHEMA_VERSION, SeverityLight,
    StutterCause, TargetProcessInfo, TelemetrySample, TraceArchive, TraceHeader,
};

const QPC_HZ: u64 = 10_000_000;
const BASE_TICK: u64 = 1_000_000;

struct ScenarioBuilder {
    header: TraceHeader,
    duration_secs: u64,
    fps: u32,
    gpu_busy_ratio: f64,
    cpu_busy_ratio: f64,
    frame_gen: bool,
}

impl ScenarioBuilder {
    fn new(duration_secs: u64, fps: u32) -> Self {
        Self {
            header: TraceHeader {
                schema_version: SCHEMA_VERSION,
                collector_version: "0.1.0".to_owned(),
                presentmon_version: Some("2.6.1".to_owned()),
                qpc_frequency_hz: NonZeroU64::new(QPC_HZ).expect("non-zero"),
                hardware: HardwareProfile {
                    cpu_model: "Intel(R) Core(TM) i5-12400F".to_owned(),
                    physical_cores: 6,
                    logical_cores: 12,
                    total_ram_mb: 16_384,
                    gpus: vec![GpuAdapterInfo {
                        name: "NVIDIA GeForce RTX 3060 Ti".to_owned(),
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
                    pid: 4242,
                    process_name: "game.exe".to_owned(),
                    display_name: Some("Test Game".to_owned()),
                },
            },
            duration_secs,
            fps,
            gpu_busy_ratio: 0.75,
            cpu_busy_ratio: 0.45,
            frame_gen: false,
        }
    }

    fn build(&self, mut telemetry_fn: impl FnMut(u64, QpcTick) -> TelemetrySample) -> TraceArchive {
        let fps_u64 = u64::from(self.fps);
        let step_ticks = QPC_HZ / fps_u64;
        let display_ms = 1_000.0 / f64::from(self.fps);
        let total_frames = self.duration_secs * fps_u64;

        let frames = (0..=total_frames)
            .map(|i| {
                let is_interp = self.frame_gen && i % 2 == 1;
                let native_ms = if self.frame_gen {
                    display_ms * 2.0
                } else {
                    display_ms
                };
                FrameSample {
                    qpc_tick: QpcTick::new(BASE_TICK + i * step_ticks),
                    process_id: 4242,
                    ms_between_presents: if is_interp { 0.0 } else { native_ms },
                    ms_between_display_change: Some(display_ms),
                    ms_gpu_busy: Some(native_ms * self.gpu_busy_ratio),
                    ms_cpu_busy: Some(native_ms * self.cpu_busy_ratio),
                    ms_cpu_wait: Some(native_ms * (1.0 - self.cpu_busy_ratio).max(0.0)),
                    dropped: false,
                    present_mode: PresentMode::HardwareIndependentFlip,
                    frame_type: if is_interp {
                        FrameType::Interpolated
                    } else {
                        FrameType::Rendered
                    },
                }
            })
            .collect();

        // Emit 5 Hz telemetry (every 200ms).
        let telemetry_step = QPC_HZ / 5;
        let telemetry_count = self.duration_secs * 5;
        let telemetry = (0..=telemetry_count)
            .map(|idx| {
                let tick = QpcTick::new(BASE_TICK + idx * telemetry_step);
                telemetry_fn(idx, tick)
            })
            .collect();

        TraceArchive {
            header: self.header.clone(),
            frames,
            telemetry,
            markers: Vec::new(),
        }
    }
}

fn healthy_telemetry(tick: QpcTick) -> TelemetrySample {
    TelemetrySample {
        qpc_tick: tick,
        gpu: Some(GpuTelemetry {
            pci_bus_id: Some("0000:01:00.0".to_owned()),
            temperature_c: MetricValue::Available(68.0),
            temperature_limited: MetricValue::Available(false),
            frequency_mhz: MetricValue::Available(1900.0),
            effective_frequency_mhz: MetricValue::Available(1880.0),
            nominal_frequency_mhz: MetricValue::Available(1900.0),
            power_w: MetricValue::Available(160.0),
            sustained_power_limit_w: MetricValue::Available(200.0),
            power_limited: MetricValue::Available(false),
            vram_size_mb: MetricValue::Available(8192.0),
            vram_used_mb: MetricValue::Available(5200.0),
            vram_utilization_pct: MetricValue::Available(63.5),
            wddm_dedicated_mb: MetricValue::Available(5000.0),
            wddm_shared_mb: MetricValue::Available(120.0),
        }),
        cpu: Some(CpuTelemetry {
            total_utilization_pct: MetricValue::Available(45.0),
            max_core_utilization_pct: MetricValue::Available(60.0),
            effective_frequency_mhz: MetricValue::Available(4100.0),
            temperature_c: MetricValue::Unavailable,
            tjmax_c: MetricValue::Unavailable,
        }),
        memory: Some(MemoryTelemetry {
            ram_used_mb: MetricValue::Available(10_000.0),
            ram_total_mb: MetricValue::Available(16_384.0),
            page_reads_per_sec: MetricValue::Available(2.0),
        }),
        background_spikes: Vec::new(),
        kernel_events: Vec::new(),
    }
}

#[test]
fn d0_detects_igpu_fallback_on_hybrid_laptop() {
    let mut builder = ScenarioBuilder::new(25, 30);
    builder.gpu_busy_ratio = 0.92;
    builder.header.hardware.gpus = vec![
        GpuAdapterInfo {
            name: "Intel(R) UHD Graphics".to_owned(),
            pci_bus_id: "0000:00:02.0".to_owned(),
            vram_mb: 128,
            is_uma: true,
            is_discrete: false,
        },
        GpuAdapterInfo {
            name: "NVIDIA GeForce RTX 4060 Laptop GPU".to_owned(),
            pci_bus_id: "0000:01:00.0".to_owned(),
            vram_mb: 8_192,
            is_uma: false,
            is_discrete: true,
        },
    ];

    let archive = builder.build(|_, tick| {
        let mut t = healthy_telemetry(tick);
        t.gpu.as_mut().expect("gpu").pci_bus_id = Some("0000:00:02.0".to_owned());
        t
    });

    let report = analyze_archive_default(&archive).expect("diagnosis ok");
    assert_eq!(report.primary.kind, BottleneckKind::IgpuFallback);
    assert_eq!(report.primary.confidence, Confidence::High);
    assert_eq!(report.severity, SeverityLight::Red);
    assert!(
        report
            .actions
            .iter()
            .all(|a| a.priority != ActionPriority::HardwareUpgrade)
    );
}

#[test]
fn d1_detects_standard_60fps_cap_and_gsync_reflex_138fps_cap() {
    // 60 FPS cap.
    let mut b60 = ScenarioBuilder::new(25, 60);
    b60.gpu_busy_ratio = 0.55;
    b60.cpu_busy_ratio = 0.35;
    let rep60 = analyze_archive_default(&b60.build(|_, tick| healthy_telemetry(tick))).expect("ok");
    assert_eq!(rep60.primary.kind, BottleneckKind::FrameRateCapped);
    assert_eq!(rep60.severity, SeverityLight::Green);

    // 138 FPS on 144Hz monitor (G-Sync + Reflex auto-cap).
    let mut b138 = ScenarioBuilder::new(25, 138);
    b138.gpu_busy_ratio = 0.50;
    b138.cpu_busy_ratio = 0.35;
    b138.header.hardware.display_refresh_hz = Some(144);
    let rep138 =
        analyze_archive_default(&b138.build(|_, tick| healthy_telemetry(tick))).expect("ok");
    assert_eq!(rep138.primary.kind, BottleneckKind::FrameRateCapped);
    assert_eq!(rep138.primary.confidence, Confidence::High);
    assert!(
        rep138
            .actions
            .iter()
            .all(|a| a.priority != ActionPriority::HardwareUpgrade)
    );
}

#[test]
fn d2_detects_thermal_throttling_but_does_not_misclassify_laptop_pl2_to_pl1_drop() {
    // Positive: GPU temperature-limited > 20%.
    let mut b_hot = ScenarioBuilder::new(25, 50);
    b_hot.gpu_busy_ratio = 0.90;
    let hot_archive = b_hot.build(|_, tick| {
        let mut t = healthy_telemetry(tick);
        let gpu = t.gpu.as_mut().expect("gpu");
        gpu.temperature_c = MetricValue::Available(91.0);
        gpu.temperature_limited = MetricValue::Available(true);
        t
    });
    let hot_rep = analyze_archive_default(&hot_archive).expect("ok");
    assert_eq!(hot_rep.primary.kind, BottleneckKind::ThermalThrottling);
    assert!(
        hot_rep
            .actions
            .iter()
            .all(|a| a.priority != ActionPriority::HardwareUpgrade)
    );

    // Counterexample: Laptop PL2->PL1 CPU clock drops 28% (5000MHz -> 3600MHz), GPU power-limited only.
    let mut b_pl = ScenarioBuilder::new(25, 70);
    b_pl.gpu_busy_ratio = 0.90;
    let pl_archive = b_pl.build(|idx, tick| {
        let mut t = healthy_telemetry(tick);
        let gpu = t.gpu.as_mut().expect("gpu");
        gpu.temperature_c = MetricValue::Available(76.0);
        gpu.temperature_limited = MetricValue::Available(false);
        gpu.power_limited = MetricValue::Available(true);
        let cpu = t.cpu.as_mut().expect("cpu");
        cpu.effective_frequency_mhz =
            MetricValue::Available(if idx < 25 { 5000.0 } else { 3600.0 });
        t
    });
    let pl_rep = analyze_archive_default(&pl_archive).expect("ok");
    assert_ne!(pl_rep.primary.kind, BottleneckKind::ThermalThrottling);
    assert_eq!(pl_rep.primary.kind, BottleneckKind::GpuBound);
}

#[test]
fn d3_vram_spill_composite_with_d5_and_uma_handheld_exemption() {
    // Positive composite: VRAM spill + GPU bound.
    let mut b_spill = ScenarioBuilder::new(25, 54);
    b_spill.gpu_busy_ratio = 0.90;
    let spill_archive = b_spill.build(|idx, tick| {
        let mut t = healthy_telemetry(tick);
        let gpu = t.gpu.as_mut().expect("gpu");
        gpu.wddm_dedicated_mb = MetricValue::Available(7850.0);
        // Shared VRAM climbs from 150 MiB to 1650 MiB (+1500 MiB).
        #[allow(clippy::cast_precision_loss)]
        let shared = 150.0 + (idx as f64) * 12.0;
        gpu.wddm_shared_mb = MetricValue::Available(shared);
        t
    });
    let rep = analyze_archive_default(&spill_archive).expect("ok");
    assert_eq!(rep.primary.kind, BottleneckKind::VramSpill);
    assert_eq!(
        rep.secondary.as_ref().map(|s| s.kind),
        Some(BottleneckKind::GpuBound)
    );
    assert_eq!(rep.severity, SeverityLight::Red);
    // Free actions must precede paid hardware upgrades.
    let first_upgrade = rep
        .actions
        .iter()
        .position(|a| a.priority == ActionPriority::HardwareUpgrade)
        .expect("upgrade direction present");
    assert!(first_upgrade > 0);
    assert_eq!(rep.actions[0].priority, ActionPriority::FreeImmediate);

    // Counterexample: UMA handheld APU (e.g., ROG Ally) must NOT trigger VramSpill.
    let mut b_uma = ScenarioBuilder::new(25, 45);
    b_uma.gpu_busy_ratio = 0.90;
    b_uma.header.hardware.gpus = vec![GpuAdapterInfo {
        name: "AMD Radeon 780M Graphics".to_owned(),
        pci_bus_id: "0000:c3:00.0".to_owned(),
        vram_mb: 4_096,
        is_uma: true,
        is_discrete: false,
    }];
    let uma_archive = b_uma.build(|idx, tick| {
        let mut t = healthy_telemetry(tick);
        let gpu = t.gpu.as_mut().expect("gpu");
        gpu.pci_bus_id = Some("0000:c3:00.0".to_owned());
        gpu.vram_size_mb = MetricValue::Available(4096.0);
        gpu.wddm_dedicated_mb = MetricValue::Available(3950.0);
        #[allow(clippy::cast_precision_loss)]
        let shared = 500.0 + (idx as f64) * 15.0;
        gpu.wddm_shared_mb = MetricValue::Available(shared);
        t
    });
    let uma_rep = analyze_archive_default(&uma_archive).expect("ok");
    assert_ne!(uma_rep.primary.kind, BottleneckKind::VramSpill);
    assert_eq!(uma_rep.primary.kind, BottleneckKind::GpuBound);
}

#[test]
fn d4_detects_ram_exhaustion_with_hard_paging() {
    let mut builder = ScenarioBuilder::new(25, 55);
    builder.gpu_busy_ratio = 0.75;
    let archive = builder.build(|_, tick| {
        let mut t = healthy_telemetry(tick);
        let mem = t.memory.as_mut().expect("mem");
        mem.ram_used_mb = MetricValue::Available(15_400.0);
        mem.page_reads_per_sec = MetricValue::Available(120.0);
        t
    });
    let rep = analyze_archive_default(&archive).expect("ok");
    assert_eq!(rep.primary.kind, BottleneckKind::RamPaging);
    assert_eq!(rep.primary.confidence, Confidence::High);
    assert_eq!(rep.severity, SeverityLight::Red);
}

#[test]
fn d5_vs_d6_counterexample_gpu_downclocking_under_cpu_bottleneck() {
    // Critical anti-misdiagnosis test:
    // GPU_Bound_Ratio inflates to 0.88 ONLY because GPU downclocked to 55% nominal (1045 / 1900 MHz)
    // while waiting on a saturated CPU core (94%). Engine MUST classify CpuOrMemoryBound, NOT GpuBound.
    let mut builder = ScenarioBuilder::new(25, 65);
    builder.gpu_busy_ratio = 0.88;
    builder.cpu_busy_ratio = 0.85;
    let archive = builder.build(|_, tick| {
        let mut t = healthy_telemetry(tick);
        let gpu = t.gpu.as_mut().expect("gpu");
        gpu.effective_frequency_mhz = MetricValue::Available(1045.0);
        gpu.nominal_frequency_mhz = MetricValue::Available(1900.0);
        gpu.power_w = MetricValue::Available(90.0);
        gpu.sustained_power_limit_w = MetricValue::Available(200.0);
        let cpu = t.cpu.as_mut().expect("cpu");
        cpu.max_core_utilization_pct = MetricValue::Available(94.0);
        t
    });

    let rep = analyze_archive_default(&archive).expect("ok");
    assert_eq!(rep.primary.kind, BottleneckKind::CpuOrMemoryBound);
    assert_eq!(rep.primary.confidence, Confidence::High);
    assert!(rep.secondary.is_none());
}

#[test]
fn d7_honestly_downgrades_when_both_gpu_and_cpu_are_underutilized() {
    // 73 FPS (not a standard cap), GPU ratio 50%, CPU max core 35% -> honest GrayUncertain.
    let mut builder = ScenarioBuilder::new(25, 73);
    builder.gpu_busy_ratio = 0.50;
    builder.cpu_busy_ratio = 0.30;
    let archive = builder.build(|_, tick| {
        let mut t = healthy_telemetry(tick);
        t.cpu.as_mut().expect("cpu").max_core_utilization_pct = MetricValue::Available(35.0);
        t
    });

    let rep = analyze_archive_default(&archive).expect("ok");
    assert_eq!(rep.primary.kind, BottleneckKind::UnderutilizedHardware);
    assert_eq!(rep.primary.confidence, Confidence::Low);
    assert_eq!(rep.severity, SeverityLight::GrayUncertain);
    assert!(
        rep.actions
            .iter()
            .all(|a| a.priority != ActionPriority::HardwareUpgrade)
    );
}

#[test]
fn frame_gen_end_to_end_sets_flag_and_uses_display_pacing() {
    let mut builder = ScenarioBuilder::new(25, 110);
    builder.frame_gen = true;
    builder.gpu_busy_ratio = 0.90;
    let archive = builder.build(|_, tick| healthy_telemetry(tick));

    let rep = analyze_archive_default(&archive).expect("ok");
    assert!(rep.frame_gen_detected);
    assert!((rep.metrics.avg_fps - 110.0).abs() < 2.0);
    assert_eq!(rep.primary.kind, BottleneckKind::GpuBound);
}

#[test]
fn dimension_b_causal_absorption_shader_compile_background_and_calm_stutters() {
    let mut builder = ScenarioBuilder::new(30, 60);
    builder.gpu_busy_ratio = 0.75;
    let mut archive = builder.build(|_, tick| healthy_telemetry(tick));

    // Helper to inject a 90ms stutter frame at second `sec` (well inside effective 2s..29s window).
    let inject_stutter = |frames: &mut [FrameSample], sec: u64, gpu_busy: f64| -> QpcTick {
        let target_tick = BASE_TICK + sec * QPC_HZ;
        let frame = frames
            .iter_mut()
            .min_by_key(|f| f.qpc_tick.0.abs_diff(target_tick))
            .expect("frame");
        frame.ms_between_presents = 90.0;
        frame.ms_between_display_change = Some(90.0);
        frame.ms_gpu_busy = Some(gpu_busy);
        frame.qpc_tick
    };

    // Stutter 1 (@ 8s): Cascading VRAM spill + HardFault + DiskIo -> MUST absorb into VramSpill ONLY.
    let t1 = inject_stutter(&mut archive.frames, 8, 12.0);
    if let Some(tel) = archive
        .telemetry
        .iter_mut()
        .min_by_key(|t| t.qpc_tick.0.abs_diff(t1.0))
    {
        tel.gpu.as_mut().expect("gpu").wddm_shared_mb = MetricValue::Available(600.0);
        tel.memory.as_mut().expect("mem").ram_used_mb = MetricValue::Available(15_600.0);
        tel.kernel_events.push(KernelStutterEvent::HardFault {
            count: 80,
            is_target_process: true,
            process_name: "game.exe".to_owned(),
        });
        tel.kernel_events.push(KernelStutterEvent::DiskIo {
            latency_ms: 55.0,
            bytes: 1_048_576,
            is_target_process: true,
            process_name: "game.exe".to_owned(),
        });
    }

    // Stutter 2 (@ 14s): Shader compilation -> CPU core 99% + GPU busy drops to 2.0ms (<50% of 12.5ms).
    let t2 = inject_stutter(&mut archive.frames, 14, 2.0);
    if let Some(tel) = archive
        .telemetry
        .iter_mut()
        .min_by_key(|t| t.qpc_tick.0.abs_diff(t2.0))
    {
        tel.cpu.as_mut().expect("cpu").max_core_utilization_pct = MetricValue::Available(99.0);
    }

    // Stutter 3 (@ 20s): Background process CPU burst -> names WeChatBrowser.exe.
    let t3 = inject_stutter(&mut archive.frames, 20, 12.0);
    if let Some(tel) = archive
        .telemetry
        .iter_mut()
        .min_by_key(|t| t.qpc_tick.0.abs_diff(t3.0))
    {
        tel.background_spikes.push(BackgroundProcessSpike {
            pid: 9001,
            process_name: "WeChatBrowser.exe".to_owned(),
            cpu_pct: 42.0,
            disk_read_bytes_per_sec: MetricValue::Unavailable,
        });
    }

    // Stutter 4 (@ 25s): Calm hardware -> NoHardwareAnomaly.
    let _t4 = inject_stutter(&mut archive.frames, 25, 12.0);

    let rep = analyze_archive_default(&archive).expect("ok");
    assert_eq!(rep.metrics.total_stutters, 4);

    let count_of = |cause: StutterCause| -> u32 {
        rep.stutter_breakdown
            .iter()
            .find(|s| s.cause == cause)
            .map_or(0, |s| s.count)
    };

    // Stutter 1 absorbed into VramSpill (0 RamPaging, 0 DiskReadLatency).
    assert_eq!(count_of(StutterCause::VramSpill), 1);
    assert_eq!(count_of(StutterCause::RamPaging), 0);
    assert_eq!(count_of(StutterCause::DiskReadLatency), 0);
    assert_eq!(count_of(StutterCause::CpuSpikeOrShaderCompile), 1);
    assert_eq!(count_of(StutterCause::BackgroundProcess), 1);
    assert_eq!(count_of(StutterCause::NoHardwareAnomaly), 1);

    let bg_detail = &rep
        .stutter_breakdown
        .iter()
        .find(|s| s.cause == StutterCause::BackgroundProcess)
        .expect("bg summary")
        .detail;
    assert!(bg_detail.contains("WeChatBrowser.exe"));
}

#[test]
fn rejects_too_short_session_with_structured_error() {
    let builder = ScenarioBuilder::new(10, 60);
    let archive = builder.build(|_, tick| healthy_telemetry(tick));
    let err = analyze_archive_default(&archive).unwrap_err();
    assert!(matches!(
        err,
        EngineError::InsufficientEffectiveDuration { .. }
    ));
}

#[test]
fn real_fixture_d4_ram_paging_with_d5_gpu_bound_regression() {
    use std::path::Path;
    use whylag_schema::read_archive_from_path;

    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .join("fixtures")
        .join("d4-ram-paging")
        .join("2026-12-28-ue-rtx4060-16g-ram-paging.whylag.jsonl.zst");

    let archive = read_archive_from_path(&fixture_path).expect("real fixture loads and validates");
    let report = analyze_archive_default(&archive).expect("real fixture diagnoses cleanly");

    assert_eq!(report.game_name, "Client-Win64-Shipping.exe");
    assert!(!report.frame_gen_detected);
    assert_eq!(report.primary.kind, BottleneckKind::RamPaging);
    assert_eq!(report.primary.confidence, Confidence::High);
    assert_eq!(
        report.secondary.as_ref().map(|s| s.kind),
        Some(BottleneckKind::GpuBound)
    );
    assert!(
        report
            .stutter_breakdown
            .iter()
            .any(|s| s.cause == StutterCause::RamPaging && s.count > 0)
    );
    assert!(report.hardware_summary.contains("7956 MiB"));
    assert!(report.hardware_summary.contains("15583 MiB RAM"));
}

#[test]
fn real_fixture_d4_ram_paging_with_qpc_aligned_kernel_etw_regression() {
    use std::path::Path;
    use whylag_schema::read_archive_from_path;

    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .join("fixtures")
        .join("d4-ram-paging")
        .join("2026-12-28-ue-rtx4060-16g-ram-paging-etw.whylag.jsonl.zst");

    let archive = read_archive_from_path(&fixture_path).expect("ETW fixture loads and validates");

    // Verify real kernel ETW events exist and share the exact QPC clock domain with frames.
    let min_frame_qpc = archive
        .frames
        .iter()
        .map(|f| f.qpc_tick.raw())
        .min()
        .expect("frames present");
    let max_frame_qpc = archive
        .frames
        .iter()
        .map(|f| f.qpc_tick.raw())
        .max()
        .expect("frames present");
    let margin = archive.header.qpc_frequency_hz.get().saturating_mul(2);

    let mut disk_events = 0usize;
    let mut target_hard_faults = 0u32;
    for sample in &archive.telemetry {
        if sample.kernel_events.is_empty() {
            continue;
        }
        assert!(
            sample.qpc_tick.raw() >= min_frame_qpc.saturating_sub(margin)
                && sample.qpc_tick.raw() <= max_frame_qpc.saturating_add(margin),
            "kernel ETW qpc_tick {} outside frame QPC domain [{min_frame_qpc}, {max_frame_qpc}]",
            sample.qpc_tick.raw()
        );
        for ev in &sample.kernel_events {
            match ev {
                KernelStutterEvent::DiskIo { .. } => disk_events += 1,
                KernelStutterEvent::HardFault {
                    count,
                    is_target_process: true,
                    ..
                } => target_hard_faults = target_hard_faults.saturating_add(*count),
                KernelStutterEvent::HardFault { .. } => {}
            }
        }
    }
    assert!(disk_events > 0, "expected captured kernel DiskIo events");
    assert!(
        target_hard_faults > 1_000,
        "expected captured target HardFault events"
    );

    let report = analyze_archive_default(&archive).expect("ETW fixture diagnoses cleanly");
    assert_eq!(report.game_name, "Client-Win64-Shipping.exe");
    assert_eq!(report.primary.kind, BottleneckKind::RamPaging);
    assert_eq!(report.primary.confidence, Confidence::High);
    assert_eq!(
        report.secondary.as_ref().map(|s| s.kind),
        Some(BottleneckKind::GpuBound)
    );
    assert!(
        report
            .stutter_breakdown
            .iter()
            .any(|s| s.cause == StutterCause::RamPaging && s.count > 0)
    );
}

#[test]
fn english_locale_diagnosis_produces_pure_english_report_matching_fixture_findings() {
    use std::path::Path;
    use whylag_engine::analyze_archive_with_locale;
    use whylag_schema::{ReportLocale, read_archive_from_path};

    let fixture_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .and_then(Path::parent)
        .expect("workspace root")
        .join("fixtures")
        .join("d4-ram-paging")
        .join("2026-12-28-ue-rtx4060-16g-ram-paging-etw.whylag.jsonl.zst");

    let archive = read_archive_from_path(&fixture_path).expect("fixture loads");
    let en_report =
        analyze_archive_with_locale(&archive, ReportLocale::EnUs).expect("english diagnosis ok");

    assert_eq!(en_report.locale, ReportLocale::EnUs);
    assert_eq!(en_report.primary.kind, BottleneckKind::RamPaging);
    let timeline = en_report
        .timeline
        .as_ref()
        .expect("real fixture produces pro timeline");
    assert!(timeline.points.len() >= 20);
    assert_ne!(timeline.stutters.len(), 0);
    assert!(timeline.points.iter().any(|p| p.gpu_freq_mhz.is_some()));
    assert_eq!(en_report.primary.confidence, Confidence::High);
    assert_eq!(
        en_report.secondary.as_ref().map(|s| s.kind),
        Some(BottleneckKind::GpuBound)
    );
    assert_ne!(en_report.actions.len(), 0);

    let contains_cjk = |s: &str| s.chars().any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c));
    assert!(!contains_cjk(&en_report.primary.label));
    assert!(!contains_cjk(&en_report.primary.summary));
    for ev in &en_report.primary.evidence {
        assert!(!contains_cjk(ev), "unexpected CJK in evidence: {ev}");
    }
    if let Some(sec) = &en_report.secondary {
        assert!(!contains_cjk(&sec.label));
        assert!(!contains_cjk(&sec.summary));
    }
    for st in &en_report.stutter_breakdown {
        assert!(
            !contains_cjk(&st.detail),
            "unexpected CJK in stutter: {}",
            st.detail
        );
    }
    for act in &en_report.actions {
        assert!(
            !contains_cjk(&act.badge),
            "unexpected CJK in badge: {}",
            act.badge
        );
        assert!(
            !contains_cjk(&act.detail),
            "unexpected CJK in action: {}",
            act.detail
        );
    }
}
