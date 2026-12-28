//! Unified session recording orchestrator merging Intel `PresentMon` SDK v2 (`L1` frame stream
//! and `L2` GPU hardware telemetry) with native Windows supplemental collectors (`L3` `PDH` `WDDM`
//! `VRAM`, `CPU` effective frequency & max core, `RAM`, background processes) and foreground focus
//! tracking into a streaming, sanitized `.whylag.jsonl.zst` archive.

use std::num::NonZeroU64;
use std::path::PathBuf;
#[cfg(not(windows))]
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use whylag_schema::{GpuTelemetry, QpcTick, TargetProcessInfo, TelemetrySample};

#[cfg(not(windows))]
use crate::error::CollectorError;
use crate::etw::TimestampedKernelEvent;

/// Default timeout for the 3-second frame capture guard (`3s Capture Guard`).
pub const DEFAULT_CAPTURE_GUARD_TIMEOUT: Duration = Duration::from_secs(3);
/// Default Layer 3 supplemental telemetry polling interval (`5 Hz`).
pub const DEFAULT_TELEMETRY_INTERVAL: Duration = Duration::from_millis(200);
/// Default Layer 2 `PresentMon` GPU telemetry polling interval (`2 Hz`).
pub const DEFAULT_GPU_POLL_INTERVAL: Duration = Duration::from_millis(500);

/// Selects how [`SessionRecorder`] connects to Intel `PresentMonService`.
#[derive(Debug, Clone)]
pub enum PresentMonConnectionMode {
    /// Launch a private isolated `PresentMonService.exe` from `sdk_dir` and terminate it on exit.
    PrivateService {
        /// Directory containing `PresentMonAPI2.dll` (or loader) and `PresentMonService.exe`.
        sdk_dir: PathBuf,
    },
    /// Connect to an already-running system-wide `PresentMonService` using the `DLL` from `sdk_dir`.
    SystemService {
        /// Directory containing `PresentMonAPI2.dll` or `PresentMonAPI2Loader.dll`.
        sdk_dir: PathBuf,
    },
}

/// Status of the optional lightweight Windows kernel `ETW` (`DiskIO` / `HardFault`) collector.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KernelEtwStatus {
    /// Kernel `ETW` system logger session is running and capturing `DiskIO` / `HardFault` events.
    Active,
    /// Kernel `ETW` could not start (e.g. non-Administrator terminal); recording continues cleanly.
    Degraded {
        /// Human-readable reason for graceful degradation.
        reason: String,
    },
    /// Kernel `ETW` was explicitly disabled via [`RecordConfig`].
    Disabled,
}

/// Configuration for one [`SessionRecorder`] capture run.
#[derive(Debug, Clone)]
pub struct RecordConfig {
    /// Target game process ID to track.
    pub target_pid: u32,
    /// Total recording duration.
    pub duration: Duration,
    /// Destination path for the `.whylag.jsonl.zst` archive.
    pub output_path: PathBuf,
    /// `PresentMon` connection strategy (private vs system service).
    pub connection: PresentMonConnectionMode,
    /// Window before firing the no-frame capture guard alert (default 3s).
    pub capture_guard_timeout: Duration,
    /// Layer 3 supplemental telemetry polling cadence (default 200ms / 5 Hz).
    pub telemetry_interval: Duration,
    /// Layer 2 GPU hardware telemetry polling cadence (default 500ms / 2 Hz).
    pub gpu_poll_interval: Duration,
    /// Maximum number of non-game background CPU spikes stored per telemetry tick.
    pub top_background_processes: usize,
    /// Whether to attempt starting lightweight kernel `ETW` (`DiskIO` / `HardFault`) capture.
    pub enable_kernel_etw: bool,
    /// Optional sanitized display title stored in `TraceHeader::target`.
    pub display_name: Option<String>,
}

impl RecordConfig {
    /// Creates a [`RecordConfig`] with recommended defaults (`5 Hz` L3, `2 Hz` L2, `3s` guard).
    #[must_use]
    pub fn new(
        target_pid: u32,
        duration: Duration,
        output_path: impl Into<PathBuf>,
        connection: PresentMonConnectionMode,
    ) -> Self {
        Self {
            target_pid,
            duration,
            output_path: output_path.into(),
            connection,
            capture_guard_timeout: DEFAULT_CAPTURE_GUARD_TIMEOUT,
            telemetry_interval: DEFAULT_TELEMETRY_INTERVAL,
            gpu_poll_interval: DEFAULT_GPU_POLL_INTERVAL,
            top_background_processes: 3,
            enable_kernel_etw: true,
            display_name: None,
        }
    }
}

/// Progress notification emitted by [`SessionRecorder::record`] during capture.
#[derive(Debug, Clone)]
pub enum RecordProgress {
    /// Connected to `PresentMon` and started writing the archive header.
    Started {
        /// Resolved sanitized target process info.
        target: TargetProcessInfo,
        /// Active `PresentMon` API version string.
        presentmon_version: Option<String>,
        /// Number of `PresentMon` GPU adapters discovered.
        gpu_adapter_count: usize,
        /// Whether lightweight kernel `ETW` (`DiskIO` / `HardFault`) started or degraded.
        kernel_etw_status: KernelEtwStatus,
    },
    /// First `Present` frame arrived from the target process within the capture guard window.
    FirstFrameCaptured {
        /// Milliseconds elapsed from recording start until the first frame arrived.
        latency_ms: f64,
    },
    /// No `Present` frames arrived before `capture_guard_timeout` elapsed (3s capture guard).
    CaptureGuardAlert {
        /// Elapsed seconds without receiving any frame from `target_pid`.
        elapsed_secs: f64,
    },
}

