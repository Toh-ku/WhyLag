//! CLI entrypoint for `WhyLag` (hardware probe, live `PresentMon` recording, and offline diagnosis).

use std::env;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use whylag_engine::analyze_archive_default;
use whylag_render as _;
#[cfg(windows)]
use whylag_schema::MetricValue;
use whylag_schema::read_archive_from_path;

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

fn run(args: &[String]) -> Result<(), String> {
    let Some(cmd) = args.first().map(String::as_str) else {
        print_usage();
        return Ok(());
    };

    match cmd {
        "probe" => run_probe(&args[1..]),
        "record" => run_record(&args[1..]),
        "analyze" => run_analyze(&args[1..]),
        "-h" | "--help" | "help" => {
            print_usage();
            Ok(())
        }
        other => {
            print_usage();
            Err(format!("unknown subcommand `{other}`"))
        }
    }
}

fn print_usage() {
    println!("WhyLag CLI (whylag-cli)");
    println!("Usage:");
    println!("  whylag-cli probe [--pid <PID>] [--secs <SECONDS>]");
    println!(
        "  whylag-cli record --pid <PID> [--secs <SECONDS>] [--out <FILE>] [--sdk-dir <DIR>] [--system-service] [--analyze]"
    );
    println!("  whylag-cli analyze <ARCHIVE_PATH>");
}

fn run_analyze(args: &[String]) -> Result<(), String> {
    let Some(path_arg) = args.first() else {
        return Err("missing <ARCHIVE_PATH> for `analyze`".to_owned());
    };
    analyze_archive_path(Path::new(path_arg))
}

fn analyze_archive_path(path: &Path) -> Result<(), String> {
    let archive = read_archive_from_path(path)
        .map_err(|e| format!("failed to read `{}`: {e}", path.display()))?;
    let report = analyze_archive_default(&archive).map_err(|e| format!("diagnosis failed: {e}"))?;

    println!("=== WhyLag Diagnosis Report ===");
    println!("Game:      {}", report.game_name);
    println!("Hardware:  {}", report.hardware_summary);
    if let Some(res) = report.resolution {
        println!("Display:   {}x{}", res.width, res.height);
    }
    println!(
        "Duration:  {:.1}s effective (filtered {:.1}s dirty)",
        report.effective_duration_secs, report.filtered_dirty_secs
    );
    println!(
        "Frame Gen: {}",
        if report.frame_gen_detected {
            "Detected"
        } else {
            "No"
        }
    );
    println!(
        "Fluency:   Avg {:.1} FPS | 1% Low {:.1} FPS | Stutters {} ({:.1}/min)",
        report.metrics.avg_fps,
        report.metrics.one_percent_low_fps,
        report.metrics.total_stutters,
        report.metrics.stutters_per_min
    );
    println!(
        "Primary:   {} [{:?} / {:?}] - {}",
        report.primary.label,
        report.primary.kind,
        report.primary.confidence,
        report.primary.summary
    );
    if let Some(sec) = &report.secondary {
        println!(
            "Secondary: {} [{:?} / {:?}] - {}",
            sec.label, sec.kind, sec.confidence, sec.summary
        );
    }
    if !report.stutter_breakdown.is_empty() {
        println!("Stutter Breakdown:");
        for item in &report.stutter_breakdown {
            println!("  - {}x [{:?}]: {}", item.count, item.cause, item.detail);
        }
    }
    if !report.actions.is_empty() {
        println!("Recommended Actions:");
        for (idx, action) in report.actions.iter().enumerate() {
            println!("  {}. [{}] {}", idx + 1, action.badge, action.detail);
        }
    }

    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct RecordCliArgs {
    pid: u32,
    secs: u64,
    out: PathBuf,
    sdk_dir: Option<PathBuf>,
    system_service: bool,
    analyze: bool,
}

fn parse_record_args(args: &[String]) -> Result<RecordCliArgs, String> {
    let mut pid: Option<u32> = None;
    let mut secs: u64 = 30;
    let mut out: Option<PathBuf> = None;
    let mut sdk_dir: Option<PathBuf> = None;
    let mut system_service = false;
    let mut analyze = false;
    let mut idx = 0usize;

    while idx < args.len() {
        match args[idx].as_str() {
            "--pid" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "missing value after `--pid`".to_owned())?;
                pid = Some(
                    val.parse::<u32>()
                        .map_err(|_| format!("invalid `--pid` value `{val}`"))?,
                );
            }
            "--secs" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "missing value after `--secs`".to_owned())?;
                secs = val
                    .parse::<u64>()
                    .map_err(|_| format!("invalid `--secs` value `{val}`"))?;
                if secs == 0 || secs > 600 {
                    return Err("`--secs` must be between 1 and 600".to_owned());
                }
            }
            "--out" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "missing value after `--out`".to_owned())?;
                out = Some(PathBuf::from(val));
            }
            "--sdk-dir" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "missing value after `--sdk-dir`".to_owned())?;
                sdk_dir = Some(PathBuf::from(val));
            }
            "--system-service" => system_service = true,
            "--analyze" => analyze = true,
            other => return Err(format!("unknown `record` argument `{other}`")),
        }
        idx += 1;
    }

    let pid = pid.ok_or_else(|| "missing required `--pid <PID>` for `record`".to_owned())?;
    let out = out.unwrap_or_else(|| PathBuf::from(format!("whylag_pid_{pid}.whylag.jsonl.zst")));

    Ok(RecordCliArgs {
        pid,
        secs,
        out,
        sdk_dir,
        system_service,
        analyze,
    })
}

