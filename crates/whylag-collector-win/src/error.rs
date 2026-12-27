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

    /// Attempted to invoke a Windows-only collector on a non-Windows target.
    #[error("collector is only supported on Windows")]
    UnsupportedPlatform,
}