/// Summary returned when [`SessionRecorder::record`] finishes writing the archive.
#[derive(Debug, Clone)]
pub struct RecordSummary {
    /// Output `.whylag.jsonl.zst` archive path.
    pub output_path: PathBuf,
    /// Sanitized target process identity written to the archive header.
    pub target: TargetProcessInfo,
    /// `PresentMon` API version string, if queried.
    pub presentmon_version: Option<String>,
    /// Active GPU adapter name observed during capture, if known.
    pub active_gpu_name: Option<String>,
    /// Active GPU adapter normalized `LUID`, if known.
    pub active_gpu_luid: Option<String>,
    /// Number of `PresentMon` GPU telemetry metrics actively polled.
    pub presentmon_gpu_metrics_count: usize,
    /// Lightweight kernel `ETW` (`DiskIO` / `HardFault`) status during this session.
    pub kernel_etw_status: KernelEtwStatus,
    /// Total [`whylag_schema::FrameSample`] records written.
    pub frame_count: u64,
    /// Total periodic [`whylag_schema::TelemetrySample`] records written.
    pub telemetry_count: u64,
    /// Total millisecond-aligned kernel `ETW` stutter events written.
    pub kernel_event_count: u64,
    /// Total [`whylag_schema::SessionMarker`] records written.
    pub marker_count: u64,
    /// Total wall/QPC elapsed recording seconds.
    pub elapsed_secs: f64,
    /// `true` if the 3-second frame capture guard fired because no frames arrived in time.
    pub capture_guard_triggered: bool,
    /// Milliseconds until the first frame was captured, if at least one frame arrived.
    pub first_frame_latency_ms: Option<f64>,
}

/// State of the 3-second frame capture guard (`3s Capture Guard`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CaptureGuardState {
    /// Recording started; waiting for the first frame from the target PID.
    WaitingForFrames,
    /// At least one frame has arrived from the target PID.
    Active {
        /// Milliseconds between recording start and first frame arrival.
        first_frame_latency_ms: f64,
    },
    /// Timeout elapsed without receiving any frame from the target PID.
    NoFramesDetected,
}

/// Pure `QPC`-backed state machine implementing the 3-second frame capture guard.
#[derive(Debug, Clone, Copy)]
pub struct CaptureGuard {
    start_qpc: QpcTick,
    qpc_frequency_hz: NonZeroU64,
    timeout_ms: f64,
    state: CaptureGuardState,
    alert_emitted: bool,
}

impl CaptureGuard {
    /// Initializes a capture guard anchored at `start_qpc`.
    #[must_use]
    pub fn new(start_qpc: QpcTick, qpc_frequency_hz: NonZeroU64, timeout: Duration) -> Self {
        Self {
            start_qpc,
            qpc_frequency_hz,
            timeout_ms: timeout.as_secs_f64() * 1_000.0,
            state: CaptureGuardState::WaitingForFrames,
            alert_emitted: false,
        }
    }

    /// Returns the current [`CaptureGuardState`].
    #[must_use]
    pub const fn state(&self) -> CaptureGuardState {
        self.state
    }

    /// Returns `true` if the no-frame alert has ever fired during this session.
    #[must_use]
    pub const fn triggered_alert(&self) -> bool {
        self.alert_emitted
    }

    /// Returns first-frame arrival latency in milliseconds when captured.
    #[must_use]
    pub const fn first_frame_latency_ms(&self) -> Option<f64> {
        match self.state {
            CaptureGuardState::Active {
                first_frame_latency_ms,
            } => Some(first_frame_latency_ms),
            _ => None,
        }
    }

    /// Records frame arrival at `now_qpc`. Returns `Some(latency_ms)` on the first frame only.
    pub fn on_frames(&mut self, now_qpc: QpcTick, frame_count: usize) -> Option<f64> {
        if frame_count == 0 {
            return None;
        }
        if !matches!(self.state, CaptureGuardState::Active { .. }) {
            let latency_ms = now_qpc
                .elapsed_ms_since(self.start_qpc, self.qpc_frequency_hz)
                .unwrap_or(0.0);
            self.state = CaptureGuardState::Active {
                first_frame_latency_ms: latency_ms,
            };
            return Some(latency_ms);
        }
        None
    }

    /// Checks whether the guard timeout has elapsed with zero frames received.
    ///
    /// Returns `Some(elapsed_secs)` exactly once when the alert fires.
    pub fn check_timeout(&mut self, now_qpc: QpcTick) -> Option<f64> {
        if self.alert_emitted || matches!(self.state, CaptureGuardState::Active { .. }) {
            return None;
        }
        let elapsed_ms = now_qpc
            .elapsed_ms_since(self.start_qpc, self.qpc_frequency_hz)
            .unwrap_or(0.0);
        if elapsed_ms >= self.timeout_ms {
            self.state = CaptureGuardState::NoFramesDetected;
            self.alert_emitted = true;
            return Some(elapsed_ms / 1_000.0);
        }
        None
    }
}