#[cfg(windows)]
fn resolve_default_sdk_dir(explicit: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(dir) = explicit {
        if dir.is_dir() {
            return Ok(dir);
        }
        return Err(format!(
            "specified `--sdk-dir` does not exist or is not a directory: `{}`",
            dir.display()
        ));
    }

    if let Ok(env_dir) = env::var("WHYLAG_PRESENTMON_SDK_DIR") {
        let p = PathBuf::from(env_dir);
        if p.is_dir() {
            return Ok(p);
        }
    }

    let mut candidates = vec![PathBuf::from("third_party").join("presentmon-sdk")];
    if let Ok(exe) = env::current_exe()
        && let Some(exe_dir) = exe.parent()
    {
        candidates.push(exe_dir.join("presentmon-sdk"));
        candidates.push(exe_dir.to_path_buf());
    }

    for candidate in candidates {
        if candidate.join("PresentMonAPI2.dll").is_file()
            || candidate.join("PresentMonAPI2Loader.dll").is_file()
        {
            return Ok(candidate);
        }
    }

    Err(
        "PresentMon SDK v2 directory not found. Place `PresentMonAPI2.dll` and `PresentMonService.exe` in `third_party/presentmon-sdk/` or pass `--sdk-dir <DIR>`."
            .to_owned(),
    )
}

#[cfg(windows)]
fn run_record(args: &[String]) -> Result<(), String> {
    use std::time::Duration;

    use whylag_collector_win::{
        PresentMonConnectionMode, RecordConfig, RecordProgress, SessionRecorder,
    };

    let parsed = parse_record_args(args)?;
    let sdk_dir = resolve_default_sdk_dir(parsed.sdk_dir)?;

    let connection = if parsed.system_service {
        PresentMonConnectionMode::SystemService { sdk_dir }
    } else {
        PresentMonConnectionMode::PrivateService { sdk_dir }
    };

    let config = RecordConfig::new(
        parsed.pid,
        Duration::from_secs(parsed.secs),
        &parsed.out,
        connection,
    );

    println!(
        "=== WhyLag Live Recorder ===\nTarget PID: {} | Duration: {}s | Mode: {} | Output: {}",
        parsed.pid,
        parsed.secs,
        if parsed.system_service {
            "System PresentMonService"
        } else {
            "Private PresentMonService"
        },
        parsed.out.display()
    );

    let pid = parsed.pid;
    let summary = SessionRecorder::record(&config, |progress| match progress {
        RecordProgress::Started {
            target,
            presentmon_version,
            gpu_adapter_count,
            kernel_etw_status,
        } => {
            println!(
                "Connected:  {} (PID {}) | PresentMon API {} | {} GPU adapter(s) detected",
                target.process_name,
                target.pid,
                presentmon_version.as_deref().unwrap_or("unknown"),
                gpu_adapter_count
            );
            print_kernel_etw_status(&kernel_etw_status);
            println!("Recording... (3s capture guard active)");
        }
        RecordProgress::FirstFrameCaptured { latency_ms } => {
            println!("[Capture Guard OK] First frame captured in {latency_ms:.0} ms.");
        }
        RecordProgress::CaptureGuardAlert { elapsed_secs } => {
            eprintln!(
                "[Capture Guard ALERT] No Present frames received from PID {pid} after {elapsed_secs:.1}s. Verify PID is the active 3D rendering process (not a launcher) and the game is rendering."
            );
        }
    })
    .map_err(|err| format_record_error(&err))?;

    print_record_summary(&summary);

    if parsed.analyze {
        println!();
        if summary.frame_count == 0 {
            eprintln!(
                "Skipping instant analysis: 0 frames were captured for PID {}.",
                parsed.pid
            );
        } else {
            analyze_archive_path(&summary.output_path)?;
        }
    }

    Ok(())
}

