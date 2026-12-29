//! Live desktop recording state machine coordinating global `RegisterHotKey`, system tray
//! residency, 3-second frame capture guard, audio cues, and automatic post-capture diagnosis.
//!
//! All Win32 FFI lives strictly inside `whylag-collector-win`; this module contains zero `unsafe`.

use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::Serialize;
use tauri::{AppHandle, Emitter};
use whylag_schema::ReportLocale;

use crate::commands::{diagnose_and_store_archive, resolve_presentmon_sdk_dir};
use crate::error::DesktopError;
use crate::store::LocalStore;
use crate::tray::{
    default_tray_tooltip, hide_main_window, restore_main_window, update_tray_tooltip,
};

/// Tauri event channel emitting [`RecordingStatus`] snapshots to the frontend.
pub const RECORDING_STATUS_EVENT: &str = "whylag://recording-status";

/// Maximum safety duration for one interactive live capture session (10 minutes).
const MAX_LIVE_CAPTURE_SECS: u64 = 600;

/// Lifecycle phase of the live desktop recording controller.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RecordingPhase {
    /// No active hotkey armed or capture running.
    Idle,
    /// Global hotkey is registered and waiting for the player to press it inside a game.
    Armed,
    /// Actively recording game frames and supplemental telemetry.
    Recording,
    /// Capture finished; running `whylag-engine` offline analysis and persisting report.
    Analyzing,
}

/// Real-time recording status snapshot mirrored to the frontend UI.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct RecordingStatus {
    /// Current lifecycle phase.
    pub phase: RecordingPhase,
    /// Active or configured global shortcut label (e.g. `"F9"`).
    pub hotkey: String,
    /// Sanitized basename of the currently recorded target game process, if any.
    pub target_process: Option<String>,
    /// Process ID of the currently recorded target game, if any.
    pub target_pid: Option<u32>,
    /// `true` once the first `Present` frame is received from the target process.
    pub first_frame_captured: bool,
    /// `true` if the 3-second capture guard fired with zero frames received.
    pub capture_guard_alert: bool,
    /// `true` if lightweight kernel `ETW` (`DiskIO` / `HardFault`) is active in this session.
    pub kernel_etw_active: bool,
    /// Human-readable Chinese status message shown in UI banners and tray tooltip.
    pub status_message: String,
    /// Last user-facing error from arming or recording, if any.
    pub last_error: Option<String>,
    /// Newly created local history ID once diagnosis succeeds (triggers auto-open in UI).
    pub completed_history_id: Option<String>,
    /// Basename of a retained sanitized archive in `failed-captures/` when capture succeeded
    /// but post-capture diagnosis failed (`ADR-0004`).
    pub retained_failed_archive: Option<String>,
}

impl RecordingStatus {
    /// Constructs a clean `Idle` status snapshot in Simplified Chinese.
    #[must_use]
    pub fn idle(hotkey: String) -> Self {
        Self::idle_localized(hotkey, ReportLocale::ZhCn)
    }

    /// Constructs a clean `Idle` status snapshot in the requested [`ReportLocale`].
    #[must_use]
    pub fn idle_localized(hotkey: String, locale: ReportLocale) -> Self {
        Self {
            phase: RecordingPhase::Idle,
            hotkey,
            target_process: None,
            target_pid: None,
            first_frame_captured: false,
            capture_guard_alert: false,
            kernel_etw_active: false,
            status_message: if locale.is_english() {
                "Ready: click Arm Capture, switch to your game, and press the shortcut to begin."
            } else {
                "就绪：点击【准备录制】后切入游戏按快捷键即可开始体检"
            }
            .to_owned(),
            last_error: None,
            completed_history_id: None,
            retained_failed_archive: None,
        }
    }
}

/// Validates and canonicalizes a user-supplied global shortcut string.
///
/// # Errors
///
/// Returns [`DesktopError::InvalidInput`] if the hotkey syntax is invalid or unsafe.
pub fn validate_hotkey_str(input: &str) -> Result<String, DesktopError> {
    #[cfg(windows)]
    {
        let spec = whylag_collector_win::HotkeySpec::parse(input)
            .map_err(|e| DesktopError::InvalidInput(e.to_string()))?;
        Ok(spec.label)
    }

    #[cfg(not(windows))]
    {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(DesktopError::InvalidInput("快捷键不能为空".to_owned()));
        }
        Ok(trimmed.to_uppercase())
    }
}