/// Merges Layer 2 `PresentMon` GPU sensor telemetry with Layer 3 `PDH` per-process `WDDM` `VRAM`
/// counters, preserving adapter `LUID` accuracy and `MetricValue::Unavailable` degradation.
///
/// When both layers report different adapter `LUID`s, Layer 3 (`PDH` per-PID `WDDM` allocation)
/// takes precedence for adapter attribution so `D0` iGPU-fallback detection is never polluted by
/// metrics from an idle discrete GPU.
#[must_use]
pub fn merge_gpu_telemetry(
    pm_gpu: Option<GpuTelemetry>,
    l3_gpu: Option<GpuTelemetry>,
) -> Option<GpuTelemetry> {
    match (pm_gpu, l3_gpu) {
        (None, None) => None,
        (Some(pm), None) => Some(pm),
        (None, Some(l3)) => Some(l3),
        (Some(mut pm), Some(l3)) => {
            let same_adapter = match (pm.pci_bus_id.as_deref(), l3.pci_bus_id.as_deref()) {
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
                _ => true,
            };

            if same_adapter {
                if pm.pci_bus_id.is_none() {
                    pm.pci_bus_id = l3.pci_bus_id;
                }
                if l3.wddm_dedicated_mb.is_available() {
                    pm.wddm_dedicated_mb = l3.wddm_dedicated_mb;
                }
                if l3.wddm_shared_mb.is_available() {
                    pm.wddm_shared_mb = l3.wddm_shared_mb;
                }
                Some(pm)
            } else {
                // Target process is allocating WDDM VRAM on a different adapter than `pm`:
                // preserve the per-PID WDDM attribution rather than attaching wrong GPU sensors.
                Some(l3)
            }
        }
    }
}

/// Converts a millisecond-aligned [`TimestampedKernelEvent`] into a standalone
/// [`TelemetrySample`] so `whylag-engine` Dimension B can slice it within `[-150ms, +50ms]`
/// without waiting for the 200ms periodic polling grid.
#[must_use]
pub fn kernel_event_to_telemetry_sample(ev: TimestampedKernelEvent) -> TelemetrySample {
    TelemetrySample {
        qpc_tick: ev.qpc_tick,
        gpu: None,
        cpu: None,
        memory: None,
        background_spikes: Vec::new(),
        kernel_events: vec![ev.event],
    }
}

/// Resolves normalized `LUID` identifiers for a `PresentMon` graphics adapter by using its
/// introspection `LUID` when present, or matching against `DXGI` [`whylag_schema::HardwareProfile`]
/// adapter names (handling MUX dual-`LUID` laptops where `PresentMon` leaves `p_luid` null).
#[must_use]
pub(crate) fn resolve_adapter_luids(
    dev_luid: Option<&str>,
    dev_name: &str,
    hw: &whylag_schema::HardwareProfile,
) -> Vec<String> {
    if let Some(luid) = dev_luid {
        return vec![luid.to_owned()];
    }
    let trimmed = dev_name.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    hw.gpus
        .iter()
        .filter(|g| g.name.trim().eq_ignore_ascii_case(trimmed))
        .map(|g| g.pci_bus_id.clone())
        .collect()
}

#[cfg(windows)]
mod win_impl {
    use std::collections::HashMap;
    use std::fs::File;
    use std::io::Write;
    use std::path::PathBuf;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::thread;
    use std::time::{Duration, Instant};

    use whylag_schema::{
        GpuTelemetry, MarkerEvent, PresentMode, SCHEMA_VERSION, SessionMarker, TargetProcessInfo,
        TraceHeader, TraceRecord, TraceWriter, sanitize_process_name,
    };

    use super::{
        CaptureGuard, KernelEtwStatus, PresentMonConnectionMode, RecordConfig, RecordProgress,
        RecordSummary, kernel_event_to_telemetry_sample, merge_gpu_telemetry,
        resolve_adapter_luids,
    };
    use crate::error::CollectorError;
    use crate::etw::{EtwFilterConfig, KernelEtwCollector};
    use crate::hardware::probe_hardware;
    use crate::presentmon::{
        GpuTelemetryPoller, IntrospectionDevice, IntrospectionInfo, PresentMonSession,
        PrivateServiceConfig, resolve_sdk_dll_path, resolve_service_exe_path,
    };
    use crate::presentmon_ffi::PresentMonApi;
    use crate::process::find_process_name_by_pid;
    use crate::supplemental::SupplementalCollector;

    /// Unified Windows session recorder combining `PresentMon` SDK v2 (`L1`/`L2`) and native
    /// Windows supplemental collectors (`L3`).
    pub struct SessionRecorder;

