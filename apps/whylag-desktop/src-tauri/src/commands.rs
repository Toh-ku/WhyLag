//! Tauri IPC command handlers and testable pure-Rust desktop operations.

// `#[tauri::command]` extractors (`State`, `AppHandle`, owned IPC payloads) must be passed by value.
#![allow(clippy::needless_pass_by_value)]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde::Serialize;
use tauri::{AppHandle, State};
use tauri_plugin_dialog::DialogExt;
use whylag_engine::analyze_archive_with_locale;
use whylag_render::{RenderConfig, render_report_to_png_file};
use whylag_schema::{DiskType, ReportLocale, read_archive_from_path, validate_archive};

use crate::error::DesktopError;
use crate::recording::{RecordingController, RecordingStatus, validate_hotkey_str};
use crate::store::{DesktopSettings, HistoryRecord, HistorySummary, LocalStore};
use crate::tray::refresh_tray_locale;

/// Shared desktop backend state managed by Tauri.
pub struct DesktopState {
    store: Mutex<LocalStore>,
    recording: Arc<RecordingController>,
    smoke_test_mode: bool,
}

impl DesktopState {
    /// Creates a new [`DesktopState`] backed by `store`.
    #[must_use]
    pub fn new(store: LocalStore, smoke_test_mode: bool) -> Self {
        let initial_settings = store.load_settings().unwrap_or_default();
        let recording = Arc::new(RecordingController::new_with_locale(
            store.base_dir().to_path_buf(),
            initial_settings.hotkey,
            initial_settings.language,
        ));
        Self {
            store: Mutex::new(store),
            recording,
            smoke_test_mode,
        }
    }

    /// Returns the currently persisted UI/report language.
    #[must_use]
    pub fn current_locale(&self) -> ReportLocale {
        self.with_store(LocalStore::load_settings)
            .map_or(ReportLocale::ZhCn, |s| s.language)
    }

    /// Returns `true` when the live recording controller is armed, recording, or analyzing.
    #[must_use]
    pub fn is_recording_busy(&self) -> bool {
        self.recording.is_busy()
    }

    /// Arms global hotkey capture and hides the main window to the system tray.
    ///
    /// # Errors
    ///
    /// Returns [`DesktopError`] if arming fails.
    pub fn arm_recording(&self, app: &AppHandle) -> Result<RecordingStatus, DesktopError> {
        self.with_store(|store| self.recording.arm(app, store))
    }

    /// Stops an active live capture or cancels armed tray standby.
    #[must_use]
    pub fn stop_or_cancel_recording(&self, app: &AppHandle) -> RecordingStatus {
        self.recording.stop_or_cancel(app)
    }

    fn with_store<T>(
        &self,
        f: impl FnOnce(&LocalStore) -> Result<T, DesktopError>,
    ) -> Result<T, DesktopError> {
        let guard = self
            .store
            .lock()
            .map_err(|_| DesktopError::Internal("本地存储锁异常".to_owned()))?;
        f(&guard)
    }
}

/// GPU adapter summary displayed on the Home header and Settings panel.
#[derive(Debug, Clone, Serialize)]
pub struct GpuOverviewItem {
    /// Sanitized GPU adapter model name.
    pub name: String,
    /// Exact dedicated `VRAM` capacity in `MiB`.
    pub vram_mb: u64,
    /// Whether this adapter is a discrete GPU.
    pub is_discrete: bool,
    /// Whether this adapter uses unified memory architecture (`iGPU` / `APU`).
    pub is_uma: bool,
}

/// Status of the local Intel `PresentMon` SDK v2 runtime binaries.
#[derive(Debug, Clone, Serialize)]
pub struct PresentMonStatus {
    /// Whether `PresentMonAPI2.dll` (or loader) loaded successfully.
    pub available: bool,
    /// Reported `PresentMon` API version string, if loaded.
    pub api_version: Option<String>,
    /// Whether `PresentMonService.exe` was located in the SDK directory.
    pub service_found: bool,
    /// Human-readable Chinese status summary.
    pub detail: String,
}

