//! Local-only persistence for `WhyLag` desktop settings and recent diagnosis history.
//!
//! Keeps at most [`MAX_HISTORY_ENTRIES`] recent reports on disk and verifies every persisted
//! report against personal-path leaks before writing.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use whylag_engine::analyze_archive_with_locale;
use whylag_schema::{
    BottleneckKind, Confidence, DiagnosisReport, ReportLocale, SeverityLight,
    contains_personal_path, read_archive_from_path, validate_archive,
};

use crate::error::DesktopError;

/// Maximum number of diagnosis runs retained in local history per `prd.md`.
pub const MAX_HISTORY_ENTRIES: usize = 20;

/// Maximum number of failed-diagnosis sanitized archives retained in `failed-captures/` per `ADR-0004`.
pub const MAX_FAILED_CAPTURES: usize = 5;

static ID_COUNTER: AtomicU64 = AtomicU64::new(1);

/// User-configurable preferences stored locally in `settings.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DesktopSettings {
    /// Global capture toggle shortcut label (default `"F9"`).
    pub hotkey: String,
    /// Whether start/alert/stop audio cues are enabled.
    pub sound_enabled: bool,
    /// Cue audio volume (`0..=100`).
    pub sound_volume: u8,
    /// Whether Windows status notifications are enabled.
    pub notifications_enabled: bool,
    /// Optional local override path to a directory containing `PresentMon` SDK binaries.
    pub presentmon_sdk_dir: Option<String>,
    /// Preferred UI and diagnosis report language (`zh-cn` or `en-us`).
    #[serde(default)]
    pub language: ReportLocale,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            hotkey: "F9".to_owned(),
            sound_enabled: true,
            sound_volume: 80,
            notifications_enabled: true,
            presentmon_sdk_dir: None,
            language: ReportLocale::ZhCn,
        }
    }
}

impl DesktopSettings {
    /// Returns a normalized copy with clamped bounds and trimmed strings.
    #[must_use]
    pub fn normalized(mut self) -> Self {
        let trimmed = self.hotkey.trim();
        self.hotkey = if trimmed.is_empty() {
            "F9".to_owned()
        } else {
            trimmed.to_uppercase()
        };
        self.sound_volume = self.sound_volume.min(100);
        self.presentmon_sdk_dir = self
            .presentmon_sdk_dir
            .map(|p| p.trim().to_owned())
            .filter(|p| !p.is_empty());
        self
    }
}

/// Compact summary row displayed in the Home view history list.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistorySummary {
    /// Unique identifier for this history entry.
    pub id: String,
    /// Creation timestamp in Unix epoch seconds.
    pub created_at_unix_secs: u64,
    /// Sanitized game title or process basename.
    pub game_name: String,
    /// Top-level traffic-light severity indicator.
    pub severity: SeverityLight,
    /// Short localized label of the primary bottleneck.
    pub primary_label: String,
    /// Structured primary bottleneck kind for instant UI localization across language switches.
    #[serde(default)]
    pub primary_kind: Option<BottleneckKind>,
    /// Confidence level of the primary finding.
    pub primary_confidence: Confidence,
    /// Effective average FPS.
    pub avg_fps: f64,
    /// `1% Low` FPS floor.
    pub one_percent_low_fps: f64,
    /// Effective gameplay duration in seconds.
    pub effective_duration_secs: f64,
    /// Whether a sanitized `.whylag.jsonl.zst` archive copy is stored for re-export.
    pub has_archive: bool,
}

/// Full history payload containing both index metadata and the structured report.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct HistoryRecord {
    /// Summary metadata for list display and export referencing.
    pub summary: HistorySummary,
    /// Full structured diagnosis report.
    pub report: DiagnosisReport,
}

/// File-backed store managing settings, up to 20 recent reports, and sanitized archive copies.
#[derive(Debug, Clone)]
pub struct LocalStore {
    base_dir: PathBuf,
}

