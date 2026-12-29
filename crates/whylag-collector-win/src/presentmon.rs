//! RAII safe abstractions over Intel `PresentMon` SDK v2:
//! private service lifecycle management, session connection, introspection parsing,
//! per-frame event streaming, and dynamic GPU telemetry polling.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use whylag_schema::{FrameSample, FrameType, GpuTelemetry, MetricValue, PresentMode, QpcTick};

use crate::hardware::format_adapter_luid;
use crate::presentmon_ffi::{
    PmDataType, PmDeviceType, PmDeviceVendor, PmFrameType, PmMetric, PmMetricType, PmPresentMode,
    PmQueryElement, PmStat, PmUnit,
};

/// Configuration for launching a private isolated `PresentMonService.exe` instance.
#[derive(Debug, Clone)]
pub struct PrivateServiceConfig {
    /// Path to `PresentMonService.exe`.
    pub service_exe: PathBuf,
    /// Full Windows named pipe path (e.g., `\\.\pipe\whylag-pm-ctrl-1234`).
    pub control_pipe: String,
    /// Isolated shared memory prefix (`--shm-name-prefix`).
    pub shm_name_prefix: String,
    /// Isolated ETW session name (`--etw-session-name`).
    pub etw_session_name: String,
    /// Maximum time to wait for the control pipe handshake after spawning.
    pub startup_timeout: Duration,
    /// Enable synthetic sine-wave mock telemetry devices (for testing only).
    pub enable_mock_telemetry: bool,
}

static PRIVATE_SERVICE_SEQ: AtomicU64 = AtomicU64::new(1);

impl PrivateServiceConfig {
    /// Builds an isolated per-session private service configuration targeting `service_exe`.
    ///
    /// Includes a process-wide monotonic sequence counter so repeated recordings inside a
    /// long-lived desktop process never collide on named pipes, shared memory, or ETW sessions.
    #[must_use]
    pub fn isolated(service_exe: impl Into<PathBuf>, tag: &str) -> Self {
        let pid = std::process::id();
        let seq = PRIVATE_SERVICE_SEQ.fetch_add(1, Ordering::Relaxed);
        let clean_tag: String = tag
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        let suffix = if clean_tag.is_empty() {
            format!("{pid}_{seq}")
        } else {
            format!("{pid}_{clean_tag}_{seq}")
        };

        Self {
            service_exe: service_exe.into(),
            control_pipe: format!(r"\\.\pipe\whylag_pm_ctrl_{suffix}"),
            shm_name_prefix: format!("whylag_pm_shm_{suffix}"),
            etw_session_name: format!("WhyLagPresentMonETW_{suffix}"),
            startup_timeout: Duration::from_secs(5),
            enable_mock_telemetry: false,
        }
    }
}

/// Resolves the `PresentMon` `DLL` (`PresentMonAPI2.dll` preferred, fallback `PresentMonAPI2Loader.dll`)
/// inside `sdk_dir`.
#[must_use]
pub fn resolve_sdk_dll_path(sdk_dir: &Path) -> Option<PathBuf> {
    let direct = sdk_dir.join("PresentMonAPI2.dll");
    if direct.is_file() {
        return Some(direct);
    }
    let loader = sdk_dir.join("PresentMonAPI2Loader.dll");
    if loader.is_file() {
        return Some(loader);
    }
    None
}

/// Resolves `PresentMonService.exe` inside `sdk_dir`.
#[must_use]
pub fn resolve_service_exe_path(sdk_dir: &Path) -> Option<PathBuf> {
    let exe = sdk_dir.join("PresentMonService.exe");
    exe.is_file().then_some(exe)
}

/// Converts a raw 8-byte Windows `LUID` (`LowPart: u32`, `HighPart: i32`) into the normalized
/// `luid:0xHIGH_0xLOW` identifier shared with `DXGI` and `PDH`.
#[must_use]
pub fn normalize_luid_bytes(bytes: &[u8]) -> Option<String> {
    if bytes.len() != 8 {
        return None;
    }
    let low = u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]);
    let high = i32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    Some(format_adapter_luid(high, low))
}

/// Maps a raw `PM_PRESENT_MODE` value into [`whylag_schema::PresentMode`].
#[must_use]
pub const fn map_present_mode(raw: PmPresentMode) -> PresentMode {
    match raw {
        PmPresentMode::HARDWARE_LEGACY_FLIP => PresentMode::HardwareLegacyFlip,
        PmPresentMode::HARDWARE_LEGACY_COPY_TO_FRONT_BUFFER => {
            PresentMode::HardwareLegacyCopyToFrontBuffer
        }
        PmPresentMode::HARDWARE_INDEPENDENT_FLIP => PresentMode::HardwareIndependentFlip,
        PmPresentMode::COMPOSED_FLIP => PresentMode::ComposedFlip,
        PmPresentMode::COMPOSED_COPY_WITH_GPU_GDI => PresentMode::ComposedCopyWithGpuGdi,
        PmPresentMode::COMPOSED_COPY_WITH_CPU_GDI => PresentMode::ComposedCopyWithCpuGdi,
        PmPresentMode::HARDWARE_COMPOSED_INDEPENDENT_FLIP => {
            PresentMode::HardwareComposedIndependentFlip
        }
        _ => PresentMode::Unknown,
    }
}

/// Maps a raw `PM_FRAME_TYPE` value into [`whylag_schema::FrameType`].
#[must_use]
pub const fn map_frame_type(raw: PmFrameType) -> FrameType {
    match raw {
        PmFrameType::APPLICATION => FrameType::Rendered,
        PmFrameType::INTEL_XEFG | PmFrameType::AMD_AFMF => FrameType::Interpolated,
        _ => FrameType::Unknown,
    }
}

/// Metadata for a hardware device reported by `pmGetIntrospectionRoot`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IntrospectionDevice {
    /// `PresentMon` device ID (`0` = independent/universal).
    pub id: u32,
    /// Device category (`GRAPHICS_ADAPTER`, `SYSTEM`, `INDEPENDENT`).
    pub device_type: PmDeviceType,
    /// Hardware vendor.
    pub vendor: PmDeviceVendor,
    /// Human-readable device name.
    pub name: String,
    /// Normalized `luid:0xHIGH_0xLOW` identifier when present.
    pub luid: Option<String>,
}

/// Metadata for a single metric reported by `pmGetIntrospectionRoot`.
#[derive(Debug, Clone)]
pub struct IntrospectionMetric {
    /// Metric ID.
    pub id: PmMetric,
    /// Metric category.
    pub metric_type: PmMetricType,
    /// Native reporting unit.
    pub unit: PmUnit,
    /// Data type when polled via dynamic/static query.
    pub polled_type: PmDataType,
    /// Data type when consumed from a frame query.
    pub frame_type: PmDataType,
    /// Supported statistics for dynamic queries.
    pub supported_stats: Vec<PmStat>,
    /// Set of device IDs on which this metric is reported as `AVAILABLE`.
    pub available_devices: HashSet<u32>,
}

/// Parsed snapshot of `PM_INTROSPECTION_ROOT` owned entirely in safe Rust memory.
#[derive(Debug, Clone, Default)]
pub struct IntrospectionInfo {
    /// Devices reported by the `PresentMon` service.
    pub devices: Vec<IntrospectionDevice>,
    /// Metrics keyed by [`PmMetric`].
    pub metrics: HashMap<PmMetric, IntrospectionMetric>,
}

impl IntrospectionInfo {
    /// Returns all graphics adapter devices discovered via introspection.
    pub fn graphics_adapters(&self) -> impl Iterator<Item = &IntrospectionDevice> {
        self.devices
            .iter()
            .filter(|d| d.device_type == PmDeviceType::GRAPHICS_ADAPTER)
    }

    /// Finds a graphics adapter matching a normalized `luid` (case-insensitive).
    #[must_use]
    pub fn find_gpu_by_luid(&self, luid: &str) -> Option<&IntrospectionDevice> {
        self.graphics_adapters().find(|d| {
            d.luid
                .as_deref()
                .is_some_and(|candidate| candidate.eq_ignore_ascii_case(luid))
        })
    }

    /// Returns `true` if `metric` is reported `AVAILABLE` on `device_id`.
    #[must_use]
    pub fn is_metric_available(&self, metric: PmMetric, device_id: u32) -> bool {
        self.metrics
            .get(&metric)
            .is_some_and(|m| m.available_devices.contains(&device_id))
    }