    impl SessionRecorder {
        /// Runs a complete capture session for `config.duration`, streaming validated, sanitized
        /// records into `config.output_path` (`.whylag.jsonl.zst`).
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError`] if loading the `PresentMon` `DLL`, connecting to the service,
        /// probing host hardware, or writing the trace archive fails.
        pub fn record<F>(
            config: &RecordConfig,
            on_progress: F,
        ) -> Result<RecordSummary, CollectorError>
        where
            F: FnMut(RecordProgress),
        {
            let never_stop = AtomicBool::new(false);
            Self::record_until(config, &never_stop, on_progress)
        }

        /// Runs a capture session until either `config.duration` elapses or `stop_flag` becomes
        /// `true` (e.g. when the user presses the global `F9` stop hotkey), streaming validated,
        /// sanitized records into `config.output_path`.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError`] if loading the `PresentMon` `DLL`, connecting to the service,
        /// probing host hardware, or writing the trace archive fails.
        #[allow(clippy::too_many_lines)]
        pub fn record_until<F>(
            config: &RecordConfig,
            stop_flag: &AtomicBool,
            mut on_progress: F,
        ) -> Result<RecordSummary, CollectorError>
        where
            F: FnMut(RecordProgress),
        {
            let (session, pm_version_str) = open_presentmon_session(&config.connection)?;
            let _ = session.set_telemetry_polling_period(500);
            let _ = session.set_etw_flush_period(50);

            let introspection = session.introspect()?;
            let (raw_exe_path, process_name) = resolve_target_process_identity(config.target_pid);
            let hw = probe_hardware(raw_exe_path.as_deref())?;

            let mut supplemental = SupplementalCollector::new(hw.logical_cores)?;
            let clock = supplemental.clock();

            let target = TargetProcessInfo {
                pid: config.target_pid,
                process_name,
                display_name: config.display_name.clone(),
            };

            let header = TraceHeader {
                schema_version: SCHEMA_VERSION,
                collector_version: env!("CARGO_PKG_VERSION").to_owned(),
                presentmon_version: pm_version_str.clone(),
                qpc_frequency_hz: clock.frequency_hz(),
                hardware: hw.clone(),
                target: target.clone(),
            };

            let file = File::create(&config.output_path)?;
            let mut writer = TraceWriter::new(file)?;
            writer.write_record(&TraceRecord::Header(header))?;

            // Register L1 frame stream and L2 GPU pollers for all discovered graphics adapters.
            session.start_tracking_process(config.target_pid)?;
            let mut frame_stream = session.create_frame_stream(&introspection)?;
            let mut gpu_pollers = build_gpu_pollers(&session, &introspection, &hw);
            let default_gpu_luid = pick_default_gpu_luid(&hw, &introspection);

            // Start optional lightweight kernel ETW (DiskIO / HardFault), degrading gracefully
            // when running without Administrator privileges.
            let (mut kernel_etw, kernel_etw_status) = if config.enable_kernel_etw {
                match KernelEtwCollector::start(
                    config.target_pid,
                    clock.frequency_hz(),
                    EtwFilterConfig::default(),
                ) {
                    Ok(collector) => (Some(collector), KernelEtwStatus::Active),
                    Err(CollectorError::PermissionDenied { .. }) => (
                        None,
                        KernelEtwStatus::Degraded {
                            reason:
                                "requires Administrator privileges for kernel DiskIO/HardFault ETW"
                                    .to_owned(),
                        },
                    ),
                    Err(err) => (
                        None,
                        KernelEtwStatus::Degraded {
                            reason: err.to_string(),
                        },
                    ),
                }
            } else {
                (None, KernelEtwStatus::Disabled)
            };

            // Prime L3 process CPU delta baseline.
            let _ = supplemental.sample(Some(config.target_pid), config.top_background_processes);

            let start_qpc = clock.now()?;
            let mut marker_count = 0u64;
            writer.write_record(&TraceRecord::SessionMarker(SessionMarker {
                qpc_tick: start_qpc,
                event: MarkerEvent::RecordingStarted,
            }))?;
            marker_count += 1;

            on_progress(RecordProgress::Started {
                target: target.clone(),
                presentmon_version: pm_version_str.clone(),
                gpu_adapter_count: gpu_pollers.len(),
                kernel_etw_status: kernel_etw_status.clone(),
            });

            let mut guard = CaptureGuard::new(
                start_qpc,
                clock.frequency_hz(),
                config.capture_guard_timeout,
            );
            let mut frame_count = 0u64;
            let mut telemetry_count = 0u64;
            let mut kernel_event_count = 0u64;
            let mut cached_pm_gpu: HashMap<String, GpuTelemetry> = HashMap::new();
            let mut active_gpu_luid = default_gpu_luid.clone();
            let mut last_present_mode: Option<PresentMode> = None;
            let mut was_focused = is_pid_foreground(config.target_pid);

            let start_instant = Instant::now();
            let mut last_l3 = Instant::now()
                .checked_sub(config.telemetry_interval)
                .unwrap_or_else(Instant::now);
            let mut last_l2 = Instant::now()
                .checked_sub(config.gpu_poll_interval)
                .unwrap_or_else(Instant::now);

            while start_instant.elapsed() < config.duration && !stop_flag.load(Ordering::Relaxed) {
                let now_qpc = clock.now()?;

                // 1. Drain L1 frame stream (~20 Hz cadence to prevent ring overflow).
                let frames = frame_stream.consume(config.target_pid, now_qpc)?;
                if let Some(latency_ms) = guard.on_frames(now_qpc, frames.len()) {
                    on_progress(RecordProgress::FirstFrameCaptured { latency_ms });
                }
                for frame in frames {
                    if frame.present_mode != PresentMode::Unknown {
                        if let Some(prev) = last_present_mode
                            && prev != frame.present_mode
                        {
                            writer.write_record(&TraceRecord::SessionMarker(SessionMarker {
                                qpc_tick: frame.qpc_tick,
                                event: MarkerEvent::PresentModeChanged {
                                    mode: frame.present_mode,
                                },
                            }))?;
                            marker_count += 1;
                        }
                        last_present_mode = Some(frame.present_mode);
                    }
                    writer.write_record(&TraceRecord::Frame(frame))?;
                    frame_count += 1;
                }

                if let Some(elapsed_secs) = guard.check_timeout(now_qpc) {
                    on_progress(RecordProgress::CaptureGuardAlert { elapsed_secs });
                }

                // 1b. Drain millisecond-aligned kernel ETW DiskIO / HardFault events.
                if let Some(etw) = &kernel_etw {
                    for ev in etw.drain_events() {
                        let sample = kernel_event_to_telemetry_sample(ev);
                        writer.write_record(&TraceRecord::Telemetry(sample))?;
                        kernel_event_count += 1;
                    }
                }

                // 2. Poll L2 PresentMon GPU hardware telemetry (~2 Hz).
                if last_l2.elapsed() >= config.gpu_poll_interval {
                    last_l2 = Instant::now();
                    for entry in &mut gpu_pollers {
                        if let Ok(mut gpu) = entry.poller.poll(config.target_pid) {
                            if gpu.pci_bus_id.is_none() {
                                gpu.pci_bus_id.clone_from(&entry.primary_luid);
                            }
                            for key in &entry.lookup_keys {
                                cached_pm_gpu.insert(key.clone(), gpu.clone());
                            }
                        }
                    }
                }

                // 3. Poll L3 supplemental telemetry + foreground focus state (~5 Hz).
                if last_l3.elapsed() >= config.telemetry_interval {
                    last_l3 = Instant::now();
                    let now_focused = is_pid_foreground(config.target_pid);
                    if let (Some(prev), Some(curr)) = (was_focused, now_focused)
                        && prev != curr
                    {
                        let event = if curr {
                            MarkerEvent::FocusGained
                        } else {
                            MarkerEvent::FocusLost
                        };
                        writer.write_record(&TraceRecord::SessionMarker(SessionMarker {
                            qpc_tick: now_qpc,
                            event,
                        }))?;
                        marker_count += 1;
                    }
                    if now_focused.is_some() {
                        was_focused = now_focused;
                    }

                    let mut sample = supplemental
                        .sample(Some(config.target_pid), config.top_background_processes)?;
                    let l3_luid = sample.gpu.as_ref().and_then(|g| g.pci_bus_id.clone());
                    if let Some(luid) = &l3_luid {
                        active_gpu_luid = Some(luid.clone());
                    }

                    let pm_gpu = select_cached_pm_gpu(
                        &cached_pm_gpu,
                        l3_luid.as_deref().or(active_gpu_luid.as_deref()),
                    );
                    sample.gpu = merge_gpu_telemetry(pm_gpu, sample.gpu);
                    writer.write_record(&TraceRecord::Telemetry(sample))?;
                    telemetry_count += 1;
                }

                let remaining = config.duration.saturating_sub(start_instant.elapsed());
                if remaining.is_zero() || stop_flag.load(Ordering::Relaxed) {
                    break;
                }
                thread::sleep(remaining.min(Duration::from_millis(50)));
            }

            // Final drain + clean teardown markers.
            let _ = session.flush_frames(config.target_pid);
            let end_qpc = clock.now()?;
            if let Ok(trailing) = frame_stream.consume(config.target_pid, end_qpc) {
                let _ = guard.on_frames(end_qpc, trailing.len());
                for frame in trailing {
                    writer.write_record(&TraceRecord::Frame(frame))?;
                    frame_count += 1;
                }
            }

            if let Some(etw) = kernel_etw.take() {
                for ev in etw.stop_and_drain() {
                    let sample = kernel_event_to_telemetry_sample(ev);
                    writer.write_record(&TraceRecord::Telemetry(sample))?;
                    kernel_event_count += 1;
                }
            }

            writer.write_record(&TraceRecord::SessionMarker(SessionMarker {
                qpc_tick: end_qpc,
                event: MarkerEvent::RecordingStopped,
            }))?;
            marker_count += 1;

            let _ = session.stop_tracking_process(config.target_pid);
            let mut file = writer.finish()?;
            file.flush()?;

            let elapsed_secs = end_qpc
                .elapsed_ms_since(start_qpc, clock.frequency_hz())
                .map_or_else(|| start_instant.elapsed().as_secs_f64(), |ms| ms / 1_000.0);

            let active_gpu_name = active_gpu_luid.as_deref().and_then(|luid| {
                introspection
                    .find_gpu_by_luid(luid)
                    .map(|d| d.name.clone())
                    .or_else(|| {
                        hw.gpus
                            .iter()
                            .find(|g| g.pci_bus_id.eq_ignore_ascii_case(luid))
                            .map(|g| g.name.clone())
                    })
            });

            let presentmon_gpu_metrics_count = active_gpu_luid
                .as_deref()
                .and_then(|luid| {
                    let needle = luid.to_ascii_lowercase();
                    gpu_pollers
                        .iter()
                        .find(|e| e.lookup_keys.iter().any(|k| k == &needle))
                        .map(|e| e.poller.metric_count())
                })
                .or_else(|| gpu_pollers.iter().map(|e| e.poller.metric_count()).max())
                .unwrap_or(0);

            Ok(RecordSummary {
                output_path: config.output_path.clone(),
                target,
                presentmon_version: pm_version_str,
                active_gpu_name,
                active_gpu_luid,
                presentmon_gpu_metrics_count,
                kernel_etw_status,
                frame_count,
                telemetry_count,
                kernel_event_count,
                marker_count,
                elapsed_secs,
                capture_guard_triggered: guard.triggered_alert(),
                first_frame_latency_ms: guard.first_frame_latency_ms(),
            })
        }
    }

    fn open_presentmon_session(
        mode: &PresentMonConnectionMode,
    ) -> Result<(PresentMonSession, Option<String>), CollectorError> {
        match mode {
            PresentMonConnectionMode::PrivateService { sdk_dir } => {
                let dll_path =
                    resolve_sdk_dll_path(sdk_dir).ok_or_else(|| CollectorError::DllLoad {
                        path: sdk_dir.display().to_string(),
                        message: "PresentMonAPI2.dll / PresentMonAPI2Loader.dll not found in SDK directory".to_owned(),
                    })?;
                let service_exe = resolve_service_exe_path(sdk_dir).ok_or_else(|| {
                    CollectorError::ServiceLaunch {
                        message: format!(
                            "PresentMonService.exe not found in `{}`",
                            sdk_dir.display()
                        ),
                    }
                })?;

                let api = Arc::new(PresentMonApi::load(&dll_path)?);
                let version = api.api_version().ok().map(|v| v.display_string());
                let cfg = PrivateServiceConfig::isolated(service_exe, "rec");
                let session = PresentMonSession::launch_private(api, &cfg)?;
                Ok((session, version))
            }
            PresentMonConnectionMode::SystemService { sdk_dir } => {
                let dll_path =
                    resolve_sdk_dll_path(sdk_dir).ok_or_else(|| CollectorError::DllLoad {
                        path: sdk_dir.display().to_string(),
                        message: "PresentMonAPI2.dll / PresentMonAPI2Loader.dll not found in SDK directory".to_owned(),
                    })?;
                let api = Arc::new(PresentMonApi::load(&dll_path)?);
                let version = api.api_version().ok().map(|v| v.display_string());
                let session = PresentMonSession::connect_system(api)?;
                Ok((session, version))
            }
        }
    }

    struct BoundGpuPoller {
        poller: GpuTelemetryPoller,
        primary_luid: Option<String>,
        lookup_keys: Vec<String>,
    }

    fn build_gpu_pollers(
        session: &PresentMonSession,
        introspection: &IntrospectionInfo,
        hw: &whylag_schema::HardwareProfile,
    ) -> Vec<BoundGpuPoller> {
        let mut pollers = Vec::new();
        for dev in introspection.graphics_adapters() {
            if let Ok(poller) = session.create_gpu_poller(introspection, dev, 1000.0) {
                let luids = resolve_adapter_luids(dev.luid.as_deref(), &dev.name, hw);
                let primary_luid = luids.first().cloned();
                let mut lookup_keys: Vec<String> =
                    luids.into_iter().map(|l| l.to_ascii_lowercase()).collect();
                lookup_keys.push(gpu_device_key(dev));
                pollers.push(BoundGpuPoller {
                    poller,
                    primary_luid,
                    lookup_keys,
                });
            }
        }
        pollers
    }

    fn gpu_device_key(dev: &IntrospectionDevice) -> String {
        dev.luid
            .as_ref()
            .map_or_else(|| format!("device:{}", dev.id), |l| l.to_ascii_lowercase())
    }

    fn pick_default_gpu_luid(
        hw: &whylag_schema::HardwareProfile,
        introspection: &IntrospectionInfo,
    ) -> Option<String> {
        if let Some(dgpu) = hw.gpus.iter().find(|g| g.is_discrete)
            && introspection.find_gpu_by_luid(&dgpu.pci_bus_id).is_some()
        {
            return Some(dgpu.pci_bus_id.clone());
        }
        introspection
            .graphics_adapters()
            .find_map(|d| d.luid.clone())
            .or_else(|| hw.gpus.first().map(|g| g.pci_bus_id.clone()))
    }

    fn select_cached_pm_gpu(
        cache: &HashMap<String, GpuTelemetry>,
        preferred_luid: Option<&str>,
    ) -> Option<GpuTelemetry> {
        if let Some(luid) = preferred_luid
            && let Some(gpu) = cache.get(&luid.to_ascii_lowercase())
        {
            return Some(gpu.clone());
        }
        cache.values().next().cloned()
    }

    /// Resolves `(optional_raw_path_for_disk_probe_only, sanitized_basename)` for `pid`.
    ///
    /// The raw path is never written to the archive; it is only used in memory to classify the
    /// storage device type (`NVMe` / `SATA` / `HDD`) of the game's drive.
    #[allow(unsafe_code)]
    fn resolve_target_process_identity(pid: u32) -> (Option<PathBuf>, String) {
        use windows::Win32::Foundation::{CloseHandle, HANDLE};
        use windows::Win32::System::Threading::{
            OpenProcess, PROCESS_NAME_FORMAT, PROCESS_QUERY_LIMITED_INFORMATION,
            QueryFullProcessImageNameW,
        };
        use windows::core::PWSTR;

        struct OwnedProcess(HANDLE);
        impl Drop for OwnedProcess {
            fn drop(&mut self) {
                if !self.0.is_invalid() {
                    // SAFETY: Handle is uniquely owned and closed once on drop.
                    let _ = unsafe { CloseHandle(self.0) };
                }
            }
        }

        // SAFETY: Querying process image name with `PROCESS_QUERY_LIMITED_INFORMATION` is read-only.
        if let Ok(raw_handle) =
            unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) }
        {
            let owned = OwnedProcess(raw_handle);
            let mut buf = [0u16; 1024];
            #[allow(clippy::cast_possible_truncation)]
            let mut len = buf.len() as u32;
            // SAFETY: `buf` is valid writable UTF-16 memory of `len` elements.
            let ok = unsafe {
                QueryFullProcessImageNameW(
                    owned.0,
                    PROCESS_NAME_FORMAT(0),
                    PWSTR::from_raw(buf.as_mut_ptr()),
                    &raw mut len,
                )
            };
            if ok.is_ok() && len > 0 {
                let raw_str = String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]);
                let sanitized = sanitize_process_name(&raw_str);
                return (Some(PathBuf::from(raw_str)), sanitized);
            }
        }

        // Fallback to `NtQuerySystemInformation` which works even on anti-cheat protected processes.
        let fallback_name =
            find_process_name_by_pid(pid).unwrap_or_else(|| format!("pid_{pid}.exe"));
        (None, fallback_name)
    }

    /// Returns `(pid, sanitized_process_basename)` for the currently focused foreground window.
    ///
    /// Returns `None` if no foreground window exists or its process ID is `0`.
    #[must_use]
    #[allow(unsafe_code)]
    pub fn foreground_process_info() -> Option<(u32, String)> {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId,
        };

        // SAFETY: `GetForegroundWindow` takes no pointers and returns null when no window is active.
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return None;
        }
        let mut fg_pid = 0u32;
        // SAFETY: `hwnd` is non-null and `fg_pid` is a valid stack out-pointer.
        let _ = unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut fg_pid)) };
        if fg_pid == 0 {
            return None;
        }
        let (_, name) = resolve_target_process_identity(fg_pid);
        Some((fg_pid, name))
    }

    #[allow(unsafe_code)]
    fn is_pid_foreground(target_pid: u32) -> Option<bool> {
        use windows::Win32::UI::WindowsAndMessaging::{
            GetForegroundWindow, GetWindowThreadProcessId,
        };

        // SAFETY: `GetForegroundWindow` takes no pointers and returns null when no window is active.
        let hwnd = unsafe { GetForegroundWindow() };
        if hwnd.0.is_null() {
            return None;
        }
        let mut fg_pid = 0u32;
        // SAFETY: `hwnd` is non-null and `fg_pid` is a valid stack out-pointer.
        let _ = unsafe { GetWindowThreadProcessId(hwnd, Some(&raw mut fg_pid)) };
        (fg_pid != 0).then_some(fg_pid == target_pid)
    }
}

