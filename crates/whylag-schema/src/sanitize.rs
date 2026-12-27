//! Shift-left privacy sanitization and numeric boundary validation for `WhyLag` traces.

use crate::error::SchemaError;
use crate::trace::{
    BackgroundProcessSpike, CpuTelemetry, FrameSample, GpuTelemetry, HardwareProfile,
    KernelStutterEvent, MemoryTelemetry, TargetProcessInfo, TelemetrySample, TraceArchive,
    TraceHeader, TraceRecord,
};
use crate::types::{MetricValue, SCHEMA_VERSION};

const PERSONAL_PATH_MARKERS: [&str; 6] = [
    "\\users\\",
    "/users/",
    "/home/",
    "%userprofile%",
    "\\appdata\\",
    "/appdata/",
];

/// Strips any directory prefixes, quotes, or drive letters from a raw executable path,
/// returning only the sanitized process basename.
///
/// Returns `"unknown"` if the input yields an empty basename.
#[must_use]
pub fn sanitize_process_name(raw: &str) -> String {
    let trimmed = raw.trim().trim_matches(|c| c == '"' || c == '\'');
    let segment = trimmed
        .rsplit(['\\', '/'])
        .find(|part| !part.is_empty())
        .unwrap_or("");

    // Also strip malformed drive-only prefixes like `C:game.exe`.
    let cleaned = if segment.len() >= 2 && segment.as_bytes()[1] == b':' {
        &segment[2..]
    } else {
        segment
    };

    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        "unknown".to_owned()
    } else {
        cleaned.to_owned()
    }
}

/// Returns `true` if `value` looks like an unsanitized local/personal filesystem path.
#[must_use]
pub fn contains_personal_path(value: &str) -> bool {
    let bytes = value.as_bytes();

    // Detect Windows drive-letter roots like `C:\` or `D:/`.
    for window in bytes.windows(3) {
        if window[0].is_ascii_alphabetic()
            && window[1] == b':'
            && (window[2] == b'\\' || window[2] == b'/')
        {
            return true;
        }
    }

    // Detect UNC network/local share prefixes like `\\server\share`.
    if value.starts_with("\\\\") || value.starts_with("//") {
        return true;
    }

    let lower = value.to_ascii_lowercase();
    PERSONAL_PATH_MARKERS
        .iter()
        .any(|marker| lower.contains(marker))
}

fn validate_no_personal_path(field: &str, value: &str) -> Result<(), SchemaError> {
    if contains_personal_path(value) {
        return Err(SchemaError::UnsanitizedPath {
            field: field.to_owned(),
        });
    }
    Ok(())
}

fn validate_bare_process_name(field: &str, value: &str) -> Result<(), SchemaError> {
    if value.trim().is_empty() {
        return Err(SchemaError::InvalidMetricValue {
            field: field.to_owned(),
            reason: "process name must not be empty".to_owned(),
        });
    }
    if contains_personal_path(value) || value.contains(['\\', '/', ':']) {
        return Err(SchemaError::UnsanitizedPath {
            field: field.to_owned(),
        });
    }
    Ok(())
}

fn validate_non_negative_finite(field: &str, value: f64) -> Result<(), SchemaError> {
    if !value.is_finite() {
        return Err(SchemaError::InvalidMetricValue {
            field: field.to_owned(),
            reason: "value must be finite (not NaN or infinity)".to_owned(),
        });
    }
    if value < 0.0 {
        return Err(SchemaError::InvalidMetricValue {
            field: field.to_owned(),
            reason: format!("value {value} must be non-negative"),
        });
    }
    Ok(())
}

fn validate_percentage(field: &str, value: f64) -> Result<(), SchemaError> {
    validate_non_negative_finite(field, value)?;
    if value > 100.0 {
        return Err(SchemaError::InvalidMetricValue {
            field: field.to_owned(),
            reason: format!("percentage {value} exceeds 100.0"),
        });
    }
    Ok(())
}

