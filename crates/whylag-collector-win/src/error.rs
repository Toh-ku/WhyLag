//! Structured error types for `whylag-collector-win`.

use thiserror::Error;

/// Errors produced by Windows native telemetry collectors.
#[derive(Debug, Error)]
pub enum CollectorError {
    /// A Win32 API call returned an error.
    #[error("Win32 API `{api}` failed: {message}")]
    Win32 {
        /// Name of the Win32 function that failed.
        api: &'static str,
        /// Formatted system error message.
        message: String,
    },

    /// A `PDH` API call returned a non-success status code.
    #[error("PDH API `{api}` failed with status 0x{status:08X}")]
    Pdh {
        /// Name of the `PDH` function that failed.
        api: &'static str,
        /// Raw `PDH_STATUS` code.
        status: u32,
    },

    /// A Windows Native API (`ntdll`) call returned an unexpected `NTSTATUS`.
    #[error("NT API `{api}` failed with status 0x{status:08X}")]
    NtStatus {
        /// Name of the NT function that failed.
        api: &'static str,
        /// Raw `NTSTATUS` code.
        status: u32,
    },

    /// Loading a `PresentMon` dynamic library or resolving one of its exported symbols failed.
    #[error("failed to load PresentMon library `{path}`: {message}")]
    DllLoad {
        /// Library path or module name that failed to load.
        path: String,
        /// Underlying loader error description.
        message: String,
    },

    /// A `PresentMon` C API call returned a non-success `PM_STATUS`.
    #[error("PresentMon API `{api}` failed with {status_name} ({status})")]
    PresentMon {
        /// Name of the `PresentMon` C API function that failed.
        api: &'static str,
        /// Raw `PM_STATUS` code.
        status: i32,
        /// Symbolic `PM_STATUS` name when recognized.
        status_name: &'static str,
    },

    /// Launching or handshaking with a private `PresentMonService.exe` instance failed.
    #[error("PresentMon private service error: {message}")]
    ServiceLaunch {
        /// Detailed reason for the failure.
        message: String,
    },

    /// Telemetry collection failed due to missing Windows privileges (Administrator or
    /// `Performance Log Users` membership required for ETW / `PresentMonService`).
    #[error("insufficient privileges for `{context}`: {detail}")]
    PermissionDenied {
        /// Operation that lacked privileges.
        context: &'static str,
        /// Human-readable remediation guidance.
        detail: String,
    },

    /// Schema validation or trace archive encoding failed.
    #[error("trace schema error: {0}")]
    Schema(#[from] whylag_schema::SchemaError),

    /// Filesystem I/O error while recording a trace archive.
    #[error("recorder I/O error: {0}")]
    Io(#[from] std::io::Error),

    /// Invalid configuration supplied by the caller (e.g. unsupported hotkey syntax).
    #[error("invalid configuration: {0}")]
    InvalidConfig(String),

    /// Attempted to invoke a Windows-only collector on a non-Windows target.
    #[error("collector is only supported on Windows")]
    UnsupportedPlatform,
}
