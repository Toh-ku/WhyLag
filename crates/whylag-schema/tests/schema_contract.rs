//! Contract tests for `whylag-schema` covering Zstd JSONL roundtrip, error cases,
//! privacy sanitization, numeric bounds, and `DiagnosisReport` serialization.

use std::io::Write;
use std::num::NonZeroU64;

use whylag_schema::{
    ActionPriority, ActionRecommendation, BackgroundProcessSpike, BottleneckFinding,
    BottleneckKind, Confidence, CpuTelemetry, DiagnosisReport, DiskType, FluencyMetrics,
    FrameSample, FrameType, GpuAdapterInfo, GpuTelemetry, HardwareProfile, KernelStutterEvent,
    MarkerEvent, MemoryTelemetry, MetricValue, PresentMode, ProMetricsSummary, QpcTick, Resolution,
    SCHEMA_VERSION, SchemaError, SessionMarker, SeverityLight, StutterCategorySummary,
    StutterCause, TargetProcessInfo, TelemetrySample, TraceArchive, TraceHeader, TraceReader,
    TraceRecord, TraceWriter, read_archive_from_path, read_archive_from_slice,
    sanitize_process_name, write_archive_to_path, write_archive_to_vec,
};

fn sample_header() -> TraceHeader {
    TraceHeader {
        schema_version: SCHEMA_VERSION,
        collector_version: "0.1.0".to_owned(),
        presentmon_version: Some("2.6.1".to_owned()),
        qpc_frequency_hz: NonZeroU64::new(10_000_000).expect("non-zero frequency"),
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
            process_name: "b1-Win64-Shipping.exe".to_owned(),
            display_name: Some("Black Myth: Wukong".to_owned()),
        },
    }
}

fn sample_archive() -> TraceArchive {
    TraceArchive {
        header: sample_header(),
        frames: vec![
            FrameSample {
                qpc_tick: QpcTick::new(1_000_000),
                process_id: 4242,
                ms_between_presents: 16.6,
                ms_between_display_change: Some(16.6),
                ms_gpu_busy: Some(14.8),
                ms_cpu_busy: Some(5.2),
                ms_cpu_wait: Some(11.4),
                dropped: false,
                present_mode: PresentMode::HardwareIndependentFlip,
                frame_type: FrameType::Rendered,
            },
            FrameSample {
                qpc_tick: QpcTick::new(1_083_000),
                process_id: 4242,
                ms_between_presents: 0.0,
                ms_between_display_change: Some(8.3),
                ms_gpu_busy: Some(7.1),
                ms_cpu_busy: None,
                ms_cpu_wait: None,
                dropped: false,
                present_mode: PresentMode::HardwareIndependentFlip,
                frame_type: FrameType::Interpolated,
            },
        ],
        telemetry: vec![TelemetrySample {
            qpc_tick: QpcTick::new(1_050_000),
            gpu: Some(GpuTelemetry {
                pci_bus_id: Some("0000:01:00.0".to_owned()),
                temperature_c: MetricValue::Available(74.0),
                temperature_limited: MetricValue::Available(false),
                frequency_mhz: MetricValue::Available(1860.0),
                effective_frequency_mhz: MetricValue::Available(1855.0),
                nominal_frequency_mhz: MetricValue::Available(1900.0),
                power_w: MetricValue::Available(195.0),
                sustained_power_limit_w: MetricValue::Available(200.0),
                power_limited: MetricValue::Available(true),
                vram_size_mb: MetricValue::Available(8192.0),
                vram_used_mb: MetricValue::Available(7820.0),
                vram_utilization_pct: MetricValue::Available(95.4),
                wddm_dedicated_mb: MetricValue::Available(7780.0),
                wddm_shared_mb: MetricValue::Available(1420.0),
            }),
            cpu: Some(CpuTelemetry {
                total_utilization_pct: MetricValue::Available(48.5),
                max_core_utilization_pct: MetricValue::Available(72.0),
                effective_frequency_mhz: MetricValue::Available(4000.0),
                temperature_c: MetricValue::Unavailable,
                tjmax_c: MetricValue::Unavailable,
            }),
            memory: Some(MemoryTelemetry {
                ram_used_mb: MetricValue::Available(13_100.0),
                ram_total_mb: MetricValue::Available(16_384.0),
                page_reads_per_sec: MetricValue::Available(12.5),
            }),
            background_spikes: vec![BackgroundProcessSpike {
                pid: 9901,
                process_name: "WeChatBrowser.exe".to_owned(),
                cpu_pct: 31.2,
                disk_read_bytes_per_sec: MetricValue::Available(24_000_000),
            }],
            kernel_events: vec![
                KernelStutterEvent::DiskIo {
                    latency_ms: 42.5,
                    bytes: 1_048_576,
                    is_target_process: true,
                    process_name: "b1-Win64-Shipping.exe".to_owned(),
                },
                KernelStutterEvent::HardFault {
                    count: 64,
                    is_target_process: true,
                    process_name: "b1-Win64-Shipping.exe".to_owned(),
                },
            ],
        }],
        markers: vec![
            SessionMarker {
                qpc_tick: QpcTick::new(900_000),
                event: MarkerEvent::RecordingStarted,
            },
            SessionMarker {
                qpc_tick: QpcTick::new(1_200_000),
                event: MarkerEvent::FocusLost,
            },
            SessionMarker {
                qpc_tick: QpcTick::new(1_500_000),
                event: MarkerEvent::ResolutionChanged {
                    width: 1920,
                    height: 1080,
                },
            },
            SessionMarker {
                qpc_tick: QpcTick::new(2_000_000),
                event: MarkerEvent::RecordingStopped,
            },
        ],
    }
}

