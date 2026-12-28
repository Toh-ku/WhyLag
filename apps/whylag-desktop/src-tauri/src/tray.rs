//! System tray residency and window lifecycle helpers for `WhyLag`.

use tauri::menu::{MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::commands::DesktopState;

/// Stable Tauri tray icon identifier.
pub const TRAY_ID: &str = "whylag-tray";

const MENU_SHOW: &str = "tray_show";
const MENU_ARM: &str = "tray_arm";
const MENU_STOP: &str = "tray_stop";
const MENU_QUIT: &str = "tray_quit";

/// Initializes the persistent system tray icon and context menu.
///
/// # Errors
///
/// Returns a Tauri error if the menu or tray icon fails to register.
pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let show_item = MenuItemBuilder::with_id(MENU_SHOW, "显示 WhyLag 主窗口").build(app)?;
    let arm_item =
        MenuItemBuilder::with_id(MENU_ARM, "准备录制（切入游戏按热键开录）").build(app)?;
    let stop_item = MenuItemBuilder::with_id(MENU_STOP, "停止录制 / 取消待命").build(app)?;
    let quit_item = MenuItemBuilder::with_id(MENU_QUIT, "退出 WhyLag").build(app)?;

    let menu = MenuBuilder::new(app)
        .item(&show_item)
        .separator()
        .item(&arm_item)
        .item(&stop_item)
        .separator()
        .item(&quit_item)
        .build()?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip("WhyLag（为啥卡）— 离线诊断与零注入录制")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| handle_tray_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                restore_main_window(tray.app_handle());
            }
        });

    if let Some(icon) = app.default_window_icon().cloned() {
        builder = builder.icon(icon);
    }

    let _ = builder.build(app)?;
    Ok(())
}

/// Updates the system tray hover tooltip text if the tray icon is active.
pub fn update_tray_tooltip(app: &AppHandle, tooltip: &str) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        let _ = tray.set_tooltip(Some(tooltip));
    }
}

/// Restores, unminimizes, and focuses the main desktop window.
pub fn restore_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Hides the main desktop window to the system tray (zero `DWM` `WebView` composition overhead).
pub fn hide_main_window(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        let _ = window.hide();
    }
}

fn handle_tray_menu(app: &AppHandle, id: &str) {
    match id {
        MENU_SHOW => restore_main_window(app),
        MENU_ARM => {
            let state = app.state::<DesktopState>();
            let _ = state.arm_recording(app);
        }
        MENU_STOP => {
            let state = app.state::<DesktopState>();
            let _ = state.stop_or_cancel_recording(app);
        }
        MENU_QUIT => {
            let state = app.state::<DesktopState>();
            let _ = state.stop_or_cancel_recording(app);
            app.exit(0);
        }
        _ => {}
    }
}
