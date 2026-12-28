//! Read-only Windows process elevation detection and standard UAC (`runas`) relaunch.
//!
//! All Win32 FFI is isolated here so `apps/whylag-desktop` stays 100% free of `unsafe`.

use crate::error::CollectorError;

/// Returns `true` when the current process token is elevated (Administrator / High Integrity).
///
/// Always returns `false` on non-Windows platforms or if the token query fails.
#[must_use]
pub fn is_current_process_elevated() -> bool {
    #[cfg(windows)]
    {
        win_impl::is_elevated()
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// Launches a new elevated instance of the current executable via standard Windows UAC
/// (`ShellExecuteW` with the `"runas"` verb).
///
/// The caller should exit the current process only after this function returns `Ok(())`.
///
/// # Errors
///
/// Returns [`CollectorError::PermissionDenied`] if the user cancels the UAC prompt, or
/// [`CollectorError::Win32`] / [`CollectorError::Io`] on other launch failures.
pub fn relaunch_current_exe_elevated() -> Result<(), CollectorError> {
    #[cfg(windows)]
    {
        win_impl::relaunch_elevated()
    }
    #[cfg(not(windows))]
    {
        Err(CollectorError::UnsupportedPlatform)
    }
}

#[cfg(windows)]
mod win_impl {
    use std::ffi::OsStr;
    use std::mem::size_of;
    use std::os::windows::ffi::OsStrExt;

    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::Security::{
        GetTokenInformation, TOKEN_ELEVATION, TOKEN_QUERY, TokenElevation,
    };
    use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    use windows::core::{PCWSTR, w};

    use crate::error::CollectorError;

    struct OwnedHandle(HANDLE);

    impl Drop for OwnedHandle {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: Handle is uniquely owned and closed once on drop.
                let _ = unsafe { CloseHandle(self.0) };
            }
        }
    }

    #[allow(unsafe_code)]
    pub(super) fn is_elevated() -> bool {
        let mut token = HANDLE::default();
        // SAFETY: `GetCurrentProcess` returns a pseudo-handle; `token` is a valid stack out-ptr.
        if unsafe { OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token) }.is_err() {
            return false;
        }
        let owned = OwnedHandle(token);

        let mut elevation = TOKEN_ELEVATION::default();
        let mut returned_len = 0u32;
        #[allow(clippy::cast_possible_truncation)]
        let buf_len = size_of::<TOKEN_ELEVATION>() as u32;

        // SAFETY: `owned.0` is a valid token opened with `TOKEN_QUERY`; `elevation` matches
        // `TokenElevation` layout and size `buf_len`.
        let ok = unsafe {
            GetTokenInformation(
                owned.0,
                TokenElevation,
                Some((&raw mut elevation).cast()),
                buf_len,
                &raw mut returned_len,
            )
        };

        ok.is_ok() && elevation.TokenIsElevated != 0
    }

    #[allow(unsafe_code)]
    pub(super) fn relaunch_elevated() -> Result<(), CollectorError> {
        let exe_path = std::env::current_exe().map_err(CollectorError::Io)?;
        let cwd_path = std::env::current_dir().ok();

        let exe_wide = to_wide_null(exe_path.as_os_str());
        let cwd_wide = cwd_path.as_ref().map(|p| to_wide_null(p.as_os_str()));
        let cwd_pcwstr = cwd_wide
            .as_ref()
            .map_or(PCWSTR::null(), |buf| PCWSTR::from_raw(buf.as_ptr()));

        // SAFETY: All wide strings are NUL-terminated and live across the synchronous
        // `ShellExecuteW` call; `"runas"` invokes the standard Windows UAC consent prompt.
        let result = unsafe {
            ShellExecuteW(
                None,
                w!("runas"),
                PCWSTR::from_raw(exe_wide.as_ptr()),
                PCWSTR::null(),
                cwd_pcwstr,
                SW_SHOWNORMAL,
            )
        };

        // Per Win32 docs, return value > 32 indicates success; <= 32 is an error code.
        let code = result.0 as isize;
        if code > 32 {
            return Ok(());
        }
        if code == 5 || code == 1223 {
            return Err(CollectorError::PermissionDenied {
                context: "ShellExecuteW(runas)",
                detail: "已取消管理员权限授权（UAC 提权未通过）".to_owned(),
            });
        }
        Err(CollectorError::Win32 {
            api: "ShellExecuteW",
            message: format!("无法以管理员身份重启应用（错误码 {code}）"),
        })
    }

    fn to_wide_null(value: &OsStr) -> Vec<u16> {
        value.encode_wide().chain(std::iter::once(0)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn elevation_check_runs_without_panicking() {
        let _elevated = is_current_process_elevated();
    }
}