#[cfg(windows)]
pub use win_impl::{SessionRecorder, foreground_process_info};

/// Non-Windows stub returning `None` for the foreground window process.
#[cfg(not(windows))]
#[must_use]
pub const fn foreground_process_info() -> Option<(u32, String)> {
    None
}

/// Non-Windows stub for [`SessionRecorder`].
#[cfg(not(windows))]
pub struct SessionRecorder;

#[cfg(not(windows))]
impl SessionRecorder {
    /// Unsupported on non-Windows targets.
    ///
    /// # Errors
    ///
    /// Always returns [`CollectorError::UnsupportedPlatform`].
    pub fn record<F>(
        _config: &RecordConfig,
        _on_progress: F,
    ) -> Result<RecordSummary, CollectorError>
    where
        F: FnMut(RecordProgress),
    {
        Err(CollectorError::UnsupportedPlatform)
    }

    /// Unsupported on non-Windows targets.
    ///
    /// # Errors
    ///
    /// Always returns [`CollectorError::UnsupportedPlatform`].
    pub fn record_until<F>(
        _config: &RecordConfig,
        _stop_flag: &AtomicBool,
        _on_progress: F,
    ) -> Result<RecordSummary, CollectorError>
    where
        F: FnMut(RecordProgress),
    {
        Err(CollectorError::UnsupportedPlatform)
    }
}