struct ControllerInner {
    status: RecordingStatus,
    stop_flag: Option<Arc<AtomicBool>>,
    #[cfg(windows)]
    hotkey_listener: Option<whylag_collector_win::GlobalHotkeyListener>,
    sdk_dir: Option<PathBuf>,
    sound_enabled: bool,
    sound_volume: u8,
    locale: ReportLocale,
}

/// Thread-safe coordinator for desktop live recording, hotkey registration, and tray updates.
pub struct RecordingController {
    inner: Mutex<ControllerInner>,
    store_base_dir: PathBuf,
}

impl RecordingController {
    /// Creates an idle [`RecordingController`] targeting `store_base_dir` in default Chinese.
    #[must_use]
    pub fn new(store_base_dir: PathBuf, default_hotkey: String) -> Self {
        Self::new_with_locale(store_base_dir, default_hotkey, ReportLocale::ZhCn)
    }

    /// Creates an idle [`RecordingController`] targeting `store_base_dir` in `locale`.
    #[must_use]
    pub fn new_with_locale(
        store_base_dir: PathBuf,
        default_hotkey: String,
        locale: ReportLocale,
    ) -> Self {
        Self {
            inner: Mutex::new(ControllerInner {
                status: RecordingStatus::idle_localized(default_hotkey, locale),
                stop_flag: None,
                #[cfg(windows)]
                hotkey_listener: None,
                sdk_dir: None,
                sound_enabled: true,
                sound_volume: 80,
                locale,
            }),
            store_base_dir,
        }
    }

    /// Updates the active display language used for live status banners and tray tooltips.
    pub fn set_locale(&self, locale: ReportLocale) {
        if let Ok(mut guard) = self.inner.lock() {
            guard.locale = locale;
            if guard.status.phase == RecordingPhase::Idle && guard.status.last_error.is_none() {
                let hk = guard.status.hotkey.clone();
                guard.status = RecordingStatus::idle_localized(hk, locale);
            }
        }
    }

    /// Returns a snapshot of the current [`RecordingStatus`].
    #[must_use]
    pub fn status(&self) -> RecordingStatus {
        self.inner.lock().map_or_else(
            |_| RecordingStatus::idle("F9".to_owned()),
            |g| g.status.clone(),
        )
    }

    /// Returns `true` while armed, actively recording, or analyzing a live capture.
    #[must_use]
    pub fn is_busy(&self) -> bool {
        self.inner
            .lock()
            .is_ok_and(|g| g.status.phase != RecordingPhase::Idle)
    }

