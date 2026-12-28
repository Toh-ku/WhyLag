//! Byte-exact dynamic C FFI bindings for Intel `PresentMon` SDK v2 (`PresentMonAPI.h`, API v3.4).
//!
//! All C enum types are represented as `#[repr(transparent)]` newtypes over `i32` (`c_int`) so
//! that unknown discriminant values returned by future `PresentMon` service versions never cause
//! Rust enum validity UB.

use std::ffi::{CStr, c_char, c_void};
use std::fmt;
use std::path::Path;

use crate::error::CollectorError;

/// Major API version from `PresentMonAPI.h` (`PM_API_VERSION_MAJOR`).
pub const PM_API_VERSION_MAJOR: u16 = 3;
/// Minor API version from `PresentMonAPI.h` (`PM_API_VERSION_MINOR`).
pub const PM_API_VERSION_MINOR: u16 = 4;
/// Minimum supported telemetry polling period in milliseconds (`PM_TELEMETRY_PERIOD_MIN`).
pub const PM_TELEMETRY_PERIOD_MIN: u32 = 50;
/// Maximum supported telemetry polling period in milliseconds (`PM_TELEMETRY_PERIOD_MAX`).
pub const PM_TELEMETRY_PERIOD_MAX: u32 = 5000;
/// Minimum supported ETW flush period in milliseconds (`PM_ETW_FLUSH_PERIOD_MIN`).
pub const PM_ETW_FLUSH_PERIOD_MIN: u32 = 8;
/// Maximum supported ETW flush period in milliseconds (`PM_ETW_FLUSH_PERIOD_MAX`).
pub const PM_ETW_FLUSH_PERIOD_MAX: u32 = 1000;
/// Maximum path length in `PresentMonAPI.h` (`PM_MAX_PATH`).
pub const PM_MAX_PATH: usize = 260;

/// C `PM_STATUS` return code from `PresentMonAPI.h`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PmStatus(pub i32);

impl PmStatus {
    /// `PM_STATUS_SUCCESS`.
    pub const SUCCESS: Self = Self(0);
    /// `PM_STATUS_FAILURE`.
    pub const FAILURE: Self = Self(1);
    /// `PM_STATUS_BAD_ARGUMENT`.
    pub const BAD_ARGUMENT: Self = Self(2);
    /// `PM_STATUS_BAD_HANDLE`.
    pub const BAD_HANDLE: Self = Self(3);
    /// `PM_STATUS_SERVICE_ERROR`.
    pub const SERVICE_ERROR: Self = Self(4);
    /// `PM_STATUS_INVALID_ETL_FILE`.
    pub const INVALID_ETL_FILE: Self = Self(5);
    /// `PM_STATUS_INVALID_PID`.
    pub const INVALID_PID: Self = Self(6);
    /// `PM_STATUS_ALREADY_TRACKING_PROCESS`.
    pub const ALREADY_TRACKING_PROCESS: Self = Self(7);
    /// `PM_STATUS_UNABLE_TO_CREATE_NSM`.
    pub const UNABLE_TO_CREATE_NSM: Self = Self(8);
    /// `PM_STATUS_INVALID_ADAPTER_ID`.
    pub const INVALID_ADAPTER_ID: Self = Self(9);
    /// `PM_STATUS_OUT_OF_RANGE`.
    pub const OUT_OF_RANGE: Self = Self(10);
    /// `PM_STATUS_INSUFFICIENT_BUFFER`.
    pub const INSUFFICIENT_BUFFER: Self = Self(11);
    /// `PM_STATUS_PIPE_ERROR`.
    pub const PIPE_ERROR: Self = Self(12);
    /// `PM_STATUS_SESSION_NOT_OPEN`.
    pub const SESSION_NOT_OPEN: Self = Self(13);
    /// `PM_STATUS_MIDDLEWARE_MISSING_PATH`.
    pub const MIDDLEWARE_MISSING_PATH: Self = Self(14);
    /// `PM_STATUS_NONEXISTENT_FILE_PATH`.
    pub const NONEXISTENT_FILE_PATH: Self = Self(15);
    /// `PM_STATUS_MIDDLEWARE_INVALID_SIGNATURE`.
    pub const MIDDLEWARE_INVALID_SIGNATURE: Self = Self(16);
    /// `PM_STATUS_MIDDLEWARE_MISSING_ENDPOINT`.
    pub const MIDDLEWARE_MISSING_ENDPOINT: Self = Self(17);
    /// `PM_STATUS_MIDDLEWARE_VERSION_LOW`.
    pub const MIDDLEWARE_VERSION_LOW: Self = Self(18);
    /// `PM_STATUS_MIDDLEWARE_VERSION_HIGH`.
    pub const MIDDLEWARE_VERSION_HIGH: Self = Self(19);
    /// `PM_STATUS_MIDDLEWARE_SERVICE_MISMATCH`.
    pub const MIDDLEWARE_SERVICE_MISMATCH: Self = Self(20);
    /// `PM_STATUS_QUERY_MALFORMED`.
    pub const QUERY_MALFORMED: Self = Self(21);
    /// `PM_STATUS_MODE_MISMATCH`.
    pub const MODE_MISMATCH: Self = Self(22);
    /// `PM_STATUS_FEATURE_DISABLED`.
    pub const FEATURE_DISABLED: Self = Self(23);

    /// Returns `true` when this status equals `PM_STATUS_SUCCESS`.
    #[must_use]
    pub const fn is_ok(self) -> bool {
        self.0 == Self::SUCCESS.0
    }