impl LocalStore {
    /// Creates a store rooted at `base_dir`, creating subdirectories on demand.
    ///
    /// # Errors
    ///
    /// Returns [`DesktopError::Io`] if the storage directories cannot be created.
    pub fn new(base_dir: PathBuf) -> Result<Self, DesktopError> {
        let store = Self { base_dir };
        store.ensure_dirs()?;
        Ok(store)
    }

    /// Returns the root directory of the local data store.
    #[must_use]
    pub fn base_dir(&self) -> &Path {
        &self.base_dir
    }

    /// Loads persisted [`DesktopSettings`], falling back to defaults if absent.
    ///
    /// # Errors
    ///
    /// Returns an error if the settings file exists but cannot be read or parsed.
    pub fn load_settings(&self) -> Result<DesktopSettings, DesktopError> {
        let path = self.settings_path();
        if !path.is_file() {
            return Ok(DesktopSettings::default());
        }
        let raw = fs::read_to_string(path)?;
        let parsed: DesktopSettings = serde_json::from_str(&raw)?;
        Ok(parsed.normalized())
    }

    /// Normalizes and writes [`DesktopSettings`] to disk.
    ///
    /// # Errors
    ///
    /// Returns an error if serialization or file writing fails.
    pub fn save_settings(
        &self,
        settings: DesktopSettings,
    ) -> Result<DesktopSettings, DesktopError> {
        self.ensure_dirs()?;
        let clean = settings.normalized();
        let json = serde_json::to_string_pretty(&clean)?;
        fs::write(self.settings_path(), json)?;
        Ok(clean)
    }

    /// Lists all retained diagnosis summaries ordered newest-first.
    ///
    /// # Errors
    ///
    /// Returns an error if the history index file is unreadable or malformed.
    pub fn list_history(&self) -> Result<Vec<HistorySummary>, DesktopError> {
        let path = self.history_index_path();
        if !path.is_file() {
            return Ok(Vec::new());
        }
        let raw = fs::read_to_string(path)?;
        let entries: Vec<HistorySummary> = serde_json::from_str(&raw)?;
        Ok(entries)
    }

    /// Persists a newly diagnosed report (and optional sanitized archive copy), enforcing the
    /// [`MAX_HISTORY_ENTRIES`] cap and privacy sanitization guard.
    ///
    /// # Errors
    ///
    /// Returns [`DesktopError::InvalidInput`] if the report contains an unsanitized personal path,
    /// or an I/O / serialization error if persistence fails.
    pub fn insert_report(
        &self,
        report: DiagnosisReport,
        source_archive_path: Option<&Path>,
    ) -> Result<HistoryRecord, DesktopError> {
        validate_report_privacy(&report)?;
        self.ensure_dirs()?;

        let id = next_history_id();
        let created_at_unix_secs = current_unix_secs();

        let has_archive = if let Some(src) = source_archive_path {
            let dst = self.archive_path(&id);
            fs::copy(src, dst)?;
            true
        } else {
            false
        };

        let report_json = serde_json::to_string_pretty(&report)?;
        fs::write(self.report_path(&id), report_json)?;

        let summary = HistorySummary {
            id,
            created_at_unix_secs,
            game_name: report.game_name.clone(),
            severity: report.severity,
            primary_label: report.primary.label.clone(),
            primary_kind: Some(report.primary.kind),
            primary_confidence: report.primary.confidence,
            avg_fps: report.metrics.avg_fps,
            one_percent_low_fps: report.metrics.one_percent_low_fps,
            effective_duration_secs: report.effective_duration_secs,
            has_archive,
        };

        let mut index = self.list_history().unwrap_or_default();
        index.insert(0, summary.clone());

        while index.len() > MAX_HISTORY_ENTRIES {
            if let Some(evicted) = index.pop() {
                self.remove_entry_files(&evicted.id);
            }
        }

        self.write_index(&index)?;
        Ok(HistoryRecord { summary, report })
    }

