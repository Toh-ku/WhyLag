//! Pure Rust offline diagnosis engine (dirty-segment filtering, Dimension A/B analysis).
//!
//! Depends only on `whylag-schema` and `thiserror`, and must remain strictly free of
//! OS-specific APIs or live collection logic.

pub mod cleaner;
pub mod config;
pub mod dimension_a;
pub mod error;
pub mod metrics;

pub use cleaner::{CleanedSession, TickInterval, clean_archive};
pub use config::EngineThresholds;
pub use dimension_a::{DimensionAResult, evaluate_dimension_a};
pub use error::EngineError;
pub use metrics::{SessionMetrics, compute_metrics};