    /// Returns the symbolic `PM_STATUS_*` constant name.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::SUCCESS => "PM_STATUS_SUCCESS",
            Self::FAILURE => "PM_STATUS_FAILURE",
            Self::BAD_ARGUMENT => "PM_STATUS_BAD_ARGUMENT",
            Self::BAD_HANDLE => "PM_STATUS_BAD_HANDLE",
            Self::SERVICE_ERROR => "PM_STATUS_SERVICE_ERROR",
            Self::INVALID_ETL_FILE => "PM_STATUS_INVALID_ETL_FILE",
            Self::INVALID_PID => "PM_STATUS_INVALID_PID",
            Self::ALREADY_TRACKING_PROCESS => "PM_STATUS_ALREADY_TRACKING_PROCESS",
            Self::UNABLE_TO_CREATE_NSM => "PM_STATUS_UNABLE_TO_CREATE_NSM",
            Self::INVALID_ADAPTER_ID => "PM_STATUS_INVALID_ADAPTER_ID",
            Self::OUT_OF_RANGE => "PM_STATUS_OUT_OF_RANGE",
            Self::INSUFFICIENT_BUFFER => "PM_STATUS_INSUFFICIENT_BUFFER",
            Self::PIPE_ERROR => "PM_STATUS_PIPE_ERROR",
            Self::SESSION_NOT_OPEN => "PM_STATUS_SESSION_NOT_OPEN",
            Self::MIDDLEWARE_MISSING_PATH => "PM_STATUS_MIDDLEWARE_MISSING_PATH",
            Self::NONEXISTENT_FILE_PATH => "PM_STATUS_NONEXISTENT_FILE_PATH",
            Self::MIDDLEWARE_INVALID_SIGNATURE => "PM_STATUS_MIDDLEWARE_INVALID_SIGNATURE",
            Self::MIDDLEWARE_MISSING_ENDPOINT => "PM_STATUS_MIDDLEWARE_MISSING_ENDPOINT",
            Self::MIDDLEWARE_VERSION_LOW => "PM_STATUS_MIDDLEWARE_VERSION_LOW",
            Self::MIDDLEWARE_VERSION_HIGH => "PM_STATUS_MIDDLEWARE_VERSION_HIGH",
            Self::MIDDLEWARE_SERVICE_MISMATCH => "PM_STATUS_MIDDLEWARE_SERVICE_MISMATCH",
            Self::QUERY_MALFORMED => "PM_STATUS_QUERY_MALFORMED",
            Self::MODE_MISMATCH => "PM_STATUS_MODE_MISMATCH",
            Self::FEATURE_DISABLED => "PM_STATUS_FEATURE_DISABLED",
            _ => "PM_STATUS_UNKNOWN",
        }
    }

    /// Converts a non-success status into a structured [`CollectorError::PresentMon`].
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::PresentMon`] if `self` is not [`PmStatus::SUCCESS`].
    pub const fn check(self, api: &'static str) -> Result<(), CollectorError> {
        if self.is_ok() {
            Ok(())
        } else {
            Err(CollectorError::PresentMon {
                api,
                status: self.0,
                status_name: self.name(),
            })
        }
    }
}

/// C `PM_METRIC` enum from `PresentMonAPI.h` (API v3.4).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PmMetric(pub i32);

impl PmMetric {
    /// `PM_METRIC_APPLICATION`.
    pub const APPLICATION: Self = Self(0);
    /// `PM_METRIC_SWAP_CHAIN_ADDRESS`.
    pub const SWAP_CHAIN_ADDRESS: Self = Self(1);
    /// `PM_METRIC_GPU_VENDOR`.
    pub const GPU_VENDOR: Self = Self(2);
    /// `PM_METRIC_GPU_NAME`.
    pub const GPU_NAME: Self = Self(3);
    /// `PM_METRIC_CPU_VENDOR`.
    pub const CPU_VENDOR: Self = Self(4);
    /// `PM_METRIC_CPU_NAME`.
    pub const CPU_NAME: Self = Self(5);
    /// `PM_METRIC_CPU_START_TIME`.
    pub const CPU_START_TIME: Self = Self(6);
    /// `PM_METRIC_CPU_START_QPC`.
    pub const CPU_START_QPC: Self = Self(7);
    /// `PM_METRIC_CPU_FRAME_TIME`.
    pub const CPU_FRAME_TIME: Self = Self(8);
    /// `PM_METRIC_CPU_BUSY`.
    pub const CPU_BUSY: Self = Self(9);
    /// `PM_METRIC_CPU_WAIT`.
    pub const CPU_WAIT: Self = Self(10);
    /// `PM_METRIC_DISPLAYED_FPS`.
    pub const DISPLAYED_FPS: Self = Self(11);
    /// `PM_METRIC_PRESENTED_FPS`.
    pub const PRESENTED_FPS: Self = Self(12);
    /// `PM_METRIC_GPU_TIME`.
    pub const GPU_TIME: Self = Self(13);
    /// `PM_METRIC_GPU_BUSY`.
    pub const GPU_BUSY: Self = Self(14);
    /// `PM_METRIC_GPU_WAIT`.
    pub const GPU_WAIT: Self = Self(15);
    /// `PM_METRIC_DROPPED_FRAMES`.
    pub const DROPPED_FRAMES: Self = Self(16);
    /// `PM_METRIC_DISPLAYED_TIME`.
    pub const DISPLAYED_TIME: Self = Self(17);
    /// `PM_METRIC_SYNC_INTERVAL`.
    pub const SYNC_INTERVAL: Self = Self(18);
    /// `PM_METRIC_PRESENT_FLAGS`.
    pub const PRESENT_FLAGS: Self = Self(19);
    /// `PM_METRIC_PRESENT_MODE`.
    pub const PRESENT_MODE: Self = Self(20);
    /// `PM_METRIC_PRESENT_RUNTIME`.
    pub const PRESENT_RUNTIME: Self = Self(21);
    /// `PM_METRIC_ALLOWS_TEARING`.
    pub const ALLOWS_TEARING: Self = Self(22);
    /// `PM_METRIC_GPU_LATENCY`.
    pub const GPU_LATENCY: Self = Self(23);
    /// `PM_METRIC_DISPLAY_LATENCY`.
    pub const DISPLAY_LATENCY: Self = Self(24);
    /// `PM_METRIC_CLICK_TO_PHOTON_LATENCY`.
    pub const CLICK_TO_PHOTON_LATENCY: Self = Self(25);
    /// `PM_METRIC_GPU_SUSTAINED_POWER_LIMIT`.
    pub const GPU_SUSTAINED_POWER_LIMIT: Self = Self(26);
    /// `PM_METRIC_GPU_POWER`.
    pub const GPU_POWER: Self = Self(27);
    /// `PM_METRIC_GPU_VOLTAGE`.
    pub const GPU_VOLTAGE: Self = Self(28);
    /// `PM_METRIC_GPU_FREQUENCY`.
    pub const GPU_FREQUENCY: Self = Self(29);
    /// `PM_METRIC_GPU_TEMPERATURE`.
    pub const GPU_TEMPERATURE: Self = Self(30);
    /// `PM_METRIC_GPU_FAN_SPEED`.
    pub const GPU_FAN_SPEED: Self = Self(31);
    /// `PM_METRIC_GPU_UTILIZATION`.
    pub const GPU_UTILIZATION: Self = Self(32);
    /// `PM_METRIC_GPU_RENDER_COMPUTE_UTILIZATION`.
    pub const GPU_RENDER_COMPUTE_UTILIZATION: Self = Self(33);
    /// `PM_METRIC_GPU_MEDIA_UTILIZATION`.
    pub const GPU_MEDIA_UTILIZATION: Self = Self(34);
    /// `PM_METRIC_GPU_POWER_LIMITED`.
    pub const GPU_POWER_LIMITED: Self = Self(35);
    /// `PM_METRIC_GPU_TEMPERATURE_LIMITED`.
    pub const GPU_TEMPERATURE_LIMITED: Self = Self(36);
    /// `PM_METRIC_GPU_CURRENT_LIMITED`.
    pub const GPU_CURRENT_LIMITED: Self = Self(37);
    /// `PM_METRIC_GPU_VOLTAGE_LIMITED`.
    pub const GPU_VOLTAGE_LIMITED: Self = Self(38);
    /// `PM_METRIC_GPU_UTILIZATION_LIMITED`.
    pub const GPU_UTILIZATION_LIMITED: Self = Self(39);
    /// `PM_METRIC_GPU_MEM_POWER`.
    pub const GPU_MEM_POWER: Self = Self(40);
    /// `PM_METRIC_GPU_MEM_VOLTAGE`.
    pub const GPU_MEM_VOLTAGE: Self = Self(41);
    /// `PM_METRIC_GPU_MEM_FREQUENCY`.
    pub const GPU_MEM_FREQUENCY: Self = Self(42);
    /// `PM_METRIC_GPU_MEM_EFFECTIVE_FREQUENCY`.
    pub const GPU_MEM_EFFECTIVE_FREQUENCY: Self = Self(43);
    /// `PM_METRIC_GPU_MEM_TEMPERATURE`.
    pub const GPU_MEM_TEMPERATURE: Self = Self(44);
    /// `PM_METRIC_GPU_MEM_SIZE`.
    pub const GPU_MEM_SIZE: Self = Self(45);
    /// `PM_METRIC_GPU_MEM_USED`.
    pub const GPU_MEM_USED: Self = Self(46);
    /// `PM_METRIC_GPU_MEM_UTILIZATION`.
    pub const GPU_MEM_UTILIZATION: Self = Self(47);
    /// `PM_METRIC_GPU_MEM_MAX_BANDWIDTH`.
    pub const GPU_MEM_MAX_BANDWIDTH: Self = Self(48);
    /// `PM_METRIC_GPU_MEM_WRITE_BANDWIDTH`.
    pub const GPU_MEM_WRITE_BANDWIDTH: Self = Self(49);
    /// `PM_METRIC_GPU_MEM_READ_BANDWIDTH`.
    pub const GPU_MEM_READ_BANDWIDTH: Self = Self(50);
    /// `PM_METRIC_GPU_MEM_POWER_LIMITED`.
    pub const GPU_MEM_POWER_LIMITED: Self = Self(51);
    /// `PM_METRIC_GPU_MEM_TEMPERATURE_LIMITED`.
    pub const GPU_MEM_TEMPERATURE_LIMITED: Self = Self(52);
    /// `PM_METRIC_GPU_MEM_CURRENT_LIMITED`.
    pub const GPU_MEM_CURRENT_LIMITED: Self = Self(53);
    /// `PM_METRIC_GPU_MEM_VOLTAGE_LIMITED`.
    pub const GPU_MEM_VOLTAGE_LIMITED: Self = Self(54);
    /// `PM_METRIC_GPU_MEM_UTILIZATION_LIMITED`.
    pub const GPU_MEM_UTILIZATION_LIMITED: Self = Self(55);
    /// `PM_METRIC_CPU_UTILIZATION`.
    pub const CPU_UTILIZATION: Self = Self(56);
    /// `PM_METRIC_CPU_POWER_LIMIT`.
    pub const CPU_POWER_LIMIT: Self = Self(57);
    /// `PM_METRIC_CPU_POWER`.
    pub const CPU_POWER: Self = Self(58);
    /// `PM_METRIC_CPU_TEMPERATURE`.
    pub const CPU_TEMPERATURE: Self = Self(59);
    /// `PM_METRIC_CPU_FREQUENCY`.
    pub const CPU_FREQUENCY: Self = Self(60);
    /// `PM_METRIC_CPU_CORE_UTILITY`.
    pub const CPU_CORE_UTILITY: Self = Self(61);
    /// `PM_METRIC_APPLICATION_FPS`.
    pub const APPLICATION_FPS: Self = Self(62);
    /// `PM_METRIC_FRAME_TYPE`.
    pub const FRAME_TYPE: Self = Self(63);
    /// `PM_METRIC_ANIMATION_ERROR`.
    pub const ANIMATION_ERROR: Self = Self(64);
    /// `PM_METRIC_ALL_INPUT_TO_PHOTON_LATENCY`.
    pub const ALL_INPUT_TO_PHOTON_LATENCY: Self = Self(65);
    /// `PM_METRIC_INSTRUMENTED_LATENCY`.
    pub const INSTRUMENTED_LATENCY: Self = Self(66);
    /// `PM_METRIC_ANIMATION_TIME`.
    pub const ANIMATION_TIME: Self = Self(67);
    /// `PM_METRIC_GPU_EFFECTIVE_FREQUENCY`.
    pub const GPU_EFFECTIVE_FREQUENCY: Self = Self(68);
    /// `PM_METRIC_GPU_VOLTAGE_REGULATOR_TEMPERATURE`.
    pub const GPU_VOLTAGE_REGULATOR_TEMPERATURE: Self = Self(69);
    /// `PM_METRIC_GPU_MEM_EFFECTIVE_BANDWIDTH`.
    pub const GPU_MEM_EFFECTIVE_BANDWIDTH: Self = Self(70);
    /// `PM_METRIC_GPU_OVERVOLTAGE_PERCENT`.
    pub const GPU_OVERVOLTAGE_PERCENT: Self = Self(71);
    /// `PM_METRIC_GPU_TEMPERATURE_PERCENT`.
    pub const GPU_TEMPERATURE_PERCENT: Self = Self(72);
    /// `PM_METRIC_GPU_POWER_PERCENT`.
    pub const GPU_POWER_PERCENT: Self = Self(73);
    /// `PM_METRIC_GPU_FAN_SPEED_PERCENT`.
    pub const GPU_FAN_SPEED_PERCENT: Self = Self(74);
    /// `PM_METRIC_GPU_CARD_POWER`.
    pub const GPU_CARD_POWER: Self = Self(75);
    /// `PM_METRIC_PRESENT_START_TIME`.
    pub const PRESENT_START_TIME: Self = Self(76);
    /// `PM_METRIC_PRESENT_START_QPC`.
    pub const PRESENT_START_QPC: Self = Self(77);
    /// `PM_METRIC_BETWEEN_PRESENTS`.
    pub const BETWEEN_PRESENTS: Self = Self(78);
    /// `PM_METRIC_IN_PRESENT_API`.
    pub const IN_PRESENT_API: Self = Self(79);
    /// `PM_METRIC_BETWEEN_DISPLAY_CHANGE`.
    pub const BETWEEN_DISPLAY_CHANGE: Self = Self(80);
    /// `PM_METRIC_UNTIL_DISPLAYED`.
    pub const UNTIL_DISPLAYED: Self = Self(81);
    /// `PM_METRIC_RENDER_PRESENT_LATENCY`.
    pub const RENDER_PRESENT_LATENCY: Self = Self(82);
    /// `PM_METRIC_BETWEEN_SIMULATION_START`.
    pub const BETWEEN_SIMULATION_START: Self = Self(83);
    /// `PM_METRIC_PC_LATENCY`.
    pub const PC_LATENCY: Self = Self(84);
    /// `PM_METRIC_DISPLAYED_FRAME_TIME`.
    pub const DISPLAYED_FRAME_TIME: Self = Self(85);
    /// `PM_METRIC_BETWEEN_APP_START`.
    pub const BETWEEN_APP_START: Self = Self(86);
    /// `PM_METRIC_PRESENTED_FRAME_TIME`.
    pub const PRESENTED_FRAME_TIME: Self = Self(87);
    /// `PM_METRIC_FLIP_DELAY`.
    pub const FLIP_DELAY: Self = Self(88);
    /// `PM_METRIC_PSO_COMPILE_COUNT`.
    pub const PSO_COMPILE_COUNT: Self = Self(89);
    /// `PM_METRIC_PSO_COMPILE_TIME`.
    pub const PSO_COMPILE_TIME: Self = Self(90);
    /// `PM_METRIC_PSO_COMPILE_BUSY_PERCENT`.
    pub const PSO_COMPILE_BUSY_PERCENT: Self = Self(91);
    /// `PM_METRIC_PROCESS_ID`.
    pub const PROCESS_ID: Self = Self(92);
    /// `PM_METRIC_SESSION_START_QPC`.
    pub const SESSION_START_QPC: Self = Self(93);
    /// `PM_METRIC_CPU_CORE_TEMPERATURE`.
    pub const CPU_CORE_TEMPERATURE: Self = Self(94);
    /// `PM_METRIC_COUNT_`.
    pub const COUNT: Self = Self(95);
}

/// C `PM_METRIC_TYPE` enum from `PresentMonAPI.h`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PmMetricType(pub i32);

impl PmMetricType {
    /// `PM_METRIC_TYPE_DYNAMIC`.
    pub const DYNAMIC: Self = Self(0);
    /// `PM_METRIC_TYPE_STATIC`.
    pub const STATIC: Self = Self(1);
    /// `PM_METRIC_TYPE_FRAME_EVENT`.
    pub const FRAME_EVENT: Self = Self(2);
    /// `PM_METRIC_TYPE_DYNAMIC_FRAME`.
    pub const DYNAMIC_FRAME: Self = Self(3);
}

/// C `PM_DEVICE_VENDOR` enum from `PresentMonAPI.h`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PmDeviceVendor(pub i32);

impl PmDeviceVendor {
    /// `PM_DEVICE_VENDOR_INTEL`.
    pub const INTEL: Self = Self(0);
    /// `PM_DEVICE_VENDOR_NVIDIA`.
    pub const NVIDIA: Self = Self(1);
    /// `PM_DEVICE_VENDOR_AMD`.
    pub const AMD: Self = Self(2);
    /// `PM_DEVICE_VENDOR_UNKNOWN`.
    pub const UNKNOWN: Self = Self(3);
}

/// C `PM_PRESENT_MODE` enum from `PresentMonAPI.h`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PmPresentMode(pub i32);

impl PmPresentMode {
    /// `PM_PRESENT_MODE_UNKNOWN`.
    pub const UNKNOWN: Self = Self(0);
    /// `PM_PRESENT_MODE_HARDWARE_LEGACY_FLIP`.
    pub const HARDWARE_LEGACY_FLIP: Self = Self(1);
    /// `PM_PRESENT_MODE_HARDWARE_LEGACY_COPY_TO_FRONT_BUFFER`.
    pub const HARDWARE_LEGACY_COPY_TO_FRONT_BUFFER: Self = Self(2);
    /// `PM_PRESENT_MODE_HARDWARE_INDEPENDENT_FLIP`.
    pub const HARDWARE_INDEPENDENT_FLIP: Self = Self(3);
    /// `PM_PRESENT_MODE_COMPOSED_FLIP`.
    pub const COMPOSED_FLIP: Self = Self(4);
    /// `PM_PRESENT_MODE_COMPOSED_COPY_WITH_GPU_GDI`.
    pub const COMPOSED_COPY_WITH_GPU_GDI: Self = Self(5);
    /// `PM_PRESENT_MODE_COMPOSED_COPY_WITH_CPU_GDI`.
    pub const COMPOSED_COPY_WITH_CPU_GDI: Self = Self(6);
    /// `PM_PRESENT_MODE_HARDWARE_COMPOSED_INDEPENDENT_FLIP` (`= 8` in `PresentMonAPI.h`).
    pub const HARDWARE_COMPOSED_INDEPENDENT_FLIP: Self = Self(8);
}

/// C `PM_UNIT` enum from `PresentMonAPI.h`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PmUnit(pub i32);

impl PmUnit {
    /// `PM_UNIT_DIMENSIONLESS`.
    pub const DIMENSIONLESS: Self = Self(0);
    /// `PM_UNIT_RATIO`.
    pub const RATIO: Self = Self(1);
    /// `PM_UNIT_BOOLEAN`.
    pub const BOOLEAN: Self = Self(2);
    /// `PM_UNIT_PERCENT`.
    pub const PERCENT: Self = Self(3);
    /// `PM_UNIT_FPS`.
    pub const FPS: Self = Self(4);
    /// `PM_UNIT_MICROSECONDS`.
    pub const MICROSECONDS: Self = Self(5);
    /// `PM_UNIT_MILLISECONDS`.
    pub const MILLISECONDS: Self = Self(6);
    /// `PM_UNIT_SECONDS`.
    pub const SECONDS: Self = Self(7);
    /// `PM_UNIT_MINUTES`.
    pub const MINUTES: Self = Self(8);
    /// `PM_UNIT_HOURS`.
    pub const HOURS: Self = Self(9);
    /// `PM_UNIT_MILLIWATTS`.
    pub const MILLIWATTS: Self = Self(10);
    /// `PM_UNIT_WATTS`.
    pub const WATTS: Self = Self(11);
    /// `PM_UNIT_KILOWATTS`.
    pub const KILOWATTS: Self = Self(12);
    /// `PM_UNIT_VERTICAL_BLANKS`.
    pub const VERTICAL_BLANKS: Self = Self(13);
    /// `PM_UNIT_MILLIVOLTS`.
    pub const MILLIVOLTS: Self = Self(14);
    /// `PM_UNIT_VOLTS`.
    pub const VOLTS: Self = Self(15);
    /// `PM_UNIT_HERTZ`.
    pub const HERTZ: Self = Self(16);
    /// `PM_UNIT_KILOHERTZ`.
    pub const KILOHERTZ: Self = Self(17);
    /// `PM_UNIT_MEGAHERTZ`.
    pub const MEGAHERTZ: Self = Self(18);
    /// `PM_UNIT_GIGAHERTZ`.
    pub const GIGAHERTZ: Self = Self(19);
    /// `PM_UNIT_CELSIUS`.
    pub const CELSIUS: Self = Self(20);
    /// `PM_UNIT_RPM`.
    pub const RPM: Self = Self(21);
    /// `PM_UNIT_BITS_PER_SECOND`.
    pub const BITS_PER_SECOND: Self = Self(22);
    /// `PM_UNIT_KILOBITS_PER_SECOND`.
    pub const KILOBITS_PER_SECOND: Self = Self(23);
    /// `PM_UNIT_MEGABITS_PER_SECOND`.
    pub const MEGABITS_PER_SECOND: Self = Self(24);
    /// `PM_UNIT_GIGABITS_PER_SECOND`.
    pub const GIGABITS_PER_SECOND: Self = Self(25);
    /// `PM_UNIT_BYTES`.
    pub const BYTES: Self = Self(26);
    /// `PM_UNIT_KILOBYTES`.
    pub const KILOBYTES: Self = Self(27);
    /// `PM_UNIT_MEGABYTES`.
    pub const MEGABYTES: Self = Self(28);
    /// `PM_UNIT_GIGABYTES`.
    pub const GIGABYTES: Self = Self(29);
    /// `PM_UNIT_QPC`.
    pub const QPC: Self = Self(30);
}

/// C `PM_STAT` enum from `PresentMonAPI.h`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PmStat(pub i32);

impl PmStat {
    /// `PM_STAT_NONE`.
    pub const NONE: Self = Self(0);
    /// `PM_STAT_AVG`.
    pub const AVG: Self = Self(1);
    /// `PM_STAT_PERCENTILE_99`.
    pub const PERCENTILE_99: Self = Self(2);
    /// `PM_STAT_PERCENTILE_95`.
    pub const PERCENTILE_95: Self = Self(3);
    /// `PM_STAT_PERCENTILE_90`.
    pub const PERCENTILE_90: Self = Self(4);
    /// `PM_STAT_PERCENTILE_01`.
    pub const PERCENTILE_01: Self = Self(5);
    /// `PM_STAT_PERCENTILE_05`.
    pub const PERCENTILE_05: Self = Self(6);
    /// `PM_STAT_PERCENTILE_10`.
    pub const PERCENTILE_10: Self = Self(7);
    /// `PM_STAT_MAX`.
    pub const MAX: Self = Self(8);
    /// `PM_STAT_MIN`.
    pub const MIN: Self = Self(9);
    /// `PM_STAT_MID_POINT`.
    pub const MID_POINT: Self = Self(10);
    /// `PM_STAT_MID_LERP`.
    pub const MID_LERP: Self = Self(11);
    /// `PM_STAT_NEWEST_POINT`.
    pub const NEWEST_POINT: Self = Self(12);
    /// `PM_STAT_OLDEST_POINT`.
    pub const OLDEST_POINT: Self = Self(13);
    /// `PM_STAT_COUNT`.
    pub const COUNT: Self = Self(14);
    /// `PM_STAT_NON_ZERO_AVG`.
    pub const NON_ZERO_AVG: Self = Self(15);
}

/// C `PM_DATA_TYPE` enum from `PresentMonAPI.h`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PmDataType(pub i32);

impl PmDataType {
    /// `PM_DATA_TYPE_DOUBLE`.
    pub const DOUBLE: Self = Self(0);
    /// `PM_DATA_TYPE_INT32`.
    pub const INT32: Self = Self(1);
    /// `PM_DATA_TYPE_UINT32`.
    pub const UINT32: Self = Self(2);
    /// `PM_DATA_TYPE_ENUM`.
    pub const ENUM: Self = Self(3);
    /// `PM_DATA_TYPE_STRING`.
    pub const STRING: Self = Self(4);
    /// `PM_DATA_TYPE_UINT64`.
    pub const UINT64: Self = Self(5);
    /// `PM_DATA_TYPE_BOOL`.
    pub const BOOL: Self = Self(6);
    /// `PM_DATA_TYPE_VOID`.
    pub const VOID: Self = Self(7);
}

/// C `PM_GRAPHICS_RUNTIME` enum from `PresentMonAPI.h`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PmGraphicsRuntime(pub i32);

impl PmGraphicsRuntime {
    /// `PM_GRAPHICS_RUNTIME_UNKNOWN`.
    pub const UNKNOWN: Self = Self(0);
    /// `PM_GRAPHICS_RUNTIME_DXGI`.
    pub const DXGI: Self = Self(1);
    /// `PM_GRAPHICS_RUNTIME_D3D9`.
    pub const D3D9: Self = Self(2);
}

/// C `PM_FRAME_TYPE` enum from `PresentMonAPI.h`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PmFrameType(pub i32);

impl PmFrameType {
    /// `PM_FRAME_TYPE_NOT_SET`.
    pub const NOT_SET: Self = Self(0);
    /// `PM_FRAME_TYPE_UNSPECIFIED`.
    pub const UNSPECIFIED: Self = Self(1);
    /// `PM_FRAME_TYPE_APPLICATION`.
    pub const APPLICATION: Self = Self(2);
    /// `PM_FRAME_TYPE_REPEATED`.
    pub const REPEATED: Self = Self(3);
    /// `PM_FRAME_TYPE_INTEL_XEFG` (`= 50`).
    pub const INTEL_XEFG: Self = Self(50);
    /// `PM_FRAME_TYPE_AMD_AFMF` (`= 100`).
    pub const AMD_AFMF: Self = Self(100);
}

/// C `PM_DEVICE_TYPE` enum from `PresentMonAPI.h`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PmDeviceType(pub i32);

impl PmDeviceType {
    /// `PM_DEVICE_TYPE_INDEPENDENT`.
    pub const INDEPENDENT: Self = Self(0);
    /// `PM_DEVICE_TYPE_GRAPHICS_ADAPTER`.
    pub const GRAPHICS_ADAPTER: Self = Self(1);
    /// `PM_DEVICE_TYPE_SYSTEM`.
    pub const SYSTEM: Self = Self(2);
}

/// C `PM_METRIC_AVAILABILITY` enum from `PresentMonAPI.h`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PmMetricAvailability(pub i32);

impl PmMetricAvailability {
    /// `PM_METRIC_AVAILABILITY_AVAILABLE`.
    pub const AVAILABLE: Self = Self(0);
    /// `PM_METRIC_AVAILABILITY_UNAVAILABLE`.
    pub const UNAVAILABLE: Self = Self(1);
    /// `PM_METRIC_AVAILABILITY_NOT_EXPORTED_BY_SOURCE`.
    pub const NOT_EXPORTED_BY_SOURCE: Self = Self(2);
    /// `PM_METRIC_AVAILABILITY_NOT_SUPPORTED_BY_DEVICE`.
    pub const NOT_SUPPORTED_BY_DEVICE: Self = Self(3);
    /// `PM_METRIC_AVAILABILITY_NOT_IMPLEMENTED_BY_PRESENTMON`.
    pub const NOT_IMPLEMENTED_BY_PRESENTMON: Self = Self(4);
}

/// C `PM_ENUM` enum from `PresentMonAPI.h`.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PmEnum(pub i32);

impl PmEnum {
    /// `PM_ENUM_STATUS`.
    pub const STATUS: Self = Self(0);
    /// `PM_ENUM_METRIC`.
    pub const METRIC: Self = Self(1);
    /// `PM_ENUM_METRIC_TYPE`.
    pub const METRIC_TYPE: Self = Self(2);
    /// `PM_ENUM_DEVICE_VENDOR`.
    pub const DEVICE_VENDOR: Self = Self(3);
    /// `PM_ENUM_PRESENT_MODE`.
    pub const PRESENT_MODE: Self = Self(4);
    /// `PM_ENUM_UNIT`.
    pub const UNIT: Self = Self(5);
    /// `PM_ENUM_STAT`.
    pub const STAT: Self = Self(6);
    /// `PM_ENUM_DATA_TYPE`.
    pub const DATA_TYPE: Self = Self(7);
    /// `PM_ENUM_GRAPHICS_RUNTIME`.
    pub const GRAPHICS_RUNTIME: Self = Self(8);
    /// `PM_ENUM_FRAME_TYPE`.
    pub const FRAME_TYPE: Self = Self(9);
    /// `PM_ENUM_DEVICE_TYPE`.
    pub const DEVICE_TYPE: Self = Self(10);
    /// `PM_ENUM_METRIC_AVAILABILITY`.
    pub const METRIC_AVAILABILITY: Self = Self(11);
    /// `PM_ENUM_NULL_ENUM`.
    pub const NULL_ENUM: Self = Self(12);
}

/// C `PM_INTROSPECTION_STRING`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PmIntrospectionString {
    /// Null-terminated UTF-8/ASCII string pointer.
    pub p_data: *const c_char,
}

/// C `PM_INTROSPECTION_OBJARRAY`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PmIntrospectionObjArray {
    /// Array of pointers to element objects.
    pub p_data: *const *const c_void,
    /// Number of pointers in `p_data`.
    pub size: usize,
}

/// C `PM_INTROSPECTION_ENUM_KEY`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PmIntrospectionEnumKey {
    /// Parent enum identifier.
    pub enum_id: PmEnum,
    /// Numeric value of the enum key.
    pub id: i32,
    /// C symbol name.
    pub p_symbol: *const PmIntrospectionString,
    /// Display name.
    pub p_name: *const PmIntrospectionString,
    /// Short display name.
    pub p_short_name: *const PmIntrospectionString,
    /// Human-readable description.
    pub p_description: *const PmIntrospectionString,
}

/// C `PM_INTROSPECTION_ENUM`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PmIntrospectionEnum {
    /// Enum identifier.
    pub id: PmEnum,
    /// C symbol name.
    pub p_symbol: *const PmIntrospectionString,
    /// Human-readable description.
    pub p_description: *const PmIntrospectionString,
    /// Array of [`PmIntrospectionEnumKey`] pointers.
    pub p_keys: *const PmIntrospectionObjArray,
}

/// C `PM_INTROSPECTION_DEVICE_LUID`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PmIntrospectionDeviceLuid {
    /// Raw LUID bytes (8 bytes on Windows: `LowPart: u32`, `HighPart: i32`).
    pub p_data: *const u8,
    /// Byte length of `p_data`.
    pub size: u32,
}

/// C `PM_INTROSPECTION_DEVICE`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PmIntrospectionDevice {
    /// `PresentMon` device ID (`0` for independent/universal metrics).
    pub id: u32,
    /// Device category.
    pub device_type: PmDeviceType,
    /// Hardware vendor.
    pub vendor: PmDeviceVendor,
    /// Human-readable device name.
    pub p_name: *const PmIntrospectionString,
    /// Optional LUID descriptor.
    pub p_luid: *const PmIntrospectionDeviceLuid,
}

/// C `PM_INTROSPECTION_DEVICE_METRIC_INFO`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PmIntrospectionDeviceMetricInfo {
    /// Device ID that this availability record describes.
    pub device_id: u32,
    /// Whether this metric is available on `device_id`.
    pub availability: PmMetricAvailability,
    /// Array element count (`1` for scalar metrics).
    pub array_size: u32,
}

/// C `PM_INTROSPECTION_DATA_TYPE_INFO`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PmIntrospectionDataTypeInfo {
    /// Data type when polled via dynamic/static query.
    pub polled_type: PmDataType,
    /// Data type when consumed from a frame query.
    pub frame_type: PmDataType,
    /// Associated enum ID when data type is [`PmDataType::ENUM`].
    pub enum_id: PmEnum,
}

/// C `PM_INTROSPECTION_STAT_INFO`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PmIntrospectionStatInfo {
    /// Supported statistic mode.
    pub stat: PmStat,
}

/// C `PM_INTROSPECTION_METRIC`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PmIntrospectionMetric {
    /// Metric identifier.
    pub id: PmMetric,
    /// Metric category (dynamic, static, frame event, or dynamic frame).
    pub metric_type: PmMetricType,
    /// Native unit reported in blobs.
    pub unit: PmUnit,
    /// Preferred display unit hint.
    pub preferred_unit_hint: PmUnit,
    /// Data type descriptor.
    pub p_type_info: *const PmIntrospectionDataTypeInfo,
    /// Supported statistics array.
    pub p_stat_info: *const PmIntrospectionObjArray,
    /// Per-device availability array.
    pub p_device_metric_info: *const PmIntrospectionObjArray,
}

/// C `PM_INTROSPECTION_UNIT`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PmIntrospectionUnit {
    /// Unit identifier.
    pub id: PmUnit,
    /// Base unit identifier.
    pub base_unit_id: PmUnit,
    /// Conversion scale factor relative to `base_unit_id`.
    pub scale: f64,
}

/// C `PM_INTROSPECTION_ROOT`.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct PmIntrospectionRoot {
    /// Array of [`PmIntrospectionMetric`] pointers.
    pub p_metrics: *const PmIntrospectionObjArray,
    /// Array of [`PmIntrospectionEnum`] pointers.
    pub p_enums: *const PmIntrospectionObjArray,
    /// Array of [`PmIntrospectionDevice`] pointers.
    pub p_devices: *const PmIntrospectionObjArray,
    /// Array of [`PmIntrospectionUnit`] pointers.
    pub p_units: *const PmIntrospectionObjArray,
}

/// C `PM_QUERY_ELEMENT` (32 bytes on x86_64 Windows).
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PmQueryElement {
    /// Metric to query.
    pub metric: PmMetric,
    /// Statistic aggregation mode (`PM_STAT_NONE` for frame queries).
    pub stat: PmStat,
    /// Target device ID (`0` for device-independent metrics).
    pub device_id: u32,
    /// Element index for array metrics (`0` for scalar metrics).
    pub array_index: u32,
    /// Output byte offset filled by `pmRegisterDynamicQuery` / `pmRegisterFrameQuery`.
    pub data_offset: u64,
    /// Output byte size filled by `pmRegisterDynamicQuery` / `pmRegisterFrameQuery`.
    pub data_size: u64,
}

impl PmQueryElement {
    /// Builds a query element with zeroed output offset/size fields ready for registration.
    #[must_use]
    pub const fn new(metric: PmMetric, stat: PmStat, device_id: u32, array_index: u32) -> Self {
        Self {
            metric,
            stat,
            device_id,
            array_index,
            data_offset: 0,
            data_size: 0,
        }
    }
}

/// C `PM_VERSION` (40 bytes on x86_64 Windows).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PmVersion {
    /// Major API version.
    pub major: u16,
    /// Minor API version.
    pub minor: u16,
    /// Patch API version.
    pub patch: u16,
    /// Null-terminated version tag string (22 bytes).
    pub tag: [c_char; 22],
    /// Null-terminated short git commit hash (8 bytes).
    pub hash: [c_char; 8],
    /// Null-terminated build config tag (4 bytes).
    pub config: [c_char; 4],
}

impl PmVersion {
    /// Formats a clean semantic version string (e.g., `3.4.0` or `3.4.0-tag`).
    #[must_use]
    pub fn display_string(&self) -> String {
        let tag = fixed_c_char_array_to_string(&self.tag);
        if tag.is_empty() {
            format!("{}.{}.{}", self.major, self.minor, self.patch)
        } else {
            format!("{}.{}.{}-{tag}", self.major, self.minor, self.patch)
        }
    }
}

impl fmt::Display for PmVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display_string())
    }
}

fn fixed_c_char_array_to_string(buf: &[c_char]) -> String {
    let bytes: Vec<u8> = buf
        .iter()
        .take_while(|&&c| c != 0)
        .map(|&c| u8::from_ne_bytes(c.to_ne_bytes()))
        .collect();
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

/// Opaque C `PM_SESSION` marker type.
#[repr(C)]
pub struct PmSessionOpaque {
    _private: [u8; 0],
}

/// Opaque C `PM_DYNAMIC_QUERY` marker type.
#[repr(C)]
pub struct PmDynamicQueryOpaque {
    _private: [u8; 0],
}

/// Opaque C `PM_FRAME_QUERY` marker type.
#[repr(C)]
pub struct PmFrameQueryOpaque {
    _private: [u8; 0],
}

/// Raw C `PM_SESSION_HANDLE`.
pub type PmSessionHandle = *mut PmSessionOpaque;
/// Raw C `PM_DYNAMIC_QUERY_HANDLE`.
pub type PmDynamicQueryHandle = *mut PmDynamicQueryOpaque;
/// Raw C `PM_FRAME_QUERY_HANDLE`.
pub type PmFrameQueryHandle = *mut PmFrameQueryOpaque;

/// Function pointer types matching `PresentMonAPI.h` `extern "C"` declarations.
pub type FnPmOpenSession = unsafe extern "C" fn(p_handle: *mut PmSessionHandle) -> PmStatus;
/// Function pointer for `pmOpenSessionWithPipe`.
pub type FnPmOpenSessionWithPipe = unsafe extern "C" fn(
    p_handle: *mut PmSessionHandle,
    control_pipe_name: *const c_char,
) -> PmStatus;
/// Function pointer for `pmCloseSession`.
pub type FnPmCloseSession = unsafe extern "C" fn(handle: PmSessionHandle) -> PmStatus;
/// Function pointer for `pmStartTrackingProcess`.
pub type FnPmStartTrackingProcess =
    unsafe extern "C" fn(handle: PmSessionHandle, process_id: u32) -> PmStatus;
/// Function pointer for `pmStopTrackingProcess`.
pub type FnPmStopTrackingProcess =
    unsafe extern "C" fn(handle: PmSessionHandle, process_id: u32) -> PmStatus;
/// Function pointer for `pmGetIntrospectionRoot`.
pub type FnPmGetIntrospectionRoot = unsafe extern "C" fn(
    handle: PmSessionHandle,
    pp_root: *mut *const PmIntrospectionRoot,
) -> PmStatus;
/// Function pointer for `pmFreeIntrospectionRoot`.
pub type FnPmFreeIntrospectionRoot =
    unsafe extern "C" fn(p_root: *const PmIntrospectionRoot) -> PmStatus;
/// Function pointer for `pmSetTelemetryPollingPeriod`.
pub type FnPmSetTelemetryPollingPeriod =
    unsafe extern "C" fn(handle: PmSessionHandle, reserved: u32, time_ms: u32) -> PmStatus;
/// Function pointer for `pmSetEtwFlushPeriod`.
pub type FnPmSetEtwFlushPeriod =
    unsafe extern "C" fn(handle: PmSessionHandle, period_ms: u32) -> PmStatus;
/// Function pointer for `pmFlushFrames`.
pub type FnPmFlushFrames =
    unsafe extern "C" fn(handle: PmSessionHandle, process_id: u32) -> PmStatus;
/// Function pointer for `pmRegisterDynamicQuery`.
pub type FnPmRegisterDynamicQuery = unsafe extern "C" fn(
    session_handle: PmSessionHandle,
    p_handle: *mut PmDynamicQueryHandle,
    p_elements: *mut PmQueryElement,
    num_elements: u64,
    window_size_ms: f64,
    metric_offset_ms: f64,
) -> PmStatus;
/// Function pointer for `pmFreeDynamicQuery`.
pub type FnPmFreeDynamicQuery = unsafe extern "C" fn(handle: PmDynamicQueryHandle) -> PmStatus;
/// Function pointer for `pmPollDynamicQuery`.
pub type FnPmPollDynamicQuery = unsafe extern "C" fn(
    handle: PmDynamicQueryHandle,
    process_id: u32,
    p_blob: *mut u8,
    num_swap_chains: *mut u32,
) -> PmStatus;
/// Function pointer for `pmPollStaticQuery`.
pub type FnPmPollStaticQuery = unsafe extern "C" fn(
    session_handle: PmSessionHandle,
    p_element: *const PmQueryElement,
    process_id: u32,
    p_blob: *mut u8,
) -> PmStatus;
/// Function pointer for `pmRegisterFrameQuery`.
pub type FnPmRegisterFrameQuery = unsafe extern "C" fn(
    session_handle: PmSessionHandle,
    p_handle: *mut PmFrameQueryHandle,
    p_elements: *mut PmQueryElement,
    num_elements: u64,
    p_blob_size: *mut u32,
) -> PmStatus;
/// Function pointer for `pmConsumeFrames`.
pub type FnPmConsumeFrames = unsafe extern "C" fn(
    handle: PmFrameQueryHandle,
    process_id: u32,
    p_blobs: *mut u8,
    p_num_frames_to_read: *mut u32,
) -> PmStatus;
/// Function pointer for `pmFreeFrameQuery`.
pub type FnPmFreeFrameQuery = unsafe extern "C" fn(handle: PmFrameQueryHandle) -> PmStatus;
/// Function pointer for `pmGetApiVersion`.
pub type FnPmGetApiVersion = unsafe extern "C" fn(p_version: *mut PmVersion) -> PmStatus;

/// Reads a nullable `PM_INTROSPECTION_STRING` pointer into an owned UTF-8 [`String`].
///
/// # Safety
///
/// `ptr` must either be null or point to a valid `PM_INTROSPECTION_STRING` owned by a live
/// `PM_INTROSPECTION_ROOT`, whose inner `p_data` is either null or a valid null-terminated C string.
#[must_use]
#[allow(unsafe_code)]
pub unsafe fn read_introspection_string(ptr: *const PmIntrospectionString) -> Option<String> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: Caller guarantees `ptr` points to a valid `PM_INTROSPECTION_STRING`.
    let inner = unsafe { (*ptr).p_data };
    if inner.is_null() {
        return None;
    }
    // SAFETY: Caller guarantees `inner` points to a valid null-terminated C string.
    let cstr = unsafe { CStr::from_ptr(inner) };
    let text = cstr.to_string_lossy().trim().to_owned();
    if text.is_empty() { None } else { Some(text) }
}

/// Dynamically loaded `PresentMon` SDK v2 C API function table.
///
/// Keeps the underlying `DLL` loaded for the lifetime of this struct. All function pointers
/// remain valid until this struct is dropped.
#[cfg(windows)]
pub struct PresentMonApi {
    _library: libloading::Library,
    /// `pmOpenSession`.
    pub open_session: FnPmOpenSession,
    /// `pmOpenSessionWithPipe`.
    pub open_session_with_pipe: FnPmOpenSessionWithPipe,
    /// `pmCloseSession`.
    pub close_session: FnPmCloseSession,
    /// `pmStartTrackingProcess`.
    pub start_tracking_process: FnPmStartTrackingProcess,
    /// `pmStopTrackingProcess`.
    pub stop_tracking_process: FnPmStopTrackingProcess,
    /// `pmGetIntrospectionRoot`.
    pub get_introspection_root: FnPmGetIntrospectionRoot,
    /// `pmFreeIntrospectionRoot`.
    pub free_introspection_root: FnPmFreeIntrospectionRoot,
    /// `pmSetTelemetryPollingPeriod`.
    pub set_telemetry_polling_period: FnPmSetTelemetryPollingPeriod,
    /// `pmSetEtwFlushPeriod`.
    pub set_etw_flush_period: FnPmSetEtwFlushPeriod,
    /// `pmFlushFrames`.
    pub flush_frames: FnPmFlushFrames,
    /// `pmRegisterDynamicQuery`.
    pub register_dynamic_query: FnPmRegisterDynamicQuery,
    /// `pmFreeDynamicQuery`.
    pub free_dynamic_query: FnPmFreeDynamicQuery,
    /// `pmPollDynamicQuery`.
    pub poll_dynamic_query: FnPmPollDynamicQuery,
    /// `pmPollStaticQuery`.
    pub poll_static_query: FnPmPollStaticQuery,
    /// `pmRegisterFrameQuery`.
    pub register_frame_query: FnPmRegisterFrameQuery,
    /// `pmConsumeFrames`.
    pub consume_frames: FnPmConsumeFrames,
    /// `pmFreeFrameQuery`.
    pub free_frame_query: FnPmFreeFrameQuery,
    /// `pmGetApiVersion`.
    pub get_api_version: FnPmGetApiVersion,
}

#[cfg(windows)]
impl fmt::Debug for PresentMonApi {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("PresentMonApi").finish_non_exhaustive()
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
impl PresentMonApi {
    /// Loads `PresentMonAPI2.dll` (or `PresentMonAPI2Loader.dll`) from `dll_path` and resolves
    /// all required `pm*` symbols.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::DllLoad`] if the library cannot be opened or any required export
    /// is missing.
    pub fn load(dll_path: impl AsRef<Path>) -> Result<Self, CollectorError> {
        let path_ref = dll_path.as_ref();
        let path_display = path_ref.display().to_string();

        // SAFETY: `dll_path` points to the Intel PresentMon SDK v2 C API DLL (`PresentMonAPI2.dll`
        // or `PresentMonAPI2Loader.dll`), which exposes standard `extern "C"` entry points.
        let library =
            unsafe { libloading::Library::new(path_ref) }.map_err(|e| CollectorError::DllLoad {
                path: path_display.clone(),
                message: e.to_string(),
            })?;

        let load_sym = |name: &'static [u8]| -> Result<*const c_void, CollectorError> {
            // SAFETY: `library` is valid and remains alive inside `PresentMonApi`; symbol bytes
            // are null-terminated ASCII names matching `PresentMonAPI.h`.
            let sym: libloading::Symbol<'_, *const c_void> =
                unsafe { library.get(name) }.map_err(|e| CollectorError::DllLoad {
                    path: path_display.clone(),
                    message: format!(
                        "missing symbol `{}`: {e}",
                        String::from_utf8_lossy(name).trim_end_matches('\0')
                    ),
                })?;
            Ok(*sym)
        };

        // Helper macro to transmute resolved raw symbol pointers to exact `extern "C"` fn types.
        macro_rules! resolve {
            ($sym:literal, $ty:ty) => {{
                let ptr = load_sym($sym)?;
                // SAFETY: The symbol name and `extern "C"` signature are verified verbatim against
                // `PresentMonAPI.h` (API v3.4), and `_library` outlives every copied function pointer.
                unsafe { std::mem::transmute::<*const c_void, $ty>(ptr) }
            }};
        }

        let open_session = resolve!(b"pmOpenSession\0", FnPmOpenSession);
        let open_session_with_pipe = resolve!(b"pmOpenSessionWithPipe\0", FnPmOpenSessionWithPipe);
        let close_session = resolve!(b"pmCloseSession\0", FnPmCloseSession);
        let start_tracking_process =
            resolve!(b"pmStartTrackingProcess\0", FnPmStartTrackingProcess);
        let stop_tracking_process = resolve!(b"pmStopTrackingProcess\0", FnPmStopTrackingProcess);
        let get_introspection_root =
            resolve!(b"pmGetIntrospectionRoot\0", FnPmGetIntrospectionRoot);
        let free_introspection_root =
            resolve!(b"pmFreeIntrospectionRoot\0", FnPmFreeIntrospectionRoot);
        let set_telemetry_polling_period = resolve!(
            b"pmSetTelemetryPollingPeriod\0",
            FnPmSetTelemetryPollingPeriod
        );
        let set_etw_flush_period = resolve!(b"pmSetEtwFlushPeriod\0", FnPmSetEtwFlushPeriod);
        let flush_frames = resolve!(b"pmFlushFrames\0", FnPmFlushFrames);
        let register_dynamic_query =
            resolve!(b"pmRegisterDynamicQuery\0", FnPmRegisterDynamicQuery);
        let free_dynamic_query = resolve!(b"pmFreeDynamicQuery\0", FnPmFreeDynamicQuery);
        let poll_dynamic_query = resolve!(b"pmPollDynamicQuery\0", FnPmPollDynamicQuery);
        let poll_static_query = resolve!(b"pmPollStaticQuery\0", FnPmPollStaticQuery);
        let register_frame_query = resolve!(b"pmRegisterFrameQuery\0", FnPmRegisterFrameQuery);
        let consume_frames = resolve!(b"pmConsumeFrames\0", FnPmConsumeFrames);
        let free_frame_query = resolve!(b"pmFreeFrameQuery\0", FnPmFreeFrameQuery);
        let get_api_version = resolve!(b"pmGetApiVersion\0", FnPmGetApiVersion);

        Ok(Self {
            _library: library,
            open_session,
            open_session_with_pipe,
            close_session,
            start_tracking_process,
            stop_tracking_process,
            get_introspection_root,
            free_introspection_root,
            set_telemetry_polling_period,
            set_etw_flush_period,
            flush_frames,
            register_dynamic_query,
            free_dynamic_query,
            poll_dynamic_query,
            poll_static_query,
            register_frame_query,
            consume_frames,
            free_frame_query,
            get_api_version,
        })
    }

    /// Queries the `PresentMon` API version exported by the loaded `DLL` (`pmGetApiVersion`).
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::PresentMon`] if `pmGetApiVersion` fails.
    pub fn api_version(&self) -> Result<PmVersion, CollectorError> {
        let mut ver = PmVersion::default();
        // SAFETY: `ver` is a valid, aligned, writable `PmVersion` stack struct matching `PM_VERSION`.
        let status = unsafe { (self.get_api_version)(&raw mut ver) };
        status.check("pmGetApiVersion")?;
        Ok(ver)
    }
}

/// Non-Windows stub for [`PresentMonApi`].
#[cfg(not(windows))]
#[derive(Debug)]
pub struct PresentMonApi;

#[cfg(not(windows))]
impl PresentMonApi {
    /// Unsupported on non-Windows targets.
    ///
    /// # Errors
    ///
    /// Always returns [`CollectorError::UnsupportedPlatform`].
    pub fn load(_dll_path: impl AsRef<Path>) -> Result<Self, CollectorError> {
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
}

#[cfg(test)]
mod tests {
    use std::mem::{align_of, offset_of, size_of};

    use super::*;

    #[test]
    fn ffi_struct_sizes_and_offsets_match_presentmon_api_header() {
        assert_eq!(size_of::<PmVersion>(), 40);
        assert_eq!(offset_of!(PmVersion, major), 0);
        assert_eq!(offset_of!(PmVersion, minor), 2);
        assert_eq!(offset_of!(PmVersion, patch), 4);
        assert_eq!(offset_of!(PmVersion, tag), 6);
        assert_eq!(offset_of!(PmVersion, hash), 28);
        assert_eq!(offset_of!(PmVersion, config), 36);

        assert_eq!(size_of::<PmQueryElement>(), 32);
        assert_eq!(align_of::<PmQueryElement>(), 8);
        assert_eq!(offset_of!(PmQueryElement, metric), 0);
        assert_eq!(offset_of!(PmQueryElement, stat), 4);
        assert_eq!(offset_of!(PmQueryElement, device_id), 8);
        assert_eq!(offset_of!(PmQueryElement, array_index), 12);
        assert_eq!(offset_of!(PmQueryElement, data_offset), 16);
        assert_eq!(offset_of!(PmQueryElement, data_size), 24);

        assert_eq!(size_of::<PmIntrospectionDeviceMetricInfo>(), 12);
        assert_eq!(size_of::<PmIntrospectionDataTypeInfo>(), 12);
        assert_eq!(size_of::<PmIntrospectionStatInfo>(), 4);
        assert_eq!(size_of::<PmIntrospectionUnit>(), 16);
    }

    #[test]
    fn ffi_enum_discriminants_match_presentmon_api_v3_4_header() {
        // PM_STATUS
        assert_eq!(PmStatus::SUCCESS.0, 0);
        assert_eq!(PmStatus::INVALID_PID.0, 6);
        assert_eq!(PmStatus::PIPE_ERROR.0, 12);
        assert_eq!(PmStatus::QUERY_MALFORMED.0, 21);
        assert_eq!(PmStatus::FEATURE_DISABLED.0, 23);

        // PM_METRIC key frame & GPU telemetry values
        assert_eq!(PmMetric::APPLICATION.0, 0);
        assert_eq!(PmMetric::CPU_START_QPC.0, 7);
        assert_eq!(PmMetric::CPU_BUSY.0, 9);
        assert_eq!(PmMetric::CPU_WAIT.0, 10);
        assert_eq!(PmMetric::GPU_BUSY.0, 14);
        assert_eq!(PmMetric::DROPPED_FRAMES.0, 16);
        assert_eq!(PmMetric::PRESENT_MODE.0, 20);
        assert_eq!(PmMetric::GPU_SUSTAINED_POWER_LIMIT.0, 26);
        assert_eq!(PmMetric::GPU_POWER.0, 27);
        assert_eq!(PmMetric::GPU_FREQUENCY.0, 29);
        assert_eq!(PmMetric::GPU_TEMPERATURE.0, 30);
        assert_eq!(PmMetric::GPU_POWER_LIMITED.0, 35);
        assert_eq!(PmMetric::GPU_TEMPERATURE_LIMITED.0, 36);
        assert_eq!(PmMetric::GPU_MEM_SIZE.0, 45);
        assert_eq!(PmMetric::GPU_MEM_USED.0, 46);
        assert_eq!(PmMetric::GPU_MEM_UTILIZATION.0, 47);
        assert_eq!(PmMetric::FRAME_TYPE.0, 63);
        assert_eq!(PmMetric::GPU_EFFECTIVE_FREQUENCY.0, 68);
        assert_eq!(PmMetric::PRESENT_START_QPC.0, 77);
        assert_eq!(PmMetric::BETWEEN_PRESENTS.0, 78);
        assert_eq!(PmMetric::BETWEEN_DISPLAY_CHANGE.0, 80);
        assert_eq!(PmMetric::PROCESS_ID.0, 92);
        assert_eq!(PmMetric::COUNT.0, 95);

        // PM_PRESENT_MODE (note gap at 7)
        assert_eq!(PmPresentMode::UNKNOWN.0, 0);
        assert_eq!(PmPresentMode::HARDWARE_INDEPENDENT_FLIP.0, 3);
        assert_eq!(PmPresentMode::COMPOSED_COPY_WITH_CPU_GDI.0, 6);
        assert_eq!(PmPresentMode::HARDWARE_COMPOSED_INDEPENDENT_FLIP.0, 8);

        // PM_FRAME_TYPE
        assert_eq!(PmFrameType::NOT_SET.0, 0);
        assert_eq!(PmFrameType::APPLICATION.0, 2);
        assert_eq!(PmFrameType::REPEATED.0, 3);
        assert_eq!(PmFrameType::INTEL_XEFG.0, 50);
        assert_eq!(PmFrameType::AMD_AFMF.0, 100);
    }

    #[cfg(windows)]
    #[test]
    fn dynamically_loads_local_presentmon_api2_dll_and_reads_version() {
        let workspace_root = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(Path::parent)
            .expect("workspace root");
        let dll_path = workspace_root
            .join("third_party")
            .join("presentmon-sdk")
            .join("PresentMonAPI2.dll");

        if !dll_path.is_file() {
            // Skip gracefully on CI hosts without vendored third_party binaries.
            return;
        }

        let api = PresentMonApi::load(&dll_path).expect("PresentMonAPI2.dll loads cleanly");
        let ver = api.api_version().expect("pmGetApiVersion succeeds");
        assert_eq!(ver.major, PM_API_VERSION_MAJOR);
        assert_eq!(ver.minor, PM_API_VERSION_MINOR);
        assert_ne!(ver.display_string(), "");
    }

    #[test]
    #[allow(unsafe_code)]
    fn reads_introspection_string_safely() {
        let raw = c"NVIDIA GeForce RTX 4060";
        let pm_str = PmIntrospectionString {
            p_data: raw.as_ptr(),
        };
        // SAFETY: `pm_str` points to a valid static null-terminated C string.
        assert_eq!(
            unsafe { read_introspection_string(&raw const pm_str) }.as_deref(),
            Some("NVIDIA GeForce RTX 4060")
        );
        // SAFETY: Null pointer is explicitly handled by `read_introspection_string`.
        assert_eq!(unsafe { read_introspection_string(std::ptr::null()) }, None);
    }
}