#[cfg(test)]
mod tests {
    use whylag_schema::{MetricValue, TelemetrySample, validate_telemetry};

    use super::*;

    const QPC_HZ: u64 = 10_000_000;

    #[test]
    fn merges_presentmon_l2_and_pdh_l3_gpu_telemetry_by_matching_luid() {
        let pm = GpuTelemetry {
            pci_bus_id: Some("luid:0x00000000_0x00013C61".to_owned()),
            temperature_c: MetricValue::Available(74.0),
            effective_frequency_mhz: MetricValue::Available(2415.0),
            power_w: MetricValue::Available(112.5),
            vram_size_mb: MetricValue::Available(8192.0),
            ..GpuTelemetry::default()
        };
        let l3 = GpuTelemetry {
            pci_bus_id: Some("luid:0x00000000_0x00013c61".to_owned()),
            wddm_dedicated_mb: MetricValue::Available(6850.0),
            wddm_shared_mb: MetricValue::Available(420.0),
            ..GpuTelemetry::default()
        };

        let merged = merge_gpu_telemetry(Some(pm), Some(l3)).expect("merged");
        assert_eq!(
            merged.pci_bus_id.as_deref(),
            Some("luid:0x00000000_0x00013C61")
        );
        assert_eq!(merged.temperature_c, MetricValue::Available(74.0));
        assert_eq!(merged.wddm_dedicated_mb, MetricValue::Available(6850.0));
        assert_eq!(merged.wddm_shared_mb, MetricValue::Available(420.0));
        assert_eq!(merged.power_limited, MetricValue::Unavailable);

        let sample = TelemetrySample {
            qpc_tick: QpcTick::new(100),
            gpu: Some(merged),
            cpu: None,
            memory: None,
            background_spikes: Vec::new(),
            kernel_events: Vec::new(),
        };
        assert!(validate_telemetry(&sample).is_ok());
    }