    /// Registers the configured Win32 `RegisterHotKey` shortcut, hides the main window to the
    /// system tray, and enters [`RecordingPhase::Armed`].
    ///
    /// # Errors
    ///
    /// Returns [`DesktopError`] if already recording, `PresentMon` SDK is missing, or Windows
    /// rejects hotkey registration.
    pub fn arm(
        self: &Arc<Self>,
        app: &AppHandle,
        store: &LocalStore,
    ) -> Result<RecordingStatus, DesktopError> {
        let settings = store.load_settings()?;
        let locale = settings.language;
        let en = locale.is_english();
        let canonical_hotkey = validate_hotkey_str(&settings.hotkey)?;

        #[cfg(not(windows))]
        {
            let _ = (app, canonical_hotkey, locale);
            return Err(DesktopError::InvalidInput(if en {
                "Live game capture is only supported on Windows; use offline trace analysis here."
            } else {
                "实时游戏录制仅支持 Windows 平台，当前环境请使用离线回放包分析"
            }
            .to_owned()));
        }

        #[cfg(windows)]
        {
            let sdk_dir = resolve_arm_sdk_dir(settings.presentmon_sdk_dir.as_deref(), en)?;

            {
                let mut guard = self
                    .inner
                    .lock()
                    .map_err(|_| DesktopError::Internal("录制状态锁异常".to_owned()))?;
                if matches!(
                    guard.status.phase,
                    RecordingPhase::Recording | RecordingPhase::Analyzing
                ) {
                    return Err(DesktopError::InvalidInput(
                        if en {
                            "A capture or analysis is already in progress; stop it first"
                        } else {
                            "当前正在录制或分析中，请先结束本次录制"
                        }
                        .to_owned(),
                    ));
                }
                // Release any previously armed hotkey before registering a new one so repeated
                // arm clicks never collide with our own registration.
                guard.hotkey_listener = None;
            }

            let spec = whylag_collector_win::HotkeySpec::parse(&canonical_hotkey)
                .map_err(|e| DesktopError::InvalidInput(e.to_string()))?;

            let controller_ref = Arc::clone(self);
            let app_handle = app.clone();
            let listener = whylag_collector_win::GlobalHotkeyListener::register(spec, move || {
                let ctrl = Arc::clone(&controller_ref);
                let ah = app_handle.clone();
                let _ = std::thread::Builder::new()
                    .name("whylag-hotkey-dispatch".to_owned())
                    .spawn(move || ctrl.on_hotkey_pressed(&ah));
            })
            .map_err(|e| DesktopError::Internal(e.to_string()))?;

            let snapshot = {
                let mut guard = self
                    .inner
                    .lock()
                    .map_err(|_| DesktopError::Internal("录制状态锁异常".to_owned()))?;
                guard.hotkey_listener = Some(listener);
                guard.sdk_dir = Some(sdk_dir);
                guard.sound_enabled = settings.sound_enabled;
                guard.sound_volume = settings.sound_volume;
                guard.locale = locale;
                guard.status = RecordingStatus {
                    phase: RecordingPhase::Armed,
                    hotkey: canonical_hotkey.clone(),
                    target_process: None,
                    target_pid: None,
                    first_frame_captured: false,
                    capture_guard_alert: false,
                    kernel_etw_active: false,
                    status_message: if en {
                        format!(
                            "Armed in tray: switch into your game and press {canonical_hotkey} to start capturing"
                        )
                    } else {
                        format!("已进入托盘待命：请切入游戏画面后按 {canonical_hotkey} 开始录制")
                    },
                    last_error: None,
                    completed_history_id: None,
                    retained_failed_archive: None,
                };
                guard.status.clone()
            };

            whylag_collector_win::play_audio_cue(
                whylag_collector_win::AudioCue::Armed,
                settings.sound_enabled,
                settings.sound_volume,
            );
            emit_and_sync_tray(app, &snapshot, locale);
            hide_main_window(app);
            Ok(snapshot)
        }
    }

    /// Stops an active live capture (triggering offline diagnosis) or disarms an armed listener.
    #[must_use]
    pub fn stop_or_cancel(&self, app: &AppHandle) -> RecordingStatus {
        let mut play_stop_cue = None;
        let mut should_restore = false;

        let (snapshot, locale) = {
            let Ok(mut guard) = self.inner.lock() else {
                return RecordingStatus::idle("F9".to_owned());
            };
            let locale = guard.locale;
            let en = locale.is_english();
            let snap = match guard.status.phase {
                RecordingPhase::Idle | RecordingPhase::Analyzing => guard.status.clone(),
                RecordingPhase::Armed => {
                    #[cfg(windows)]
                    {
                        guard.hotkey_listener = None;
                    }
                    let hk = guard.status.hotkey.clone();
                    guard.status = RecordingStatus::idle_localized(hk, locale);
                    if en {
                        "Tray standby cancelled"
                    } else {
                        "已取消托盘待命录制"
                    }
                    .clone_into(&mut guard.status.status_message);
                    should_restore = true;
                    guard.status.clone()
                }
                RecordingPhase::Recording => {
                    if let Some(flag) = &guard.stop_flag {
                        flag.store(true, Ordering::SeqCst);
                    }
                    if en {
                        "Stopping capture and generating diagnosis report..."
                    } else {
                        "正在结束录制并生成诊断报告..."
                    }
                    .clone_into(&mut guard.status.status_message);
                    play_stop_cue = Some((guard.sound_enabled, guard.sound_volume));
                    guard.status.clone()
                }
            };
            (snap, locale)
        };

        #[cfg(windows)]
        if let Some((enabled, volume)) = play_stop_cue {
            whylag_collector_win::play_audio_cue(
                whylag_collector_win::AudioCue::RecordingStopped,
                enabled,
                volume,
            );
        }

        #[cfg(not(windows))]
        let _ = play_stop_cue;

        emit_and_sync_tray(app, &snapshot, locale);
        if should_restore {
            restore_main_window(app);
        }
        snapshot
    }