    /// Selects the preferred [`PmStat`] for a dynamic query on `metric`.
    #[must_use]
    pub fn preferred_dynamic_stat(&self, metric: PmMetric) -> PmStat {
        let Some(info) = self.metrics.get(&metric) else {
            return PmStat::AVG;
        };
        for preferred in [
            PmStat::NEWEST_POINT,
            PmStat::AVG,
            PmStat::MID_POINT,
            PmStat::MID_LERP,
            PmStat::MAX,
        ] {
            if info.supported_stats.contains(&preferred) {
                return preferred;
            }
        }
        info.supported_stats.first().copied().unwrap_or(PmStat::AVG)
    }
}

/// Converts a metric value from `unit` to MiB (used for `VRAM` metrics).
#[must_use]
pub fn convert_to_mib(value: f64, unit: PmUnit) -> f64 {
    match unit {
        PmUnit::BYTES => value / (1024.0 * 1024.0),
        PmUnit::KILOBYTES => value / 1024.0,
        PmUnit::GIGABYTES => value * 1024.0,
        _ => value,
    }
}

/// Converts a frequency metric value from `unit` to MHz.
#[must_use]
pub fn convert_to_mhz(value: f64, unit: PmUnit) -> f64 {
    match unit {
        PmUnit::HERTZ => value / 1_000_000.0,
        PmUnit::KILOHERTZ => value / 1_000.0,
        PmUnit::GIGAHERTZ => value * 1_000.0,
        _ => value,
    }
}

/// Converts a power metric value from `unit` to Watts.
#[must_use]
pub fn convert_to_watts(value: f64, unit: PmUnit) -> f64 {
    match unit {
        PmUnit::MILLIWATTS => value / 1_000.0,
        PmUnit::KILOWATTS => value * 1_000.0,
        _ => value,
    }
}

/// Converts a duration metric value from `unit` to milliseconds.
#[must_use]
pub fn convert_to_ms(value: f64, unit: PmUnit) -> f64 {
    match unit {
        PmUnit::MICROSECONDS => value / 1_000.0,
        PmUnit::SECONDS => value * 1_000.0,
        _ => value,
    }
}

/// Converts a utilization metric value from `unit` to percentage (`0.0..=100.0`).
#[must_use]
pub fn convert_to_percent(value: f64, unit: PmUnit) -> f64 {
    let pct = match unit {
        PmUnit::RATIO => value * 100.0,
        _ => value,
    };
    pct.clamp(0.0, 100.0)
}

/// Reads an `f64` value from a query blob element according to its `data_offset`, `data_size`,
/// and reported [`PmDataType`].
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub(crate) fn read_blob_f64(
    blob: &[u8],
    elem: &PmQueryElement,
    data_type: PmDataType,
) -> Option<f64> {
    let slice = blob_slice(blob, elem)?;
    let value = match (data_type, slice.len()) {
        (PmDataType::UINT64, 8) => u64::from_le_bytes(slice.try_into().ok()?) as f64,
        (PmDataType::UINT32, 4) => f64::from(u32::from_le_bytes(slice.try_into().ok()?)),
        (PmDataType::INT32 | PmDataType::ENUM, 4) => {
            f64::from(i32::from_le_bytes(slice.try_into().ok()?))
        }
        (PmDataType::BOOL, 1) => {
            if slice[0] != 0 {
                1.0
            } else {
                0.0
            }
        }
        (_, 8) => f64::from_le_bytes(slice.try_into().ok()?),
        (_, 4) => f64::from(f32::from_le_bytes(slice.try_into().ok()?)),
        _ => return None,
    };
    value.is_finite().then_some(value)
}

/// Reads a `u64` value from a query blob element.
#[must_use]
pub(crate) fn read_blob_u64(blob: &[u8], elem: &PmQueryElement) -> Option<u64> {
    let slice = blob_slice(blob, elem)?;
    match slice.len() {
        8 => Some(u64::from_le_bytes(slice.try_into().ok()?)),
        4 => Some(u64::from(u32::from_le_bytes(slice.try_into().ok()?))),
        _ => None,
    }
}

/// Reads a `u32` value from a query blob element.
#[must_use]
pub(crate) fn read_blob_u32(blob: &[u8], elem: &PmQueryElement) -> Option<u32> {
    let slice = blob_slice(blob, elem)?;
    match slice.len() {
        4 => Some(u32::from_le_bytes(slice.try_into().ok()?)),
        8 => u32::try_from(u64::from_le_bytes(slice.try_into().ok()?)).ok(),
        _ => None,
    }
}

/// Reads an `i32` enum discriminant from a query blob element.
#[must_use]
pub(crate) fn read_blob_i32(blob: &[u8], elem: &PmQueryElement) -> Option<i32> {
    let slice = blob_slice(blob, elem)?;
    match slice.len() {
        4 => Some(i32::from_le_bytes(slice.try_into().ok()?)),
        _ => None,
    }
}

/// Reads a boolean flag from a query blob element (supporting both `bool` byte and `f64` ratio).
#[must_use]
pub(crate) fn read_blob_bool(
    blob: &[u8],
    elem: &PmQueryElement,
    data_type: PmDataType,
) -> Option<bool> {
    let slice = blob_slice(blob, elem)?;
    match (data_type, slice.len()) {
        (PmDataType::UINT32 | PmDataType::INT32 | PmDataType::ENUM, 4) => {
            Some(u32::from_le_bytes(slice.try_into().ok()?) != 0)
        }
        (_, 1) => Some(slice[0] != 0),
        (_, 8) => {
            let v = f64::from_le_bytes(slice.try_into().ok()?);
            v.is_finite().then_some(v >= 0.5)
        }
        _ => None,
    }
}

fn blob_slice<'a>(blob: &'a [u8], elem: &PmQueryElement) -> Option<&'a [u8]> {
    let offset = usize::try_from(elem.data_offset).ok()?;
    let size = usize::try_from(elem.data_size).ok()?;
    let end = offset.checked_add(size)?;
    blob.get(offset..end)
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct RegisteredMetricField {
    pub element: PmQueryElement,
    pub unit: PmUnit,
    pub data_type: PmDataType,
}

/// Decodes a single [`FrameSample`] from a raw frame query blob.
#[must_use]
pub(crate) fn decode_frame_blob(
    blob: &[u8],
    fields: &[RegisteredMetricField],
    fallback_pid: u32,
    fallback_qpc: QpcTick,
) -> Option<FrameSample> {
    let mut process_id = fallback_pid;
    let mut present_qpc: Option<u64> = None;
    let mut cpu_start_qpc: Option<u64> = None;
    let mut ms_between_presents: Option<f64> = None;
    let mut ms_between_display_change: Option<f64> = None;
    let mut gpu_busy_ms: Option<f64> = None;
    let mut cpu_busy_ms: Option<f64> = None;
    let mut cpu_wait_ms: Option<f64> = None;
    let mut dropped = false;
    let mut present_mode = PresentMode::Unknown;
    let mut frame_type = FrameType::Unknown;

    for field in fields {
        match field.element.metric {
            PmMetric::PROCESS_ID => {
                if let Some(pid) = read_blob_u32(blob, &field.element)
                    && pid > 0
                {
                    process_id = pid;
                }
            }
            PmMetric::PRESENT_START_QPC => {
                present_qpc = read_blob_u64(blob, &field.element).filter(|&v| v > 0);
            }
            PmMetric::CPU_START_QPC => {
                cpu_start_qpc = read_blob_u64(blob, &field.element).filter(|&v| v > 0);
            }
            PmMetric::BETWEEN_PRESENTS => {
                ms_between_presents = read_blob_f64(blob, &field.element, field.data_type)
                    .map(|v| convert_to_ms(v, field.unit))
                    .filter(|v| v.is_finite() && *v >= 0.0);
            }
            PmMetric::BETWEEN_DISPLAY_CHANGE => {
                ms_between_display_change = read_blob_f64(blob, &field.element, field.data_type)
                    .map(|v| convert_to_ms(v, field.unit))
                    .filter(|v| v.is_finite() && *v > 0.0);
            }
            PmMetric::GPU_BUSY => {
                gpu_busy_ms = read_blob_f64(blob, &field.element, field.data_type)
                    .map(|v| convert_to_ms(v, field.unit))
                    .filter(|v| v.is_finite() && *v >= 0.0);
            }
            PmMetric::CPU_BUSY => {
                cpu_busy_ms = read_blob_f64(blob, &field.element, field.data_type)
                    .map(|v| convert_to_ms(v, field.unit))
                    .filter(|v| v.is_finite() && *v >= 0.0);
            }
            PmMetric::CPU_WAIT => {
                cpu_wait_ms = read_blob_f64(blob, &field.element, field.data_type)
                    .map(|v| convert_to_ms(v, field.unit))
                    .filter(|v| v.is_finite() && *v >= 0.0);
            }
            PmMetric::DROPPED_FRAMES => {
                if let Some(flag) = read_blob_bool(blob, &field.element, field.data_type) {
                    dropped = flag;
                }
            }
            PmMetric::PRESENT_MODE => {
                if let Some(raw) = read_blob_i32(blob, &field.element) {
                    present_mode = map_present_mode(PmPresentMode(raw));
                }
            }
            PmMetric::FRAME_TYPE => {
                if let Some(raw) = read_blob_i32(blob, &field.element) {
                    frame_type = map_frame_type(PmFrameType(raw));
                }
            }
            _ => {}
        }
    }

    let ms_presents = ms_between_presents?;
    let qpc_tick = present_qpc
        .or(cpu_start_qpc)
        .map_or(fallback_qpc, QpcTick::new);

    Some(FrameSample {
        qpc_tick,
        process_id,
        ms_between_presents: ms_presents,
        ms_between_display_change,
        ms_gpu_busy: gpu_busy_ms,
        ms_cpu_busy: cpu_busy_ms,
        ms_cpu_wait: cpu_wait_ms,
        dropped,
        present_mode,
        frame_type,
    })
}