/// Sanitized host hardware and backend readiness overview for the Home header.
#[derive(Debug, Clone, Serialize)]
pub struct SystemOverview {
    /// Single-line hardware summary formatted with exact `MiB`.
    pub hardware_summary: String,
    /// CPU brand string.
    pub cpu_model: String,
    /// Physical CPU core count.
    pub physical_cores: u32,
    /// Logical CPU thread count.
    pub logical_cores: u32,
    /// Exact physical system `RAM` in `MiB`.
    pub total_ram_mb: u64,
    /// Enumerated GPU adapters.
    pub gpus: Vec<GpuOverviewItem>,
    /// Primary display resolution formatted as `WIDTH×HEIGHT`, if available.
    pub display_resolution: Option<String>,
    /// Primary display refresh rate in Hz, if available.
    pub display_refresh_hz: Option<u32>,
    /// Storage media classification label (`NVMe SSD` / `SATA SSD` / `HDD` / `Unknown`).
    pub disk_type: String,
    /// Local `PresentMon` SDK v2 readiness status.
    pub presentmon: PresentMonStatus,
    /// Whether the desktop app is currently running with Administrator elevation.
    pub is_elevated: bool,
    /// App version string.
    pub app_version: String,
}

/// Result returned after exporting a PNG diagnosis card or sanitized trace archive.
#[derive(Debug, Clone, Serialize)]
pub struct ExportResult {
    /// Whether a file was written (`false` if the user cancelled the save dialog).
    pub saved: bool,
    /// Basename of the saved file for user feedback (never leaks full personal paths).
    pub file_name: Option<String>,
    /// Output image width in physical pixels (for PNG exports).
    pub width: Option<u32>,
    /// Output image height in physical pixels (for PNG exports).
    pub height: Option<u32>,
    /// Output file size in bytes.
    pub size_bytes: Option<u64>,
}

/// Discoverable local fixture shortcut shown only when running inside a source checkout.
#[derive(Debug, Clone, Serialize)]
pub struct FixtureShortcut {
    /// Friendly display label derived from the relative fixture directory and filename.
    pub label: String,
    /// File path passed back to `diagnose_archive_path`.
    pub path: String,
}

/// Smoke-test handshake payload used during automated desktop startup verification.
#[derive(Debug, Clone, Serialize)]
pub struct SmokeStatus {
    /// Whether the desktop binary was started with `--smoke-test`.
    pub smoke_test_mode: bool,
}

/// Returns sanitized host hardware metadata and `PresentMon` backend readiness.
///
/// # Errors
///
/// Returns [`DesktopError`] if local settings cannot be read.
#[tauri::command]
pub fn get_system_overview(state: State<'_, DesktopState>) -> Result<SystemOverview, DesktopError> {
    let settings = state.with_store(LocalStore::load_settings)?;
    Ok(collect_system_overview(
        settings.presentmon_sdk_dir.as_deref(),
        settings.language,
    ))
}

/// Lists retained local diagnosis summaries (newest first, up to 20 entries).
///
/// # Errors
///
/// Returns [`DesktopError`] if the local history index cannot be read.
#[tauri::command]
pub fn list_history(state: State<'_, DesktopState>) -> Result<Vec<HistorySummary>, DesktopError> {
    state.with_store(LocalStore::list_history)
}

