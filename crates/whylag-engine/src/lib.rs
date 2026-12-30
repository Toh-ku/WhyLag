//! Pure Rust offline diagnosis engine (dirty-segment filtering, Dimension A/B analysis).
//!
//! Depends only on `whylag-schema` and `thiserror`, and must remain strictly free of
//! OS-specific APIs or live collection logic.

pub mod advice;
pub mod cleaner;
pub mod config;
pub mod dimension_a;
pub mod dimension_b;
pub mod error;
pub mod metrics;
pub mod timeline;

use whylag_schema::{
    DiagnosisReport, DiskType, FluencyMetrics, HardwareProfile, ReportLocale, Resolution,
    SCHEMA_VERSION, TraceArchive,
};

pub use advice::{build_recommendations, build_recommendations_localized};
pub use cleaner::{CleanedSession, CleaningBreakdown, TickInterval, clean_archive};
pub use config::EngineThresholds;
pub use dimension_a::{DimensionAResult, evaluate_dimension_a, evaluate_dimension_a_localized};
pub use dimension_b::{
    DimensionBResult, StutterEvent, evaluate_dimension_b, evaluate_dimension_b_localized,
};
pub use error::EngineError;
pub use metrics::{SessionMetrics, compute_metrics};
pub use timeline::build_report_timeline;

/// Runs the complete offline diagnosis pipeline over a [`TraceArchive`] using default thresholds
/// and the default Simplified Chinese (`zh-CN`) locale.
///
/// # Errors
///
/// Returns [`EngineError`] if schema validation fails, no valid frames exist, or effective
/// gameplay duration after dirty-segment filtering is below the minimum threshold.
pub fn analyze_archive_default(archive: &TraceArchive) -> Result<DiagnosisReport, EngineError> {
    analyze_archive_localized(archive, &EngineThresholds::default(), ReportLocale::ZhCn)
}

/// Runs the complete offline diagnosis pipeline over a [`TraceArchive`] using default thresholds
/// and the requested [`ReportLocale`].
///
/// # Errors
///
/// Returns [`EngineError`] if schema validation fails, no valid frames exist, or effective
/// gameplay duration after dirty-segment filtering is below the minimum threshold.
pub fn analyze_archive_with_locale(
    archive: &TraceArchive,
    locale: ReportLocale,
) -> Result<DiagnosisReport, EngineError> {
    analyze_archive_localized(archive, &EngineThresholds::default(), locale)
}

/// Runs the complete offline diagnosis pipeline over a [`TraceArchive`] with explicit thresholds
/// and the default Simplified Chinese (`zh-CN`) locale.
///
/// # Errors
///
/// Returns [`EngineError`] if schema validation fails, no valid frames exist, or effective
/// gameplay duration is below `config.min_effective_duration_secs`.
pub fn analyze_archive(
    archive: &TraceArchive,
    config: &EngineThresholds,
) -> Result<DiagnosisReport, EngineError> {
    analyze_archive_localized(archive, config, ReportLocale::ZhCn)
}

