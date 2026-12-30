import { useCallback, useEffect, useRef, useState } from "react";
import {
  armRecording,
  clearHistory,
  completeSmokeTest,
  deleteHistoryEntry,
  diagnoseArchivePath,
  exportReportPng,
  exportSanitizedArchive,
  extractErrorMessage,
  getRecordingStatus,
  getSettings,
  getSmokeStatus,
  getSystemOverview,
  listBundledFixtures,
  listHistory,
  loadHistoryReport,
  onRecordingStatusChanged,
  openDataDir,
  pickArchiveAndDiagnose,
  relaunchAsAdmin,
  saveSettings,
  stopOrCancelRecording,
} from "./api";
import {
  SettingsModal,
  type SettingsTab,
} from "./components/SettingsModal";
import {
  bottleneckKindLabel,
  formatBytes,
  isEnglish,
  type DesktopSettings,
  type FixtureShortcut,
  type HistoryRecord,
  type HistorySummary,
  type RecordingStatus,
  type ReportLocale,
  type SystemOverview,
} from "./types";
import { HomeView } from "./views/HomeView";
import { ReportView } from "./views/ReportView";

interface ToastMessage {
  kind: "success" | "error" | "info";
  text: string;
  showOpenDataDir?: boolean;
}

const DEFAULT_SETTINGS: DesktopSettings = {
  hotkey: "F9",
  sound_enabled: true,
  sound_volume: 80,
  notifications_enabled: true,
  presentmon_sdk_dir: null,
  language: "zh-cn",
};

const DEFAULT_RECORDING: RecordingStatus = {
  phase: "idle",
  hotkey: "F9",
  target_process: null,
  target_pid: null,
  first_frame_captured: false,
  capture_guard_alert: false,
  kernel_etw_active: false,
  status_message: "就绪",
  last_error: null,
  completed_history_id: null,
  retained_failed_archive: null,
};