    /// Loads a full [`HistoryRecord`] by its `id`.
    ///
    /// # Errors
    ///
    /// Returns [`DesktopError::NotFound`] if the entry or report file is missing.
    pub fn load_record(&self, id: &str) -> Result<HistoryRecord, DesktopError> {
        validate_history_id(id)?;
        let index = self.list_history()?;
        let summary = index
            .into_iter()
            .find(|item| item.id == id)
            .ok_or_else(|| DesktopError::NotFound(id.to_owned()))?;
        let report_path = self.report_path(id);
        if !report_path.is_file() {
            return Err(DesktopError::NotFound(id.to_owned()));
        }
        let raw = fs::read_to_string(report_path)?;
        let report: DiagnosisReport = serde_json::from_str(&raw)?;
        Ok(HistoryRecord { summary, report })
    }

    /// Loads a full [`HistoryRecord`] and, when its stored language differs from `locale` and
    /// a sanitized `.whylag.jsonl.zst` archive copy is available, re-runs offline diagnosis in
    /// `locale` so both the UI and exported PNG match the active language (`ADR-0005`).
    ///
    /// # Errors
    ///
    /// Returns [`DesktopError::NotFound`] if the entry does not exist, or an I/O / parse error.
    pub fn load_record_for_locale(
        &self,
        id: &str,
        locale: ReportLocale,
    ) -> Result<HistoryRecord, DesktopError> {
        let mut record = self.load_record(id)?;
        let needs_reanalysis = record.report.locale != locale || record.report.timeline.is_none();
        if needs_reanalysis
            && let Ok(archive_path) = self.stored_archive_path(id)
            && let Ok(archive) = read_archive_from_path(&archive_path)
            && let Ok(localized_report) = analyze_archive_with_locale(&archive, locale)
        {
            record
                .summary
                .primary_label
                .clone_from(&localized_report.primary.label);
            record.summary.primary_kind = Some(localized_report.primary.kind);
            record.report = localized_report;
        }
        Ok(record)
    }

    /// Returns the stored sanitized `.whylag.jsonl.zst` archive path for `id`, if present.
    ///
    /// # Errors
    ///
    /// Returns [`DesktopError::InvalidInput`] for invalid IDs or [`DesktopError::NotFound`] if no
    /// archive copy exists for `id`.
    pub fn stored_archive_path(&self, id: &str) -> Result<PathBuf, DesktopError> {
        validate_history_id(id)?;
        let path = self.archive_path(id);
        if path.is_file() {
            Ok(path)
        } else {
            Err(DesktopError::NotFound(format!(
                "历史记录 {id} 没有关联的脱敏回放包"
            )))
        }
    }

    /// Deletes a single history entry and its associated report/archive files, returning the
    /// updated summary list.
    ///
    /// # Errors
    ///
    /// Returns an error if the ID is invalid or updating the index fails.
    pub fn delete_entry(&self, id: &str) -> Result<Vec<HistorySummary>, DesktopError> {
        validate_history_id(id)?;
        let mut index = self.list_history()?;
        index.retain(|item| item.id != id);
        self.remove_entry_files(id);
        self.write_index(&index)?;
        Ok(index)
    }

    /// Removes all stored diagnosis history entries, their files, and retained failed captures.
    ///
    /// # Errors
    ///
    /// Returns an error if rewriting the empty index fails.
    pub fn clear_history(&self) -> Result<(), DesktopError> {
        let index = self.list_history().unwrap_or_default();
        for item in &index {
            self.remove_entry_files(&item.id);
        }
        if let Ok(entries) = fs::read_dir(self.failed_captures_dir()) {
            for entry in entries.flatten() {
                let _ = fs::remove_file(entry.path());
            }
        }
        self.write_index(&[])
    }

    /// Validates and retains a sanitized `.whylag.jsonl.zst` archive whose post-capture diagnosis
    /// failed (`ADR-0004`), enforcing the bounded [`MAX_FAILED_CAPTURES`] FIFO cap.
    ///
    /// Returns the stored basename under `failed-captures/` (never leaking personal paths).
    ///
    /// # Errors
    ///
    /// Returns [`DesktopError`] if the archive is unreadable, fails schema/privacy validation, or
    /// cannot be copied into `failed-captures/`.
    pub fn retain_failed_capture(
        &self,
        src_path: &Path,
        process_name: &str,
    ) -> Result<String, DesktopError> {
        let archive = read_archive_from_path(src_path)?;
        validate_archive(&archive)?;
        self.ensure_dirs()?;

        let dir = self.failed_captures_dir();
        let file_name = next_failed_capture_filename(process_name);
        let dst = dir.join(&file_name);
        fs::copy(src_path, &dst)?;

        prune_failed_captures(&dir, MAX_FAILED_CAPTURES);
        Ok(file_name)
    }

