//! Safe global hotkey registration backed strictly by Win32 `RegisterHotKey`.
//!
//! Per `WhyLag` architecture guardrails (`AGENTS.md` §5.2), low-level keyboard hooks
//! (`SetWindowsHookEx(WH_KEYBOARD_LL)`) are strictly forbidden.

use crate::error::CollectorError;

/// Win32 `MOD_ALT` flag.
pub const MOD_ALT_BIT: u32 = 0x0001;
/// Win32 `MOD_CONTROL` flag.
pub const MOD_CONTROL_BIT: u32 = 0x0002;
/// Win32 `MOD_SHIFT` flag.
pub const MOD_SHIFT_BIT: u32 = 0x0004;
/// Win32 `MOD_NOREPEAT` flag preventing held-key autorepeat floods.
pub const MOD_NOREPEAT_BIT: u32 = 0x4000;

/// Parsed global hotkey specification (`modifiers` + Win32 virtual-key code).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeySpec {
    /// Bitwise OR of `MOD_ALT_BIT`, `MOD_CONTROL_BIT`, `MOD_SHIFT_BIT`.
    pub modifiers: u32,
    /// Win32 virtual-key code (`VK_*`).
    pub vk: u32,
    /// Canonical user-facing shortcut string (e.g. `"F9"`, `"Ctrl+Shift+F9"`).
    pub label: String,
}

impl HotkeySpec {
    /// Parses a human-readable hotkey string such as `"F9"`, `"Ctrl+Shift+F9"`, or `"Alt+F10"`.
    ///
    /// Supported primary keys: `F1`–`F12`, `A`–`Z`, `0`–`9`, `Insert`, `Pause`, `ScrollLock`,
    /// `Home`, `End`. Non-function keys (`A`–`Z`, `0`–`9`) require at least one modifier
    /// (`Ctrl` / `Alt` / `Shift`) so they cannot hijack normal typing or game controls.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::InvalidConfig`] when the string is empty, contains unsupported
    /// keys, or specifies a plain alphanumeric key without modifiers.
    pub fn parse(input: &str) -> Result<Self, CollectorError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(CollectorError::InvalidConfig(
                "快捷键不能为空（建议使用 F9 或 Ctrl+Shift+F9）".to_owned(),
            ));
        }

        let mut modifiers = 0u32;
        let mut key_token: Option<&str> = None;

        for raw_part in trimmed.split('+') {
            let part = raw_part.trim();
            if part.is_empty() {
                return Err(CollectorError::InvalidConfig(format!(
                    "快捷键格式无效：{trimmed}"
                )));
            }
            match part.to_ascii_uppercase().as_str() {
                "CTRL" | "CONTROL" => modifiers |= MOD_CONTROL_BIT,
                "ALT" => modifiers |= MOD_ALT_BIT,
                "SHIFT" => modifiers |= MOD_SHIFT_BIT,
                _ => {
                    if key_token.is_some() {
                        return Err(CollectorError::InvalidConfig(format!(
                            "快捷键只能包含一个主键：{trimmed}"
                        )));
                    }
                    key_token = Some(part);
                }
            }
        }

        let Some(raw_key) = key_token else {
            return Err(CollectorError::InvalidConfig(format!(
                "快捷键缺少主键：{trimmed}"
            )));
        };

        let (vk, canonical_key, is_function_or_special) = parse_virtual_key(raw_key)?;
        if !is_function_or_special && modifiers == 0 {
            return Err(CollectorError::InvalidConfig(format!(
                "字母/数字键 {canonical_key} 必须搭配 Ctrl/Alt/Shift 使用，避免与游戏按键冲突"
            )));
        }

        let mut parts: Vec<&str> = Vec::new();
        if modifiers & MOD_CONTROL_BIT != 0 {
            parts.push("Ctrl");
        }
        if modifiers & MOD_ALT_BIT != 0 {
            parts.push("Alt");
        }
        if modifiers & MOD_SHIFT_BIT != 0 {
            parts.push("Shift");
        }
        parts.push(&canonical_key);

        Ok(Self {
            modifiers,
            vk,
            label: parts.join("+"),
        })
    }
}

