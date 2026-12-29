//! Strongly-typed domain primitives shared across `WhyLag` crates.

use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

/// Current supported schema version for `.whylag.jsonl.zst` archives and reports.
pub const SCHEMA_VERSION: u32 = 1;

/// Output language for diagnosis reports, rendered cards, CLI summaries, and desktop UI.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ReportLocale {
    /// Simplified Chinese (`zh-CN`), the default locale.
    #[default]
    ZhCn,
    /// English (`en-US`).
    EnUs,
}

impl ReportLocale {
    /// Returns `true` when this locale is English (`en-US`).
    #[must_use]
    pub const fn is_english(self) -> bool {
        matches!(self, Self::EnUs)
    }

    /// Returns the BCP-47 language tag (`"zh-CN"` or `"en-US"`).
    #[must_use]
    pub const fn code(self) -> &'static str {
        match self {
            Self::ZhCn => "zh-CN",
            Self::EnUs => "en-US",
        }
    }

    /// Parses a user-facing language tag (`zh`, `zh-cn`, `en`, `en-us`, case-insensitive).
    #[must_use]
    pub fn parse_tag(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "zh" | "zh-cn" | "zh_cn" | "cn" | "chinese" => Some(Self::ZhCn),
            "en" | "en-us" | "en_us" | "us" | "english" => Some(Self::EnUs),
            _ => None,
        }
    }
}

/// Raw monotonic tick captured from Windows `QueryPerformanceCounter` (QPC).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct QpcTick(pub u64);

impl QpcTick {
    /// Creates a new [`QpcTick`] from a raw counter tick value.
    #[must_use]
    pub const fn new(ticks: u64) -> Self {
        Self(ticks)
    }

    /// Returns the raw underlying tick count.
    #[must_use]
    pub const fn raw(self) -> u64 {
        self.0
    }

    /// Computes elapsed milliseconds from `earlier` to `self` using `qpc_frequency_hz`.
    ///
    /// Returns `None` if `self < earlier`.
    #[must_use]
    #[allow(clippy::cast_precision_loss)]
    pub fn elapsed_ms_since(self, earlier: Self, qpc_frequency_hz: NonZeroU64) -> Option<f64> {
        let delta = self.0.checked_sub(earlier.0)?;
        Some((delta as f64) * 1_000.0 / (qpc_frequency_hz.get() as f64))
    }
}

/// Explicit availability wrapper for hardware and OS telemetry metrics.
///
/// Missing sensors, stripped PDH counters, or unsupported hardware must degrade gracefully
/// to [`MetricValue::Unavailable`] rather than aborting recording or fabricating zeroes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "status", content = "value", rename_all = "snake_case")]
pub enum MetricValue<T> {
    /// Metric was successfully collected.
    Available(T),
    /// Metric could not be collected on this host or sample tick.
    #[default]
    Unavailable,
}

impl<T> MetricValue<T> {
    /// Constructs a [`MetricValue`] from an [`Option`].
    #[must_use]
    pub fn from_option(value: Option<T>) -> Self {
        match value {
            Some(v) => Self::Available(v),
            None => Self::Unavailable,
        }
    }

    /// Returns `true` when this metric holds a value.
    #[must_use]
    pub const fn is_available(&self) -> bool {
        matches!(self, Self::Available(_))
    }

    /// Borrows the inner value if available.
    #[must_use]
    pub const fn as_option(&self) -> Option<&T> {
        match self {
            Self::Available(v) => Some(v),
            Self::Unavailable => None,
        }
    }

    /// Transforms an available value while preserving [`MetricValue::Unavailable`].
    #[must_use]
    pub fn map<U, F: FnOnce(T) -> U>(self, f: F) -> MetricValue<U> {
        match self {
            Self::Available(v) => MetricValue::Available(f(v)),
            Self::Unavailable => MetricValue::Unavailable,
        }
    }
}

/// Storage device classification for the drive hosting the target game.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DiskType {
    /// `NVMe` solid-state drive.
    NvmeSsd,
    /// `SATA` or other non-`NVMe` solid-state drive.
    SataSsd,
    /// Mechanical hard disk drive.
    Hdd,
    /// Storage bus or media type could not be determined.
    #[default]
    Unknown,
}