/// Loads a full [`HistoryRecord`] by its history `id`.
///
/// # Errors
///
/// Returns [`DesktopError::NotFound`] if no record matches `id`.
#[tauri::command]
pub fn load_history_report(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<HistoryRecord, DesktopError> {
    state.with_store(|store| {
        let locale = store.load_settings().unwrap_or_default().language;
        store.load_record_for_locale(&id, locale)
    })
}

/// Deletes one history entry by `id` and returns the remaining summaries.
///
/// # Errors
///
/// Returns [`DesktopError`] if `id` is invalid or persistence fails.
#[tauri::command]
pub fn delete_history_entry(
    state: State<'_, DesktopState>,
    id: String,
) -> Result<Vec<HistorySummary>, DesktopError> {
    state.with_store(|store| store.delete_entry(&id))
}

/// Clears all stored diagnosis history entries and associated files.
///
/// # Errors
///
/// Returns [`DesktopError`] if clearing the local store fails.
#[tauri::command]
pub fn clear_history(state: State<'_, DesktopState>) -> Result<(), DesktopError> {
    state.with_store(LocalStore::clear_history)
}

/// Reads, validates, and diagnoses a `.whylag.jsonl.zst` trace archive at `path`, persisting the
/// result into local history.
///
/// # Errors
///
/// Returns [`DesktopError`] if the file does not exist, fails schema validation, or cannot be
/// diagnosed.
#[tauri::command]
pub fn diagnose_archive_path(
    state: State<'_, DesktopState>,
    path: String,
) -> Result<HistoryRecord, DesktopError> {
    let archive_path = PathBuf::from(path.trim());
    state.with_store(|store| diagnose_and_store_archive(store, &archive_path))
}

/// Opens a native file dialog for `.whylag.jsonl.zst` archives, diagnoses the chosen archive, and
/// stores it in local history. Returns `Ok(None)` if the user cancels the dialog.
///
/// # Errors
///
/// Returns [`DesktopError`] if the chosen archive fails validation or diagnosis.
#[tauri::command]
pub fn pick_archive_and_diagnose(
    app: AppHandle,
    state: State<'_, DesktopState>,
) -> Result<Option<HistoryRecord>, DesktopError> {
    let en = state.current_locale().is_english();
    let picked = app
        .dialog()
        .file()
        .set_title(if en {
            "Open WhyLag Offline Trace Archive (.whylag.jsonl.zst)"
        } else {
            "选择 WhyLag 离线回放包 (.whylag.jsonl.zst)"
        })
        .add_filter(
            if en {
                "WhyLag Trace Archive"
            } else {
                "WhyLag 回放包"
            },
            &["zst"],
        )
        .blocking_pick_file();

    let Some(file_path) = picked else {
        return Ok(None);
    };

    let path = file_path.into_path().map_err(|e| {
        DesktopError::InvalidInput(if en {
            format!("Unsupported file path: {e}")
        } else {
            format!("不支持的文件路径：{e}")
        })
    })?;

    let record = state.with_store(|store| diagnose_and_store_archive(store, &path))?;
    Ok(Some(record))
}

/// Exports the specified history report as a `HiDPI` PNG diagnosis card via a native save dialog.
///
/// # Errors
///
/// Returns [`DesktopError`] if the report is missing or rendering/writing fails.
#[tauri::command]
pub fn export_report_png(
    app: AppHandle,
    state: State<'_, DesktopState>,
    history_id: String,
    scale: Option<f32>,
) -> Result<ExportResult, DesktopError> {
    let locale = state.current_locale();
    let en = locale.is_english();
    let record = state.with_store(|store| store.load_record_for_locale(&history_id, locale))?;
    let default_name = format!(
        "{}-whylag-card.png",
        sanitize_file_stem(&record.report.game_name)
    );

    let chosen = app
        .dialog()
        .file()
        .set_title(if en {
            "Export WhyLag HiDPI Diagnosis Card (PNG)"
        } else {
            "导出 WhyLag 高清诊断长图 (PNG)"
        })
        .set_file_name(&default_name)
        .add_filter(if en { "PNG Image" } else { "PNG 图片" }, &["png"])
        .blocking_save_file();

    let Some(save_path) = chosen else {
        return Ok(ExportResult {
            saved: false,
            file_name: None,
            width: None,
            height: None,
            size_bytes: None,
        });
    };

    let out_path = save_path.into_path().map_err(|e| {
        DesktopError::InvalidInput(if en {
            format!("Unsupported save path: {e}")
        } else {
            format!("不支持的保存路径：{e}")
        })
    })?;

    let render_scale = scale.unwrap_or(2.0);
    state.with_store(|store| export_report_png_to_path(store, &history_id, &out_path, render_scale))
}

/// Exports a privacy-verified copy of the `.whylag.jsonl.zst` archive associated with
/// `history_id` via a native save dialog.
///
/// # Errors
///
/// Returns [`DesktopError`] if no archive is associated with `history_id` or validation fails.
#[tauri::command]
pub fn export_sanitized_archive(
    app: AppHandle,
    state: State<'_, DesktopState>,
    history_id: String,
) -> Result<ExportResult, DesktopError> {
    let en = state.current_locale().is_english();
    let (record, src_path) = state.with_store(|store| {
        let rec = store.load_record(&history_id)?;
        let src = store.stored_archive_path(&history_id)?;
        Ok((rec, src))
    })?;

    let default_name = format!(
        "{}-sanitized.whylag.jsonl.zst",
        sanitize_file_stem(&record.report.game_name)
    );

    let chosen = app
        .dialog()
        .file()
        .set_title(if en {
            "Export Sanitized Trace Archive (.whylag.jsonl.zst)"
        } else {
            "导出脱敏回放包 (.whylag.jsonl.zst)"
        })
        .set_file_name(&default_name)
        .add_filter(
            if en {
                "WhyLag Trace Archive"
            } else {
                "WhyLag 回放包"
            },
            &["zst"],
        )
        .blocking_save_file();

    let Some(save_path) = chosen else {
        return Ok(ExportResult {
            saved: false,
            file_name: None,
            width: None,
            height: None,
            size_bytes: None,
        });
    };

    let out_path = save_path.into_path().map_err(|e| {
        DesktopError::InvalidInput(if en {
            format!("Unsupported save path: {e}")
        } else {
            format!("不支持的保存路径：{e}")
        })
    })?;

    export_verified_archive_to_path(&src_path, &out_path)
}

/// Loads persisted user settings.
///
/// # Errors
///
/// Returns [`DesktopError`] if reading or parsing settings fails.
#[tauri::command]
pub fn get_settings(state: State<'_, DesktopState>) -> Result<DesktopSettings, DesktopError> {
    state.with_store(LocalStore::load_settings)
}

/// Persists updated user settings after validating the configured global shortcut.
///
/// # Errors
///
/// Returns [`DesktopError`] if the hotkey syntax is invalid or writing settings fails.
#[tauri::command]
pub fn save_settings(
    app: AppHandle,
    state: State<'_, DesktopState>,
    mut settings: DesktopSettings,
) -> Result<DesktopSettings, DesktopError> {
    settings.hotkey = validate_hotkey_str(&settings.hotkey)?;
    let saved = state.with_store(|store| store.save_settings(settings))?;
    state.recording.set_locale(saved.language);
    refresh_tray_locale(&app, saved.language);
    Ok(saved)
}

/// Validates a global hotkey string without registering it globally.
///
/// # Errors
///
/// Returns [`DesktopError::InvalidInput`] if the hotkey format is invalid.
#[tauri::command]
pub fn validate_hotkey(hotkey: String) -> Result<String, DesktopError> {
    validate_hotkey_str(&hotkey)
}

/// Returns the current live recording status snapshot.
#[must_use]
#[tauri::command]
pub fn get_recording_status(state: State<'_, DesktopState>) -> RecordingStatus {
    state.recording.status()
}

/// Registers the global `RegisterHotKey` shortcut and hides the main window to the system tray.
///
/// # Errors
///
/// Returns [`DesktopError`] if `PresentMon` SDK is unavailable or hotkey registration fails.
#[tauri::command]
pub fn arm_recording(
    app: AppHandle,
    state: State<'_, DesktopState>,
) -> Result<RecordingStatus, DesktopError> {
    state.arm_recording(&app)
}

/// Stops an active live capture or cancels armed tray standby.
#[must_use]
#[tauri::command]
pub fn stop_or_cancel_recording(app: AppHandle, state: State<'_, DesktopState>) -> RecordingStatus {
    state.stop_or_cancel_recording(&app)
}

/// Relaunches `WhyLag` with Administrator privileges via standard Windows UAC (`runas`).
///
/// Only needed when the target game itself runs elevated (Windows `UIPI` blocks `WM_HOTKEY` from
/// reaching non-elevated processes) or when the user wants lightweight kernel `ETW` `DiskIO` /
/// `HardFault` telemetry enabled.
///
/// # Errors
///
/// Returns [`DesktopError`] if a recording is currently active, UAC is cancelled, or launching
/// fails.
#[tauri::command]
pub fn relaunch_as_admin(
    app: AppHandle,
    state: State<'_, DesktopState>,
) -> Result<(), DesktopError> {
    if matches!(
        state.recording.status().phase,
        crate::recording::RecordingPhase::Recording | crate::recording::RecordingPhase::Analyzing
    ) {
        return Err(DesktopError::InvalidInput(
            "当前正在录制或分析中，请先结束后再重启".to_owned(),
        ));
    }

    let _ = state.stop_or_cancel_recording(&app);

    #[cfg(windows)]
    {
        whylag_collector_win::relaunch_current_exe_elevated()
            .map_err(|e| DesktopError::Internal(e.to_string()))?;
        app.exit(0);
        Ok(())
    }

    #[cfg(not(windows))]
    {
        Err(DesktopError::InvalidInput(
            "管理员提权重启仅支持 Windows 平台".to_owned(),
        ))
    }
}

/// Opens the local `WhyLag` data directory in the OS file manager.
///
/// # Errors
///
/// Returns [`DesktopError`] if launching the file manager fails.
#[tauri::command]
pub fn open_data_dir(state: State<'_, DesktopState>) -> Result<(), DesktopError> {
    let dir = state.with_store(|store| Ok(store.base_dir().to_path_buf()))?;
    fs::create_dir_all(&dir)?;

    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&dir)
            .spawn()?;
    }

    #[cfg(not(windows))]
    {
        let _ = dir;
    }

    Ok(())
}

