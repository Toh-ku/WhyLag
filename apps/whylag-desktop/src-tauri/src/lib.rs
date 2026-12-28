//! `WhyLag` Tauri v2 desktop backend library.

pub mod commands;
pub mod error;
pub mod recording;
pub mod store;
pub mod tray;

use std::path::PathBuf;

use tauri::{Manager, WindowEvent};

use crate::commands::DesktopState;
use crate::store::LocalStore;

/// Starts the `WhyLag` Tauri v2 desktop application.
///
/// # Panics
///
/// Panics if the underlying Tauri runtime or local data directory fails to initialize.
pub fn run() {
    let smoke_test_mode = std::env::args().any(|arg| arg == "--smoke-test");

    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .setup(move |app| {
            let base_dir = app
                .path()
                .app_local_data_dir()
                .unwrap_or_else(|_| fallback_local_data_dir());
            let local_store = LocalStore::new(base_dir)?;
            app.manage(DesktopState::new(local_store, smoke_test_mode));
            tray::setup_tray(app.handle())?;
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                let state = window.state::<DesktopState>();
                if state.is_recording_busy() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::get_system_overview,
            commands::list_history,
            commands::load_history_report,
            commands::delete_history_entry,
            commands::clear_history,
            commands::diagnose_archive_path,
            commands::pick_archive_and_diagnose,
            commands::export_report_png,
            commands::export_sanitized_archive,
            commands::get_settings,
            commands::save_settings,
            commands::validate_hotkey,
            commands::get_recording_status,
            commands::arm_recording,
            commands::stop_or_cancel_recording,
            commands::relaunch_as_admin,
            commands::open_data_dir,
            commands::list_bundled_fixtures,
            commands::get_smoke_status,
            commands::complete_smoke_test,
        ])
        .run(tauri::generate_context!())
        .expect("failed to run WhyLag desktop application");
}

fn fallback_local_data_dir() -> PathBuf {
    std::env::var_os("LOCALAPPDATA")
        .map_or_else(std::env::temp_dir, PathBuf::from)
        .join("WhyLag")
}
