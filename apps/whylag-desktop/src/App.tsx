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
  formatBytes,
  type DesktopSettings,
  type FixtureShortcut,
  type HistoryRecord,
  type HistorySummary,
  type RecordingStatus,
  type SystemOverview,
} from "./types";
import { HomeView } from "./views/HomeView";
import { ReportView } from "./views/ReportView";
import { SettingsView } from "./views/SettingsView";

type ActiveView = "home" | "report" | "settings";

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
  const [view, setView] = useState<ActiveView>("home");
  const [overview, setOverview] = useState<SystemOverview | null>(null);
  const [recording, setRecording] = useState<RecordingStatus>(DEFAULT_RECORDING);
  const [history, setHistory] = useState<HistorySummary[]>([]);
  const [fixtures, setFixtures] = useState<FixtureShortcut[]>([]);
  const [settings, setSettings] = useState<DesktopSettings>(DEFAULT_SETTINGS);
  const [activeRecord, setActiveRecord] = useState<HistoryRecord | null>(null);
  const [busy, setBusy] = useState(false);
  const [toast, setToast] = useState<ToastMessage | null>(null);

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
          showToast("error", extractErrorMessage(err));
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
            setView("report");
            showToast(
              "success",
              `实机录制完成，已生成《${record.report.game_name}》诊断报告。`,
            );
          } catch (err) {
            if (active) {
              showToast("error", extractErrorMessage(err));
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

  const handleArmRecording = async () => {
    setToast(null);
    try {
      const next = await armRecording();
      setRecording(next);
      showToast("info", next.status_message);
    } catch (err) {
      showToast("error", extractErrorMessage(err));
    }
  };

  const handleStopOrCancelRecording = async () => {
    try {
      const next = await stopOrCancelRecording();
      setRecording(next);
      showToast("info", next.status_message);
    } catch (err) {
      showToast("error", extractErrorMessage(err));
    }
  };

  const handleRelaunchAsAdmin = async () => {
    try {
      await relaunchAsAdmin();
    } catch (err) {
      showToast("error", extractErrorMessage(err));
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
      setView("report");
      showToast("success", `已完成《${record.report.game_name}》离线诊断。`);
    } catch (err) {
      showToast("error", extractErrorMessage(err));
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
      setView("report");
      showToast("success", `已加载真实样本《${record.report.game_name}》诊断报告。`);
    } catch (err) {
      showToast("error", extractErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const handleOpenHistory = async (id: string) => {
    setBusy(true);
    setToast(null);
    try {
      const record = await loadHistoryReport(id);
      setActiveRecord(record);
      setView("report");
    } catch (err) {
      showToast("error", extractErrorMessage(err));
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
        setView("home");
      }
      showToast("info", "已删除选中的本地体检记录。");
    } catch (err) {
      showToast("error", extractErrorMessage(err));
    }
  };

  const handleExportPng = async (historyId: string) => {
    setBusy(true);
    try {
      const res = await exportReportPng(historyId, 2.0);
      if (!res.saved) return;
      const dims =
        res.width && res.height ? `${res.width}×${res.height} px` : "";
      const size = res.size_bytes ? formatBytes(res.size_bytes) : "";
      showToast(
        "success",
        `已导出高清长图 ${res.file_name ?? ""}（${dims}${dims && size ? " · " : ""}${size}）。`,
      );
    } catch (err) {
      showToast("error", extractErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const handleExportArchive = async (historyId: string) => {
    setBusy(true);
    try {
      const res = await exportSanitizedArchive(historyId);
      if (!res.saved) return;
      const size = res.size_bytes ? `（${formatBytes(res.size_bytes)}）` : "";
      showToast(
        "success",
        `已导出脱敏回放包 ${res.file_name ?? ""}${size}。`,
      );
    } catch (err) {
      showToast("error", extractErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const handleSaveSettings = async (next: DesktopSettings) => {
    setBusy(true);
    try {
      const saved = await saveSettings(next);
      setSettings(saved);
      const sys = await getSystemOverview();
      setOverview(sys);
      showToast("success", "本地设置已保存。");
    } catch (err) {
      showToast("error", extractErrorMessage(err));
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
      showToast("error", extractErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  const handleOpenDataDir = async () => {
    try {
      await openDataDir();
    } catch (err) {
      showToast("error", extractErrorMessage(err));
    }
  };

  const handleClearHistory = async () => {
    setBusy(true);
    try {
      await clearHistory();
      setHistory([]);
      setActiveRecord(null);
      showToast("info", "已清空全部本地历史记录。");
    } catch (err) {
      showToast("error", extractErrorMessage(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="app-shell">
      <header className="topbar">
        <div className="brand-group">
          <div className="brand-badge" aria-hidden="true">
            <svg width="20" height="20" viewBox="0 0 24 24" fill="none">
              <polyline
                points="2,14 7,14 10,5 14,19 17,11 22,11"
                stroke="#10B981"
                strokeWidth="2.4"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </svg>
          </div>
          <div style={{ minWidth: 0 }}>
            <div className="brand-title">
              <h1>WhyLag</h1>
              <span className="brand-subtitle">
                为啥卡 · PC 游戏卡顿与硬件瓶颈诊断
              </span>
            </div>
            <div className="hardware-strip tabular">
              {overview
                ? `${overview.hardware_summary}${overview.display_resolution ? ` | ${overview.display_resolution}${overview.display_refresh_hz ? `@${overview.display_refresh_hz}Hz` : ""}` : ""}`
                : "正在读取本机硬件配置..."}
            </div>
          </div>
        </div>

        <div className="topbar-actions">
          {view !== "home" && (
            <button
              type="button"
              className="btn"
              onClick={() => setView("home")}
            >
              首页
            </button>
          )}
          {view !== "settings" && (
            <button
              type="button"
              className="btn"
              onClick={() => setView("settings")}
            >
              设置
            </button>
          )}
        </div>
      </header>

      {toast && (
        <div className={`toast toast-${toast.kind}`} role="status">
          <span>{toast.text}</span>
          <div style={{ display: "flex", gap: 6, flexShrink: 0 }}>
            {toast.showOpenDataDir && (
              <button
                type="button"
                className="btn"
                style={{ padding: "2px 8px", fontSize: 12 }}
                onClick={handleOpenDataDir}
              >
                打开数据目录
              </button>
            )}
            <button
              type="button"
              className="btn btn-ghost"
              style={{ padding: "2px 6px", fontSize: 12 }}
              onClick={() => setToast(null)}
            >
              关闭
            </button>
          </div>
        </div>
      )}

      {view === "home" && (
        <HomeView
          overview={overview}
          recording={recording}
          history={history}
          fixtures={fixtures}
          hotkey={settings.hotkey}
          busy={busy}
          onArmRecording={handleArmRecording}
          onStopOrCancelRecording={handleStopOrCancelRecording}
          onRelaunchAsAdmin={handleRelaunchAsAdmin}
          onPickArchive={handlePickArchive}
          onDiagnoseFixture={handleDiagnoseFixture}
          onOpenHistory={handleOpenHistory}
          onDeleteHistory={handleDeleteHistory}
        />
      )}

      {view === "report" && activeRecord && (
        <ReportView
          record={activeRecord}
          busy={busy}
          onBack={() => setView("home")}
          onExportPng={handleExportPng}
          onExportArchive={handleExportArchive}
        />
      )}

      {view === "settings" && (
        <SettingsView
          settings={settings}
          overview={overview}
          historyCount={history.length}
          busy={busy}
          onBack={() => setView("home")}
          onSaveSettings={handleSaveSettings}
          onRefreshOverview={handleRefreshOverview}
          onRelaunchAsAdmin={handleRelaunchAsAdmin}
          onOpenDataDir={handleOpenDataDir}
          onClearHistory={handleClearHistory}
        />
      )}
    </div>
  );
}
