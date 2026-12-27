//! Structured error types for `whylag-engine`.

use thiserror::Error;
use whylag_schema::SchemaError;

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
    #[error(
        "effective gameplay duration ({effective_secs:.1}s) is below minimum required ({min_required_secs:.1}s)"
    )]
    InsufficientEffectiveDuration {
        /// Remaining effective gameplay duration in seconds.
        effective_secs: f64,
        /// Minimum effective gameplay duration required for diagnosis.
        min_required_secs: f64,
    },
}