/// Lists sanitized `.whylag.jsonl.zst` samples in the workspace `fixtures/` directory if running
/// inside a development checkout. Returns an empty list in packaged end-user installs.
#[must_use]
#[tauri::command]
pub fn list_bundled_fixtures() -> Vec<FixtureShortcut> {
    let Some(fixtures_dir) = locate_fixtures_dir() else {
        return Vec::new();
    };
    let mut found = Vec::new();
    collect_fixture_files(&fixtures_dir, &fixtures_dir, &mut found);
    found.sort_by(|a, b| a.label.cmp(&b.label));
    found
}

/// Reports whether the binary was launched in automated `--smoke-test` mode.
#[must_use]
#[tauri::command]
pub fn get_smoke_status(state: State<'_, DesktopState>) -> SmokeStatus {
    SmokeStatus {
        smoke_test_mode: state.smoke_test_mode,
    }
}

/// Completes the automated `--smoke-test` run from the frontend and exits cleanly with status 0.
#[tauri::command]
pub fn complete_smoke_test(app: AppHandle, state: State<'_, DesktopState>, summary: String) {
    if state.smoke_test_mode {
        println!("WHYLAG_DESKTOP_SMOKE_OK: {summary}");
        app.exit(0);
    }
}

/// Pure-Rust helper: reads, validates, diagnoses, and persists an archive into `store`.
///
/// # Errors
///
/// Returns [`DesktopError`] if the archive is missing, invalid, or cannot be diagnosed.
pub fn diagnose_and_store_archive(
    store: &LocalStore,
    archive_path: &Path,
) -> Result<HistoryRecord, DesktopError> {
    if !archive_path.is_file() {
        return Err(DesktopError::NotFound(
            archive_path.file_name().map_or_else(
                || "archive".to_owned(),
                |n| n.to_string_lossy().into_owned(),
            ),
        ));
    }
    let locale = store.load_settings().unwrap_or_default().language;
    let archive = read_archive_from_path(archive_path)?;
    let report = analyze_archive_with_locale(&archive, locale)?;
    store.insert_report(report, Some(archive_path))
}