fn validate_temperature_c(field: &str, value: f64) -> Result<(), SchemaError> {
    if !value.is_finite() {
        return Err(SchemaError::InvalidMetricValue {
            field: field.to_owned(),
            reason: "temperature must be finite".to_owned(),
        });
    }
    if !(-40.0..=200.0).contains(&value) {
        return Err(SchemaError::InvalidMetricValue {
            field: field.to_owned(),
            reason: format!("temperature {value} C is outside [-40.0, 200.0]"),
        });
    }
    Ok(())
}

fn validate_metric<F>(field: &str, metric: MetricValue<f64>, check: F) -> Result<(), SchemaError>
where
    F: FnOnce(&str, f64) -> Result<(), SchemaError>,
{
    if let MetricValue::Available(v) = metric {
        check(field, v)?;
    }
    Ok(())
}

fn validate_hardware(hw: &HardwareProfile) -> Result<(), SchemaError> {
    validate_no_personal_path("header.hardware.cpu_model", &hw.cpu_model)?;
    for (idx, gpu) in hw.gpus.iter().enumerate() {
        validate_no_personal_path(&format!("header.hardware.gpus[{idx}].name"), &gpu.name)?;
        validate_no_personal_path(
            &format!("header.hardware.gpus[{idx}].pci_bus_id"),
            &gpu.pci_bus_id,
        )?;
    }
    Ok(())
}

fn validate_target(target: &TargetProcessInfo) -> Result<(), SchemaError> {
    validate_bare_process_name("header.target.process_name", &target.process_name)?;
    if let Some(display_name) = &target.display_name {
        validate_no_personal_path("header.target.display_name", display_name)?;
    }
    Ok(())
}

/// Validates a [`TraceHeader`] for schema version compatibility and path sanitization.
///
/// # Errors
///
/// Returns [`SchemaError::UnsupportedVersion`], [`SchemaError::UnsanitizedPath`], or
/// [`SchemaError::InvalidMetricValue`] if any check fails.
pub fn validate_header(header: &TraceHeader) -> Result<(), SchemaError> {
    if header.schema_version != SCHEMA_VERSION {
        return Err(SchemaError::UnsupportedVersion {
            found: header.schema_version,
            supported: SCHEMA_VERSION,
        });
    }
    validate_no_personal_path("header.collector_version", &header.collector_version)?;
    if let Some(pm_ver) = &header.presentmon_version {
        validate_no_personal_path("header.presentmon_version", pm_ver)?;
    }
    validate_hardware(&header.hardware)?;
    validate_target(&header.target)?;
    Ok(())
}

/// Validates numeric invariants of a [`FrameSample`].
///
/// # Errors
///
/// Returns [`SchemaError::InvalidMetricValue`] if any timing field is `NaN`, infinite, or negative.
pub fn validate_frame(frame: &FrameSample) -> Result<(), SchemaError> {
    validate_non_negative_finite("frame.ms_between_presents", frame.ms_between_presents)?;
    if let Some(v) = frame.ms_between_display_change {
        validate_non_negative_finite("frame.ms_between_display_change", v)?;
    }
    if let Some(v) = frame.ms_gpu_busy {
        validate_non_negative_finite("frame.ms_gpu_busy", v)?;
    }
    if let Some(v) = frame.ms_cpu_busy {
        validate_non_negative_finite("frame.ms_cpu_busy", v)?;
    }
    if let Some(v) = frame.ms_cpu_wait {
        validate_non_negative_finite("frame.ms_cpu_wait", v)?;
    }
    Ok(())
}