    /// Lists currently retained failed-capture archive filenames (oldest to newest).
    #[must_use]
    pub fn list_failed_captures(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.failed_captures_dir()) else {
            return Vec::new();
        };
        let mut names: Vec<String> = entries
            .flatten()
            .filter_map(|e| {
                let name = e.file_name().to_string_lossy().into_owned();
                name.ends_with(".whylag.jsonl.zst").then_some(name)
            })
            .collect();
        names.sort();
        names
    }

    fn ensure_dirs(&self) -> Result<(), DesktopError> {
        fs::create_dir_all(self.reports_dir())?;
        fs::create_dir_all(self.archives_dir())?;
        fs::create_dir_all(self.failed_captures_dir())?;
        Ok(())
    }

    fn settings_path(&self) -> PathBuf {
        self.base_dir.join("settings.json")
    }

    fn history_dir(&self) -> PathBuf {
        self.base_dir.join("history")
    }

    fn failed_captures_dir(&self) -> PathBuf {
        self.base_dir.join("failed-captures")
    }

    fn history_index_path(&self) -> PathBuf {
        self.history_dir().join("index.json")
    }

    fn reports_dir(&self) -> PathBuf {
        self.history_dir().join("reports")
    }

    fn archives_dir(&self) -> PathBuf {
        self.history_dir().join("archives")
    }

    fn report_path(&self, id: &str) -> PathBuf {
        self.reports_dir().join(format!("{id}.json"))
    }

    fn archive_path(&self, id: &str) -> PathBuf {
        self.archives_dir().join(format!("{id}.whylag.jsonl.zst"))
    }

    fn remove_entry_files(&self, id: &str) {
        let _ = fs::remove_file(self.report_path(id));
        let _ = fs::remove_file(self.archive_path(id));
    }

    fn write_index(&self, entries: &[HistorySummary]) -> Result<(), DesktopError> {
        self.ensure_dirs()?;
        let json = serde_json::to_string_pretty(entries)?;
        fs::write(self.history_index_path(), json)?;
        Ok(())
    }
}

fn validate_history_id(id: &str) -> Result<(), DesktopError> {
    if id.is_empty()
        || id.len() > 64
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(DesktopError::InvalidInput(format!("非法历史记录 ID: {id}")));
    }
    Ok(())
}

fn validate_report_privacy(report: &DiagnosisReport) -> Result<(), DesktopError> {
    let check = |field: &str, text: &str| -> Result<(), DesktopError> {
        if contains_personal_path(text) {
            return Err(DesktopError::InvalidInput(format!(
                "报告字段 {field} 包含未脱敏的个人路径"
            )));
        }
        Ok(())
    };

    check("game_name", &report.game_name)?;
    check("hardware_summary", &report.hardware_summary)?;
    check("primary.label", &report.primary.label)?;
    check("primary.summary", &report.primary.summary)?;
    for item in &report.primary.evidence {
        check("primary.evidence", item)?;
    }
    if let Some(sec) = &report.secondary {
        check("secondary.label", &sec.label)?;
        check("secondary.summary", &sec.summary)?;
    }
    for item in &report.stutter_breakdown {
        check("stutter_breakdown.detail", &item.detail)?;
    }
    for action in &report.actions {
        check("actions.detail", &action.detail)?;
    }
    Ok(())
}

fn current_unix_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn next_history_id() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    format!("diag-{millis}-{seq}")
}

fn next_failed_capture_filename(process_name: &str) -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis());
    let seq = ID_COUNTER.fetch_add(1, Ordering::Relaxed);
    let stem: String = process_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    let trimmed = stem.trim_matches('_');
    let label = if trimmed.is_empty() {
        "capture".to_owned()
    } else {
        trimmed.chars().take(32).collect()
    };
    format!("failed-{millis:013}-{seq:04}-{label}.whylag.jsonl.zst")
}

