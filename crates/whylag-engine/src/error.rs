//! Structured error types for `whylag-engine`.

use thiserror::Error;
use whylag_schema::SchemaError;

use crate::cleaner::CleaningBreakdown;

/// Errors returned by the offline diagnosis pipeline.
#[derive(Debug, Error)]
pub enum EngineError {
    /// Input trace archive failed `whylag-schema` validation.
    #[error("invalid trace archive: {0}")]
    InvalidArchive(#[from] SchemaError),

    /// No displayable frames remained after dirty-segment filtering.
    #[error("trace archive contains no valid frames after filtering")]
    NoValidFrames,

    /// Effective gameplay duration after dirty-segment filtering is too short for reliable diagnosis.
    #[error("{}", format_insufficient_duration(*effective_secs, *min_required_secs, breakdown))]
    InsufficientEffectiveDuration {
        /// Remaining effective gameplay duration in seconds.
        effective_secs: f64,
        /// Minimum effective gameplay duration required for diagnosis.
        min_required_secs: f64,
        /// Per-stage cleaning statistics explaining why effective duration fell below threshold.
        breakdown: CleaningBreakdown,
    },
}

fn format_insufficient_duration(
    effective_secs: f64,
    min_required_secs: f64,
    breakdown: &CleaningBreakdown,
) -> String {
    let mut exclusions = Vec::new();
    if breakdown.trim_secs >= 0.05 {
        exclusions.push(format!("trim {:.1}s", breakdown.trim_secs));
    }
    if breakdown.focus_loss_secs >= 0.05 {
        exclusions.push(format!("focus {:.1}s", breakdown.focus_loss_secs));
    }
    if breakdown.mode_switch_secs >= 0.05 {
        exclusions.push(format!("mode-switch {:.1}s", breakdown.mode_switch_secs));
    }
    if breakdown.static_menu_secs >= 0.05 {
        exclusions.push(format!("static-menu {:.1}s", breakdown.static_menu_secs));
    }
    if breakdown.frame_gap_secs >= 0.05 {
        exclusions.push(format!("frame-gap {:.1}s", breakdown.frame_gap_secs));
    }

    let detail = if exclusions.is_empty() {
        format!(
            "total {:.1}s, {} frames",
            breakdown.total_duration_secs, breakdown.total_frames
        )
    } else {
        format!(
            "total {:.1}s, {} frames; excluded: {}",
            breakdown.total_duration_secs,
            breakdown.total_frames,
            exclusions.join(", ")
        )
    };

    format!(
        "effective gameplay duration ({effective_secs:.1}s) is below minimum required ({min_required_secs:.1}s) [{detail}]"
    )
}