/// Pure-Rust helper: renders the stored report `history_id` to `out_path` as a PNG card.
///
/// # Errors
///
/// Returns [`DesktopError`] if `history_id` does not exist or rendering/I/O fails.
pub fn export_report_png_to_path(
    store: &LocalStore,
    history_id: &str,
    out_path: &Path,
    scale: f32,
) -> Result<ExportResult, DesktopError> {
    let locale = store.load_settings().unwrap_or_default().language;
    let record = store.load_record_for_locale(history_id, locale)?;
    let config = RenderConfig {
        scale,
        ..RenderConfig::default()
    };
    let rendered = render_report_to_png_file(&record.report, &config, out_path)?;
    Ok(ExportResult {
        saved: true,
        file_name: out_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned()),
        width: Some(rendered.width),
        height: Some(rendered.height),
        size_bytes: Some(rendered.bytes.len() as u64),
    })
}

/// Pure-Rust helper: validates an existing `.whylag.jsonl.zst` archive and copies it to `out_path`.
///
/// # Errors
///
/// Returns [`DesktopError`] if re-validation fails or the file cannot be copied.
pub fn export_verified_archive_to_path(
    src_path: &Path,
    out_path: &Path,
) -> Result<ExportResult, DesktopError> {
    let archive = read_archive_from_path(src_path)?;
    validate_archive(&archive)?;
    if let Some(parent) = out_path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent)?;
    }
    let bytes = fs::copy(src_path, out_path)?;
    Ok(ExportResult {
        saved: true,
        file_name: out_path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned()),
        width: None,
        height: None,
        size_bytes: Some(bytes),
    })
}