fn parse_virtual_key(token: &str) -> Result<(u32, String, bool), CollectorError> {
    let upper = token.to_ascii_uppercase();
    if let Some(rest) = upper.strip_prefix('F')
        && let Ok(num) = rest.parse::<u32>()
        && (1..=12).contains(&num)
    {
        // VK_F1 = 0x70 .. VK_F12 = 0x7B
        return Ok((0x70 + (num - 1), format!("F{num}"), true));
    }

    match upper.as_str() {
        "INSERT" | "INS" => return Ok((0x2D, "Insert".to_owned(), true)),
        "PAUSE" => return Ok((0x13, "Pause".to_owned(), true)),
        "SCROLLLOCK" | "SCROLL" => return Ok((0x91, "ScrollLock".to_owned(), true)),
        "HOME" => return Ok((0x24, "Home".to_owned(), true)),
        "END" => return Ok((0x23, "End".to_owned(), true)),
        _ => {}
    }

    if upper.len() == 1 {
        let byte = upper.as_bytes()[0];
        if byte.is_ascii_uppercase() || byte.is_ascii_digit() {
            return Ok((u32::from(byte), upper, false));
        }
    }

    Err(CollectorError::InvalidConfig(format!(
        "不支持的快捷键主键：{token}（支持 F1~F12、Insert、Pause、ScrollLock、Home、End 或组合字母/数字键）"
    )))
}