fn prune_failed_captures(dir: &Path, max_keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(String, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            name.ends_with(".whylag.jsonl.zst")
                .then_some((name, e.path()))
        })
        .collect();
    files.sort_by(|a, b| a.0.cmp(&b.0));

    if files.len() > max_keep {
        let excess = files.len() - max_keep;
        for (_, path) in files.into_iter().take(excess) {
            let _ = fs::remove_file(path);
        }
    }
}

#[cfg(test)]
mod tests {
    use whylag_schema::{
        BottleneckFinding, BottleneckKind, FluencyMetrics, ProMetricsSummary, SCHEMA_VERSION,
    };

    use super::*;

    fn sample_report(name: &str) -> DiagnosisReport {
        DiagnosisReport {
            schema_version: SCHEMA_VERSION,
            locale: whylag_schema::ReportLocale::ZhCn,
            game_name: name.to_owned(),
            resolution: None,
            effective_duration_secs: 60.0,
            filtered_dirty_secs: 3.0,
            frame_gen_detected: false,
            hardware_summary: "AMD Ryzen 9 7940HX | RTX 4060 (7956 MiB) | 15583 MiB RAM | NVMe SSD"
                .to_owned(),
            severity: SeverityLight::Yellow,
            metrics: FluencyMetrics {
                avg_fps: 92.4,
                one_percent_low_fps: 58.1,
                stutters_per_min: 1.0,
                total_stutters: 1,
            },
            primary: BottleneckFinding {
                kind: BottleneckKind::GpuBound,
                confidence: Confidence::High,
                label: "显卡算力瓶颈".to_owned(),
                summary: "显卡算力接近上限。".to_owned(),
                evidence: vec!["GPU Busy 占比 91%".to_owned()],
            },
            secondary: None,
            stutter_breakdown: Vec::new(),
            actions: Vec::new(),
            pro_metrics: ProMetricsSummary::default(),
            timeline: None,
        }
    }