fn sanitize_file_stem(raw: &str) -> String {
    let clean: String = raw
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = clean.trim_matches('_');
    if trimmed.is_empty() {
        "whylag-report".to_owned()
    } else {
        trimmed.chars().take(48).collect()
    }
}

fn locate_fixtures_dir() -> Option<PathBuf> {
    let mut current = std::env::current_dir().ok()?;
    for _ in 0..4 {
        let candidate = current.join("fixtures");
        if candidate.is_dir() {
            return Some(candidate);
        }
        if !current.pop() {
            break;
        }
    }
    None
}

fn collect_fixture_files(root: &Path, dir: &Path, out: &mut Vec<FixtureShortcut>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() {
            collect_fixture_files(root, &path, out);
        } else if path
            .file_name()
            .is_some_and(|n| n.to_string_lossy().ends_with(".whylag.jsonl.zst"))
        {
            let label = path.strip_prefix(root).map_or_else(
                |_| {
                    path.file_name().map_or_else(
                        || "fixture".to_owned(),
                        |n| n.to_string_lossy().into_owned(),
                    )
                },
                |rel| rel.to_string_lossy().replace('\\', "/"),
            );
            out.push(FixtureShortcut {
                label,
                path: path.to_string_lossy().into_owned(),
            });
        }
    }
}

#[cfg(windows)]
fn collect_system_overview(sdk_dir_override: Option<&str>, locale: ReportLocale) -> SystemOverview {
    let en = locale.is_english();
    let hw = whylag_collector_win::probe_hardware(None).unwrap_or_else(|_| {
        whylag_schema::HardwareProfile {
            cpu_model: if en { "Unknown CPU" } else { "未知处理器" }.to_owned(),
            physical_cores: 0,
            logical_cores: 0,
            total_ram_mb: 0,
            gpus: Vec::new(),
            display_refresh_hz: None,
            display_width: None,
            display_height: None,
            game_disk_type: DiskType::Unknown,
        }
    });
    let gpus: Vec<GpuOverviewItem> = hw
        .gpus
        .iter()
        .map(|g| GpuOverviewItem {
            name: g.name.clone(),
            vram_mb: g.vram_mb,
            is_discrete: g.is_discrete,
            is_uma: g.is_uma,
        })
        .collect();

    let primary_gpu_label = hw
        .gpus
        .iter()
        .find(|g| g.is_discrete)
        .or_else(|| hw.gpus.first())
        .map_or_else(
            || if en { "Unknown GPU" } else { "未知显卡" }.to_owned(),
            |g| format!("{} ({} MiB)", g.name, g.vram_mb),
        );

    let disk_type = format_disk_type(hw.game_disk_type, locale).to_owned();
    let hardware_summary = format!(
        "{} | {} | {} MiB RAM | {}",
        hw.cpu_model, primary_gpu_label, hw.total_ram_mb, disk_type
    );
    let display_resolution = match (hw.display_width, hw.display_height) {
        (Some(w), Some(h)) => Some(format!("{w}×{h}")),
        _ => None,
    };

    let presentmon = probe_presentmon_status(sdk_dir_override, locale);

    SystemOverview {
        hardware_summary,
        cpu_model: hw.cpu_model,
        physical_cores: hw.physical_cores,
        logical_cores: hw.logical_cores,
        total_ram_mb: hw.total_ram_mb,
        gpus,
        display_resolution,
        display_refresh_hz: hw.display_refresh_hz,
        disk_type,
        presentmon,
        is_elevated: whylag_collector_win::is_current_process_elevated(),
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
    }
}