fn compress_raw_jsonl(jsonl: &str) -> Vec<u8> {
    let mut encoder = zstd::stream::write::Encoder::new(Vec::new(), 1).expect("init zstd");
    encoder.write_all(jsonl.as_bytes()).expect("write jsonl");
    encoder.finish().expect("finish zstd")
}

#[test]
fn roundtrip_archive_in_memory_and_on_disk() {
    let archive = sample_archive();
    let encoded = write_archive_to_vec(&archive).expect("encode archive");
    let decoded = read_archive_from_slice(&encoded).expect("decode archive");
    assert_eq!(archive, decoded);

    // Verify disk file helper as well.
    let tmp_path = std::env::temp_dir().join(format!(
        "whylag-schema-roundtrip-{}.whylag.jsonl.zst",
        std::process::id()
    ));
    write_archive_to_path(&tmp_path, &archive).expect("write file");
    let from_disk = read_archive_from_path(&tmp_path).expect("read file");
    let _ = std::fs::remove_file(&tmp_path);
    assert_eq!(archive, from_disk);
}

#[test]
fn qpc_tick_elapsed_ms_calculation() {
    let freq = NonZeroU64::new(10_000_000).expect("non-zero");
    let start = QpcTick::new(10_000_000);
    let end = QpcTick::new(10_166_000);
    let elapsed = end.elapsed_ms_since(start, freq).expect("monotonic delta");
    assert!((elapsed - 16.6).abs() < 1e-6);
    assert!(start.elapsed_ms_since(end, freq).is_none());
}

