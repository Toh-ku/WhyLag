//! System tray residency and window lifecycle helpers for `WhyLag`.

use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};
use whylag_schema::ReportLocale;

use crate::commands::DesktopState;

/// Stable Tauri tray icon identifier.
pub const TRAY_ID: &str = "whylag-tray";

const MENU_SHOW: &str = "tray_show";
const MENU_ARM: &str = "tray_arm";
const MENU_STOP: &str = "tray_stop";
const MENU_QUIT: &str = "tray_quit";

fn build_tray_menu(app: &AppHandle, locale: ReportLocale) -> tauri::Result<Menu<Wry>> {
    let en = locale.is_english();
    let show_item = MenuItemBuilder::with_id(
        MENU_SHOW,
        if en {
            "Show WhyLag Window"
        } else {
            "显示 WhyLag 主窗口"
        },
    )
    .build(app)?;
    let arm_item = MenuItemBuilder::with_id(
        MENU_ARM,
        if en {
            "Arm Capture (Press Hotkey In-Game)"
        } else {
            "准备录制（切入游戏按热键开录）"
        },
    )
    .build(app)?;
    let stop_item = MenuItemBuilder::with_id(
        MENU_STOP,
        if en {
            "Stop Capture / Cancel Standby"
        } else {
            "停止录制 / 取消待命"
        },
    )
    .build(app)?;
    let quit_item =
        MenuItemBuilder::with_id(MENU_QUIT, if en { "Quit WhyLag" } else { "退出 WhyLag" })
            .build(app)?;

    MenuBuilder::new(app)
        .item(&show_item)
        .separator()
        .item(&arm_item)
        .item(&stop_item)
        .separator()
        .item(&quit_item)
        .build()
}

/// Returns the default idle tray tooltip text for `locale`.
#[must_use]
pub const fn default_tray_tooltip(locale: ReportLocale) -> &'static str {
    if locale.is_english() {
        "WhyLag — Offline PC Game Bottleneck Doctor"
    } else {
        "WhyLag（为啥卡）— 离线诊断与零注入录制"
    }
}

/// Initializes the persistent system tray icon and context menu.
///
/// # Errors
///
/// Returns a Tauri error if the menu or tray icon fails to register.
pub fn setup_tray(app: &AppHandle) -> tauri::Result<()> {
    let locale = app
        .try_state::<DesktopState>()
        .map_or(ReportLocale::ZhCn, |s| s.current_locale());
    let menu = build_tray_menu(app, locale)?;

    let mut builder = TrayIconBuilder::with_id(TRAY_ID)
        .menu(&menu)
        .tooltip(default_tray_tooltip(locale))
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

/// Rebuilds the system tray context menu and idle tooltip for `locale`.
pub fn refresh_tray_locale(app: &AppHandle, locale: ReportLocale) {
    if let Some(tray) = app.tray_by_id(TRAY_ID) {
        if let Ok(menu) = build_tray_menu(app, locale) {
            let _ = tray.set_menu(Some(menu));
        }
        let _ = tray.set_tooltip(Some(default_tray_tooltip(locale)));
    }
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