fn validate_gpu_telemetry(gpu: &GpuTelemetry) -> Result<(), SchemaError> {
    if let Some(bus_id) = &gpu.pci_bus_id {
        validate_no_personal_path("telemetry.gpu.pci_bus_id", bus_id)?;
    }
    validate_metric(
        "telemetry.gpu.temperature_c",
        gpu.temperature_c,
        validate_temperature_c,
    )?;
    validate_metric(
        "telemetry.gpu.frequency_mhz",
        gpu.frequency_mhz,
        validate_non_negative_finite,
    )?;
    validate_metric(
        "telemetry.gpu.effective_frequency_mhz",
        gpu.effective_frequency_mhz,
        validate_non_negative_finite,
    )?;
    validate_metric(
        "telemetry.gpu.nominal_frequency_mhz",
        gpu.nominal_frequency_mhz,
        validate_non_negative_finite,
    )?;
    validate_metric(
        "telemetry.gpu.power_w",
        gpu.power_w,
        validate_non_negative_finite,
    )?;
    validate_metric(
        "telemetry.gpu.sustained_power_limit_w",
        gpu.sustained_power_limit_w,
        validate_non_negative_finite,
    )?;
    validate_metric(
        "telemetry.gpu.vram_size_mb",
        gpu.vram_size_mb,
        validate_non_negative_finite,
    )?;
    validate_metric(
        "telemetry.gpu.vram_used_mb",
        gpu.vram_used_mb,
        validate_non_negative_finite,
    )?;
    validate_metric(
        "telemetry.gpu.vram_utilization_pct",
        gpu.vram_utilization_pct,
        validate_percentage,
    )?;
    validate_metric(
        "telemetry.gpu.wddm_dedicated_mb",
        gpu.wddm_dedicated_mb,
        validate_non_negative_finite,
    )?;
    validate_metric(
        "telemetry.gpu.wddm_shared_mb",
        gpu.wddm_shared_mb,
        validate_non_negative_finite,
    )?;
    Ok(())
}

fn validate_cpu_telemetry(cpu: &CpuTelemetry) -> Result<(), SchemaError> {
    validate_metric(
        "telemetry.cpu.total_utilization_pct",
        cpu.total_utilization_pct,
        validate_percentage,
    )?;
    validate_metric(
        "telemetry.cpu.max_core_utilization_pct",
        cpu.max_core_utilization_pct,
        validate_percentage,
    )?;
    validate_metric(
        "telemetry.cpu.effective_frequency_mhz",
        cpu.effective_frequency_mhz,
        validate_non_negative_finite,
    )?;
    validate_metric(
        "telemetry.cpu.temperature_c",
        cpu.temperature_c,
        validate_temperature_c,
    )?;
    validate_metric("telemetry.cpu.tjmax_c", cpu.tjmax_c, validate_temperature_c)?;
    Ok(())
}

fn validate_memory_telemetry(mem: &MemoryTelemetry) -> Result<(), SchemaError> {
    validate_metric(
        "telemetry.memory.ram_used_mb",
        mem.ram_used_mb,
        validate_non_negative_finite,
    )?;
    validate_metric(
        "telemetry.memory.ram_total_mb",
        mem.ram_total_mb,
        validate_non_negative_finite,
    )?;
    validate_metric(
        "telemetry.memory.page_reads_per_sec",
        mem.page_reads_per_sec,
        validate_non_negative_finite,
    )?;
    Ok(())
}

fn validate_background_spike(
    idx: usize,
    spike: &BackgroundProcessSpike,
) -> Result<(), SchemaError> {
    validate_bare_process_name(
        &format!("telemetry.background_spikes[{idx}].process_name"),
        &spike.process_name,
    )?;
    validate_percentage(
        &format!("telemetry.background_spikes[{idx}].cpu_pct"),
        spike.cpu_pct,
    )?;
    Ok(())
}

fn validate_kernel_event(idx: usize, event: &KernelStutterEvent) -> Result<(), SchemaError> {
    match event {
        KernelStutterEvent::DiskIo {
            latency_ms,
            process_name,
            ..
        } => {
            validate_non_negative_finite(
                &format!("telemetry.kernel_events[{idx}].latency_ms"),
                *latency_ms,
            )?;
            validate_bare_process_name(
                &format!("telemetry.kernel_events[{idx}].process_name"),
                process_name,
            )?;
        }
        KernelStutterEvent::HardFault { process_name, .. } => {
            validate_bare_process_name(
                &format!("telemetry.kernel_events[{idx}].process_name"),
                process_name,
            )?;
        }
    }
    Ok(())
}