#[test]
fn rejects_empty_archive_and_missing_or_duplicate_header() {
    let empty_zst = compress_raw_jsonl("");
    assert!(matches!(
        TraceReader::new(empty_zst.as_slice()),
        Err(SchemaError::EmptyArchive)
    ));

    // Writer must reject frame before header.
    let mut writer = TraceWriter::new(Vec::new()).expect("init writer");
    let frame = sample_archive().frames.remove(0);
    assert!(matches!(
        writer.write_record(&TraceRecord::Frame(frame.clone())),
        Err(SchemaError::MissingHeader)
    ));
    assert!(matches!(writer.finish(), Err(SchemaError::MissingHeader)));

    // Writer must reject duplicate header.
    let mut writer = TraceWriter::new(Vec::new()).expect("init writer");
    let hdr = sample_header();
    writer
        .write_record(&TraceRecord::Header(hdr.clone()))
        .expect("first header ok");
    assert!(matches!(
        writer.write_record(&TraceRecord::Header(hdr.clone())),
        Err(SchemaError::DuplicateHeader)
    ));

    // Reader must reject non-header first record.
    let non_header_line =
        serde_json::to_string(&TraceRecord::Frame(frame)).expect("serialize frame");
    let non_header_zst = compress_raw_jsonl(&format!("{non_header_line}\n"));
    assert!(matches!(
        TraceReader::new(non_header_zst.as_slice()),
        Err(SchemaError::MissingHeader)
    ));

    // Reader must reject duplicate header in stream.
    let hdr_line = serde_json::to_string(&TraceRecord::Header(hdr)).expect("serialize header");
    let dup_zst = compress_raw_jsonl(&format!("{hdr_line}\n{hdr_line}\n"));
    let mut reader = TraceReader::new(dup_zst.as_slice()).expect("first header parses");
    assert!(matches!(
        reader.next_record(),
        Err(SchemaError::DuplicateHeader)
    ));
}

#[test]
fn rejects_unsupported_schema_version_and_corrupt_json() {
    let mut future_hdr = sample_header();
    future_hdr.schema_version = 999;
    let line = serde_json::to_string(&TraceRecord::Header(future_hdr)).expect("serialize header");
    let zst = compress_raw_jsonl(&format!("{line}\n"));
    assert!(matches!(
        TraceReader::new(zst.as_slice()),
        Err(SchemaError::UnsupportedVersion {
            found: 999,
            supported: SCHEMA_VERSION
        })
    ));

    let corrupt_zst = compress_raw_jsonl("{not valid json\n");
    assert!(matches!(
        TraceReader::new(corrupt_zst.as_slice()),
        Err(SchemaError::Json(_))
    ));
}

#[test]
fn rejects_unsanitized_paths_on_write_and_read() {
    let mut archive = sample_archive();
    archive.header.target.process_name = r"C:\Users\Alice\Games\b1.exe".to_owned();
    assert!(matches!(
        write_archive_to_vec(&archive),
        Err(SchemaError::UnsanitizedPath { .. })
    ));

    // After sanitizing, it succeeds.
    archive.header.target.process_name = sanitize_process_name(&archive.header.target.process_name);
    assert_eq!(archive.header.target.process_name, "b1.exe");
    assert!(write_archive_to_vec(&archive).is_ok());

    // Personal path in collector_version is rejected.
    let mut bad_collector = sample_archive();
    bad_collector.header.collector_version = "/Users/alice/dev/whylag".to_owned();
    assert!(matches!(
        write_archive_to_vec(&bad_collector),
        Err(SchemaError::UnsanitizedPath { .. })
    ));

    // Personal path in background spike process_name is rejected.
    let mut bad_spike = sample_archive();
    bad_spike.telemetry[0].background_spikes[0].process_name =
        r"D:\Programs\WeChat\WeChatBrowser.exe".to_owned();
    assert!(matches!(
        write_archive_to_vec(&bad_spike),
        Err(SchemaError::UnsanitizedPath { .. })
    ));
}

#[test]
fn rejects_invalid_numeric_bounds_in_writer() {
    let mut bad_nan = sample_archive();
    bad_nan.frames[0].ms_gpu_busy = Some(f64::NAN);
    assert!(matches!(
        write_archive_to_vec(&bad_nan),
        Err(SchemaError::InvalidMetricValue { .. })
    ));

    let mut bad_inf = sample_archive();
    bad_inf.telemetry[0]
        .gpu
        .as_mut()
        .expect("gpu")
        .frequency_mhz = MetricValue::Available(f64::INFINITY);
    assert!(matches!(
        write_archive_to_vec(&bad_inf),
        Err(SchemaError::InvalidMetricValue { .. })
    ));

    let mut bad_pct = sample_archive();
    bad_pct.telemetry[0]
        .cpu
        .as_mut()
        .expect("cpu")
        .max_core_utilization_pct = MetricValue::Available(125.0);
    assert!(matches!(
        write_archive_to_vec(&bad_pct),
        Err(SchemaError::InvalidMetricValue { .. })
    ));
}