#[cfg(windows)]
fn print_kernel_etw_status(status: &whylag_collector_win::KernelEtwStatus) {
    use whylag_collector_win::KernelEtwStatus;

    match status {
        KernelEtwStatus::Active => println!("Kernel ETW: Active (DiskIO + HardFault)"),
        KernelEtwStatus::Degraded { reason } => println!("Kernel ETW: Degraded ({reason})"),
        KernelEtwStatus::Disabled => println!("Kernel ETW: Disabled"),
    }
}

#[cfg(windows)]
fn print_record_summary(summary: &whylag_collector_win::RecordSummary) {
    println!("\n=== Recording Complete ===");
    println!("Archive:    {}", summary.output_path.display());
    println!(
        "Process:    {} (PID {})",
        summary.target.process_name, summary.target.pid
    );
    println!(
        "Active GPU: {} ({}) [{} PresentMon GPU metrics]",
        summary.active_gpu_name.as_deref().unwrap_or("unknown"),
        summary.active_gpu_luid.as_deref().unwrap_or("no LUID"),
        summary.presentmon_gpu_metrics_count
    );
    println!(
        "Records:    {} frames | {} telemetry samples | {} kernel ETW events | {} markers | {:.1}s elapsed",
        summary.frame_count,
        summary.telemetry_count,
        summary.kernel_event_count,
        summary.marker_count,
        summary.elapsed_secs
    );
    if summary.capture_guard_triggered {
        println!(
            "Warning:    3s capture guard triggered (no frames arrived within initial 3 seconds)."
        );
    }
}

#[cfg(windows)]
fn format_record_error(err: &whylag_collector_win::CollectorError) -> String {
    use whylag_collector_win::CollectorError;

    match err {
        CollectorError::PermissionDenied { context, detail } => format!(
            "permission denied during {context}: {detail}\nHint: re-run this command from an Administrator PowerShell terminal, add your user to the `Performance Log Users` group, or pass `--system-service` if Intel PresentMonService is already installed as a Windows service."
        ),
        CollectorError::DllLoad { path, message } => format!(
            "failed to load PresentMon SDK DLL from `{path}`: {message}\nHint: pass `--sdk-dir <DIR>` pointing to `PresentMonAPI2.dll` / `PresentMonAPI2Loader.dll`."
        ),
        other => other.to_string(),
    }
}

#[cfg(not(windows))]
fn run_record(args: &[String]) -> Result<(), String> {
    let _ = parse_record_args(args)?;
    Err("`record` is only supported on Windows".to_owned())
}

