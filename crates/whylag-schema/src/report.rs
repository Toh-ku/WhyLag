//! Shared diagnosis report contract produced by `whylag-engine` and consumed by
//! `whylag-render`, `whylag-cli`, and the desktop UI.

use serde::{Deserialize, Serialize};

use crate::types::{
    ActionPriority, BottleneckKind, Confidence, MetricValue, ReportLocale, SeverityLight,
    StutterCause,
};

/// Pixel dimensions for display or swapchain resolution.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resolution {
    /// Horizontal resolution in pixels.
    pub width: u32,
    /// Vertical resolution in pixels.
    pub height: u32,
}

/// Headline smoothness indicators computed over the cleaned gameplay segment.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FluencyMetrics {
    /// Effective average frames per second (based on display interval).
    pub avg_fps: f64,
    /// `1% Low` frames per second representing worst-case frame pacing floor.
    pub one_percent_low_fps: f64,
    /// Noticeable stutters per minute during effective gameplay.
    pub stutters_per_min: f64,
    /// Total count of noticeable stutters during effective gameplay.
    pub total_stutters: u32,
}

/// Single sustained bottleneck finding (primary or secondary) with confidence and evidence.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BottleneckFinding {
    /// Dimension A category (`D0`–`D8`).
    pub kind: BottleneckKind,
    /// Evidence confidence level.
    pub confidence: Confidence,
    /// Short user-facing Chinese/localized label (e.g., `爆显存`).
    pub label: String,
    /// One-sentence human-readable explanation.
    pub summary: String,
    /// Concise evidence strings supporting this conclusion.
    pub evidence: Vec<String>,
}

/// Aggregated stutter attribution count for one Dimension B cause.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StutterCategorySummary {
    /// Dimension B root cause after causal absorption.
    pub cause: StutterCause,
    /// Number of stutter events attributed to this cause.
    pub count: u32,
    /// Human-readable summary (may name offending background process basenames).
    pub detail: String,
}

/// Ordered user recommendation (always free/tuneable actions before paid upgrades).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionRecommendation {
    /// Priority tier.
    pub priority: ActionPriority,
    /// Short action badge or category label.
    pub badge: String,
    /// Concrete, actionable instruction for the player.
    pub detail: String,
}

/// Collapsible pro-level telemetry summary displayed at the bottom of the diagnosis card.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ProMetricsSummary {
    /// Median `GPU_Bound_Ratio` expressed as a percentage (`0.0..=100.0`).
    pub gpu_bound_ratio_pct: MetricValue<f64>,
    /// Median effective GPU clock frequency in MHz.
    pub gpu_effective_freq_mhz: MetricValue<f64>,
    /// Effective GPU frequency relative to nominal clock (`%`).
    pub gpu_freq_ratio_to_nominal_pct: MetricValue<f64>,
    /// Median GPU core temperature in degrees Celsius.
    pub gpu_temp_c: MetricValue<f64>,
    /// Percentage of effective gameplay spent GPU thermal-limited (`0.0..=100.0`).
    pub gpu_temp_limited_pct: MetricValue<f64>,
    /// Peak dedicated `VRAM` used in GiB.
    pub vram_dedicated_gb: MetricValue<f64>,
    /// Total physical `VRAM` capacity in GiB.
    pub vram_total_gb: MetricValue<f64>,
    /// Peak `WDDM` shared `VRAM` increase above baseline in GiB.
    pub vram_shared_peak_delta_gb: MetricValue<f64>,
}

/// One downsampled time bucket (typically 1 second) for the collapsible pro timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelinePoint {
    /// Elapsed seconds from the start of the cleaned effective session.
    pub t_secs: f64,
    /// Median display frame interval in milliseconds (`msBetweenDisplayChange` / `msBetweenPresents`).
    pub display_ms: f64,
    /// Median `msGPUBusy` in milliseconds during this bucket, if available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_busy_ms: Option<f64>,
    /// Median effective GPU clock frequency in MHz during this bucket, if available.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gpu_freq_mhz: Option<f64>,
}

/// One transient stutter marker plotted along the collapsible pro timeline.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TimelineStutterMarker {
    /// Elapsed seconds from the start of the cleaned effective session.
    pub t_secs: f64,
    /// Display interval (ms) of the stuttering frame.
    pub display_ms: f64,
    /// Absorbed Dimension B root cause.
    pub cause: StutterCause,
}

/// Downsampled pro-level `Frametime` / `GPU Busy` / `GPU Frequency` timeline with stutter markers.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct ReportTimeline {
    /// Bucket duration in seconds (default `1.0`, scaled up for long captures).
    pub bucket_secs: f64,
    /// Total elapsed span covered by the timeline in seconds.
    pub span_secs: f64,
    /// Chronologically ordered downsampled buckets.
    pub points: Vec<TimelinePoint>,
    /// Noticeable stutter markers aligned onto the same `t_secs` axis.
    #[serde(default)]
    pub stutters: Vec<TimelineStutterMarker>,
}

/// Complete structured diagnosis report rendered to desktop UI and PNG share cards.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct DiagnosisReport {
    /// Schema version matching [`crate::SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Output language used to generate user-facing text in this report.
    #[serde(default)]
    pub locale: ReportLocale,
    /// Sanitized game display title or process basename.
    pub game_name: String,
    /// Detected game or display resolution, if available.
    pub resolution: Option<Resolution>,
    /// Effective analyzed gameplay duration in seconds after dirty-segment filtering.
    pub effective_duration_secs: f64,
    /// Total seconds filtered out as menus, loading screens, or focus loss.
    pub filtered_dirty_secs: f64,
    /// Whether frame generation (`DLSS` / `FSR` / `XeSS` FG) was detected.
    pub frame_gen_detected: bool,
    /// Concise one-line sanitized hardware summary for the report header.
    pub hardware_summary: String,
    /// Overall traffic-light severity status.
    pub severity: SeverityLight,
    /// Core fluency indicators (`Avg FPS`, `1% Low`, stutters/min).
    pub metrics: FluencyMetrics,
    /// Primary sustained bottleneck finding.
    pub primary: BottleneckFinding,
    /// Optional concurrent secondary bottleneck finding.
    pub secondary: Option<BottleneckFinding>,
    /// Breakdown of transient stutters by absorbed root cause.
    pub stutter_breakdown: Vec<StutterCategorySummary>,
    /// Prioritized actionable next steps for the user.
    pub actions: Vec<ActionRecommendation>,
    /// Collapsible pro metrics for enthusiasts and forum helpers.
    pub pro_metrics: ProMetricsSummary,
    /// Optional downsampled pro timeline (`Frametime` / `GPU Busy` / `GPU Clock` + stutter markers).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timeline: Option<ReportTimeline>,
}