    #[test]
    fn preserves_l3_adapter_attribution_when_luids_mismatch() {
        let pm_dgpu = GpuTelemetry {
            pci_bus_id: Some("luid:0x00000000_0x00013C61".to_owned()),
            temperature_c: MetricValue::Available(45.0),
            ..GpuTelemetry::default()
        };
        let l3_igpu = GpuTelemetry {
            pci_bus_id: Some("luid:0x00000000_0x000148AA".to_owned()),
            wddm_dedicated_mb: MetricValue::Available(512.0),
            wddm_shared_mb: MetricValue::Available(1400.0),
            ..GpuTelemetry::default()
        };

        let merged = merge_gpu_telemetry(Some(pm_dgpu), Some(l3_igpu)).expect("merged");
        assert_eq!(
            merged.pci_bus_id.as_deref(),
            Some("luid:0x00000000_0x000148AA")
        );
        // Must not attach idle dGPU temperature to the active iGPU record.
        assert_eq!(merged.temperature_c, MetricValue::Unavailable);
        assert_eq!(merged.wddm_shared_mb, MetricValue::Available(1400.0));
    }

    #[test]
    fn capture_guard_fires_alert_after_three_seconds_without_frames() {
        let freq = NonZeroU64::new(QPC_HZ).expect("non-zero");
        let start = QpcTick::new(1_000_000);
        let mut guard = CaptureGuard::new(start, freq, Duration::from_secs(3));

        assert_eq!(guard.state(), CaptureGuardState::WaitingForFrames);
        assert!(
            guard
                .check_timeout(QpcTick::new(start.raw() + 2 * QPC_HZ))
                .is_none()
        );
        assert!(!guard.triggered_alert());

        let elapsed = guard
            .check_timeout(QpcTick::new(start.raw() + 3 * QPC_HZ))
            .expect("guard fires at 3.0s");
        assert!((elapsed - 3.0).abs() < 1e-6);
        assert!(guard.triggered_alert());
        assert_eq!(guard.state(), CaptureGuardState::NoFramesDetected);

        // Alert only fires once.
        assert!(
            guard
                .check_timeout(QpcTick::new(start.raw() + 5 * QPC_HZ))
                .is_none()
        );
    }

