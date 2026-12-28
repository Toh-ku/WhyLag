import { useCallback, useEffect, useState } from "react";
import {
  clearHistory,
  completeSmokeTest,
  deleteHistoryEntry,
  diagnoseArchivePath,
  exportReportPng,
  exportSanitizedArchive,
  extractErrorMessage,
  getSettings,
  getSmokeStatus,
  getSystemOverview,
  listBundledFixtures,
  listHistory,
  loadHistoryReport,
  openDataDir,
  pickArchiveAndDiagnose,
  saveSettings,
} from "./api";
import {
  formatBytes,
  type DesktopSettings,
  type FixtureShortcut,
  type HistoryRecord,
  type HistorySummary,
  type SystemOverview,
} from "./types";
import { HomeView } from "./views/HomeView";
import { ReportView } from "./views/ReportView";
import { SettingsView } from "./views/SettingsView";

type ActiveView = "home" | "report" | "settings";

interface ToastMessage {
  kind: "success" | "error" | "info";
  text: string;
}

const DEFAULT_SETTINGS: DesktopSettings = {
  hotkey: "F9",
  sound_enabled: true,
  sound_volume: 80,
  notifications_enabled: true,
  presentmon_sdk_dir: null,
};

export function App() {
  const [view, setView] = useState<ActiveView>("home");
  const [overview, setOverview] = useState<SystemOverview | null>(null);
  const [history, setHistory] = useState<HistorySummary[]>([]);
  const [fixtures, setFixtures] = useState<FixtureShortcut[]>([]);
  const [settings, setSettings] = useState<DesktopSettings>(DEFAULT_SETTINGS);
  const [activeRecord, setActiveRecord] = useState<HistoryRecord | null>(null);
  const [busy, setBusy] = useState(false);
  const [toast, setToast] = useState<ToastMessage | null>(null);

  const showToast = useCallback((kind: ToastMessage["kind"], text: string) => {
    setToast({ kind, text });
  }, []);

  const refreshInitialData = useCallback(async () => {
    const [sys, hist, cfg, fx] = await Promise.all([
      getSystemOverview(),
      listHistory(),
      getSettings(),
      listBundledFixtures(),
    ]);
    setOverview(sys);
    setHistory(hist);
    setSettings(cfg);
    setFixtures(fx);
    return { sys, hist, cfg, fx };
  }, []);

  useEffect(() => {
    let cancelled = false;
    (async () => {
      try {
        const [{ sys, hist, fx }, smoke] = await Promise.all([
          refreshInitialData(),
          getSmokeStatus(),
        ]);
        if (!cancelled && smoke.smoke_test_mode) {
          await completeSmokeTest(
            `overview=${sys.total_ram_mb}MiB;history=${hist.length};fixtures=${fx.length}`,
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
          <button
            type="button"
            className="btn btn-ghost"
            style={{ padding: "2px 6px", fontSize: 12 }}
            onClick={() => setToast(null)}
          >
            关闭
          </button>
        </div>
      )}

      {view === "home" && (
        <HomeView
          overview={overview}
          history={history}
          fixtures={fixtures}
          hotkey={settings.hotkey}
          busy={busy}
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
          onOpenDataDir={handleOpenDataDir}
          onClearHistory={handleClearHistory}
        />
      )}
    </div>
  );
}