/// Validates a [`TelemetrySample`] for privacy sanitization and numeric sanity.
///
/// # Errors
///
/// Returns [`SchemaError::UnsanitizedPath`] or [`SchemaError::InvalidMetricValue`] on violation.
pub fn validate_telemetry(sample: &TelemetrySample) -> Result<(), SchemaError> {
    if let Some(gpu) = &sample.gpu {
        validate_gpu_telemetry(gpu)?;
    }
    if let Some(cpu) = &sample.cpu {
        validate_cpu_telemetry(cpu)?;
    }
    if let Some(mem) = &sample.memory {
        validate_memory_telemetry(mem)?;
    }
    for (idx, spike) in sample.background_spikes.iter().enumerate() {
        validate_background_spike(idx, spike)?;
    }
    for (idx, event) in sample.kernel_events.iter().enumerate() {
        validate_kernel_event(idx, event)?;
    }
    Ok(())
}

/// Validates a single [`TraceRecord`] before serialization or after deserialization.
///
/// # Errors
///
/// Returns a [`SchemaError`] if version, sanitization, or numeric bounds fail.
pub fn validate_record(record: &TraceRecord) -> Result<(), SchemaError> {
    match record {
        TraceRecord::Header(header) => validate_header(header),
        TraceRecord::Frame(frame) => validate_frame(frame),
        TraceRecord::Telemetry(sample) => validate_telemetry(sample),
        TraceRecord::SessionMarker(_) => Ok(()),
    }
}

/// Validates an entire materialized [`TraceArchive`].
///
/// # Errors
///
/// Returns the first [`SchemaError`] encountered in the header, frames, or telemetry samples.
pub fn validate_archive(archive: &TraceArchive) -> Result<(), SchemaError> {
    validate_header(&archive.header)?;
    for frame in &archive.frames {
        validate_frame(frame)?;
    }
    for sample in &archive.telemetry {
        validate_telemetry(sample)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{FrameType, PresentMode, QpcTick};

    #[test]
    fn sanitize_process_name_strips_windows_and_posix_paths() {
        assert_eq!(
            sanitize_process_name(r"C:\Users\Alice\Games\BlackMyth\b1.exe"),
            "b1.exe"
        );
        assert_eq!(sanitize_process_name("/Users/alice/games/app"), "app");
        assert_eq!(sanitize_process_name(r#""D:\Steam\game.exe""#), "game.exe");
        assert_eq!(sanitize_process_name("C:game.exe"), "game.exe");
        assert_eq!(sanitize_process_name("   "), "unknown");
    }

    #[test]
    fn detects_personal_paths_without_false_positives_on_hardware_strings() {
        assert!(contains_personal_path(r"C:\Users\Alice\Desktop\test.exe"));
        assert!(contains_personal_path("/Users/bob/Documents/trace"));
        assert!(contains_personal_path("/home/dev/whylag"));
        assert!(contains_personal_path(r"\\FILESERVER\share\file"));
        assert!(contains_personal_path(r"%USERPROFILE%\AppData\Local"));

        assert!(!contains_personal_path("NVIDIA GeForce RTX 3060 Ti"));
        assert!(!contains_personal_path("0000:01:00.0"));
        assert!(!contains_personal_path("Intel(R) Core(TM) i5-12400F"));
        assert!(!contains_personal_path("0.1.0"));
    }

    #[test]
    fn rejects_nan_infinity_and_negative_frame_timings() {
        let mut frame = FrameSample {
            qpc_tick: QpcTick::new(100),
            process_id: 42,
            ms_between_presents: 16.6,
            ms_between_display_change: Some(16.6),
            ms_gpu_busy: Some(12.0),
            ms_cpu_busy: Some(4.0),
            ms_cpu_wait: Some(0.5),
            dropped: false,
            present_mode: PresentMode::HardwareIndependentFlip,
            frame_type: FrameType::Rendered,
        };
        assert!(validate_frame(&frame).is_ok());

        frame.ms_between_presents = f64::NAN;
        assert!(matches!(
            validate_frame(&frame),
            Err(SchemaError::InvalidMetricValue { .. })
        ));

        frame.ms_between_presents = f64::INFINITY;
        assert!(matches!(
            validate_frame(&frame),
            Err(SchemaError::InvalidMetricValue { .. })
        ));

        frame.ms_between_presents = -1.0;
        assert!(matches!(
            validate_frame(&frame),
            Err(SchemaError::InvalidMetricValue { .. })
        ));
    }
}