    fn temp_store_dir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "whylag_desktop_store_test_{}_{}",
            std::process::id(),
            tag
        ));
        let _ = fs::remove_dir_all(&dir);
        dir
    }

    #[test]
    fn enforces_max_20_history_entries_and_cleans_evicted_files() {
        let dir = temp_store_dir("retention");
        let store = LocalStore::new(dir.clone()).expect("store created");

        let mut inserted_ids = Vec::new();
        for idx in 0..24 {
            let rec = store
                .insert_report(sample_report(&format!("Game-{idx}.exe")), None)
                .expect("insert succeeds");
            inserted_ids.push(rec.summary.id);
        }

        let listed = store.list_history().expect("list succeeds");
        assert_eq!(listed.len(), MAX_HISTORY_ENTRIES);
        assert_eq!(listed[0].game_name, "Game-23.exe");
        assert_eq!(listed[MAX_HISTORY_ENTRIES - 1].game_name, "Game-4.exe");

        // Oldest 4 entries must be evicted from disk as well.
        for evicted in &inserted_ids[..4] {
            assert!(store.load_record(evicted).is_err());
        }
        assert!(store.load_record(&inserted_ids[23]).is_ok());

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_roundtrip_and_clamp_bounds() {
        let dir = temp_store_dir("settings");
        let store = LocalStore::new(dir.clone()).expect("store created");

        let default_cfg = store.load_settings().expect("default settings");
        assert_eq!(default_cfg.hotkey, "F9");
        assert_eq!(default_cfg.sound_volume, 80);

        let saved = store
            .save_settings(DesktopSettings {
                hotkey: "  f10 ".to_owned(),
                sound_enabled: false,
                sound_volume: 150,
                notifications_enabled: true,
                presentmon_sdk_dir: Some("  ".to_owned()),
                language: ReportLocale::EnUs,
            })
            .expect("save settings");

        assert_eq!(saved.hotkey, "F10");
        assert_eq!(saved.sound_volume, 100);
        assert_eq!(saved.presentmon_sdk_dir, None);
        assert_eq!(saved.language, ReportLocale::EnUs);

        let reloaded = store.load_settings().expect("reload settings");
        assert_eq!(reloaded, saved);

        // Legacy settings.json without `language` must default to ZhCn.
        fs::write(
            store.settings_path(),
            r#"{"hotkey":"F9","sound_enabled":true,"sound_volume":80,"notifications_enabled":true,"presentmon_sdk_dir":null}"#,
        )
        .expect("write legacy settings");
        let legacy = store.load_settings().expect("load legacy settings");
        assert_eq!(legacy.language, ReportLocale::ZhCn);

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn rejects_unsanitized_personal_paths_before_persisting() {
        let dir = temp_store_dir("privacy");
        let store = LocalStore::new(dir.clone()).expect("store created");

        let mut leaky = sample_report("Game.exe");
        leaky.primary.summary = r"读取 C:\Users\Alice\Desktop\save.dat 失败".to_owned();

        let err = store
            .insert_report(leaky, None)
            .expect_err("must reject personal path");
        assert_eq!(err.code(), "invalid_input");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn retains_failed_captures_with_fifo_limit_and_privacy_validation() {
        use std::num::NonZeroU64;
        use whylag_schema::{
            DiskType, GpuAdapterInfo, HardwareProfile, TargetProcessInfo, TraceHeader, TraceRecord,
            TraceWriter,
        };

        let dir = temp_store_dir("failed_captures");
        let store = LocalStore::new(dir.clone()).expect("store created");

        let valid_src = dir.join("valid_temp.whylag.jsonl.zst");
        {
            let file = fs::File::create(&valid_src).expect("create valid temp");
            let mut writer = TraceWriter::new(file).expect("writer");
            writer
                .write_record(&TraceRecord::Header(TraceHeader {
                    schema_version: SCHEMA_VERSION,
                    collector_version: "0.1.0".to_owned(),
                    presentmon_version: Some("2.6.1".to_owned()),
                    qpc_frequency_hz: NonZeroU64::new(10_000_000).expect("non-zero"),
                    hardware: HardwareProfile {
                        cpu_model: "Test CPU".to_owned(),
                        physical_cores: 6,
                        logical_cores: 12,
                        total_ram_mb: 16_384,
                        gpus: vec![GpuAdapterInfo {
                            name: "Test GPU".to_owned(),
                            pci_bus_id: "0000:01:00.0".to_owned(),
                            vram_mb: 8_192,
                            is_uma: false,
                            is_discrete: true,
                        }],
                        display_refresh_hz: Some(144),
                        display_width: Some(1920),
                        display_height: Some(1080),
                        game_disk_type: DiskType::NvmeSsd,
                    },
                    target: TargetProcessInfo {
                        pid: 42,
                        process_name: "indie_game.exe".to_owned(),
                        display_name: None,
                    },
                }))
                .expect("write header");
            writer.finish().expect("finish");
        }

        let mut retained = Vec::new();
        for _ in 0..7 {
            let name = store
                .retain_failed_capture(&valid_src, "indie_game.exe")
                .expect("retain valid failed capture");
            retained.push(name);
        }

        let listed = store.list_failed_captures();
        assert_eq!(listed.len(), MAX_FAILED_CAPTURES);
        assert_eq!(listed, retained[2..]);

        // Corrupted file must be rejected without creating a failed-capture entry.
        let corrupt_src = dir.join("corrupt.whylag.jsonl.zst");
        fs::write(&corrupt_src, b"not a zstd archive").expect("write corrupt");
        assert!(
            store
                .retain_failed_capture(&corrupt_src, "bad.exe")
                .is_err()
        );
        assert_eq!(store.list_failed_captures().len(), MAX_FAILED_CAPTURES);

        // Clearing history also removes retained failed captures.
        store.clear_history().expect("clear history");
        assert_eq!(store.list_failed_captures(), Vec::<String>::new());

        let _ = fs::remove_dir_all(&dir);
    }
}