/// Windows presentation path reported by `PresentMon`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PresentMode {
    /// Hardware legacy flip.
    HardwareLegacyFlip,
    /// Hardware legacy copy to front buffer.
    HardwareLegacyCopyToFrontBuffer,
    /// Hardware independent flip (`DXGI` flip model bypassing `DWM` composition).
    HardwareIndependentFlip,
    /// Composed flip via `DWM`.
    ComposedFlip,
    /// Composed copy with GPU `GDI`.
    ComposedCopyWithGpuGdi,
    /// Composed copy with CPU `GDI`.
    ComposedCopyWithCpuGdi,
    /// Hardware composed independent flip.
    HardwareComposedIndependentFlip,
    /// Unknown or unrecognized present mode.
    #[default]
    Unknown,
}

/// Frame generation classification reported by `PresentMon` `FrameType`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FrameType {
    /// Native frame rendered by the application.
    Rendered,
    /// Synthetic interpolated frame (e.g., `DLSS` / `FSR` / `XeSS` frame generation).
    Interpolated,
    /// Frame type unavailable or not reported.
    #[default]
    Unknown,
}

/// Sustained bottleneck category for Dimension A (`D0`–`D8`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BottleneckKind {
    /// `D0`: Discrete GPU is present, but target game is rendering on integrated GPU.
    IgpuFallback,
    /// `D1`: Frame rate is capped (`VSync`, in-game cap, or refresh-rate sync limit).
    FrameRateCapped,
    /// `D2`: Explicit thermal throttling (`GPUTemperatureLimited` or CPU `TJMax` throttling).
    ThermalThrottling,
    /// `D3`: Dedicated `VRAM` exhausted and spilling into `WDDM` shared system memory.
    VramSpill,
    /// `D4`: Physical `RAM` exhausted with sustained hard page faults.
    RamPaging,
    /// `D5`: Sustained GPU compute bottleneck (cross-validated with GPU clock/power).
    GpuBound,
    /// `D6`: Sustained CPU or memory subsystem bottleneck (cross-validated with CPU load).
    CpuOrMemoryBound,
    /// `D7`: Neither GPU nor CPU is saturated (honest low-confidence downgrade).
    UnderutilizedHardware,
    /// `D8`: GPU and CPU load are reasonably balanced.
    Balanced,
}

/// Confidence level attached to a diagnosis finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Confidence {
    /// Weak or conflicting evidence; do not recommend hardware purchases.
    Low,
    /// Partial cross-validation or balanced state.
    Medium,
    /// Multiple independent telemetry signals agree.
    High,
}

/// Traffic-light status indicator for the top-level diagnosis card.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SeverityLight {
    /// Running smoothly or balanced without severe bottlenecks.
    Green,
    /// Moderate bottleneck or tuneable settings issue.
    Yellow,
    /// Severe bottleneck or frequent noticeable stutters.
    Red,
    /// Insufficient or non-hardware evidence (honest uncertainty).
    GrayUncertain,
}

/// Transient stutter attribution category for Dimension B (ordered by causal absorption priority).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StutterCause {
    /// Priority 1: `WDDM` shared `VRAM` spill spike (absorbs downstream paging/disk symptoms).
    VramSpill,
    /// Priority 2: High `RAM` usage with `ETW` hard page fault burst.
    RamPaging,
    /// Priority 3: High-latency `ETW` physical disk read by the target game.
    DiskReadLatency,
    /// Priority 4: Non-game background process CPU or disk I/O burst.
    BackgroundProcess,
    /// Priority 5: Target CPU spike paired with `msGPUBusy` drop (e.g., shader compilation).
    CpuSpikeOrShaderCompile,
    /// Priority 6: No hardware anomaly observed (engine, network sync, or driver wait).
    NoHardwareAnomaly,
}

/// Action priority tier ensuring free optimizations always precede paid hardware upgrades.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ActionPriority {
    /// Free in-game settings or Windows graphics assignment changes.
    FreeImmediate,
    /// Thermal maintenance, power plan checks, or closing background apps.
    MaintenanceOrBackground,
    /// Paid hardware upgrade direction (specification only, never specific product shilling).
    HardwareUpgrade,
}
