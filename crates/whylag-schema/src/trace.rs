//! Versioned offline trace archive (`.whylag.jsonl.zst`) record definitions.

use std::num::NonZeroU64;

use serde::{Deserialize, Serialize};

use crate::types::{DiskType, FrameType, MetricValue, PresentMode, QpcTick};

/// Static metadata for a single GPU adapter present on the host.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GpuAdapterInfo {
    /// Human-readable GPU adapter name (e.g., `NVIDIA GeForce RTX 3060 Ti`).
    pub name: String,
    /// PCI bus identifier used to match `PresentMon` telemetry and detect iGPU fallback.
    pub pci_bus_id: String,
    /// Dedicated physical `VRAM` capacity in MiB.
    pub vram_mb: u64,
    /// Whether this adapter uses Unified Memory Architecture (`UMA`, e.g., iGPU or handheld APU).
    pub is_uma: bool,
    /// Whether this adapter is a discrete GPU.
    pub is_discrete: bool,
}

/// Static host hardware profile captured at recording start.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HardwareProfile {
    /// CPU brand/model string.
    pub cpu_model: String,
    /// Number of physical CPU cores.
    pub physical_cores: u32,
    /// Number of logical CPU threads.
    pub logical_cores: u32,
    /// Total installed physical `RAM` in MiB.
    pub total_ram_mb: u64,
    /// All GPU adapters detected on the host.
    pub gpus: Vec<GpuAdapterInfo>,
    /// Active display refresh rate in Hz (used for `D1` frame-cap detection).
    pub display_refresh_hz: Option<u32>,
    /// Active display width in pixels.
    pub display_width: Option<u32>,
    /// Active display height in pixels.
    pub display_height: Option<u32>,
    /// Storage type of the disk hosting the target game executable.
    pub game_disk_type: DiskType,
}

/// Sanitized target game process identity (basename only, never personal paths).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetProcessInfo {
    /// Windows process ID of the rendering game process.
    pub pid: u32,
    /// Sanitized executable basename (e.g., `b1-Win64-Shipping.exe`).
    pub process_name: String,
    /// Optional friendly display title if safely resolved without paths.
    pub display_name: Option<String>,
}

/// First record of every `.whylag.jsonl.zst` archive.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TraceHeader {
    /// Format schema version; must equal [`crate::SCHEMA_VERSION`].
    pub schema_version: u32,
    /// Version string of the `WhyLag` collector that generated this archive.
    pub collector_version: String,
    /// Optional version string of the active `PresentMon` service/SDK.
    pub presentmon_version: Option<String>,
    /// `QueryPerformanceFrequency` in ticks per second (guaranteed non-zero).
    pub qpc_frequency_hz: NonZeroU64,
    /// Static host hardware profile.
    pub hardware: HardwareProfile,
    /// Target rendering process captured in this session.
    pub target: TargetProcessInfo,
}

/// Per-frame timing sample produced by `PresentMon` (Layer 1).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct FrameSample {
    /// Monotonic `QPC` timestamp when the frame event occurred.
    pub qpc_tick: QpcTick,
    /// Process ID that submitted the frame.
    pub process_id: u32,
    /// Time in milliseconds between consecutive `Present()` calls (`msBetweenPresents`).
    pub ms_between_presents: f64,
    /// Actual display interval in milliseconds (`msBetweenDisplayChange`), frame-gen aware.
    pub ms_between_display_change: Option<f64>,
    /// Active GPU execution duration for this frame (`msGPUBusy`) in milliseconds.
    pub ms_gpu_busy: Option<f64>,
    /// Active CPU frame preparation duration (`msCPUBusy`) in milliseconds.
    pub ms_cpu_busy: Option<f64>,
    /// CPU wait/sync duration (`msCPUWait`) in milliseconds.
    pub ms_cpu_wait: Option<f64>,
    /// Whether `PresentMon` marked this frame as dropped before display.
    pub dropped: bool,
    /// Presentation path for this frame.
    pub present_mode: PresentMode,
    /// Native rendered vs interpolated frame classification.
    pub frame_type: FrameType,
}

/// GPU telemetry snapshot (Layer 2 `PresentMon` + Layer 3 `WDDM` process memory).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct GpuTelemetry {
    /// PCI bus identifier of the GPU executing the target workload.
    pub pci_bus_id: Option<String>,
    /// Core GPU temperature in degrees Celsius.
    pub temperature_c: MetricValue<f64>,
    /// Whether GPU clocks are limited by thermal constraints (`GPUTemperatureLimited`).
    pub temperature_limited: MetricValue<bool>,
    /// Reported GPU core clock frequency in MHz (`GPUFrequency`).
    pub frequency_mhz: MetricValue<f64>,
    /// Effective GPU core clock frequency in MHz (`GPUEffectiveFrequency`).
    pub effective_frequency_mhz: MetricValue<f64>,
    /// Nominal or base GPU clock reference in MHz, when available.
    pub nominal_frequency_mhz: MetricValue<f64>,
    /// GPU board/core power draw in Watts (`GPUPower`).
    pub power_w: MetricValue<f64>,
    /// GPU sustained power limit in Watts (`GPUSustainedPowerLimit`).
    pub sustained_power_limit_w: MetricValue<f64>,
    /// Whether GPU clocks are limited by power target (`GPUPowerLimited`).
    pub power_limited: MetricValue<bool>,
    /// Total adapter physical `VRAM` capacity in MiB (`GPUMemorySize`).
    pub vram_size_mb: MetricValue<f64>,
    /// Adapter-wide `VRAM` used in MiB (`GPUMemorySizeUsed`).
    pub vram_used_mb: MetricValue<f64>,
    /// Adapter-wide `VRAM` utilization percentage (`0.0..=100.0`).
    pub vram_utilization_pct: MetricValue<f64>,
    /// Target process `WDDM` dedicated `VRAM` usage in MiB (PDH / `D3DKMTQueryStatistics`).
    pub wddm_dedicated_mb: MetricValue<f64>,
    /// Target process `WDDM` shared/non-local `VRAM` usage in MiB (key `D3` spill signal).
    pub wddm_shared_mb: MetricValue<f64>,
}