#[cfg(windows)]
fn run_probe(args: &[String]) -> Result<(), String> {
    use std::thread;
    use std::time::Duration;

    use whylag_collector_win::{SupplementalCollector, probe_hardware};
    use whylag_schema::validate_telemetry;

    let (target_pid, secs) = parse_probe_args(args)?;

    let hw = probe_hardware(None).map_err(|e| format!("hardware probe failed: {e}"))?;
    let mut collector = SupplementalCollector::new(hw.logical_cores)
        .map_err(|e| format!("collector init failed: {e}"))?;

    print_hardware_profile(&hw, &collector);

    let pid_to_watch = target_pid.unwrap_or_else(std::process::id);
    println!("\nSampling 5 Hz for {secs}s (target PID: {pid_to_watch})...");

    // Initial priming sample for process delta baseline.
    let _ = collector
        .sample(Some(pid_to_watch), 3)
        .map_err(|e| format!("initial sample failed: {e}"))?;

    let ticks = secs.saturating_mul(5).max(1);
    let mut last_sample = None;
    let mut valid_count = 0usize;

    for _ in 0..ticks {
        thread::sleep(Duration::from_millis(200));
        let sample = collector
            .sample(Some(pid_to_watch), 3)
            .map_err(|e| format!("sample failed: {e}"))?;
        validate_telemetry(&sample).map_err(|e| format!("schema validation failed: {e}"))?;
        valid_count += 1;
        last_sample = Some(sample);
    }

    println!("Collected {valid_count} schema-validated telemetry samples.");
    if let Some(sample) = last_sample {
        print_sample_summary(&sample, pid_to_watch);
    }

    Ok(())
}

#[cfg(windows)]
fn print_hardware_profile(
    hw: &whylag_schema::HardwareProfile,
    collector: &whylag_collector_win::SupplementalCollector,
) {
    println!("=== WhyLag Host Hardware Probe ===");
    println!(
        "CPU:       {} ({} physical / {} logical cores)",
        hw.cpu_model, hw.physical_cores, hw.logical_cores
    );
    println!("RAM:       {} MiB", hw.total_ram_mb);
    println!("Disk:      {:?}", hw.game_disk_type);
    println!(
        "Display:   {}x{} @ {} Hz",
        hw.display_width
            .map_or_else(|| "?".to_owned(), |v| v.to_string()),
        hw.display_height
            .map_or_else(|| "?".to_owned(), |v| v.to_string()),
        hw.display_refresh_hz
            .map_or_else(|| "?".to_owned(), |v| v.to_string())
    );
    println!("QPC Freq:  {} Hz", collector.clock().frequency_hz());
    println!(
        "PDH GPU:   {}",
        if collector.has_gpu_memory_counters() {
            "Available (\\GPU Process Memory(*))"
        } else {
            "Unavailable"
        }
    );
    println!("GPUs ({}):", hw.gpus.len());
    for (idx, gpu) in hw.gpus.iter().enumerate() {
        println!(
            "  [{idx}] {} | VRAM {} MiB | {} | {}",
            gpu.name,
            gpu.vram_mb,
            if gpu.is_uma { "UMA/iGPU" } else { "Discrete" },
            gpu.pci_bus_id
        );
    }
}

#[cfg(windows)]
fn print_sample_summary(sample: &whylag_schema::TelemetrySample, pid_to_watch: u32) {
    println!("Latest Sample (QPC {}):", sample.qpc_tick.raw());
    if let Some(cpu) = &sample.cpu {
        println!(
            "  CPU:  total={} | max_core={} | eff_freq={}",
            fmt_metric(cpu.total_utilization_pct, "%"),
            fmt_metric(cpu.max_core_utilization_pct, "%"),
            fmt_metric(cpu.effective_frequency_mhz, " MHz")
        );
    }
    if let Some(mem) = &sample.memory {
        println!(
            "  RAM:  used={} / total={} | page_reads={}",
            fmt_metric(mem.ram_used_mb, " MiB"),
            fmt_metric(mem.ram_total_mb, " MiB"),
            fmt_metric(mem.page_reads_per_sec, "/s")
        );
    }
    if let Some(gpu) = &sample.gpu {
        println!(
            "  VRAM: dedicated={} | shared={} | adapter={}",
            fmt_metric(gpu.wddm_dedicated_mb, " MiB"),
            fmt_metric(gpu.wddm_shared_mb, " MiB"),
            gpu.pci_bus_id.as_deref().unwrap_or("unknown")
        );
    } else {
        println!(
            "  VRAM: Unavailable for PID {pid_to_watch} (process has no active GPU allocation or PDH counter unavailable)"
        );
    }
    if sample.background_spikes.is_empty() {
        println!("  BG:   No measurable background CPU spikes");
    } else {
        println!("  BG Top {}:", sample.background_spikes.len());
        for bg in &sample.background_spikes {
            println!(
                "    - {} (PID {}): {:.1}% CPU",
                bg.process_name, bg.pid, bg.cpu_pct
            );
        }
    }
}

