import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import type {
  DesktopSettings,
  ExportResult,
  FixtureShortcut,
  HistoryRecord,
  HistorySummary,
  RecordingStatus,
  ReportLocale,
  SmokeStatus,
  SystemOverview,
} from "./types";

interface StructuredError {
  code?: string;
  message?: string;
}

export function extractErrorMessage(
  error: unknown,
  locale: ReportLocale = "zh-cn",
): string {
  if (typeof error === "string") {
    return error;
  }
  if (error && typeof error === "object") {
    const maybe = error as StructuredError;
    if (typeof maybe.message === "string" && maybe.message.length > 0) {
      return maybe.message;
    }
  }
  if (error instanceof Error) {
    return error.message;
  }
  return locale === "en-us"
    ? "An unexpected error occurred. Please try again."
    : "发生未知错误，请稍后重试。";
}

export function getSystemOverview(): Promise<SystemOverview> {
  return invoke<SystemOverview>("get_system_overview");
}

export function listHistory(): Promise<HistorySummary[]> {
  return invoke<HistorySummary[]>("list_history");
}

export function loadHistoryReport(id: string): Promise<HistoryRecord> {
  return invoke<HistoryRecord>("load_history_report", { id });
}

export function deleteHistoryEntry(id: string): Promise<HistorySummary[]> {
  return invoke<HistorySummary[]>("delete_history_entry", { id });
}

export function clearHistory(): Promise<void> {
  return invoke<void>("clear_history");
}

export function pickArchiveAndDiagnose(): Promise<HistoryRecord | null> {
  return invoke<HistoryRecord | null>("pick_archive_and_diagnose");
}

export function diagnoseArchivePath(path: string): Promise<HistoryRecord> {
  return invoke<HistoryRecord>("diagnose_archive_path", { path });
}

export function exportReportPng(
  historyId: string,
  scale = 2.0,
): Promise<ExportResult> {
  return invoke<ExportResult>("export_report_png", {
    historyId,
    scale,
  });
}

export function exportSanitizedArchive(
  historyId: string,
): Promise<ExportResult> {
  return invoke<ExportResult>("export_sanitized_archive", {
    historyId,
  });
}

export function getSettings(): Promise<DesktopSettings> {
  return invoke<DesktopSettings>("get_settings");
}

export function saveSettings(
  settings: DesktopSettings,
): Promise<DesktopSettings> {
  return invoke<DesktopSettings>("save_settings", { settings });
}

export function openDataDir(): Promise<void> {
  return invoke<void>("open_data_dir");
}

export function listBundledFixtures(): Promise<FixtureShortcut[]> {
  return invoke<FixtureShortcut[]>("list_bundled_fixtures");
}

export function getSmokeStatus(): Promise<SmokeStatus> {
  return invoke<SmokeStatus>("get_smoke_status");
}

export function completeSmokeTest(summary: string): Promise<void> {
  return invoke<void>("complete_smoke_test", { summary });
}

export function getRecordingStatus(): Promise<RecordingStatus> {
  return invoke<RecordingStatus>("get_recording_status");
}

export function armRecording(): Promise<RecordingStatus> {
  return invoke<RecordingStatus>("arm_recording");
}

export function stopOrCancelRecording(): Promise<RecordingStatus> {
  return invoke<RecordingStatus>("stop_or_cancel_recording");
}

export function validateHotkey(hotkey: string): Promise<string> {
  return invoke<string>("validate_hotkey", { hotkey });
}

export function relaunchAsAdmin(): Promise<void> {
  return invoke<void>("relaunch_as_admin");
}

export function onRecordingStatusChanged(
  handler: (status: RecordingStatus) => void,
): Promise<UnlistenFn> {
  return listen<RecordingStatus>("whylag://recording-status", (event) => {
    handler(event.payload);
  });
}