/// CPU telemetry snapshot (Layer 2/3 + optional Layer 4 temperature).
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct CpuTelemetry {
    /// Total CPU utilization percentage (`0.0..=100.0`).
    pub total_utilization_pct: MetricValue<f64>,
    /// Highest single logical core utilization percentage (`0.0..=100.0`).
    pub max_core_utilization_pct: MetricValue<f64>,
    /// Effective CPU frequency in MHz (PDH `Processor Frequency * % Processor Performance / 100`).
    pub effective_frequency_mhz: MetricValue<f64>,
    /// Optional CPU package/max core temperature in degrees Celsius (P1 `PawnIO`).
    pub temperature_c: MetricValue<f64>,
    /// Optional CPU thermal junction maximum (`TJMax`) in degrees Celsius.
    pub tjmax_c: MetricValue<f64>,
}

/// System physical memory and paging telemetry snapshot.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct MemoryTelemetry {
    /// Used physical `RAM` in MiB.
    pub ram_used_mb: MetricValue<f64>,
    /// Total physical `RAM` in MiB.
    pub ram_total_mb: MetricValue<f64>,
    /// Hard page reads per second (`\Memory\Page Reads/sec`).
    pub page_reads_per_sec: MetricValue<f64>,
}

/// Non-game background process CPU/disk burst captured via `NtQuerySystemInformation`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct BackgroundProcessSpike {
    /// Process ID of the background process.
    pub pid: u32,
    /// Sanitized executable basename (no personal directories).
    pub process_name: String,
    /// Instantaneous CPU utilization percentage attributed to this process.
    pub cpu_pct: f64,
    /// Instantaneous disk read throughput in bytes per second, if available.
    pub disk_read_bytes_per_sec: MetricValue<u64>,
}

/// Millisecond-accurate kernel `ETW` event aligned to `QPC` ticks for Dimension B attribution.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "event_type", rename_all = "snake_case")]
pub enum KernelStutterEvent {
    /// Physical disk read/write event from kernel `DiskIO` `ETW`.
    DiskIo {
        /// I/O completion latency in milliseconds.
        latency_ms: f64,
        /// Number of bytes transferred.
        bytes: u64,
        /// Whether this I/O belonged to the target game process.
        is_target_process: bool,
        /// Sanitized executable basename of the process that triggered the I/O.
        process_name: String,
    },
    /// Hard page fault event from kernel `HardFault` `ETW`.
    HardFault {
        /// Number of hard faults aggregated in this burst.
        count: u32,
        /// Whether this fault belonged to the target game process.
        is_target_process: bool,
        /// Sanitized executable basename of the faulting process.
        process_name: String,
    },
}

/// Combined system and hardware telemetry sample aligned to a `QPC` tick.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TelemetrySample {
    /// Monotonic `QPC` timestamp when this sample was captured.
    pub qpc_tick: QpcTick,
    /// GPU hardware and `WDDM` memory metrics, if sampled on this tick.
    pub gpu: Option<GpuTelemetry>,
    /// CPU load, frequency, and optional thermal metrics.
    pub cpu: Option<CpuTelemetry>,
    /// Physical memory and hard paging metrics.
    pub memory: Option<MemoryTelemetry>,
    /// Top background processes exhibiting CPU or I/O bursts on this tick.
    #[serde(default)]
    pub background_spikes: Vec<BackgroundProcessSpike>,
    /// Kernel `ETW` disk and hard-fault events aligned near this tick.
    #[serde(default)]
    pub kernel_events: Vec<KernelStutterEvent>,
}

/// Session lifecycle or state-change marker used by dirty-segment filtering.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "event", rename_all = "snake_case")]
pub enum MarkerEvent {
    /// User initiated recording.
    RecordingStarted,
    /// User stopped recording.
    RecordingStopped,
    /// Target game window lost foreground focus (e.g., Alt+Tab).
    FocusLost,
    /// Target game window regained foreground focus.
    FocusGained,
    /// Target game swapchain or window resolution changed.
    ResolutionChanged {
        /// New width in pixels.
        width: u32,
        /// New height in pixels.
        height: u32,
    },
    /// Target game present mode transitioned.
    PresentModeChanged {
        /// New present mode.
        mode: PresentMode,
    },
}

/// Timestamped session marker record.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionMarker {
    /// Monotonic `QPC` timestamp when the state change occurred.
    pub qpc_tick: QpcTick,
    /// Session event payload.
    pub event: MarkerEvent,
}

/// Tagged top-level JSONL record stored inside `.whylag.jsonl.zst` archives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum TraceRecord {
    /// Archive header (must be the first and only header record).
    Header(TraceHeader),
    /// Per-frame timing sample.
    Frame(FrameSample),
    /// Periodic or event-driven hardware/system telemetry sample.
    Telemetry(TelemetrySample),
    /// Session lifecycle or focus/resolution marker.
    SessionMarker(SessionMarker),
}

/// In-memory materialized representation of a complete `.whylag.jsonl.zst` archive.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TraceArchive {
    /// Archive metadata header.
    pub header: TraceHeader,
    /// Per-frame timing samples.
    pub frames: Vec<FrameSample>,
    /// System and hardware telemetry samples.
    pub telemetry: Vec<TelemetrySample>,
    /// Session focus, resolution, and lifecycle markers.
    pub markers: Vec<SessionMarker>,
}