/// Decodes a [`GpuTelemetry`] snapshot from a dynamic query blob.
#[must_use]
pub(crate) fn decode_gpu_telemetry_blob(
    blob: &[u8],
    fields: &[RegisteredMetricField],
    pci_bus_id: Option<String>,
) -> GpuTelemetry {
    let mut out = GpuTelemetry {
        pci_bus_id,
        ..GpuTelemetry::default()
    };

    for field in fields {
        match field.element.metric {
            PmMetric::GPU_TEMPERATURE => {
                if let Some(v) = read_blob_f64(blob, &field.element, field.data_type)
                    && (-40.0..=200.0).contains(&v)
                {
                    out.temperature_c = MetricValue::Available(v);
                }
            }
            PmMetric::GPU_TEMPERATURE_LIMITED => {
                if let Some(v) = read_blob_bool(blob, &field.element, field.data_type) {
                    out.temperature_limited = MetricValue::Available(v);
                }
            }
            PmMetric::GPU_FREQUENCY => {
                if let Some(v) = read_blob_f64(blob, &field.element, field.data_type) {
                    let mhz = convert_to_mhz(v, field.unit);
                    if mhz.is_finite() && mhz >= 0.0 {
                        out.frequency_mhz = MetricValue::Available(mhz);
                    }
                }
            }
            PmMetric::GPU_EFFECTIVE_FREQUENCY => {
                if let Some(v) = read_blob_f64(blob, &field.element, field.data_type) {
                    let mhz = convert_to_mhz(v, field.unit);
                    if mhz.is_finite() && mhz >= 0.0 {
                        out.effective_frequency_mhz = MetricValue::Available(mhz);
                    }
                }
            }
            PmMetric::GPU_POWER => {
                if let Some(v) = read_blob_f64(blob, &field.element, field.data_type) {
                    let w = convert_to_watts(v, field.unit);
                    if w.is_finite() && w >= 0.0 {
                        out.power_w = MetricValue::Available(w);
                    }
                }
            }
            PmMetric::GPU_SUSTAINED_POWER_LIMIT => {
                if let Some(v) = read_blob_f64(blob, &field.element, field.data_type) {
                    let w = convert_to_watts(v, field.unit);
                    if w.is_finite() && w >= 0.0 {
                        out.sustained_power_limit_w = MetricValue::Available(w);
                    }
                }
            }
            PmMetric::GPU_POWER_LIMITED => {
                if let Some(v) = read_blob_bool(blob, &field.element, field.data_type) {
                    out.power_limited = MetricValue::Available(v);
                }
            }
            PmMetric::GPU_MEM_SIZE => {
                if let Some(v) = read_blob_f64(blob, &field.element, field.data_type) {
                    let mib = convert_to_mib(v, field.unit);
                    if mib.is_finite() && mib >= 0.0 {
                        out.vram_size_mb = MetricValue::Available(mib);
                    }
                }
            }
            PmMetric::GPU_MEM_USED => {
                if let Some(v) = read_blob_f64(blob, &field.element, field.data_type) {
                    let mib = convert_to_mib(v, field.unit);
                    if mib.is_finite() && mib >= 0.0 {
                        out.vram_used_mb = MetricValue::Available(mib);
                    }
                }
            }
            PmMetric::GPU_MEM_UTILIZATION => {
                if let Some(v) = read_blob_f64(blob, &field.element, field.data_type) {
                    let pct = convert_to_percent(v, field.unit);
                    if pct.is_finite() {
                        out.vram_utilization_pct = MetricValue::Available(pct);
                    }
                }
            }
            _ => {}
        }
    }

    // If effective frequency was unavailable on this GPU vendor, reuse reported frequency.
    if !out.effective_frequency_mhz.is_available() && out.frequency_mhz.is_available() {
        out.effective_frequency_mhz = out.frequency_mhz;
    }

    out
}

#[cfg(windows)]
mod win_impl {
    use std::collections::{HashMap, HashSet};
    use std::ffi::CString;
    use std::io::{BufRead, BufReader};
    use std::os::windows::process::CommandExt;
    use std::process::{Child, Command, Stdio};
    use std::sync::{Arc, Mutex};
    use std::thread;
    use std::time::{Duration, Instant};

    use whylag_schema::{FrameSample, GpuTelemetry, QpcTick};

    use super::{
        IntrospectionDevice, IntrospectionInfo, IntrospectionMetric, PrivateServiceConfig,
        RegisteredMetricField, decode_frame_blob, decode_gpu_telemetry_blob, normalize_luid_bytes,
    };
    use crate::error::CollectorError;
    use crate::presentmon_ffi::{
        PmDataType, PmDynamicQueryHandle, PmFrameQueryHandle, PmIntrospectionDevice,
        PmIntrospectionDeviceMetricInfo, PmIntrospectionMetric, PmIntrospectionObjArray,
        PmIntrospectionRoot, PmIntrospectionStatInfo, PmMetric, PmMetricAvailability,
        PmQueryElement, PmSessionHandle, PmStat, PmStatus, PmUnit, PmVersion, PresentMonApi,
        read_introspection_string,
    };

    /// Win32 `CREATE_NO_WINDOW` flag so GUI hosts (`whylag-desktop`) spawning console-subsystem
    /// `PresentMonService.exe` never pop up a black terminal window or steal fullscreen game focus.
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    const FRAME_QUERY_METRICS: [PmMetric; 11] = [
        PmMetric::PROCESS_ID,
        PmMetric::PRESENT_START_QPC,
        PmMetric::CPU_START_QPC,
        PmMetric::BETWEEN_PRESENTS,
        PmMetric::BETWEEN_DISPLAY_CHANGE,
        PmMetric::GPU_BUSY,
        PmMetric::CPU_BUSY,
        PmMetric::CPU_WAIT,
        PmMetric::DROPPED_FRAMES,
        PmMetric::PRESENT_MODE,
        PmMetric::FRAME_TYPE,
    ];

    const GPU_TELEMETRY_METRICS: [PmMetric; 10] = [
        PmMetric::GPU_TEMPERATURE,
        PmMetric::GPU_TEMPERATURE_LIMITED,
        PmMetric::GPU_FREQUENCY,
        PmMetric::GPU_EFFECTIVE_FREQUENCY,
        PmMetric::GPU_POWER,
        PmMetric::GPU_SUSTAINED_POWER_LIMIT,
        PmMetric::GPU_POWER_LIMITED,
        PmMetric::GPU_MEM_SIZE,
        PmMetric::GPU_MEM_USED,
        PmMetric::GPU_MEM_UTILIZATION,
    ];

    /// RAII handle owning a private isolated `PresentMonService.exe` child process.
    ///
    /// Automatically terminates and reaps the child process on [`Drop`].
    #[derive(Debug)]
    pub struct PrivatePresentMonService {
        child: Child,
        control_pipe: String,
        stderr_log: Arc<Mutex<String>>,
    }

    impl PrivatePresentMonService {
        /// Spawns a private `PresentMonService.exe` configured with isolated pipe, shared memory,
        /// and ETW session names.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::ServiceLaunch`] if the executable is missing or cannot spawn.
        pub fn spawn(config: &PrivateServiceConfig) -> Result<Self, CollectorError> {
            if !config.service_exe.is_file() {
                return Err(CollectorError::ServiceLaunch {
                    message: format!(
                        "PresentMonService.exe not found at `{}`",
                        config.service_exe.display()
                    ),
                });
            }

            let mut cmd = Command::new(&config.service_exe);
            cmd.arg("--control-pipe")
                .arg(&config.control_pipe)
                .arg("--shm-name-prefix")
                .arg(&config.shm_name_prefix)
                .arg("--etw-session-name")
                .arg(&config.etw_session_name)
                .arg("--disable-ipc-log")
                .arg("--log-level")
                .arg("error")
                .arg("--enable-stdio-log")
                .arg("--disable-colorized-stdio-log")
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::piped())
                .creation_flags(CREATE_NO_WINDOW);