/// Resolves the first local directory containing `PresentMonAPI2.dll` (or loader).
#[cfg(windows)]
#[must_use]
pub fn resolve_presentmon_sdk_dir(sdk_dir_override: Option<&str>) -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Some(dir) = sdk_dir_override {
        candidates.push(PathBuf::from(dir));
    }
    if let Ok(exe_path) = std::env::current_exe()
        && let Some(exe_dir) = exe_path.parent()
    {
        candidates.push(exe_dir.join("presentmon-sdk"));
        candidates.push(exe_dir.to_path_buf());
    }
    if let Ok(mut cwd) = std::env::current_dir() {
        for _ in 0..4 {
            let candidate = cwd.join("third_party").join("presentmon-sdk");
            if candidate.is_dir() {
                candidates.push(candidate);
                break;
            }
            if !cwd.pop() {
                break;
            }
        }
    }

    candidates
        .into_iter()
        .find(|dir| whylag_collector_win::presentmon::resolve_sdk_dll_path(dir).is_some())
}

/// Non-Windows stub for `PresentMon` SDK resolution.
#[cfg(not(windows))]
#[must_use]
pub fn resolve_presentmon_sdk_dir(_sdk_dir_override: Option<&str>) -> Option<PathBuf> {
    None
}

#[cfg(windows)]
fn probe_presentmon_status(
    sdk_dir_override: Option<&str>,
    locale: ReportLocale,
) -> PresentMonStatus {
    let en = locale.is_english();
    if let Some(sdk_dir) = resolve_presentmon_sdk_dir(sdk_dir_override) {
        let dll = whylag_collector_win::presentmon::resolve_sdk_dll_path(&sdk_dir);
        let service_found =
            whylag_collector_win::presentmon::resolve_service_exe_path(&sdk_dir).is_some();
        if let Some(dll_path) = dll {
            match whylag_collector_win::PresentMonApi::load(&dll_path) {
                Ok(api) => {
                    let version_str = api
                        .api_version()
                        .ok()
                        .map(|v| format!("{}.{}.{}", v.major, v.minor, v.patch));
                    let detail = match (en, &version_str, service_found) {
                        (true, Some(v), true) => {
                            format!("PresentMon SDK v{v} ready (private service available)")
                        }
                        (true, Some(v), false) => {
                            format!("Loaded PresentMon API v{v} (private service binary missing)")
                        }
                        (true, None, true) => {
                            "PresentMon library and private service ready".to_owned()
                        }
                        (true, None, false) => {
                            "PresentMon library loaded (service binary missing)".to_owned()
                        }
                        (false, Some(v), true) => {
                            format!("PresentMon SDK v{v} 就绪（私有服务可用）")
                        }
                        (false, Some(v), false) => {
                            format!("已加载 PresentMon API v{v}（未发现本地私有服务程序）")
                        }
                        (false, None, true) => "PresentMon 动态库与私有服务已就绪".to_owned(),
                        (false, None, false) => {
                            "已加载 PresentMon 动态库（待配置服务程序）".to_owned()
                        }
                    };
                    return PresentMonStatus {
                        available: true,
                        api_version: version_str,
                        service_found,
                        detail,
                    };
                }
                Err(err) => {
                    return PresentMonStatus {
                        available: false,
                        api_version: None,
                        service_found,
                        detail: if en {
                            format!("Found PresentMon DLL but failed to load: {err}")
                        } else {
                            format!("检测到 PresentMon 动态库但加载失败：{err}")
                        },
                    };
                }
            }
        }
    }

    PresentMonStatus {
        available: false,
        api_version: None,
        service_found: false,
        detail: if en {
            "Local PresentMon SDK not found (offline trace analysis and PNG export remain available)"
        } else {
            "未检测到本地 PresentMon SDK（离线回放分析与出图仍可正常使用）"
        }
        .to_owned(),
    }
}

#[cfg(not(windows))]
fn collect_system_overview(
    _sdk_dir_override: Option<&str>,
    locale: ReportLocale,
) -> SystemOverview {
    let en = locale.is_english();
    SystemOverview {
        hardware_summary: if en {
            "Non-Windows host (offline analysis mode only)"
        } else {
            "非 Windows 平台（仅离线分析模式）"
        }
        .to_owned(),
        cpu_model: "Unavailable".to_owned(),
        physical_cores: 0,
        logical_cores: 0,
        total_ram_mb: 0,
        gpus: Vec::new(),
        display_resolution: None,
        display_refresh_hz: None,
        disk_type: format_disk_type(DiskType::Unknown, locale).to_owned(),
        presentmon: PresentMonStatus {
            available: false,
            api_version: None,
            service_found: false,
            detail: if en {
                "Live capture requires Windows; offline trace diagnosis is available"
            } else {
                "实时采集仅支持 Windows 平台，离线回放诊断可用"
            }
            .to_owned(),
        },
        is_elevated: false,
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
    }
}