/// Runs the complete offline diagnosis pipeline over a [`TraceArchive`] with explicit thresholds
/// and an explicit [`ReportLocale`].
///
/// Pipeline stages:
/// 1. Schema validation & dirty-segment cleaning ([`clean_archive`])
/// 2. Display-interval fluency & frame-generation metrics ([`compute_metrics`])
/// 3. Dimension A `D0`–`D8` multi-factor cross-validation ([`evaluate_dimension_a_localized`])
/// 4. Dimension B transient stutter causal absorption chain ([`evaluate_dimension_b_localized`])
/// 5. Prioritized action checklist generation ([`build_recommendations_localized`])
///
/// # Errors
///
/// Returns [`EngineError`] if schema validation fails, no valid frames exist, or effective
/// gameplay duration is below `config.min_effective_duration_secs`.
pub fn analyze_archive_localized(
    archive: &TraceArchive,
    config: &EngineThresholds,
    locale: ReportLocale,
) -> Result<DiagnosisReport, EngineError> {
    let cleaned = clean_archive(archive, config)?;
    let metrics = compute_metrics(&cleaned, config)?;
    let dim_a = evaluate_dimension_a_localized(&cleaned, &metrics, config, locale);
    let dim_b = evaluate_dimension_b_localized(&cleaned, &metrics, config, locale);
    let actions = build_recommendations_localized(
        &dim_a.primary,
        dim_a.secondary.as_ref(),
        &dim_b,
        archive.header.hardware.game_disk_type,
        locale,
    );

    let game_name = archive
        .header
        .target
        .display_name
        .clone()
        .unwrap_or_else(|| archive.header.target.process_name.clone());

    let resolution = match (
        archive.header.hardware.display_width,
        archive.header.hardware.display_height,
    ) {
        (Some(width), Some(height)) => Some(Resolution { width, height }),
        _ => None,
    };

    let timeline = build_report_timeline(&cleaned, &dim_b);

    Ok(DiagnosisReport {
        schema_version: SCHEMA_VERSION,
        locale,
        game_name,
        resolution,
        effective_duration_secs: cleaned.effective_duration_secs,
        filtered_dirty_secs: cleaned.filtered_dirty_secs,
        frame_gen_detected: metrics.frame_gen_detected,
        hardware_summary: format_hardware_summary(&archive.header.hardware),
        severity: dim_a.severity,
        metrics: FluencyMetrics {
            avg_fps: metrics.avg_fps,
            one_percent_low_fps: metrics.one_percent_low_fps,
            stutters_per_min: dim_b.stutters_per_min,
            total_stutters: dim_b.total_stutters,
        },
        primary: dim_a.primary,
        secondary: dim_a.secondary,
        stutter_breakdown: dim_b.breakdown,
        actions,
        pro_metrics: metrics.pro_metrics,
        timeline,
    })
}

fn format_hardware_summary(hw: &HardwareProfile) -> String {
    let gpu_label = hw
        .gpus
        .iter()
        .find(|g| g.is_discrete)
        .or_else(|| hw.gpus.first())
        .map_or_else(
            || "Unknown GPU".to_owned(),
            |g| format!("{} ({} MiB)", g.name, g.vram_mb),
        );

    let disk_label = match hw.game_disk_type {
        DiskType::NvmeSsd => "NVMe SSD",
        DiskType::SataSsd => "SATA SSD",
        DiskType::Hdd => "HDD",
        DiskType::Unknown => "Unknown Disk",
    };

    format!(
        "{} | {gpu_label} | {} MiB RAM | {disk_label}",
        hw.cpu_model, hw.total_ram_mb
    )
}

#[cfg(test)]
mod tests {
    use whylag_schema::GpuAdapterInfo;

    use super::*;

    #[test]
    fn hardware_summary_displays_exact_mib_without_rounding() {
        let hw = HardwareProfile {
            cpu_model: "AMD Ryzen 9 7940HX".to_owned(),
            physical_cores: 16,
            logical_cores: 32,
            total_ram_mb: 15_583,
            gpus: vec![GpuAdapterInfo {
                name: "NVIDIA GeForce RTX 4060 Laptop GPU".to_owned(),
                pci_bus_id: "luid:0x00000000_0x00013C2D".to_owned(),
                vram_mb: 7_956,
                is_uma: false,
                is_discrete: true,
            }],
            display_refresh_hz: Some(165),
            display_width: Some(2560),
            display_height: Some(1600),
            game_disk_type: DiskType::NvmeSsd,
        };

        assert_eq!(
            format_hardware_summary(&hw),
            "AMD Ryzen 9 7940HX | NVIDIA GeForce RTX 4060 Laptop GPU (7956 MiB) | 15583 MiB RAM | NVMe SSD"
        );
    }
}