            if config.enable_mock_telemetry {
                cmd.arg("--enable-mock-telemetry");
            }

            let mut child = cmd.spawn().map_err(|e| CollectorError::ServiceLaunch {
                message: format!("failed to spawn `{}`: {e}", config.service_exe.display()),
            })?;

            let stderr_log = Arc::new(Mutex::new(String::new()));
            if let Some(stderr) = child.stderr.take() {
                let log_sink = Arc::clone(&stderr_log);
                let _ = thread::Builder::new()
                    .name("whylag-pm-stderr".to_owned())
                    .spawn(move || {
                        let mut reader = BufReader::new(stderr);
                        let mut line = Vec::new();
                        loop {
                            line.clear();
                            match reader.read_until(b'\n', &mut line) {
                                Ok(0) | Err(_) => break,
                                Ok(_) => {
                                    let text = String::from_utf8_lossy(&line);
                                    if let Ok(mut buf) = log_sink.lock()
                                        && buf.len() < 16 * 1024
                                    {
                                        buf.push_str(&text);
                                    }
                                }
                            }
                        }
                    });
            }

            Ok(Self {
                child,
                control_pipe: config.control_pipe.clone(),
                stderr_log,
            })
        }

        /// Returns the named pipe path exposed by this private service.
        #[must_use]
        pub fn control_pipe(&self) -> &str {
            &self.control_pipe
        }

        /// Returns the captured stderr diagnostics emitted by the service so far.
        #[must_use]
        pub fn captured_stderr(&self) -> String {
            self.stderr_log
                .lock()
                .map_or_default(|g| g.trim().to_owned())
        }

