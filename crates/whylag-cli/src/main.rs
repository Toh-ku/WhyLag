//! CLI entrypoint for `WhyLag` (hardware probe, offline diagnosis, and regression verification).

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use whylag_engine::analyze_archive_default;
use whylag_render as _;
use whylag_schema::{MetricValue, read_archive_from_path};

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
    println!("  whylag-cli analyze <ARCHIVE_PATH>");
}

fn run_analyze(args: &[String]) -> Result<(), String> {
    let Some(path_arg) = args.first() else {
        return Err("missing <ARCHIVE_PATH> for `analyze`".to_owned());
    };
    let path = PathBuf::from(path_arg);
    let archive = read_archive_from_path(&path)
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
    println!(
        "RAM:       {} MiB ({} GiB)",
        hw.total_ram_mb,
        hw.total_ram_mb / 1024
    );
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