    #[cfg(windows)]
    fn on_hotkey_pressed(self: &Arc<Self>, app: &AppHandle) {
        let phase = self.status().phase;
        match phase {
            RecordingPhase::Armed => self.start_live_capture(app),
            RecordingPhase::Recording => {
                let _ = self.stop_or_cancel(app);
            }
            RecordingPhase::Idle | RecordingPhase::Analyzing => {}
        }
    }

    #[cfg(windows)]
    #[allow(clippy::too_many_lines)]
    fn start_live_capture(self: &Arc<Self>, app: &AppHandle) {
        use whylag_collector_win::{
            AudioCue, KernelEtwStatus, PresentMonConnectionMode, RecordConfig, RecordProgress,
            SessionRecorder, foreground_process_info, play_audio_cue,
        };

        let self_pid = std::process::id();
        let fg = foreground_process_info();

        let Some((target_pid, target_name)) = fg.filter(|(pid, _)| *pid != self_pid) else {
            let (snapshot, sound_cfg, locale) = {
                let Ok(mut guard) = self.inner.lock() else {
                    return;
                };
                let locale = guard.locale;
                guard.status.capture_guard_alert = true;
                guard.status.status_message = if locale.is_english() {
                    format!(
                        "Focus is not on a game window. Switch into your game and press {} again.",
                        guard.status.hotkey
                    )
                } else {
                    format!(
                        "当前焦点不在游戏窗口，请先切入游戏后再按 {}",
                        guard.status.hotkey
                    )
                };
                (
                    guard.status.clone(),
                    (guard.sound_enabled, guard.sound_volume),
                    locale,
                )
            };
            play_audio_cue(AudioCue::CaptureGuardAlert, sound_cfg.0, sound_cfg.1);
            emit_and_sync_tray(app, &snapshot, locale);
            return;
        };

        let stop_flag = Arc::new(AtomicBool::new(false));
        let (sdk_dir, sound_enabled, sound_volume, hotkey, locale, snapshot) = {
            let Ok(mut guard) = self.inner.lock() else {
                return;
            };
            if guard.status.phase != RecordingPhase::Armed {
                return;
            }
            let Some(sdk_dir) = guard.sdk_dir.clone() else {
                return;
            };
            let locale = guard.locale;
            guard.stop_flag = Some(Arc::clone(&stop_flag));
            guard.status.phase = RecordingPhase::Recording;
            guard.status.target_process = Some(target_name.clone());
            guard.status.target_pid = Some(target_pid);
            guard.status.first_frame_captured = false;
            guard.status.capture_guard_alert = false;
            guard.status.kernel_etw_active = false;
            guard.status.last_error = None;
            guard.status.completed_history_id = None;
            guard.status.retained_failed_archive = None;
            guard.status.status_message = if locale.is_english() {
                format!(
                    "Recording {target_name} (waiting for first frame, press {} to stop)",
                    guard.status.hotkey
                )
            } else {
                format!(
                    "正在录制 {target_name}（等待首帧确认，再按 {} 结束）",
                    guard.status.hotkey
                )
            };
            (
                sdk_dir,
                guard.sound_enabled,
                guard.sound_volume,
                guard.status.hotkey.clone(),
                locale,
                guard.status.clone(),
            )
        };

        emit_and_sync_tray(app, &snapshot, locale);

        let temp_dir = self.store_base_dir.join("temp");
        let _ = fs::create_dir_all(&temp_dir);
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_millis());
        let temp_archive = temp_dir.join(format!("live-{stamp}.whylag.jsonl.zst"));

        let record_cfg = RecordConfig::new(
            target_pid,
            Duration::from_secs(MAX_LIVE_CAPTURE_SECS),
            temp_archive.clone(),
            PresentMonConnectionMode::PrivateService { sdk_dir },
        );

        let controller_ref = Arc::clone(self);
        let app_handle = app.clone();
        let store_dir = self.store_base_dir.clone();
        let en = locale.is_english();

