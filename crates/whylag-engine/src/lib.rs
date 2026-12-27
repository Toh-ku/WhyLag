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

use whylag_schema::{
    DiagnosisReport, DiskType, FluencyMetrics, HardwareProfile, Resolution, SCHEMA_VERSION,
    TraceArchive,
};

pub use advice::build_recommendations;
pub use cleaner::{CleanedSession, TickInterval, clean_archive};
pub use config::EngineThresholds;
pub use dimension_a::{DimensionAResult, evaluate_dimension_a};
pub use dimension_b::{DimensionBResult, StutterEvent, evaluate_dimension_b};
pub use error::EngineError;
pub use metrics::{SessionMetrics, compute_metrics};

/// Runs the complete offline diagnosis pipeline over a [`TraceArchive`] using default thresholds.
///
/// # Errors
///
/// Returns [`EngineError`] if schema validation fails, no valid frames exist, or effective
/// gameplay duration after dirty-segment filtering is below the minimum threshold.
pub fn analyze_archive_default(archive: &TraceArchive) -> Result<DiagnosisReport, EngineError> {
    analyze_archive(archive, &EngineThresholds::default())
}

/// Runs the complete offline diagnosis pipeline over a [`TraceArchive`] with explicit thresholds.
///
/// Pipeline stages:
/// 1. Schema validation & dirty-segment cleaning ([`clean_archive`])
/// 2. Display-interval fluency & frame-generation metrics ([`compute_metrics`])
/// 3. Dimension A `D0`–`D8` multi-factor cross-validation ([`evaluate_dimension_a`])
/// 4. Dimension B transient stutter causal absorption chain ([`evaluate_dimension_b`])
/// 5. Prioritized action checklist generation ([`build_recommendations`])
///
/// # Errors
///
/// Returns [`EngineError`] if schema validation fails, no valid frames exist, or effective
/// gameplay duration is below `config.min_effective_duration_secs`.
pub fn analyze_archive(
    archive: &TraceArchive,
    config: &EngineThresholds,
) -> Result<DiagnosisReport, EngineError> {
    let cleaned = clean_archive(archive, config)?;
    let metrics = compute_metrics(&cleaned, config)?;
    let dim_a = evaluate_dimension_a(&cleaned, &metrics, config);
    let dim_b = evaluate_dimension_b(&cleaned, &metrics, config);
    let actions = build_recommendations(
        &dim_a.primary,
        dim_a.secondary.as_ref(),
        &dim_b,
        archive.header.hardware.game_disk_type,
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

    Ok(DiagnosisReport {
        schema_version: SCHEMA_VERSION,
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
            |g| format!("{} ({} GB)", g.name, g.vram_mb / 1024),
        );

    let ram_gb = hw.total_ram_mb / 1024;
    let disk_label = match hw.game_disk_type {
        DiskType::NvmeSsd => "NVMe SSD",
        DiskType::SataSsd => "SATA SSD",
        DiskType::Hdd => "HDD",
        DiskType::Unknown => "Unknown Disk",
    };

    format!(
        "{} | {gpu_label} | {ram_gb} GB RAM | {disk_label}",
        hw.cpu_model
    )
}