export function App() {
  const [sidebarOpen, setSidebarOpen] = useState(true);
  const [settingsOpen, setSettingsOpen] = useState(false);
  const [settingsInitialTab, setSettingsInitialTab] =
    useState<SettingsTab>("general");

  const [overview, setOverview] = useState<SystemOverview | null>(null);
  const [recording, setRecording] =
    useState<RecordingStatus>(DEFAULT_RECORDING);
  const [history, setHistory] = useState<HistorySummary[]>([]);
  const [fixtures, setFixtures] = useState<FixtureShortcut[]>([]);
  const [settings, setSettings] = useState<DesktopSettings>(DEFAULT_SETTINGS);
  const [activeRecord, setActiveRecord] = useState<HistoryRecord | null>(null);
  const [busy, setBusy] = useState(false);
  const [toast, setToast] = useState<ToastMessage | null>(null);

  const locale: ReportLocale = settings.language;
  const en = isEnglish(locale);
  const localeRef = useRef<ReportLocale>(locale);
  localeRef.current = locale;

  const lastCompletedIdRef = useRef<string | null>(null);

  const showToast = useCallback(
    (
      kind: ToastMessage["kind"],
      text: string,
      options?: { showOpenDataDir?: boolean },
    ) => {
      setToast({
        kind,
        text,
        showOpenDataDir: options?.showOpenDataDir,
      });
    },
    [],
  );

  // Auto-dismiss non-error toasts to keep UI quiet.
  useEffect(() => {
    if (!toast || toast.kind === "error") return;
    const timer = window.setTimeout(() => setToast(null), 4200);
    return () => window.clearTimeout(timer);
  }, [toast]);

  const refreshInitialData = useCallback(async () => {
    const [sys, hist, cfg, fx, rec] = await Promise.all([
      getSystemOverview(),
      listHistory(),
      getSettings(),
      listBundledFixtures(),
      getRecordingStatus(),
    ]);
    setOverview(sys);
    setHistory(hist);
    setSettings(cfg);
    setFixtures(fx);
    setRecording(rec);
    return { sys, hist, cfg, fx, rec };
  }, []);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const [{ sys, hist, fx, rec }, smoke] = await Promise.all([
          refreshInitialData(),
          getSmokeStatus(),
        ]);
        if (!cancelled && smoke.smoke_test_mode) {
          await completeSmokeTest(
            `overview=${sys.total_ram_mb}MiB;history=${hist.length};fixtures=${fx.length};rec=${rec.phase}`,
          );
        }
      } catch (err) {
        if (!cancelled) {
          showToast("error", extractErrorMessage(err, localeRef.current));
        }
      }
    })();
    return () => {
      cancelled = true;
    };
  }, [refreshInitialData, showToast]);

  useEffect(() => {
    let unlisten: (() => void) | null = null;
    let active = true;

    onRecordingStatusChanged((status) => {
      if (!active) return;
      setRecording(status);

      if (status.last_error) {
        showToast("error", status.last_error, {
          showOpenDataDir: Boolean(status.retained_failed_archive),
        });
      }

      if (
        status.completed_history_id &&
        status.completed_history_id !== lastCompletedIdRef.current
      ) {
        lastCompletedIdRef.current = status.completed_history_id;
        const completedId = status.completed_history_id;
        void (async () => {
          try {
            const [updated, record] = await Promise.all([
              listHistory(),
              loadHistoryReport(completedId),
            ]);
            if (!active) return;
            setHistory(updated);
            setActiveRecord(record);
            showToast(
              "success",
              isEnglish(localeRef.current)
                ? `Diagnosis ready for ${record.report.game_name}.`
                : `已生成《${record.report.game_name}》诊断报告。`,
            );
          } catch (err) {
            if (active) {
              showToast("error", extractErrorMessage(err, localeRef.current));
            }
          }
        })();
      }
    })
      .then((fn) => {
        if (active) {
          unlisten = fn;
        } else {
          fn();
        }
      })
      .catch(() => {
        // Ignore outside Tauri runtime.
      });

    return () => {
      active = false;
      if (unlisten) {
        unlisten();
      }
    };
  }, [showToast]);

  const openSettings = (tab: SettingsTab = "general") => {
    setSettingsInitialTab(tab);
    setSettingsOpen(true);
  };

  const handleArmRecording = async () => {
    setToast(null);
    try {
      const next = await armRecording();
      setRecording(next);
    } catch (err) {
      showToast("error", extractErrorMessage(err, locale));
    }
  };

  const handleStopOrCancelRecording = async () => {
    try {
      const next = await stopOrCancelRecording();
      setRecording(next);
    } catch (err) {
      showToast("error", extractErrorMessage(err, locale));
    }
  };

  const handleRelaunchAsAdmin = async () => {
    try {
      await relaunchAsAdmin();
    } catch (err) {
      showToast("error", extractErrorMessage(err, locale));
    }
  };

  const handlePickArchive = async () => {
    setBusy(true);
    setToast(null);
    try {
      const record = await pickArchiveAndDiagnose();
      if (!record) return;
      const updated = await listHistory();
      setHistory(updated);
      setActiveRecord(record);
    } catch (err) {
      showToast("error", extractErrorMessage(err, locale));
    } finally {
      setBusy(false);
    }
  };

  const handleDiagnoseFixture = async (path: string) => {
    setBusy(true);
    setToast(null);
    try {
      const record = await diagnoseArchivePath(path);
      const updated = await listHistory();
      setHistory(updated);
      setActiveRecord(record);
    } catch (err) {
      showToast("error", extractErrorMessage(err, locale));
    } finally {
      setBusy(false);
    }
  };

  const handleOpenHistory = async (id: string) => {
    if (activeRecord?.summary.id === id) return;
    setBusy(true);
    setToast(null);
    try {
      const record = await loadHistoryReport(id);
      setActiveRecord(record);
    } catch (err) {
      showToast("error", extractErrorMessage(err, locale));
    } finally {
      setBusy(false);
    }
  };

  const handleDeleteHistory = async (id: string) => {
    try {
      const updated = await deleteHistoryEntry(id);
      setHistory(updated);
      if (activeRecord?.summary.id === id) {
        setActiveRecord(null);
      }
    } catch (err) {
      showToast("error", extractErrorMessage(err, locale));
    }
  };

  const handleExportPng = async (historyId: string) => {
    setBusy(true);
    try {
      const res = await exportReportPng(historyId, 2.0);
      if (!res.saved) return;
      const dims =
        res.width && res.height ? `${res.width}×${res.height}` : "";
      const size = res.size_bytes ? formatBytes(res.size_bytes) : "";
      const meta = `${dims}${dims && size ? " · " : ""}${size}`;
      showToast(
        "success",
        en
          ? `Saved PNG ${res.file_name ?? ""} (${meta})`
          : `已保存长图 ${res.file_name ?? ""}（${meta}）`,
      );
    } catch (err) {
      showToast("error", extractErrorMessage(err, locale));
    } finally {
      setBusy(false);
    }
  };

  const handleExportArchive = async (historyId: string) => {
    setBusy(true);
    try {
      const res = await exportSanitizedArchive(historyId);
      if (!res.saved) return;
      const size = res.size_bytes ? formatBytes(res.size_bytes) : "";
      showToast(
        "success",
        en
          ? `Exported archive ${res.file_name ?? ""}${size ? ` (${size})` : ""}`
          : `已导出回放包 ${res.file_name ?? ""}${size ? `（${size}）` : ""}`,
      );
    } catch (err) {
      showToast("error", extractErrorMessage(err, locale));
    } finally {
      setBusy(false);
    }
  };

  const handleSaveSettings = async (
    next: DesktopSettings,
    options?: { silent?: boolean },
  ) => {
    setBusy(true);
    try {
      const saved = await saveSettings(next);
      setSettings(saved);
      const [sys, rec] = await Promise.all([
        getSystemOverview(),
        getRecordingStatus(),
      ]);
      setOverview(sys);
      setRecording(rec);
      if (activeRecord) {
        const refreshed = await loadHistoryReport(activeRecord.summary.id);
        setActiveRecord(refreshed);
      }
      if (!options?.silent) {
        showToast(
          "success",
          isEnglish(next.language) ? "Settings saved." : "设置已保存。",
        );
      }
    } catch (err) {
      showToast("error", extractErrorMessage(err, next.language));
    } finally {
      setBusy(false);
    }
  };

  const handleRefreshOverview = async () => {
    setBusy(true);
    try {
      const sys = await getSystemOverview();
      setOverview(sys);
      showToast("info", sys.presentmon.detail);
    } catch (err) {
      showToast("error", extractErrorMessage(err, locale));
    } finally {
      setBusy(false);
    }
  };

  const handleOpenDataDir = async () => {
    try {
      await openDataDir();
    } catch (err) {
      showToast("error", extractErrorMessage(err, locale));
    }
  };

  const handleClearHistory = async () => {
    setBusy(true);
    try {
      await clearHistory();
      setHistory([]);
      setActiveRecord(null);
      showToast(
        "info",
        en ? "All local history cleared." : "已清空全部本地记录。",
      );
    } catch (err) {
      showToast("error", extractErrorMessage(err, locale));
    } finally {
      setBusy(false);
    }
  };

  const canLiveRecord = Boolean(
    overview?.presentmon.available && overview.presentmon.service_found,
  );

  return (
    <div className="workspace">
      {/* Collapsible Left Sidebar */}
      <aside
        className={`sidebar ${sidebarOpen ? "is-open" : "is-collapsed"}`}
        aria-label={en ? "Checkup history and settings" : "历史记录与设置"}
      >
        <div className="sidebar-inner">
          <div className="sidebar-top">
            <button
              type="button"
              className="brand-btn"
              onClick={() => setActiveRecord(null)}
            >
              <span className="brand-mark" aria-hidden="true">
                <svg width="16" height="16" viewBox="0 0 24 24" fill="none">
                  <polyline
                    points="2,13 7,13 10,5 14,19 17,11 22,11"
                    stroke="currentColor"
                    strokeWidth="2.4"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                </svg>
              </span>
              <span className="brand-name">WhyLag</span>
            </button>

            <button
              type="button"
              className="icon-btn"
              title={en ? "Collapse sidebar" : "收起侧栏"}
              aria-label={en ? "Collapse sidebar" : "收起侧栏"}
              onClick={() => setSidebarOpen(false)}
            >
              <svg width="16" height="16" viewBox="0 0 24 24" fill="none">
                <rect
                  x="3"
                  y="4"
                  width="18"
                  height="16"
                  rx="3"
                  stroke="currentColor"
                  strokeWidth="1.8"
                />
                <line
                  x1="9"
                  y1="4"
                  x2="9"
                  y2="20"
                  stroke="currentColor"
                  strokeWidth="1.8"
                />
              </svg>
            </button>
          </div>

          <div className="sidebar-new-wrap">
            <button
              type="button"
              className={`sidebar-new-btn ${activeRecord === null ? "is-active" : ""}`}
              onClick={() => setActiveRecord(null)}
            >
              <svg width="15" height="15" viewBox="0 0 24 24" fill="none">
                <path
                  d="M12 5v14M5 12h14"
                  stroke="currentColor"
                  strokeWidth="2"
                  strokeLinecap="round"
                />
              </svg>
              <span>{en ? "New Checkup" : "新体检"}</span>
            </button>
          </div>

          <div className="sidebar-history">
            {history.length === 0 ? (
              <div className="sidebar-empty">
                {en ? "No checkups yet" : "暂无体检记录"}
              </div>
            ) : (
              <>
                <div className="sidebar-section-label">
                  {en ? "Recent" : "最近记录"}
                </div>
                <div className="sidebar-list">
                  {history.map((item) => {
                    const isSelected = activeRecord?.summary.id === item.id;
                    const primaryText = item.primary_kind
                      ? bottleneckKindLabel(item.primary_kind, locale)
                      : item.primary_label;
                    return (
                      <div
                        key={item.id}
                        className={`sidebar-item ${isSelected ? "is-selected" : ""}`}
                        role="button"
                        tabIndex={0}
                        onClick={() => void handleOpenHistory(item.id)}
                        onKeyDown={(e) => {
                          if (e.key === "Enter" || e.key === " ") {
                            e.preventDefault();
                            void handleOpenHistory(item.id);
                          }
                        }}
                      >
                        <span className={`dot dot-${item.severity}`} />
                        <div className="sidebar-item-body">
                          <div className="sidebar-item-title">
                            {item.game_name}
                          </div>
                          <div className="sidebar-item-sub tabular">
                            {item.avg_fps.toFixed(0)} FPS · {primaryText}
                          </div>
                        </div>
                        <button
                          type="button"
                          className="sidebar-item-del"
                          title={en ? "Delete" : "删除"}
                          aria-label={en ? "Delete entry" : "删除该条记录"}
                          onClick={(e) => {
                            e.stopPropagation();
                            void handleDeleteHistory(item.id);
                          }}
                        >
                          <svg
                            width="13"
                            height="13"
                            viewBox="0 0 24 24"
                            fill="none"
                          >
                            <path
                              d="M18 6L6 18M6 6l12 12"
                              stroke="currentColor"
                              strokeWidth="2"
                              strokeLinecap="round"
                            />
                          </svg>
                        </button>
                      </div>
                    );
                  })}
                </div>
              </>
            )}
          </div>

          {/* Single Secondary / Settings Entry anchored at Sidebar Bottom */}
          <div className="sidebar-footer">
            <button
              type="button"
              className="sidebar-settings-btn"
              onClick={() => openSettings("general")}
            >
              <span className="sidebar-settings-left">
                <svg width="16" height="16" viewBox="0 0 24 24" fill="none">
                  <circle
                    cx="12"
                    cy="12"
                    r="3.2"
                    stroke="currentColor"
                    strokeWidth="1.8"
                  />
                  <path
                    d="M19.4 15a1.65 1.65 0 0 0 .33 1.82l.06.06a2 2 0 1 1-2.83 2.83l-.06-.06a1.65 1.65 0 0 0-1.82-.33 1.65 1.65 0 0 0-1 1.51V21a2 2 0 1 1-4 0v-.09a1.65 1.65 0 0 0-1-1.51 1.65 1.65 0 0 0-1.82.33l-.06.06a2 2 0 1 1-2.83-2.83l.06-.06a1.65 1.65 0 0 0 .33-1.82 1.65 1.65 0 0 0-1.51-1H3a2 2 0 1 1 0-4h.09a1.65 1.65 0 0 0 1.51-1 1.65 1.65 0 0 0-.33-1.82l-.06-.06a2 2 0 1 1 2.83-2.83l.06.06a1.65 1.65 0 0 0 1.82.33h.08a1.65 1.65 0 0 0 1-1.51V3a2 2 0 1 1 4 0v.09a1.65 1.65 0 0 0 1 1.51 1.65 1.65 0 0 0 1.82-.33l.06-.06a2 2 0 1 1 2.83 2.83l-.06.06a1.65 1.65 0 0 0-.33 1.82v.08a1.65 1.65 0 0 0 1.51 1H21a2 2 0 1 1 0 4h-.09a1.65 1.65 0 0 0-1.51 1z"
                    stroke="currentColor"
                    strokeWidth="1.6"
                    strokeLinecap="round"
                    strokeLinejoin="round"
                  />
                </svg>
                <span>{en ? "Settings" : "设置"}</span>
              </span>
              <span
                className={`dot ${canLiveRecord ? "dot-green" : "dot-yellow"}`}
                title={overview?.presentmon.detail ?? ""}
              />
            </button>
          </div>
        </div>
      </aside>

      {/* De-chromed Single Main Canvas */}
      <main className="canvas-pane">
        <div className="canvas-topbar">
          <div className="canvas-topbar-left">
            {!sidebarOpen && (
              <>
                <button
                  type="button"
                  className="icon-btn"
                  title={en ? "Open sidebar" : "展开侧栏"}
                  aria-label={en ? "Open sidebar" : "展开侧栏"}
                  onClick={() => setSidebarOpen(true)}
                >
                  <svg width="16" height="16" viewBox="0 0 24 24" fill="none">
                    <rect
                      x="3"
                      y="4"
                      width="18"
                      height="16"
                      rx="3"
                      stroke="currentColor"
                      strokeWidth="1.8"
                    />
                    <line
                      x1="9"
                      y1="4"
                      x2="9"
                      y2="20"
                      stroke="currentColor"
                      strokeWidth="1.8"
                    />
                  </svg>
                </button>
                {activeRecord && (
                  <button
                    type="button"
                    className="btn btn-tonal btn-sm"
                    onClick={() => setActiveRecord(null)}
                  >
                    {en ? "+ New" : "+ 新体检"}
                  </button>
                )}
              </>
            )}
          </div>

          <div className="canvas-topbar-right">
            {activeRecord && (
              <>
                <button
                  type="button"
                  className="btn btn-quiet btn-sm"
                  disabled={busy || !activeRecord.summary.has_archive}
                  onClick={() => void handleExportArchive(activeRecord.summary.id)}
                >
                  {en ? "Export Archive" : "导出回放包"}
                </button>
                <button
                  type="button"
                  className="btn btn-primary btn-sm"
                  disabled={busy}
                  onClick={() => void handleExportPng(activeRecord.summary.id)}
                >
                  {busy
                    ? en
                      ? "Exporting..."
                      : "导出中..."
                    : en
                      ? "Export PNG"
                      : "导出长图"}
                </button>
              </>
            )}
          </div>
        </div>

        <div className="canvas-scroll">
          {activeRecord ? (
            <ReportView locale={locale} record={activeRecord} />
          ) : (
            <HomeView
              locale={locale}
              overview={overview}
              recording={recording}
              fixtures={fixtures}
              hotkey={settings.hotkey}
              busy={busy}
              onArmRecording={handleArmRecording}
              onStopOrCancelRecording={handleStopOrCancelRecording}
              onRelaunchAsAdmin={handleRelaunchAsAdmin}
              onPickArchive={handlePickArchive}
              onDiagnoseFixture={handleDiagnoseFixture}
              onOpenEnvironmentSettings={() => openSettings("environment")}
            />
          )}
        </div>

        {/* Floating Quiet Toast */}
        {toast && (
          <div className={`toast-float toast-${toast.kind}`} role="status">
            <span className="toast-text">{toast.text}</span>
            <div className="toast-actions">
              {toast.showOpenDataDir && (
                <button
                  type="button"
                  className="toast-action-btn"
                  onClick={handleOpenDataDir}
                >
                  {en ? "Open Folder" : "打开目录"}
                </button>
              )}
              <button
                type="button"
                className="toast-close-btn"
                aria-label={en ? "Dismiss" : "关闭"}
                onClick={() => setToast(null)}
              >
                ×
              </button>
            </div>
          </div>
        )}
      </main>

      {/* In-Context Settings Modal */}
      <SettingsModal
        open={settingsOpen}
        initialTab={settingsInitialTab}
        locale={locale}
        settings={settings}
        overview={overview}
        historyCount={history.length}
        busy={busy}
        onClose={() => setSettingsOpen(false)}
        onSaveSettings={handleSaveSettings}
        onRefreshOverview={handleRefreshOverview}
        onRelaunchAsAdmin={handleRelaunchAsAdmin}
        onOpenDataDir={handleOpenDataDir}
        onClearHistory={handleClearHistory}
      />
    </div>
  );
}
