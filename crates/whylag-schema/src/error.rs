//! Structured error types for `whylag-schema`.

use thiserror::Error;

/// Errors produced when validating, serializing, or streaming `WhyLag` schema data.
#[derive(Debug, Error)]
pub enum SchemaError {
    /// Underlying I/O failure while reading or writing a trace archive.
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// JSON serialization or deserialization failure on a JSONL record.
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),

    /// The input stream contained no records.
    #[error("trace archive is empty")]
    EmptyArchive,

    /// The first record in a trace archive was not `TraceRecord::Header`.
    #[error("first record in trace archive must be a header")]
    MissingHeader,

    /// A second `TraceRecord::Header` appeared after the initial header.
    #[error("duplicate header record encountered in trace archive")]
    DuplicateHeader,

    /// The archive's `schema_version` is not supported by this version of `whylag-schema`.
    #[error("unsupported trace schema version {found} (supported: {supported})")]
    UnsupportedVersion {
        /// Version found in the input header.
        found: u32,
        /// Version supported by this crate.
        supported: u32,
    },

    /// A string field contained an unsanitized personal path or directory fragment.
    #[error("unsanitized path or user directory detected in field `{field}`")]
    UnsanitizedPath {
        /// Logical field path where the violation was detected.
        field: String,
    },

    /// A numeric metric failed physical or floating-point validity checks.
    #[error("invalid metric value in field `{field}`: {reason}")]
    InvalidMetricValue {
        /// Logical field path where the invalid metric was found.
        field: String,
        /// Human-readable reason explaining the violation.
        reason: String,
    },
}
