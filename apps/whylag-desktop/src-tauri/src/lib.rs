//! `WhyLag` Tauri v2 desktop backend library.

/// Starts the `WhyLag` Tauri v2 desktop application.
///
/// # Panics
///
/// Panics if the underlying Tauri runtime fails to initialize.
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .run(tauri::generate_context!())
        .expect("failed to run WhyLag desktop application");
}