const fn format_disk_type(disk: DiskType, locale: ReportLocale) -> &'static str {
    match disk {
        DiskType::NvmeSsd => "NVMe SSD",
        DiskType::SataSsd => "SATA SSD",
        DiskType::Hdd => "HDD",
        DiskType::Unknown => {
            if locale.is_english() {
                "Unknown Disk"
            } else {
                "未知磁盘"
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn workspace_fixture_path() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("..")
            .join("fixtures")
            .join("d4-ram-paging")
            .join("2026-12-28-ue-rtx4060-16g-ram-paging-etw.whylag.jsonl.zst")
    }

    #[test]
    fn diagnoses_real_fixture_stores_history_and_exports_png_and_archive() {
        let fixture = workspace_fixture_path();
        assert!(
            fixture.is_file(),
            "expected real fixture at {}",
            fixture.display()
        );

        let dir =
            std::env::temp_dir().join(format!("whylag_desktop_cmd_test_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let store = LocalStore::new(dir.clone()).expect("create store");

        let record = diagnose_and_store_archive(&store, &fixture).expect("diagnose fixture");
        assert!(record.summary.has_archive);
        assert!(record.report.metrics.avg_fps > 0.0);

        let png_out = dir.join("exported_card.png");
        let png_res = export_report_png_to_path(&store, &record.summary.id, &png_out, 2.0)
            .expect("render png");
        assert!(png_res.saved);
        assert_eq!(png_res.width, Some(1840));
        assert!(png_res.size_bytes.unwrap_or(0) > 10_000);
        let png_bytes = fs::read(&png_out).expect("read png");
        assert_eq!(&png_bytes[..8], b"\x89PNG\r\n\x1a\n");

        let archive_out = dir.join("exported_copy.whylag.jsonl.zst");
        let src_archive = store
            .stored_archive_path(&record.summary.id)
            .expect("stored archive path");
        let archive_res =
            export_verified_archive_to_path(&src_archive, &archive_out).expect("export archive");
        assert!(archive_res.saved);
        assert!(archive_res.size_bytes.unwrap_or(0) > 1_000);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn system_overview_returns_sanitized_non_empty_summary() {
        let overview = collect_system_overview(None, ReportLocale::ZhCn);
        assert_ne!(overview.hardware_summary, "");
        assert!(!whylag_schema::contains_personal_path(
            &overview.hardware_summary
        ));

        let en_overview = collect_system_overview(None, ReportLocale::EnUs);
        assert_ne!(en_overview.hardware_summary, "");
    }

    #[test]
    fn switches_stored_history_record_to_english_via_reanalysis() {
        let fixture = workspace_fixture_path();
        let dir = std::env::temp_dir().join(format!(
            "whylag_desktop_i18n_cmd_test_{}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let store = LocalStore::new(dir.clone()).expect("create store");

        let zh_record = diagnose_and_store_archive(&store, &fixture).expect("diagnose zh");
        assert_eq!(zh_record.report.locale, ReportLocale::ZhCn);
        assert!(
            zh_record
                .report
                .timeline
                .as_ref()
                .is_some_and(|t| t.points.len() >= 20)
        );

        let en_record = store
            .load_record_for_locale(&zh_record.summary.id, ReportLocale::EnUs)
            .expect("re-diagnose in english");
        assert_eq!(en_record.report.locale, ReportLocale::EnUs);
        assert!(en_record.report.timeline.is_some());
        assert_eq!(en_record.report.primary.kind, zh_record.report.primary.kind);
        assert!(
            !en_record
                .report
                .primary
                .label
                .chars()
                .any(|c| ('\u{4E00}'..='\u{9FFF}').contains(&c))
        );

        let _ = fs::remove_dir_all(&dir);
    }
}