        let _ = std::thread::Builder::new()
            .name("whylag-live-recorder".to_owned())
            .spawn(move || {
                let record_res = SessionRecorder::record_until(&record_cfg, &stop_flag, |ev| {
                    match ev {
                        RecordProgress::Started {
                            kernel_etw_status, ..
                        } => {
                            let etw_ok = matches!(kernel_etw_status, KernelEtwStatus::Active);
                            let snap = controller_ref.inner.lock().ok().map(|mut guard| {
                                guard.status.kernel_etw_active = etw_ok;
                                guard.status.clone()
                            });
                            if let Some(snap) = snap {
                                emit_and_sync_tray(&app_handle, &snap, locale);
                            }
                        }
                        RecordProgress::FirstFrameCaptured { latency_ms } => {
                            play_audio_cue(AudioCue::CaptureConfirmed, sound_enabled, sound_volume);
                            let snap = controller_ref.inner.lock().ok().map(|mut guard| {
                                guard.status.first_frame_captured = true;
                                guard.status.capture_guard_alert = false;
                                guard.status.status_message = if en {
                                    format!(
                                        "Captured live frames from {target_name} ({latency_ms:.0} ms). Press {hotkey} to stop and diagnose."
                                    )
                                } else {
                                    format!(
                                        "已捕获 {target_name} 真实帧流（{latency_ms:.0} ms），再按 {hotkey} 结束并分析"
                                    )
                                };
                                guard.status.clone()
                            });
                            if let Some(snap) = snap {
                                emit_and_sync_tray(&app_handle, &snap, locale);
                            }
                        }
                        RecordProgress::CaptureGuardAlert { elapsed_secs } => {
                            play_audio_cue(
                                AudioCue::CaptureGuardAlert,
                                sound_enabled,
                                sound_volume,
                            );
                            let snap = controller_ref.inner.lock().ok().map(|mut guard| {
                                guard.status.capture_guard_alert = true;
                                guard.status.status_message = if en {
                                    format!(
                                        "3s capture guard alert: {elapsed_secs:.1}s elapsed with 0 frames from {target_name} (check game window focus or anti-cheat elevation)"
                                    )
                                } else {
                                    format!(
                                        "3 秒防盲录告警：已录制 {elapsed_secs:.1}s 但未检测到 {target_name} 画面帧（请检查游戏窗口焦点或反作弊拦截）"
                                    )
                                };
                                guard.status.clone()
                            });
                            if let Some(snap) = snap {
                                emit_and_sync_tray(&app_handle, &snap, locale);
                            }
                        }
                    }
                });

                // Transition to Analyzing and unregister global hotkey.
                let analyzing_snap = {
                    let Ok(mut guard) = controller_ref.inner.lock() else {
                        let _ = fs::remove_file(&temp_archive);
                        return;
                    };
                    guard.stop_flag = None;
                    guard.hotkey_listener = None;
                    guard.status.phase = RecordingPhase::Analyzing;
                    if en {
                        "Capture complete — filtering menus and generating diagnosis report..."
                    } else {
                        "录制完成，正在清洗脏片段并生成诊断报告..."
                    }
                    .clone_into(&mut guard.status.status_message);
                    guard.status.clone()
                };
                emit_and_sync_tray(&app_handle, &analyzing_snap, locale);

                let mut retained_failed_archive: Option<String> = None;
                let final_result = match record_res {
                    Ok(summary) => match LocalStore::new(store_dir) {
                        Ok(store) => match diagnose_and_store_archive(&store, &temp_archive) {
                            Ok(record) => Ok(record),
                            Err(err) => {
                                if let Ok(retained_name) = store
                                    .retain_failed_capture(&temp_archive, &summary.target.process_name)
                                {
                                    retained_failed_archive = Some(retained_name);
                                }
                                Err(err)
                            }
                        },
                        Err(err) => Err(err),
                    },
                    Err(err) => Err(DesktopError::Internal(if en {
                        format!("Capture failed: {err}")
                    } else {
                        format!("录制失败：{err}")
                    })),
                };
                let _ = fs::remove_file(&temp_archive);

                let final_snap = {
                    let Ok(mut guard) = controller_ref.inner.lock() else {
                        return;
                    };
                    let mut next = RecordingStatus::idle_localized(hotkey, locale);
                    match final_result {
                        Ok(record) => {
                            next.completed_history_id = Some(record.summary.id);
                            next.status_message = if en {
                                format!(
                                    "Live diagnosis complete for {}",
                                    record.report.game_name
                                )
                            } else {
                                format!("已完成《{}》实机录制诊断", record.report.game_name)
                            };
                        }
                        Err(err) => {
                            let err_text = err.display_localized(locale);
                            let msg = if let Some(ref retained) = retained_failed_archive {
                                if en {
                                    format!(
                                        "{err_text} (Sanitized archive saved to failed-captures/{retained}; click Open Data Folder to inspect or submit feedback.)"
                                    )
                                } else {
                                    format!(
                                        "{err_text}（本次脱敏回放包已保留为 failed-captures/{retained}，可点击“打开数据目录”查看或反馈）"
                                    )
                                }
                            } else {
                                err_text
                            };
                            next.retained_failed_archive = retained_failed_archive;
                            next.last_error = Some(msg.clone());
                            next.status_message = msg;
                        }
                    }
                    guard.status = next;
                    guard.status.clone()
                };

                emit_and_sync_tray(&app_handle, &final_snap, locale);
                restore_main_window(&app_handle);
            });
    }
}

