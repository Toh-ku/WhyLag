//! Windows-specific telemetry collector for `WhyLag`.
//!
//! Integrates Intel `PresentMon` SDK v2 alongside native Windows supplemental collectors
//! (`PDH`, `NtQuerySystemInformation`, and lightweight kernel `ETW`).

pub mod audio;
pub mod elevation;
pub mod error;
pub mod etw;
pub mod hardware;
pub mod hotkey;
pub mod pdh;
pub mod presentmon;
pub mod presentmon_ffi;
pub mod process;
pub mod qpc;
pub mod recorder;
pub mod supplemental;

pub use audio::{AudioCue, play_audio_cue};
pub use elevation::{is_current_process_elevated, relaunch_current_exe_elevated};
pub use error::CollectorError;
pub use etw::{EtwEventAggregator, EtwFilterConfig, KernelEtwCollector, TimestampedKernelEvent};
pub use hardware::probe_hardware;
pub use hotkey::{GlobalHotkeyListener, HotkeySpec};
pub use pdh::{PdhCollector, PdhSample, effective_cpu_freq_mhz, parse_gpu_process_instance};
pub use presentmon::{
    FrameStream, GpuTelemetryPoller, IntrospectionDevice, IntrospectionInfo, PresentMonSession,
    PrivatePresentMonService, PrivateServiceConfig,
};
pub use presentmon_ffi::{PmVersion, PresentMonApi};
pub use process::{ProcessSnapshotCollector, compute_cpu_delta_pct};
pub use qpc::QpcClock;
pub use recorder::{
    CaptureGuard, CaptureGuardState, KernelEtwStatus, PresentMonConnectionMode, RecordConfig,
    RecordProgress, RecordSummary, SessionRecorder, foreground_process_info,
    kernel_event_to_telemetry_sample, merge_gpu_telemetry,
};
pub use supplemental::SupplementalCollector;
