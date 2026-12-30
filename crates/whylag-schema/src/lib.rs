//! Shared data contracts for `WhyLag` trace archives and diagnosis reports.
//!
//! This crate is intentionally platform-independent and enforces shift-left validation
//! (schema version checks, privacy path sanitization, and numeric invariants) at the
//! serialization boundary.

pub mod codec;
pub mod error;
pub mod report;
pub mod sanitize;
pub mod trace;
pub mod types;

pub use codec::{
    DEFAULT_ZSTD_LEVEL, TraceReader, TraceWriter, read_archive_from_path, read_archive_from_slice,
    write_archive_to_path, write_archive_to_vec,
};
pub use error::SchemaError;
pub use report::{
    ActionRecommendation, BottleneckFinding, DiagnosisReport, FluencyMetrics, ProMetricsSummary,
    ReportTimeline, Resolution, StutterCategorySummary, TimelinePoint, TimelineStutterMarker,
};
pub use sanitize::{
    contains_personal_path, sanitize_process_name, validate_archive, validate_frame,
    validate_header, validate_record, validate_telemetry,
};
pub use trace::{
    BackgroundProcessSpike, CpuTelemetry, FrameSample, GpuAdapterInfo, GpuTelemetry,
    HardwareProfile, KernelStutterEvent, MarkerEvent, MemoryTelemetry, SessionMarker,
    TargetProcessInfo, TelemetrySample, TraceArchive, TraceHeader, TraceRecord,
};
pub use types::{
    ActionPriority, BottleneckKind, Confidence, DiskType, FrameType, MetricValue, PresentMode,
    QpcTick, ReportLocale, SCHEMA_VERSION, SeverityLight, StutterCause,
};