    #[test]
    fn capture_guard_marks_active_when_first_frame_arrives_in_time() {
        let freq = NonZeroU64::new(QPC_HZ).expect("non-zero");
        let start = QpcTick::new(1_000_000);
        let mut guard = CaptureGuard::new(start, freq, Duration::from_secs(3));

        let latency = guard
            .on_frames(QpcTick::new(start.raw() + QPC_HZ / 2), 4)
            .expect("first frame latency");
        assert!((latency - 500.0).abs() < 1e-6);
        assert!(!guard.triggered_alert());
        assert!(
            guard
                .check_timeout(QpcTick::new(start.raw() + 10 * QPC_HZ))
                .is_none()
        );
        // Subsequent frames do not re-emit first-frame latency.
        assert!(
            guard
                .on_frames(QpcTick::new(start.raw() + QPC_HZ), 10)
                .is_none()
        );
    }

    #[test]
    fn resolves_adapter_luids_by_dxgi_name_when_presentmon_luid_is_absent() {
        use whylag_schema::{DiskType, GpuAdapterInfo, HardwareProfile};

        let hw = HardwareProfile {
            cpu_model: "Ryzen".to_owned(),
            physical_cores: 8,
            logical_cores: 16,
            total_ram_mb: 16_384,
            gpus: vec![
                GpuAdapterInfo {
                    name: "NVIDIA GeForce RTX 4060 Laptop GPU".to_owned(),
                    pci_bus_id: "luid:0x00000000_0x00013C2D".to_owned(),
                    vram_mb: 7956,
                    is_uma: false,
                    is_discrete: true,
                },
                GpuAdapterInfo {
                    name: "NVIDIA GeForce RTX 4060 Laptop GPU".to_owned(),
                    pci_bus_id: "luid:0x00000000_0x00022932".to_owned(),
                    vram_mb: 7956,
                    is_uma: false,
                    is_discrete: true,
                },
            ],
            display_refresh_hz: Some(165),
            display_width: Some(2560),
            display_height: Some(1600),
            game_disk_type: DiskType::NvmeSsd,
        };

        let matched = resolve_adapter_luids(None, "NVIDIA GeForce RTX 4060 Laptop GPU", &hw);
        assert_eq!(
            matched,
            vec![
                "luid:0x00000000_0x00013C2D".to_owned(),
                "luid:0x00000000_0x00022932".to_owned()
            ]
        );

        let direct = resolve_adapter_luids(
            Some("luid:0x00000000_0x0000ABCD"),
            "NVIDIA GeForce RTX 4060 Laptop GPU",
            &hw,
        );
        assert_eq!(direct, vec!["luid:0x00000000_0x0000ABCD".to_owned()]);
    }
}