        /// Checks whether the service process has exited prematurely and returns any stderr output.
        fn check_early_exit(&mut self) -> Option<(Option<i32>, String)> {
            let status = self.child.try_wait().ok()??;
            // Give stderr drain thread a brief moment to collect final lines.
            thread::sleep(Duration::from_millis(20));
            Some((status.code(), self.captured_stderr()))
        }
    }

    impl Drop for PrivatePresentMonService {
        fn drop(&mut self) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }

    struct SessionInner {
        handle: PmSessionHandle,
        // Drop order matters: `close_session` runs in `Drop::drop` while `_service` and `api`
        // are still alive; then `_service` terminates the private service; finally `api` unloads DLL.
        _service: Option<PrivatePresentMonService>,
        api: Arc<PresentMonApi>,
    }

    // SAFETY: `PresentMon` C API session handles are thread-safe per SDK design; access is
    // coordinated through `&self` wrappers with RAII lifetime tracking.
    #[allow(unsafe_code)]
    unsafe impl Send for SessionInner {}
    #[allow(unsafe_code)]
    unsafe impl Sync for SessionInner {}

    impl Drop for SessionInner {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            if !self.handle.is_null() {
                // SAFETY: `self.handle` was returned by `pmOpenSession*` and is closed once here
                // before `_service` or `api` are dropped.
                let _ = unsafe { (self.api.close_session)(self.handle) };
                self.handle = std::ptr::null_mut();
            }
        }
    }

    /// RAII connection to a running Intel `PresentMon` service (system or private).
    pub struct PresentMonSession {
        inner: Arc<SessionInner>,
    }

    impl PresentMonSession {
        /// Connects to the default system-wide `PresentMonService` (`pmOpenSession`).
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PresentMon`] if no system service is reachable or handshake fails.
        #[allow(unsafe_code)]
        pub fn connect_system(api: Arc<PresentMonApi>) -> Result<Self, CollectorError> {
            let mut handle: PmSessionHandle = std::ptr::null_mut();
            // SAFETY: `handle` is a valid aligned out-pointer.
            let status = unsafe { (api.open_session)(&raw mut handle) };
            status.check("pmOpenSession")?;
            if handle.is_null() {
                return Err(CollectorError::PresentMon {
                    api: "pmOpenSession",
                    status: PmStatus::BAD_HANDLE.0,
                    status_name: PmStatus::BAD_HANDLE.name(),
                });
            }
            Ok(Self {
                inner: Arc::new(SessionInner {
                    handle,
                    _service: None,
                    api,
                }),
            })
        }

        /// Spawns a private [`PrivatePresentMonService`] and connects to it over its isolated
        /// control pipe via `pmOpenSessionWithPipe`.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PermissionDenied`] when `PresentMonService.exe` fails to open
        /// an ETW session due to missing privileges, or [`CollectorError::ServiceLaunch`] /
        /// [`CollectorError::PresentMon`] on other startup failures.
        #[allow(unsafe_code)]
        pub fn launch_private(
            api: Arc<PresentMonApi>,
            config: &PrivateServiceConfig,
        ) -> Result<Self, CollectorError> {
            let mut service = PrivatePresentMonService::spawn(config)?;
            let pipe_cstr = CString::new(service.control_pipe()).map_err(|_| {
                CollectorError::ServiceLaunch {
                    message: "control pipe name contains interior NUL byte".to_owned(),
                }
            })?;

            let deadline = Instant::now() + config.startup_timeout;

            loop {
                if let Some((exit_code, stderr)) = service.check_early_exit() {
                    return Err(classify_service_exit(exit_code, &stderr));
                }

                let stderr_so_far = service.captured_stderr();
                if is_pipe_permission_denied(&stderr_so_far) {
                    return Err(classify_service_exit(None, &stderr_so_far));
                }

                let mut handle: PmSessionHandle = std::ptr::null_mut();
                // SAFETY: `handle` is a valid out-pointer and `pipe_cstr` is a valid C string.
                let status =
                    unsafe { (api.open_session_with_pipe)(&raw mut handle, pipe_cstr.as_ptr()) };
                if status.is_ok() && !handle.is_null() {
                    return Ok(Self {
                        inner: Arc::new(SessionInner {
                            handle,
                            _service: Some(service),
                            api,
                        }),
                    });
                }

                if Instant::now() >= deadline {
                    if let Some((exit_code, stderr)) = service.check_early_exit() {
                        return Err(classify_service_exit(exit_code, &stderr));
                    }
                    let stderr = service.captured_stderr();
                    if is_permission_denied_log(&stderr) {
                        return Err(classify_service_exit(None, &stderr));
                    }
                    return Err(CollectorError::ServiceLaunch {
                        message: format!(
                            "timed out after {:.1}s waiting for PresentMonService control pipe `{}` (last status: {} ({})){}",
                            config.startup_timeout.as_secs_f64(),
                            service.control_pipe(),
                            status.name(),
                            status.0,
                            if stderr.is_empty() {
                                String::new()
                            } else {
                                format!("; stderr: {stderr}")
                            }
                        ),
                    });
                }

                thread::sleep(Duration::from_millis(50));
            }
        }

        /// Queries the loaded `PresentMon` `DLL` API version.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PresentMon`] if `pmGetApiVersion` fails.
        pub fn api_version(&self) -> Result<PmVersion, CollectorError> {
            self.inner.api.api_version()
        }

        /// Configures the hardware telemetry polling interval in milliseconds (`50..=5000`).
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PresentMon`] on failure.
        #[allow(unsafe_code)]
        pub fn set_telemetry_polling_period(&self, period_ms: u32) -> Result<(), CollectorError> {
            // SAFETY: `self.inner.handle` is a valid open session handle.
            let status = unsafe {
                (self.inner.api.set_telemetry_polling_period)(self.inner.handle, 0, period_ms)
            };
            status.check("pmSetTelemetryPollingPeriod")
        }

        /// Configures the ETW buffer flush interval in milliseconds (`8..=1000`).
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PresentMon`] on failure.
        #[allow(unsafe_code)]
        pub fn set_etw_flush_period(&self, period_ms: u32) -> Result<(), CollectorError> {
            // SAFETY: `self.inner.handle` is a valid open session handle.
            let status =
                unsafe { (self.inner.api.set_etw_flush_period)(self.inner.handle, period_ms) };
            status.check("pmSetEtwFlushPeriod")
        }

        /// Starts tracking frame and telemetry data for `process_id`.
        ///
        /// Tolerates `PM_STATUS_ALREADY_TRACKING_PROCESS` idempotently.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PresentMon`] on failure.
        #[allow(unsafe_code)]
        pub fn start_tracking_process(&self, process_id: u32) -> Result<(), CollectorError> {
            // SAFETY: `self.inner.handle` is a valid open session handle.
            let status =
                unsafe { (self.inner.api.start_tracking_process)(self.inner.handle, process_id) };
            if status == PmStatus::ALREADY_TRACKING_PROCESS {
                return Ok(());
            }
            status.check("pmStartTrackingProcess")
        }

        /// Stops tracking `process_id`.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PresentMon`] on failure.
        #[allow(unsafe_code)]
        pub fn stop_tracking_process(&self, process_id: u32) -> Result<(), CollectorError> {
            // SAFETY: `self.inner.handle` is a valid open session handle.
            let status =
                unsafe { (self.inner.api.stop_tracking_process)(self.inner.handle, process_id) };
            status.check("pmStopTrackingProcess")
        }

        /// Flushes any buffered ETW frames for `process_id`.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PresentMon`] on failure.
        #[allow(unsafe_code)]
        pub fn flush_frames(&self, process_id: u32) -> Result<(), CollectorError> {
            // SAFETY: `self.inner.handle` is a valid open session handle.
            let status = unsafe { (self.inner.api.flush_frames)(self.inner.handle, process_id) };
            status.check("pmFlushFrames")
        }

        /// Fetches and parses `PM_INTROSPECTION_ROOT`, freeing the native tree before returning.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PresentMon`] if `pmGetIntrospectionRoot` fails.
        #[allow(unsafe_code)]
        pub fn introspect(&self) -> Result<IntrospectionInfo, CollectorError> {
            // RAII guard ensures `pmFreeIntrospectionRoot` always executes even on panic.
            struct RootGuard<'a> {
                api: &'a PresentMonApi,
                ptr: *const PmIntrospectionRoot,
            }
            impl Drop for RootGuard<'_> {
                fn drop(&mut self) {
                    // SAFETY: `self.ptr` was returned by `pmGetIntrospectionRoot` and freed once.
                    let _ = unsafe { (self.api.free_introspection_root)(self.ptr) };
                }
            }

            let mut root_ptr: *const PmIntrospectionRoot = std::ptr::null();
            // SAFETY: `self.inner.handle` is open and `root_ptr` is a valid out-pointer.
            let status = unsafe {
                (self.inner.api.get_introspection_root)(self.inner.handle, &raw mut root_ptr)
            };
            status.check("pmGetIntrospectionRoot")?;
            if root_ptr.is_null() {
                return Ok(IntrospectionInfo::default());
            }

            let _guard = RootGuard {
                api: &self.inner.api,
                ptr: root_ptr,
            };

            // SAFETY: `root_ptr` is non-null and valid until `_guard` drops.
            Ok(unsafe { parse_introspection_root(root_ptr) })
        }

        /// Registers a per-frame query for all available `WhyLag` L1 frame metrics.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PresentMon`] if registering the frame query fails.
        #[allow(unsafe_code)]
        pub fn create_frame_stream(
            &self,
            introspection: &IntrospectionInfo,
        ) -> Result<FrameStream, CollectorError> {
            let mut elements = Vec::new();
            let mut meta = Vec::new();

            for metric in FRAME_QUERY_METRICS {
                let info = introspection.metrics.get(&metric);
                // Frame metrics are device-independent (`device_id = 0`). If introspection is
                // populated, filter to metrics available on device 0; always include core
                // `BETWEEN_PRESENTS` as baseline.
                if let Some(m) = info {
                    if !m.available_devices.is_empty() && !m.available_devices.contains(&0) {
                        continue;
                    }
                    elements.push(PmQueryElement::new(metric, PmStat::NONE, 0, 0));
                    meta.push((m.unit, m.frame_type));
                } else if metric == PmMetric::BETWEEN_PRESENTS {
                    elements.push(PmQueryElement::new(metric, PmStat::NONE, 0, 0));
                    meta.push((PmUnit::MILLISECONDS, PmDataType::DOUBLE));
                }
            }

            let mut handle: PmFrameQueryHandle = std::ptr::null_mut();
            let mut blob_size: u32 = 0;

            // SAFETY: `self.inner.handle` is open; `elements` is a valid mutable slice of length
            // `elements.len()`, and `handle`/`blob_size` are valid stack out-pointers.
            let status = unsafe {
                (self.inner.api.register_frame_query)(
                    self.inner.handle,
                    &raw mut handle,
                    elements.as_mut_ptr(),
                    elements.len() as u64,
                    &raw mut blob_size,
                )
            };
            status.check("pmRegisterFrameQuery")?;

            let fields: Vec<RegisteredMetricField> = elements
                .into_iter()
                .zip(meta)
                .map(|(element, (unit, data_type))| RegisteredMetricField {
                    element,
                    unit,
                    data_type,
                })
                .collect();

            let stride = (blob_size as usize).max(1);
            let capacity_frames = 1024usize;

            Ok(FrameStream {
                handle,
                session: Arc::clone(&self.inner),
                fields,
                blob_size: stride,
                buffer: vec![0u8; stride.saturating_mul(capacity_frames)],
                capacity_frames,
            })
        }

        /// Registers a dynamic query polling only the GPU telemetry metrics confirmed `AVAILABLE`
        /// for `device` by [`IntrospectionInfo`].
        ///
        /// If `device` exposes none of the tracked GPU metrics, returns a degraded no-op poller
        /// that emits `MetricValue::Unavailable` fields without failing.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PresentMon`] if `pmRegisterDynamicQuery` rejects the query.
        #[allow(unsafe_code)]
        pub fn create_gpu_poller(
            &self,
            introspection: &IntrospectionInfo,
            device: &IntrospectionDevice,
            window_size_ms: f64,
        ) -> Result<GpuTelemetryPoller, CollectorError> {
            let mut elements = Vec::new();
            let mut meta = Vec::new();

            for metric in GPU_TELEMETRY_METRICS {
                if !introspection.is_metric_available(metric, device.id) {
                    continue;
                }
                if let Some(info) = introspection.metrics.get(&metric) {
                    let stat = introspection.preferred_dynamic_stat(metric);
                    elements.push(PmQueryElement::new(metric, stat, device.id, 0));
                    meta.push((info.unit, info.polled_type));
                }
            }

            if elements.is_empty() {
                return Ok(GpuTelemetryPoller {
                    handle: std::ptr::null_mut(),
                    session: Arc::clone(&self.inner),
                    fields: Vec::new(),
                    blob_size: 0,
                    buffer: Vec::new(),
                    pci_bus_id: device.luid.clone(),
                });
            }

            let mut handle: PmDynamicQueryHandle = std::ptr::null_mut();
            // SAFETY: `self.inner.handle` is open; `elements` is a valid mutable slice of length
            // `elements.len()`, and `handle` is a valid out-pointer.
            let status = unsafe {
                (self.inner.api.register_dynamic_query)(
                    self.inner.handle,
                    &raw mut handle,
                    elements.as_mut_ptr(),
                    elements.len() as u64,
                    window_size_ms,
                    0.0,
                )
            };
            status.check("pmRegisterDynamicQuery")?;

            let mut blob_size = 0usize;
            let fields: Vec<RegisteredMetricField> = elements
                .into_iter()
                .zip(meta)
                .map(|(element, (unit, data_type))| {
                    let end =
                        usize::try_from(element.data_offset.saturating_add(element.data_size))
                            .unwrap_or(0);
                    blob_size = blob_size.max(end);
                    RegisteredMetricField {
                        element,
                        unit,
                        data_type,
                    }
                })
                .collect();

            let stride = blob_size.max(1);
            // Allocate enough room for up to 8 swap chains upfront.
            let buffer = vec![0u8; stride.saturating_mul(8)];

            Ok(GpuTelemetryPoller {
                handle,
                session: Arc::clone(&self.inner),
                fields,
                blob_size: stride,
                buffer,
                pci_bus_id: device.luid.clone(),
            })
        }
    }

    /// RAII per-frame event consumer wrapping `PM_FRAME_QUERY_HANDLE`.
    pub struct FrameStream {
        handle: PmFrameQueryHandle,
        session: Arc<SessionInner>,
        fields: Vec<RegisteredMetricField>,
        blob_size: usize,
        buffer: Vec<u8>,
        capacity_frames: usize,
    }

    impl FrameStream {
        /// Consumes all currently buffered frames for `process_id` into [`FrameSample`] records.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PresentMon`] if `pmConsumeFrames` fails.
        #[allow(unsafe_code)]
        pub fn consume(
            &mut self,
            process_id: u32,
            fallback_qpc: QpcTick,
        ) -> Result<Vec<FrameSample>, CollectorError> {
            let mut frames = Vec::new();

            loop {
                #[allow(clippy::cast_possible_truncation)]
                let mut count = self.capacity_frames as u32;
                // SAFETY: `self.handle` is registered and `self.buffer` holds at least
                // `count * self.blob_size` writable bytes.
                let status = unsafe {
                    (self.session.api.consume_frames)(
                        self.handle,
                        process_id,
                        self.buffer.as_mut_ptr(),
                        &raw mut count,
                    )
                };
                status.check("pmConsumeFrames")?;

                let read = (count as usize).min(self.capacity_frames);
                for i in 0..read {
                    let start = i * self.blob_size;
                    let end = start + self.blob_size;
                    if let Some(blob) = self.buffer.get(start..end)
                        && let Some(sample) =
                            decode_frame_blob(blob, &self.fields, process_id, fallback_qpc)
                    {
                        frames.push(sample);
                    }
                }

                if read < self.capacity_frames {
                    break;
                }
            }

            Ok(frames)
        }
    }

    impl Drop for FrameStream {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            if !self.handle.is_null() {
                // SAFETY: `self.handle` was created by `pmRegisterFrameQuery` and is freed once
                // while `self.session` keeps the session and DLL alive.
                let _ = unsafe { (self.session.api.free_frame_query)(self.handle) };
                self.handle = std::ptr::null_mut();
            }
        }
    }

    /// RAII GPU telemetry poller wrapping `PM_DYNAMIC_QUERY_HANDLE`.
    pub struct GpuTelemetryPoller {
        handle: PmDynamicQueryHandle,
        session: Arc<SessionInner>,
        fields: Vec<RegisteredMetricField>,
        blob_size: usize,
        buffer: Vec<u8>,
        pci_bus_id: Option<String>,
    }

    impl GpuTelemetryPoller {
        /// Returns the normalized GPU adapter `LUID` targeted by this poller, if known.
        #[must_use]
        pub fn pci_bus_id(&self) -> Option<&str> {
            self.pci_bus_id.as_deref()
        }

        /// Returns the number of GPU metrics actively registered on this poller.
        #[must_use]
        pub fn metric_count(&self) -> usize {
            self.fields.len()
        }

        /// Polls the current GPU telemetry snapshot for `process_id`.
        ///
        /// Missing or unsupported sensors remain [`whylag_schema::MetricValue::Unavailable`].
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PresentMon`] if `pmPollDynamicQuery` returns an unexpected
        /// error.
        #[allow(unsafe_code)]
        pub fn poll(&mut self, process_id: u32) -> Result<GpuTelemetry, CollectorError> {
            if self.handle.is_null() || self.fields.is_empty() {
                return Ok(GpuTelemetry {
                    pci_bus_id: self.pci_bus_id.clone(),
                    ..GpuTelemetry::default()
                });
            }

            #[allow(clippy::cast_possible_truncation)]
            let mut num_swap_chains = (self.buffer.len() / self.blob_size).max(1) as u32;
            // SAFETY: `self.handle` is registered and `self.buffer` holds at least
            // `num_swap_chains * self.blob_size` writable bytes.
            let mut status = unsafe {
                (self.session.api.poll_dynamic_query)(
                    self.handle,
                    process_id,
                    self.buffer.as_mut_ptr(),
                    &raw mut num_swap_chains,
                )
            };

            if status == PmStatus::INSUFFICIENT_BUFFER && num_swap_chains > 0 {
                let needed = self.blob_size.saturating_mul(num_swap_chains as usize);
                self.buffer.resize(needed, 0);
                // SAFETY: `self.buffer` was resized to hold `num_swap_chains * self.blob_size` bytes.
                status = unsafe {
                    (self.session.api.poll_dynamic_query)(
                        self.handle,
                        process_id,
                        self.buffer.as_mut_ptr(),
                        &raw mut num_swap_chains,
                    )
                };
            }

            status.check("pmPollDynamicQuery")?;
            if num_swap_chains == 0 {
                return Ok(GpuTelemetry {
                    pci_bus_id: self.pci_bus_id.clone(),
                    ..GpuTelemetry::default()
                });
            }

            let blob = &self.buffer[..self.blob_size];
            Ok(decode_gpu_telemetry_blob(
                blob,
                &self.fields,
                self.pci_bus_id.clone(),
            ))
        }
    }

    impl Drop for GpuTelemetryPoller {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            if !self.handle.is_null() {
                // SAFETY: `self.handle` was created by `pmRegisterDynamicQuery` and is freed once
                // while `self.session` keeps the session and DLL alive.
                let _ = unsafe { (self.session.api.free_dynamic_query)(self.handle) };
                self.handle = std::ptr::null_mut();
            }
        }
    }

    fn is_pipe_permission_denied(stderr: &str) -> bool {
        let lower = stderr.to_ascii_lowercase();
        lower.contains("failed to create named pipe")
            && (lower.contains("0x00000005")
                || lower.contains("access is denied")
                || lower.contains("error_access_denied"))
    }

    fn is_permission_denied_log(stderr: &str) -> bool {
        let lower = stderr.to_ascii_lowercase();
        lower.contains("0x00000005")
            || lower.contains("access is denied")
            || lower.contains("privilege")
            || lower.contains("administrator")
            || lower.contains("error_access_denied")
            || lower.contains("failed to start trace")
    }

    fn classify_service_exit(exit_code: Option<i32>, stderr: &str) -> CollectorError {
        if is_permission_denied_log(stderr) {
            return CollectorError::PermissionDenied {
                context: "PresentMonService control pipe / ETW session",
                detail: format!(
                    "PresentMonService was denied access (exit={exit_code:?}); run in an Administrator terminal or add your account to the `Performance Log Users` group. Service output: {stderr}"
                ),
            };
        }

        CollectorError::ServiceLaunch {
            message: if stderr.is_empty() {
                format!("PresentMonService exited prematurely with status {exit_code:?}")
            } else {
                format!("PresentMonService exited prematurely ({exit_code:?}): {stderr}")
            },
        }
    }

    #[allow(unsafe_code)]
    unsafe fn obj_array_ptrs<'a, T>(arr: *const PmIntrospectionObjArray) -> &'a [*const T] {
        if arr.is_null() {
            return &[];
        }
        // SAFETY: Caller guarantees `arr` points to a valid `PM_INTROSPECTION_OBJARRAY`.
        let obj = unsafe { &*arr };
        if obj.p_data.is_null() || obj.size == 0 {
            return &[];
        }
        // SAFETY: `obj.p_data` points to `obj.size` element pointers owned by the live root.
        unsafe { std::slice::from_raw_parts(obj.p_data.cast::<*const T>(), obj.size) }
    }

    #[allow(unsafe_code)]
    unsafe fn parse_introspection_root(root_ptr: *const PmIntrospectionRoot) -> IntrospectionInfo {
        // SAFETY: Caller guarantees `root_ptr` is a valid non-null `PM_INTROSPECTION_ROOT`.
        let root = unsafe { &*root_ptr };

        let mut devices = Vec::new();
        // SAFETY: `root.p_devices` is an array of `*const PmIntrospectionDevice`.
        for &dev_ptr in unsafe { obj_array_ptrs::<PmIntrospectionDevice>(root.p_devices) } {
            if dev_ptr.is_null() {
                continue;
            }
            // SAFETY: Non-null device pointer owned by `root`.
            let dev = unsafe { &*dev_ptr };
            // SAFETY: `dev.p_name` is nullable and owned by `root`.
            let name = unsafe { read_introspection_string(dev.p_name) }
                .unwrap_or_else(|| format!("Device {}", dev.id));
            let luid = if dev.p_luid.is_null() {
                None
            } else {
                // SAFETY: `dev.p_luid` is non-null and owned by `root`.
                let raw_luid = unsafe { &*dev.p_luid };
                if raw_luid.p_data.is_null() || raw_luid.size == 0 {
                    None
                } else {
                    // SAFETY: `raw_luid.p_data` points to `raw_luid.size` valid bytes.
                    let bytes = unsafe {
                        std::slice::from_raw_parts(raw_luid.p_data, raw_luid.size as usize)
                    };
                    normalize_luid_bytes(bytes)
                }
            };

            devices.push(IntrospectionDevice {
                id: dev.id,
                device_type: dev.device_type,
                vendor: dev.vendor,
                name,
                luid,
            });
        }

        let mut metrics = HashMap::new();
        // SAFETY: `root.p_metrics` is an array of `*const PmIntrospectionMetric`.
        for &metric_ptr in unsafe { obj_array_ptrs::<PmIntrospectionMetric>(root.p_metrics) } {
            if metric_ptr.is_null() {
                continue;
            }
            // SAFETY: Non-null metric pointer owned by `root`.
            let metric = unsafe { &*metric_ptr };
            let (polled_type, frame_type) = if metric.p_type_info.is_null() {
                (PmDataType::DOUBLE, PmDataType::DOUBLE)
            } else {
                // SAFETY: `metric.p_type_info` is non-null and owned by `root`.
                let ti = unsafe { &*metric.p_type_info };
                (ti.polled_type, ti.frame_type)
            };

            let mut supported_stats = Vec::new();
            // SAFETY: `metric.p_stat_info` is an array of `*const PmIntrospectionStatInfo`.
            for &stat_ptr in
                unsafe { obj_array_ptrs::<PmIntrospectionStatInfo>(metric.p_stat_info) }
            {
                if !stat_ptr.is_null() {
                    // SAFETY: Non-null stat info pointer owned by `root`.
                    supported_stats.push(unsafe { (*stat_ptr).stat });
                }
            }

            let mut available_devices = HashSet::new();
            // SAFETY: `metric.p_device_metric_info` is an array of `*const PmIntrospectionDeviceMetricInfo`.
            for &dmi_ptr in unsafe {
                obj_array_ptrs::<PmIntrospectionDeviceMetricInfo>(metric.p_device_metric_info)
            } {
                if !dmi_ptr.is_null() {
                    // SAFETY: Non-null device metric info pointer owned by `root`.
                    let dmi = unsafe { &*dmi_ptr };
                    if dmi.availability == PmMetricAvailability::AVAILABLE {
                        available_devices.insert(dmi.device_id);
                    }
                }
            }

            metrics.insert(
                metric.id,
                IntrospectionMetric {
                    id: metric.id,
                    metric_type: metric.metric_type,
                    unit: metric.unit,
                    polled_type,
                    frame_type,
                    supported_stats,
                    available_devices,
                },
            );
        }

        IntrospectionInfo { devices, metrics }
    }
}

#[cfg(windows)]
pub use win_impl::{FrameStream, GpuTelemetryPoller, PresentMonSession, PrivatePresentMonService};

#[cfg(not(windows))]
mod stub_impl {
    use std::sync::Arc;

    use whylag_schema::{FrameSample, GpuTelemetry, QpcTick};

    use super::{IntrospectionDevice, IntrospectionInfo, PrivateServiceConfig};
    use crate::error::CollectorError;
    use crate::presentmon_ffi::{PmVersion, PresentMonApi};

    /// Non-Windows stub for `PrivatePresentMonService`.
    #[derive(Debug)]
    pub struct PrivatePresentMonService;

    impl PrivatePresentMonService {
        /// Unsupported on non-Windows targets.
        ///
        /// # Errors
        ///
        /// Always returns [`CollectorError::UnsupportedPlatform`].
        pub fn spawn(_config: &PrivateServiceConfig) -> Result<Self, CollectorError> {
            Err(CollectorError::UnsupportedPlatform)
        }
    }

    /// Non-Windows stub for `PresentMonSession`.
    #[derive(Debug)]
    pub struct PresentMonSession;

    impl PresentMonSession {
        /// Unsupported on non-Windows targets.
        ///
        /// # Errors
        ///
        /// Always returns [`CollectorError::UnsupportedPlatform`].
        pub fn connect_system(_api: Arc<PresentMonApi>) -> Result<Self, CollectorError> {
            Err(CollectorError::UnsupportedPlatform)
        }

        /// Unsupported on non-Windows targets.
        ///
        /// # Errors
        ///
        /// Always returns [`CollectorError::UnsupportedPlatform`].
        pub fn launch_private(
            _api: Arc<PresentMonApi>,
            _config: &PrivateServiceConfig,
        ) -> Result<Self, CollectorError> {
            Err(CollectorError::UnsupportedPlatform)
        }

        /// Unsupported on non-Windows targets.
        ///
        /// # Errors
        ///
        /// Always returns [`CollectorError::UnsupportedPlatform`].
        pub fn api_version(&self) -> Result<PmVersion, CollectorError> {
            Err(CollectorError::UnsupportedPlatform)
        }

        /// Unsupported on non-Windows targets.
        ///
        /// # Errors
        ///
        /// Always returns [`CollectorError::UnsupportedPlatform`].
        pub fn introspect(&self) -> Result<IntrospectionInfo, CollectorError> {
            Err(CollectorError::UnsupportedPlatform)
        }

        /// Unsupported on non-Windows targets.
        ///
        /// # Errors
        ///
        /// Always returns [`CollectorError::UnsupportedPlatform`].
        pub fn create_frame_stream(
            &self,
            _introspection: &IntrospectionInfo,
        ) -> Result<FrameStream, CollectorError> {
            Err(CollectorError::UnsupportedPlatform)
        }

        /// Unsupported on non-Windows targets.
        ///
        /// # Errors
        ///
        /// Always returns [`CollectorError::UnsupportedPlatform`].
        pub fn create_gpu_poller(
            &self,
            _introspection: &IntrospectionInfo,
            _device: &IntrospectionDevice,
            _window_size_ms: f64,
        ) -> Result<GpuTelemetryPoller, CollectorError> {
            Err(CollectorError::UnsupportedPlatform)
        }
    }

    /// Non-Windows stub for `FrameStream`.
    #[derive(Debug)]
    pub struct FrameStream;

    impl FrameStream {
        /// Unsupported on non-Windows targets.
        ///
        /// # Errors
        ///
        /// Always returns [`CollectorError::UnsupportedPlatform`].
        pub fn consume(
            &mut self,
            _process_id: u32,
            _fallback_qpc: QpcTick,
        ) -> Result<Vec<FrameSample>, CollectorError> {
            Err(CollectorError::UnsupportedPlatform)
        }
    }

    /// Non-Windows stub for `GpuTelemetryPoller`.
    #[derive(Debug)]
    pub struct GpuTelemetryPoller;

    impl GpuTelemetryPoller {
        /// Unsupported on non-Windows targets.
        ///
        /// # Errors
        ///
        /// Always returns [`CollectorError::UnsupportedPlatform`].
        pub fn poll(&mut self, _process_id: u32) -> Result<GpuTelemetry, CollectorError> {
            Err(CollectorError::UnsupportedPlatform)
        }
    }
}

#[cfg(not(windows))]
pub use stub_impl::{FrameStream, GpuTelemetryPoller, PresentMonSession, PrivatePresentMonService};

#[cfg(test)]
mod tests {
    use whylag_schema::{TelemetrySample, validate_frame, validate_telemetry};

    use super::*;

    #[test]
    fn normalizes_windows_luid_bytes_matching_dxgi_and_pdh() {
        // LowPart = 0x00013C61, HighPart = 0x00000000 (little-endian).
        let bytes = [0x61, 0x3C, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00];
        assert_eq!(
            normalize_luid_bytes(&bytes).as_deref(),
            Some("luid:0x00000000_0x00013C61")
        );
        assert_eq!(normalize_luid_bytes(&[0u8; 4]), None);
    }

    #[test]
    fn maps_present_mode_and_frame_type_including_frame_gen() {
        assert_eq!(
            map_present_mode(PmPresentMode::HARDWARE_INDEPENDENT_FLIP),
            PresentMode::HardwareIndependentFlip
        );
        assert_eq!(
            map_present_mode(PmPresentMode::HARDWARE_COMPOSED_INDEPENDENT_FLIP),
            PresentMode::HardwareComposedIndependentFlip
        );
        assert_eq!(map_present_mode(PmPresentMode(999)), PresentMode::Unknown);

        assert_eq!(
            map_frame_type(PmFrameType::APPLICATION),
            FrameType::Rendered
        );
        assert_eq!(
            map_frame_type(PmFrameType::INTEL_XEFG),
            FrameType::Interpolated
        );
        assert_eq!(
            map_frame_type(PmFrameType::AMD_AFMF),
            FrameType::Interpolated
        );
        assert_eq!(map_frame_type(PmFrameType::NOT_SET), FrameType::Unknown);
    }

    fn make_frame_field(
        metric: PmMetric,
        data_offset: u64,
        data_size: u64,
        unit: PmUnit,
        data_type: PmDataType,
    ) -> RegisteredMetricField {
        RegisteredMetricField {
            element: PmQueryElement {
                metric,
                stat: PmStat::NONE,
                device_id: 0,
                array_index: 0,
                data_offset,
                data_size,
            },
            unit,
            data_type,
        }
    }

    #[test]
    fn decodes_frame_blob_with_frame_gen_and_qpc_timestamp() {
        let mut blob = vec![0u8; 64];
        blob[0..4].copy_from_slice(&4242u32.to_le_bytes());
        blob[4..12].copy_from_slice(&987_654_321u64.to_le_bytes());
        blob[12..20].copy_from_slice(&16.667f64.to_le_bytes());
        blob[20..28].copy_from_slice(&8.333f64.to_le_bytes());
        blob[28..36].copy_from_slice(&14.2f64.to_le_bytes());
        blob[36..44].copy_from_slice(&4.1f64.to_le_bytes());
        blob[44..52].copy_from_slice(&12.5f64.to_le_bytes());
        blob[52] = 0;
        blob[56..60].copy_from_slice(&PmPresentMode::HARDWARE_INDEPENDENT_FLIP.0.to_le_bytes());
        blob[60..64].copy_from_slice(&PmFrameType::INTEL_XEFG.0.to_le_bytes());

        let fields = [
            make_frame_field(
                PmMetric::PROCESS_ID,
                0,
                4,
                PmUnit::DIMENSIONLESS,
                PmDataType::UINT32,
            ),
            make_frame_field(
                PmMetric::PRESENT_START_QPC,
                4,
                8,
                PmUnit::QPC,
                PmDataType::UINT64,
            ),
            make_frame_field(
                PmMetric::BETWEEN_PRESENTS,
                12,
                8,
                PmUnit::MILLISECONDS,
                PmDataType::DOUBLE,
            ),
            make_frame_field(
                PmMetric::BETWEEN_DISPLAY_CHANGE,
                20,
                8,
                PmUnit::MILLISECONDS,
                PmDataType::DOUBLE,
            ),
            make_frame_field(
                PmMetric::GPU_BUSY,
                28,
                8,
                PmUnit::MILLISECONDS,
                PmDataType::DOUBLE,
            ),
            make_frame_field(
                PmMetric::CPU_BUSY,
                36,
                8,
                PmUnit::MILLISECONDS,
                PmDataType::DOUBLE,
            ),
            make_frame_field(
                PmMetric::CPU_WAIT,
                44,
                8,
                PmUnit::MILLISECONDS,
                PmDataType::DOUBLE,
            ),
            make_frame_field(
                PmMetric::DROPPED_FRAMES,
                52,
                1,
                PmUnit::BOOLEAN,
                PmDataType::BOOL,
            ),
            make_frame_field(
                PmMetric::PRESENT_MODE,
                56,
                4,
                PmUnit::DIMENSIONLESS,
                PmDataType::ENUM,
            ),
            make_frame_field(
                PmMetric::FRAME_TYPE,
                60,
                4,
                PmUnit::DIMENSIONLESS,
                PmDataType::ENUM,
            ),
        ];

        let frame = decode_frame_blob(&blob, &fields, 1, QpcTick::new(1)).expect("frame decoded");
        assert!(validate_frame(&frame).is_ok());
        assert_eq!(frame.process_id, 4242);
        assert_eq!(frame.qpc_tick.raw(), 987_654_321);
        assert!((frame.ms_between_presents - 16.667).abs() < 1e-6);
        assert!((frame.ms_between_display_change.expect("display change") - 8.333).abs() < 1e-6);
        assert!((frame.ms_gpu_busy.expect("gpu busy") - 14.2).abs() < 1e-6);
        assert_eq!(frame.present_mode, PresentMode::HardwareIndependentFlip);
        assert_eq!(frame.frame_type, FrameType::Interpolated);
        assert!(!frame.dropped);
    }

    #[test]
    fn decodes_gpu_telemetry_blob_with_unit_conversions_and_unavailable_degradation() {
        let mut blob = vec![0u8; 48];
        // Temperature: 76.5 C
        blob[0..8].copy_from_slice(&76.5f64.to_le_bytes());
        // Temp limited: 1.0 (ratio avg)
        blob[8..16].copy_from_slice(&1.0f64.to_le_bytes());
        // GPU frequency: 2450.0 MHz
        blob[16..24].copy_from_slice(&2450.0f64.to_le_bytes());
        // GPU power: 115_000.0 mW -> 115.0 W
        blob[24..32].copy_from_slice(&115_000.0f64.to_le_bytes());
        // VRAM size: 8 GiB in bytes -> 8192 MiB
        blob[32..40].copy_from_slice(&(8.0_f64 * 1024.0 * 1024.0 * 1024.0).to_le_bytes());
        // VRAM used: 6144 MiB in bytes -> 6144 MiB
        blob[40..48].copy_from_slice(&(6144.0_f64 * 1024.0 * 1024.0).to_le_bytes());

        let field = |metric, offset, unit| RegisteredMetricField {
            element: PmQueryElement {
                metric,
                stat: PmStat::AVG,
                device_id: 1,
                array_index: 0,
                data_offset: offset,
                data_size: 8,
            },
            unit,
            data_type: PmDataType::DOUBLE,
        };

        let fields = vec![
            field(PmMetric::GPU_TEMPERATURE, 0, PmUnit::CELSIUS),
            field(PmMetric::GPU_TEMPERATURE_LIMITED, 8, PmUnit::RATIO),
            field(PmMetric::GPU_FREQUENCY, 16, PmUnit::MEGAHERTZ),
            field(PmMetric::GPU_POWER, 24, PmUnit::MILLIWATTS),
            field(PmMetric::GPU_MEM_SIZE, 32, PmUnit::BYTES),
            field(PmMetric::GPU_MEM_USED, 40, PmUnit::BYTES),
        ];

        let gpu = decode_gpu_telemetry_blob(
            &blob,
            &fields,
            Some("luid:0x00000000_0x00013C61".to_owned()),
        );
        assert_eq!(gpu.temperature_c, MetricValue::Available(76.5));
        assert_eq!(gpu.temperature_limited, MetricValue::Available(true));
        assert_eq!(gpu.frequency_mhz, MetricValue::Available(2450.0));
        // Effective frequency falls back to reported frequency when not separately present.
        assert_eq!(gpu.effective_frequency_mhz, MetricValue::Available(2450.0));
        assert_eq!(gpu.power_w, MetricValue::Available(115.0));
        assert_eq!(gpu.vram_size_mb, MetricValue::Available(8192.0));
        assert_eq!(gpu.vram_used_mb, MetricValue::Available(6144.0));
        // Unregistered metrics remain cleanly Unavailable.
        assert_eq!(gpu.power_limited, MetricValue::Unavailable);
        assert_eq!(gpu.sustained_power_limit_w, MetricValue::Unavailable);

        let sample = TelemetrySample {
            qpc_tick: QpcTick::new(100),
            gpu: Some(gpu),
            cpu: None,
            memory: None,
            background_spikes: Vec::new(),
            kernel_events: Vec::new(),
        };
        assert!(validate_telemetry(&sample).is_ok());
    }

    #[cfg(windows)]
    #[test]
    fn live_private_service_launch_or_permission_classification() {
        use std::sync::Arc;

        use crate::error::CollectorError;
        use crate::presentmon_ffi::PresentMonApi;

        let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root");
        let sdk_dir = workspace_root.join("third_party").join("presentmon-sdk");
        let Some(dll_path) = resolve_sdk_dll_path(&sdk_dir) else {
            return;
        };
        let Some(service_exe) = resolve_service_exe_path(&sdk_dir) else {
            return;
        };

        let api = Arc::new(PresentMonApi::load(&dll_path).expect("load PresentMonAPI2.dll"));
        let mut cfg = PrivateServiceConfig::isolated(service_exe, "unit_test");
        cfg.startup_timeout = Duration::from_secs(3);

        match PresentMonSession::launch_private(api, &cfg) {
            Ok(session) => {
                let info = session.introspect().expect("introspection succeeds");
                assert!(!info.metrics.is_empty());
                let _frame_stream = session
                    .create_frame_stream(&info)
                    .expect("frame query registers");
                if let Some(gpu) = info.graphics_adapters().next() {
                    let _poller = session
                        .create_gpu_poller(&info, gpu, 1000.0)
                        .expect("gpu poller registers");
                }
            }
            Err(CollectorError::PermissionDenied { .. }) => {
                // Expected when running tests in a non-elevated terminal without Performance Log Users.
            }
            Err(other) => {
                panic!("unexpected error launching private PresentMonService: {other}");
            }
        }
    }

    #[test]
    fn private_service_isolated_generates_distinct_pipe_names_per_session() {
        let a = PrivateServiceConfig::isolated("PresentMonService.exe", "rec");
        let b = PrivateServiceConfig::isolated("PresentMonService.exe", "rec");
        assert_ne!(a.control_pipe, b.control_pipe);
        assert_ne!(a.shm_name_prefix, b.shm_name_prefix);
        assert_ne!(a.etw_session_name, b.etw_session_name);
    }
}