#[cfg(not(windows))]
fn run_probe(_args: &[String]) -> Result<(), String> {
    Err("`probe` is only supported on Windows".to_owned())
}

#[cfg(windows)]
fn parse_probe_args(args: &[String]) -> Result<(Option<u32>, u64), String> {
    let mut pid: Option<u32> = None;
    let mut secs: u64 = 5;
    let mut idx = 0usize;

    while idx < args.len() {
        match args[idx].as_str() {
            "--pid" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "missing value after `--pid`".to_owned())?;
                pid = Some(
                    val.parse::<u32>()
                        .map_err(|_| format!("invalid `--pid` value `{val}`"))?,
                );
            }
            "--secs" => {
                idx += 1;
                let val = args
                    .get(idx)
                    .ok_or_else(|| "missing value after `--secs`".to_owned())?;
                secs = val
                    .parse::<u64>()
                    .map_err(|_| format!("invalid `--secs` value `{val}`"))?;
                if secs == 0 || secs > 300 {
                    return Err("`--secs` must be between 1 and 300".to_owned());
                }
            }
            other => return Err(format!("unknown `probe` argument `{other}`")),
        }
        idx += 1;
    }

    Ok((pid, secs))
}

#[cfg(windows)]
fn fmt_metric(metric: MetricValue<f64>, unit: &str) -> String {
    match metric {
        MetricValue::Available(v) => format!("{v:.1}{unit}"),
        MetricValue::Unavailable => "Unavailable".to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn to_args(slice: &[&str]) -> Vec<String> {
        slice.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parses_record_args_with_defaults_and_flags() {
        let minimal = parse_record_args(&to_args(&["--pid", "4242"])).expect("minimal args");
        assert_eq!(minimal.pid, 4242);
        assert_eq!(minimal.secs, 30);
        assert_eq!(
            minimal.out,
            PathBuf::from("whylag_pid_4242.whylag.jsonl.zst")
        );
        assert!(!minimal.system_service);
        assert!(!minimal.analyze);

        let full = parse_record_args(&to_args(&[
            "--pid",
            "9999",
            "--secs",
            "45",
            "--out",
            "sample.whylag.jsonl.zst",
            "--sdk-dir",
            "third_party/presentmon-sdk",
            "--system-service",
            "--analyze",
        ]))
        .expect("full args");
        assert_eq!(full.pid, 9999);
        assert_eq!(full.secs, 45);
        assert_eq!(full.out, PathBuf::from("sample.whylag.jsonl.zst"));
        assert_eq!(
            full.sdk_dir,
            Some(PathBuf::from("third_party/presentmon-sdk"))
        );
        assert!(full.system_service);
        assert!(full.analyze);
    }

    #[test]
    fn rejects_missing_pid_or_invalid_duration() {
        assert!(parse_record_args(&to_args(&["--secs", "10"])).is_err());
        assert!(parse_record_args(&to_args(&["--pid", "100", "--secs", "0"])).is_err());
        assert!(parse_record_args(&to_args(&["--pid", "100", "--secs", "999"])).is_err());
        assert!(parse_record_args(&to_args(&["--pid", "100", "--bogus"])).is_err());
    }

    #[cfg(windows)]
    fn make_etw_test_header(freq: std::num::NonZeroU64) -> whylag_schema::TraceHeader {
        use whylag_schema::{
            DiskType, GpuAdapterInfo, HardwareProfile, SCHEMA_VERSION, TargetProcessInfo,
            TraceHeader,
        };

        TraceHeader {
            schema_version: SCHEMA_VERSION,
            collector_version: "0.1.0".to_owned(),
            presentmon_version: Some("3.4.0".to_owned()),
            qpc_frequency_hz: freq,
            hardware: HardwareProfile {
                cpu_model: "Test CPU".to_owned(),
                physical_cores: 8,
                logical_cores: 16,
                total_ram_mb: 16_384,
                gpus: vec![GpuAdapterInfo {
                    name: "Test GPU".to_owned(),
                    pci_bus_id: "luid:0x00000000_0x00010000".to_owned(),
                    vram_mb: 8_192,
                    is_uma: false,
                    is_discrete: true,
                }],
                display_refresh_hz: Some(144),
                display_width: Some(2560),
                display_height: Some(1440),
                game_disk_type: DiskType::Hdd,
            },
            target: TargetProcessInfo {
                pid: 4242,
                process_name: "game.exe".to_owned(),
                display_name: None,
            },
        }
    }

    #[cfg(windows)]
    #[test]
    fn etw_aggregator_events_drive_engine_dimension_b_attribution() {
        use std::num::NonZeroU64;

        use whylag_collector_win::etw::{DecodedDiskIo, EtwEventAggregator, EtwFilterConfig};
        use whylag_collector_win::kernel_event_to_telemetry_sample;
        use whylag_schema::{
            FrameSample, FrameType, PresentMode, QpcTick, StutterCause, TraceArchive,
        };

        const QPC_HZ: u64 = 10_000_000;
        let freq = NonZeroU64::new(QPC_HZ).expect("non-zero");
        let base = 1_000_000u64;
        let step = QPC_HZ / 60;

        let frames = (0..=(25 * 60))
            .map(|i| {
                let disp_ms = if i == 10 * 60 || i == 16 * 60 {
                    85.0
                } else {
                    16.6
                };
                FrameSample {
                    qpc_tick: QpcTick::new(base + i * step),
                    process_id: 4242,
                    ms_between_presents: disp_ms,
                    ms_between_display_change: Some(disp_ms),
                    ms_gpu_busy: Some(12.0),
                    ms_cpu_busy: Some(5.0),
                    ms_cpu_wait: Some(11.0),
                    dropped: false,
                    present_mode: PresentMode::HardwareIndependentFlip,
                    frame_type: FrameType::Rendered,
                }
            })
            .collect();

        let mut agg = EtwEventAggregator::new(4242, freq, EtwFilterConfig::default());
        let mut telemetry = Vec::new();

        // Inject a 55 ms DiskIO read 20 ms before the stutter at t=10s.
        let disk_qpc = QpcTick::new(base + 10 * QPC_HZ - (QPC_HZ / 50));
        let disk_ev = agg
            .ingest_disk_io(
                disk_qpc,
                Some(4242),
                r"D:\Games\game.exe",
                DecodedDiskIo {
                    disk_number: 0,
                    transfer_size: 512 * 1024,
                    high_res_response_ticks: 550_000,
                    issuing_thread_id: Some(99),
                },
            )
            .expect("disk spike retained");
        telemetry.push(kernel_event_to_telemetry_sample(disk_ev));

        // Inject 20 target HardFault events in a 20 ms burst right before the stutter at t=16s.
        let fault_base = base + 16 * QPC_HZ - (QPC_HZ / 25);
        for k in 0..20u64 {
            let _ = agg.ingest_hard_fault(
                QpcTick::new(fault_base + k * (QPC_HZ / 1_000)),
                Some(4242),
                r"D:\Games\game.exe",
            );
        }
        for ev in agg.flush_all() {
            telemetry.push(kernel_event_to_telemetry_sample(ev));
        }

        let archive = TraceArchive {
            header: make_etw_test_header(freq),
            frames,
            telemetry,
            markers: Vec::new(),
        };

        let report = analyze_archive_default(&archive).expect("diagnosis succeeds");
        assert_eq!(report.metrics.total_stutters, 2);
        assert!(
            report
                .stutter_breakdown
                .iter()
                .any(|s| s.cause == StutterCause::DiskReadLatency && s.count == 1)
        );
        assert!(
            report
                .stutter_breakdown
                .iter()
                .any(|s| s.cause == StutterCause::RamPaging && s.count == 1)
        );
    }
}