#[cfg(windows)]
fn resolve_arm_sdk_dir(sdk_dir_override: Option<&str>, en: bool) -> Result<PathBuf, DesktopError> {
    let sdk_dir = resolve_presentmon_sdk_dir(sdk_dir_override).ok_or_else(|| {
        DesktopError::NotFound(
            if en {
                "Local PresentMon SDK (PresentMonAPI2.dll / PresentMonService.exe) not found; check the SDK path in Settings"
            } else {
                "未检测到本地 PresentMon SDK（PresentMonAPI2.dll / PresentMonService.exe），请在设置中检查路径"
            }
            .to_owned(),
        )
    })?;

    if whylag_collector_win::presentmon::resolve_service_exe_path(&sdk_dir).is_none() {
        return Err(DesktopError::NotFound(
            if en {
                "PresentMonService.exe not found in SDK directory; cannot start private telemetry service"
            } else {
                "SDK 目录缺少 PresentMonService.exe，无法启动私有采集服务"
            }
            .to_owned(),
        ));
    }

    Ok(sdk_dir)
}

fn emit_and_sync_tray(app: &AppHandle, status: &RecordingStatus, locale: ReportLocale) {
    let en = locale.is_english();
    let tooltip = match status.phase {
        RecordingPhase::Idle => default_tray_tooltip(locale).to_owned(),
        RecordingPhase::Armed => {
            if en {
                format!("WhyLag — Armed (press {} in-game)", status.hotkey)
            } else {
                format!("WhyLag — 待命（按 {} 开录）", status.hotkey)
            }
        }
        RecordingPhase::Recording => {
            if status.capture_guard_alert {
                if en {
                    "WhyLag — ⚠ No frames detected after 3s".to_owned()
                } else {
                    "WhyLag — ⚠ 3 秒未检测到游戏帧流".to_owned()
                }
            } else if en {
                format!(
                    "WhyLag — Recording: {}",
                    status.target_process.as_deref().unwrap_or("Game")
                )
            } else {
                format!(
                    "WhyLag — 录制中：{}",
                    status.target_process.as_deref().unwrap_or("目标游戏")
                )
            }
        }
        RecordingPhase::Analyzing => {
            if en {
                "WhyLag — Generating diagnosis report...".to_owned()
            } else {
                "WhyLag — 正在生成诊断报告...".to_owned()
            }
        }
    };
    update_tray_tooltip(app, &tooltip);
    let _ = app.emit(RECORDING_STATUS_EVENT, status);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_canonical_hotkeys_and_rejects_invalid_ones() {
        assert_eq!(validate_hotkey_str(" f9 ").expect("valid F9"), "F9");
        assert_eq!(
            validate_hotkey_str("shift+ctrl+f10").expect("valid combo"),
            "Ctrl+Shift+F10"
        );
        assert!(validate_hotkey_str("").is_err());
        #[cfg(windows)]
        assert!(validate_hotkey_str("R").is_err());
    }

    #[test]
    fn controller_starts_idle_and_reports_not_busy() {
        let dir = std::env::temp_dir().join("whylag_recording_ctrl_test");
        let ctrl = RecordingController::new(dir, "F9".to_owned());
        let status = ctrl.status();
        assert_eq!(status.phase, RecordingPhase::Idle);
        assert_eq!(status.hotkey, "F9");
        assert!(!ctrl.is_busy());
    }
}