#[test]
fn diagnosis_report_json_roundtrip() {
    let report = DiagnosisReport {
        schema_version: SCHEMA_VERSION,
        locale: whylag_schema::ReportLocale::ZhCn,
        game_name: "黑神话：悟空".to_owned(),
        resolution: Some(Resolution {
            width: 2560,
            height: 1440,
        }),
        effective_duration_secs: 174.0,
        filtered_dirty_secs: 18.0,
        frame_gen_detected: false,
        hardware_summary: "i5-12400F | RTX 3060 Ti 8G | 16G RAM | NVMe".to_owned(),
        severity: SeverityLight::Red,
        metrics: FluencyMetrics {
            avg_fps: 54.0,
            one_percent_low_fps: 26.0,
            stutters_per_min: 4.8,
            total_stutters: 14,
        },
        primary: BottleneckFinding {
            kind: BottleneckKind::VramSpill,
            confidence: Confidence::High,
            label: "爆显存".to_owned(),
            summary: "专用显存接近上限且共享显存持续攀升。".to_owned(),
            evidence: vec!["专用显存峰值 7.6/8.0 GB，共享显存跃升 +1.4 GB".to_owned()],
        },
        secondary: Some(BottleneckFinding {
            kind: BottleneckKind::GpuBound,
            confidence: Confidence::Medium,
            label: "显卡算力吃紧".to_owned(),
            summary: "显卡干活比例 89% 且维持高有效频率。".to_owned(),
            evidence: vec!["GPU Busy 占比 89%，有效频率 1860 MHz".to_owned()],
        }),
        stutter_breakdown: vec![StutterCategorySummary {
            cause: StutterCause::VramSpill,
            count: 8,
            detail: "共享显存跃升 +1.4 GB，连带引发系统内存换页".to_owned(),
        }],
        actions: vec![
            ActionRecommendation {
                priority: ActionPriority::FreeImmediate,
                badge: "免费立即可做".to_owned(),
                detail: "游戏内调低贴图质量一档并开启 DLSS 质量档".to_owned(),
            },
            ActionRecommendation {
                priority: ActionPriority::HardwareUpgrade,
                badge: "升级参考方向".to_owned(),
                detail: "优先考虑 12GB 及以上显存显卡".to_owned(),
            },
        ],
        pro_metrics: ProMetricsSummary {
            gpu_bound_ratio_pct: MetricValue::Available(89.0),
            gpu_effective_freq_mhz: MetricValue::Available(1860.0),
            gpu_freq_ratio_to_nominal_pct: MetricValue::Available(96.0),
            gpu_temp_c: MetricValue::Available(74.0),
            gpu_temp_limited_pct: MetricValue::Available(0.0),
            vram_dedicated_gb: MetricValue::Available(7.6),
            vram_total_gb: MetricValue::Available(8.0),
            vram_shared_peak_delta_gb: MetricValue::Available(1.4),
        },
        timeline: None,
    };

    let json = serde_json::to_string_pretty(&report).expect("serialize report");
    let decoded: DiagnosisReport = serde_json::from_str(&json).expect("deserialize report");
    assert_eq!(report, decoded);

    // Backward compatibility: legacy JSON without `locale` or `timeline` defaults cleanly.
    let mut value: serde_json::Value = serde_json::from_str(&json).expect("json value");
    let obj = value.as_object_mut().expect("report object");
    obj.remove("locale");
    obj.remove("timeline");
    let legacy: DiagnosisReport =
        serde_json::from_value(value).expect("legacy report deserializes");
    assert_eq!(legacy.locale, whylag_schema::ReportLocale::ZhCn);
    assert_eq!(legacy.timeline, None);
    assert_eq!(
        whylag_schema::ReportLocale::parse_tag("en-US"),
        Some(whylag_schema::ReportLocale::EnUs)
    );
    assert_eq!(
        whylag_schema::ReportLocale::parse_tag("zh"),
        Some(whylag_schema::ReportLocale::ZhCn)
    );
    assert_eq!(whylag_schema::ReportLocale::parse_tag("fr"), None);
}