#[cfg(windows)]
mod win_impl {
    use std::sync::mpsc;
    use std::thread::{self, JoinHandle};

    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::Threading::GetCurrentThreadId;
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        HOT_KEY_MODIFIERS, RegisterHotKey, UnregisterHotKey,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GetMessageW, MSG, PostThreadMessageW, WM_HOTKEY, WM_QUIT,
    };

    use super::{HotkeySpec, MOD_NOREPEAT_BIT};
    use crate::error::CollectorError;

    const WHYLAG_HOTKEY_ID: i32 = 0x574C;

    /// RAII Win32 `RegisterHotKey` listener running on a lightweight message-only thread.
    ///
    /// Dropping this handle posts `WM_QUIT` to the thread, unregisters the hotkey, and joins.
    pub struct GlobalHotkeyListener {
        spec: HotkeySpec,
        thread_id: u32,
        join_handle: Option<JoinHandle<()>>,
    }

    impl GlobalHotkeyListener {
        /// Registers `spec` globally using Win32 `RegisterHotKey` and invokes `on_press` whenever
        /// `WM_HOTKEY` is received.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::Win32`] if Windows rejects registration (for example when
        /// another application has already registered the same shortcut).
        #[allow(unsafe_code)]
        pub fn register<F>(spec: HotkeySpec, mut on_press: F) -> Result<Self, CollectorError>
        where
            F: FnMut() + Send + 'static,
        {
            let (tx, rx) = mpsc::sync_channel::<Result<u32, CollectorError>>(1);
            let spec_clone = spec.clone();

            let handle = thread::Builder::new()
                .name("whylag-hotkey".to_owned())
                .spawn(move || {
                    // SAFETY: `GetCurrentThreadId` has no preconditions and returns the Win32 TID.
                    let tid = unsafe { GetCurrentThreadId() };
                    let mods = HOT_KEY_MODIFIERS(spec_clone.modifiers | MOD_NOREPEAT_BIT);

                    // SAFETY: Passing `None` binds the hotkey to this thread's message queue; we
                    // unconditionally call `UnregisterHotKey` before this thread exits.
                    let reg =
                        unsafe { RegisterHotKey(None, WHYLAG_HOTKEY_ID, mods, spec_clone.vk) };
                    if let Err(err) = reg {
                        const E_ACCESSDENIED_HRESULT: i32 = -2_147_024_891; // 0x8007_0005
                        let mapped = if err.code().0 == E_ACCESSDENIED_HRESULT {
                            CollectorError::PermissionDenied {
                                context: "RegisterHotKey",
                                detail: format!(
                                    "当前进程令牌无权注册全局快捷键 {}：{err}",
                                    spec_clone.label
                                ),
                            }
                        } else {
                            CollectorError::Win32 {
                                api: "RegisterHotKey",
                                message: format!(
                                    "无法注册全局快捷键 {}（可能已被其他程序占用）：{err}",
                                    spec_clone.label
                                ),
                            }
                        };
                        let _ = tx.send(Err(mapped));
                        return;
                    }

                    let _ = tx.send(Ok(tid));

                    let mut msg = MSG::default();
                    loop {
                        // SAFETY: `msg` is a valid writable `MSG` struct on the stack; filtering on
                        // this thread's message queue (`HWND::default()`) blocks cleanly until a
                        // `WM_HOTKEY` or `WM_QUIT` arrives.
                        let status = unsafe { GetMessageW(&raw mut msg, None, 0, 0) };
                        if status.0 <= 0 {
                            break;
                        }
                        if msg.message == WM_HOTKEY
                            && i32::try_from(msg.wParam.0).ok() == Some(WHYLAG_HOTKEY_ID)
                        {
                            on_press();
                        }
                    }

                    // SAFETY: Matches the successful `RegisterHotKey` call on this exact thread.
                    let _ = unsafe { UnregisterHotKey(None, WHYLAG_HOTKEY_ID) };
                })
                .map_err(CollectorError::Io)?;

            match rx.recv() {
                Ok(Ok(thread_id)) => Ok(Self {
                    spec,
                    thread_id,
                    join_handle: Some(handle),
                }),
                Ok(Err(err)) => {
                    let _ = handle.join();
                    Err(err)
                }
                Err(_) => {
                    let _ = handle.join();
                    Err(CollectorError::Win32 {
                        api: "RegisterHotKey",
                        message: "全局热键监听线程意外提前退出".to_owned(),
                    })
                }
            }
        }

        /// Returns the registered [`HotkeySpec`].
        #[must_use]
        pub const fn spec(&self) -> &HotkeySpec {
            &self.spec
        }
    }

    impl Drop for GlobalHotkeyListener {
        #[allow(unsafe_code)]
        fn drop(&mut self) {
            if self.thread_id != 0 {
                // SAFETY: `self.thread_id` is the Win32 TID of our dedicated message-loop thread.
                let _ =
                    unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            }
            if let Some(handle) = self.join_handle.take() {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(windows)]
pub use win_impl::GlobalHotkeyListener;

/// Non-Windows stub for [`GlobalHotkeyListener`].
#[cfg(not(windows))]
pub struct GlobalHotkeyListener {
    spec: HotkeySpec,
}

#[cfg(not(windows))]
impl GlobalHotkeyListener {
    /// Unsupported on non-Windows platforms.
    ///
    /// # Errors
    ///
    /// Always returns [`CollectorError::UnsupportedPlatform`].
    pub fn register<F>(_spec: HotkeySpec, _on_press: F) -> Result<Self, CollectorError>
    where
        F: FnMut() + Send + 'static,
    {
        Err(CollectorError::UnsupportedPlatform)
    }

    /// Returns the registered [`HotkeySpec`].
    #[must_use]
    pub const fn spec(&self) -> &HotkeySpec {
        &self.spec
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_function_and_combo_hotkeys() {
        let f9 = HotkeySpec::parse(" f9 ").expect("valid F9");
        assert_eq!(f9.modifiers, 0);
        assert_eq!(f9.vk, 0x78);
        assert_eq!(f9.label, "F9");

        let combo = HotkeySpec::parse("shift + ctrl + f10").expect("valid combo");
        assert_eq!(combo.modifiers, MOD_CONTROL_BIT | MOD_SHIFT_BIT);
        assert_eq!(combo.vk, 0x79);
        assert_eq!(combo.label, "Ctrl+Shift+F10");

        let alt_r = HotkeySpec::parse("alt+r").expect("valid Alt+R");
        assert_eq!(alt_r.modifiers, MOD_ALT_BIT);
        assert_eq!(alt_r.vk, u32::from(b'R'));
        assert_eq!(alt_r.label, "Alt+R");
    }

    #[test]
    fn rejects_empty_or_unmodified_alphanumeric_hotkeys() {
        assert!(HotkeySpec::parse("").is_err());
        assert!(HotkeySpec::parse("Ctrl+").is_err());
        assert!(HotkeySpec::parse("R").is_err());
        assert!(HotkeySpec::parse("F13").is_err());
        assert!(HotkeySpec::parse("Ctrl+F9+F10").is_err());
    }

    #[cfg(windows)]
    #[test]
    fn registers_and_unregisters_hotkey_cleanly_or_reports_permission_denied() {
        // Use an uncommon combo so it will not collide with host desktop shortcuts.
        let spec = HotkeySpec::parse("Ctrl+Alt+Shift+F12").expect("valid spec");
        match GlobalHotkeyListener::register(spec.clone(), || {}) {
            Ok(listener) => {
                assert_eq!(listener.spec(), &spec);
                drop(listener);
                // Immediately re-registering confirms `UnregisterHotKey` ran on drop.
                let listener2 =
                    GlobalHotkeyListener::register(spec, || {}).expect("re-register after drop");
                drop(listener2);
            }
            Err(CollectorError::PermissionDenied {
                context: "RegisterHotKey",
                ..
            }) => {
                // Expected inside restricted AppContainer / non-interactive sandbox tokens.
            }
            Err(other) => panic!("unexpected hotkey registration error: {other}"),
        }
    }
}
