import { useEffect, useState } from "react";
import { extractErrorMessage, validateHotkey } from "../api";
import {
  isEnglish,
  type DesktopSettings,
  type ReportLocale,
  type SystemOverview,
} from "../types";

export type SettingsTab = "general" | "environment" | "data";

interface SettingsModalProps {
  open: boolean;
  initialTab?: SettingsTab;
  locale: ReportLocale;
  settings: DesktopSettings;
  overview: SystemOverview | null;
  historyCount: number;
  busy: boolean;
  onClose: () => void;
  onSaveSettings: (
    next: DesktopSettings,
    options?: { silent?: boolean },
  ) => Promise<void> | void;
  onRefreshOverview: () => void;
  onRelaunchAsAdmin: () => void;
  onOpenDataDir: () => void;
  onClearHistory: () => void;
}

export function SettingsModal({
  open,
  initialTab = "general",
  locale,
  settings,
  overview,
  historyCount,
  busy,
  onClose,
  onSaveSettings,
  onRefreshOverview,
  onRelaunchAsAdmin,
  onOpenDataDir,
  onClearHistory,
}: SettingsModalProps) {
  const [activeTab, setActiveTab] = useState<SettingsTab>(initialTab);
  const [hotkeyDraft, setHotkeyDraft] = useState(settings.hotkey);
  const [sdkDirDraft, setSdkDirDraft] = useState(
    settings.presentmon_sdk_dir ?? "",
  );
  const [volumeDraft, setVolumeDraft] = useState(settings.sound_volume);
  const [hotkeyError, setHotkeyError] = useState<string | null>(null);
  const [confirmClear, setConfirmClear] = useState(false);

  const en = isEnglish(locale);

  useEffect(() => {
    if (open) {
      setActiveTab(initialTab);
      setConfirmClear(false);
    }
  }, [open, initialTab]);

  useEffect(() => {
    setHotkeyDraft(settings.hotkey);
    setSdkDirDraft(settings.presentmon_sdk_dir ?? "");
    setVolumeDraft(settings.sound_volume);
    setHotkeyError(null);
  }, [settings]);

  useEffect(() => {
    if (!open) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [open, onClose]);

  if (!open) return null;

  const hotkeyDirty = hotkeyDraft.trim() !== settings.hotkey;
  const sdkDirDirty =
    (sdkDirDraft.trim() || null) !== (settings.presentmon_sdk_dir ?? null);

  const handleApplyHotkey = async () => {
    try {
      const canonical = await validateHotkey(hotkeyDraft);
      setHotkeyError(null);
      await onSaveSettings({ ...settings, hotkey: canonical });
    } catch (err) {
      setHotkeyError(extractErrorMessage(err, locale));
    }
  };

  const handleApplySdkDir = async () => {
    await onSaveSettings({
      ...settings,
      presentmon_sdk_dir: sdkDirDraft.trim() || null,
    });
  };

  const handleLanguageChange = (nextLang: ReportLocale) => {
    if (nextLang === settings.language) return;
    void onSaveSettings({ ...settings, language: nextLang }, { silent: true });
  };

  const handleToggleSound = (enabled: boolean) => {
    void onSaveSettings(
      { ...settings, sound_enabled: enabled },
      { silent: true },
    );
  };

  const handleCommitVolume = () => {
    if (volumeDraft === settings.sound_volume) return;
    void onSaveSettings(
      { ...settings, sound_volume: volumeDraft },
      { silent: true },
    );
  };

  const handleToggleNotifications = (enabled: boolean) => {
    void onSaveSettings(
      { ...settings, notifications_enabled: enabled },
      { silent: true },
    );
  };

  return (
    <div
      className="modal-backdrop"
      role="presentation"
      onMouseDown={(e) => {
        if (e.target === e.currentTarget) {
          onClose();
        }
      }}
    >
      <div
        className="modal-dialog"
        role="dialog"
        aria-modal="true"
        aria-label={en ? "Settings" : "设置"}
      >
        <div className="modal-header">
          <div className="modal-title-group">
            <h2 className="modal-title">{en ? "Settings" : "设置"}</h2>
            <span className="modal-version tabular">
              v{overview?.app_version ?? "0.1.0"}
            </span>
          </div>
          <button
            type="button"
            className="icon-btn"
            aria-label={en ? "Close settings" : "关闭设置"}
            onClick={onClose}
          >
            <svg width="16" height="16" viewBox="0 0 24 24" fill="none">
              <path
                d="M18 6L6 18M6 6l12 12"
                stroke="currentColor"
                strokeWidth="2"
                strokeLinecap="round"
              />
            </svg>
          </button>
        </div>

        {/* Horizontal Capsule Pill Tabs */}
        <div className="modal-tabs" role="tablist">
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "general"}
            className={`modal-tab ${activeTab === "general" ? "is-active" : ""}`}
            onClick={() => setActiveTab("general")}
          >
            {en ? "General & Capture" : "录制与常规"}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "environment"}
            className={`modal-tab ${activeTab === "environment" ? "is-active" : ""}`}
            onClick={() => setActiveTab("environment")}
          >
            {en ? "Environment" : "环境与硬件"}
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={activeTab === "data"}
            className={`modal-tab ${activeTab === "data" ? "is-active" : ""}`}
            onClick={() => setActiveTab("data")}
          >
            {en ? "Data & Privacy" : "数据与隐私"}
          </button>
        </div>

        <div className="modal-body">
          {activeTab === "general" && (
            <div className="settings-group">
              <div className="setting-row">
                <div className="setting-info">
                  <div className="setting-label">
                    {en ? "Language" : "界面与报告语言"}
                  </div>
                  <div className="setting-desc">
                    {en
                      ? "Applies to client, tray, reports, and PNG cards"
                      : "同步作用于客户端、诊断结论与导出 PNG"}
                  </div>
                </div>
                <div className="segmented-control">
                  <button
                    type="button"
                    disabled={busy}
                    className={`seg-btn ${settings.language === "zh-cn" ? "is-active" : ""}`}
                    onClick={() => handleLanguageChange("zh-cn")}
                  >
                    简体中文
                  </button>
                  <button
                    type="button"
                    disabled={busy}
                    className={`seg-btn ${settings.language === "en-us" ? "is-active" : ""}`}
                    onClick={() => handleLanguageChange("en-us")}
                  >
                    English
                  </button>
                </div>
              </div>

              <div className="setting-row">
                <div className="setting-info">
                  <div className="setting-label">
                    {en ? "Capture Hotkey" : "录制快捷键"}
                  </div>
                  <div className="setting-desc">
                    {en
                      ? "Win32 RegisterHotKey · F1–F12 or modifier + key"
                      : "Win32 RegisterHotKey · 支持 F1~F12 或组合键"}
                  </div>
                  {hotkeyError && (
                    <div className="setting-error">{hotkeyError}</div>
                  )}
                </div>
                <div className="inline-input-group">
                  <input
                    type="text"
                    className="tonal-input tonal-input-sm tabular"
                    value={hotkeyDraft}
                    maxLength={24}
                    onChange={(e) => {
                      setHotkeyError(null);
                      setHotkeyDraft(e.target.value);
                    }}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && hotkeyDirty) {
                        e.preventDefault();
                        void handleApplyHotkey();
                      }
                    }}
                  />
                  {hotkeyDirty && (
                    <button
                      type="button"
                      className="btn btn-primary btn-sm"
                      disabled={busy}
                      onClick={() => void handleApplyHotkey()}
                    >
                      {en ? "Apply" : "应用"}
                    </button>
                  )}
                </div>
              </div>

              <div className="setting-row">
                <div className="setting-info">
                  <div className="setting-label">
                    {en ? "Audio Cues" : "捕获提示音"}
                  </div>
                  <div className="setting-desc">
                    {en
                      ? "First-frame chime, 3s alert beep, and stop chime"
                      : "首帧确认音、3 秒无帧告警音与结束音"}
                  </div>
                </div>
                <label className="switch">
                  <input
                    type="checkbox"
                    checked={settings.sound_enabled}
                    disabled={busy}
                    onChange={(e) => handleToggleSound(e.target.checked)}
                  />
                  <span className="switch-track" />
                </label>
              </div>

              {settings.sound_enabled && (
                <div className="setting-row">
                  <div className="setting-info">
                    <div className="setting-label">
                      {en ? "Cue Volume" : "提示音音量"}
                    </div>
                  </div>
                  <div className="range-wrap">
                    <input
                      type="range"
                      className="tonal-range"
                      min={0}
                      max={100}
                      value={volumeDraft}
                      onChange={(e) => setVolumeDraft(Number(e.target.value))}
                      onMouseUp={handleCommitVolume}
                      onTouchEnd={handleCommitVolume}
                      onKeyUp={handleCommitVolume}
                    />
                    <span className="range-value tabular">{volumeDraft}%</span>
                  </div>
                </div>
              )}

              <div className="setting-row">
                <div className="setting-info">
                  <div className="setting-label">
                    {en ? "System Notifications" : "系统状态通知"}
                  </div>
                  <div className="setting-desc">
                    {en
                      ? "Alert when no frames arrive within 3 seconds"
                      : "3 秒未捕获到前台帧流时弹出系统提醒"}
                  </div>
                </div>
                <label className="switch">
                  <input
                    type="checkbox"
                    checked={settings.notifications_enabled}
                    disabled={busy}
                    onChange={(e) =>
                      handleToggleNotifications(e.target.checked)
                    }
                  />
                  <span className="switch-track" />
                </label>
              </div>
            </div>
          )}

          {activeTab === "environment" && (
            <div className="settings-group">
              <div className="tonal-panel">
                <div className="tonal-panel-head">
                  <div className="status-inline">
                    <span
                      className={`dot ${overview?.presentmon.available ? "dot-green" : "dot-yellow"}`}
                    />
                    <span className="setting-label">
                      {overview?.presentmon.available
                        ? en
                          ? `PresentMon SDK v${overview.presentmon.api_version ?? "2"} Ready`
                          : `PresentMon SDK v${overview.presentmon.api_version ?? "2"} 已就绪`
                        : en
                          ? "PresentMon SDK Not Found"
                          : "未检测到 PresentMon SDK"}
                    </span>
                  </div>
                  <button
                    type="button"
                    className="btn btn-tonal btn-sm"
                    disabled={busy}
                    onClick={onRefreshOverview}
                  >
                    {en ? "Re-check" : "重新检测"}
                  </button>
                </div>
                {overview && (
                  <div className="setting-desc">{overview.presentmon.detail}</div>
                )}
              </div>

              <div className="setting-row">
                <div className="setting-info">
                  <div className="setting-label">
                    {en ? "Privilege Level" : "当前运行权限"}
                  </div>
                  <div className="setting-desc">
                    {overview?.is_elevated
                      ? en
                        ? "Administrator · Elevated hotkeys & kernel ETW enabled"
                        : "管理员权限 · 支持提权游戏热键与内核 ETW"
                      : en
                        ? "Standard user · Elevate for admin games & kernel ETW"
                        : "普通权限 · 提权游戏热键受 Windows UIPI 限制"}
                  </div>
                </div>
                {overview && !overview.is_elevated ? (
                  <button
                    type="button"
                    className="btn btn-tonal btn-sm"
                    disabled={busy}
                    onClick={onRelaunchAsAdmin}
                  >
                    {en ? "Relaunch as Admin" : "管理员重启"}
                  </button>
                ) : (
                  <span className="soft-badge soft-badge-ok">
                    {en ? "Admin" : "管理员"}
                  </span>
                )}
              </div>

              <div className="setting-row setting-row-stack">
                <div className="setting-info">
                  <div className="setting-label">
                    {en
                      ? "PresentMon SDK Path Override"
                      : "PresentMon SDK 目录覆盖（可选）"}
                  </div>
                  <div className="setting-desc">
                    {en
                      ? "Leave blank for automatic detection"
                      : "留空则自动探测内置与默认目录"}
                  </div>
                </div>
                <div className="inline-input-group inline-input-full">
                  <input
                    type="text"
                    className="tonal-input tonal-input-grow"
                    placeholder={en ? "Auto-detect" : "留空使用默认探测路径"}
                    value={sdkDirDraft}
                    onChange={(e) => setSdkDirDraft(e.target.value)}
                    onKeyDown={(e) => {
                      if (e.key === "Enter" && sdkDirDirty) {
                        e.preventDefault();
                        void handleApplySdkDir();
                      }
                    }}
                  />
                  {sdkDirDirty && (
                    <button
                      type="button"
                      className="btn btn-primary btn-sm"
                      disabled={busy}
                      onClick={() => void handleApplySdkDir()}
                    >
                      {en ? "Apply" : "应用"}
                    </button>
                  )}
                </div>
              </div>

              {overview && (
                <div className="hw-probe-list">
                  <div className="hw-probe-row">
                    <span className="hw-probe-key">CPU</span>
                    <span className="hw-probe-val tabular">
                      {overview.cpu_model} ({overview.physical_cores}C/
                      {overview.logical_cores}T)
                    </span>
                  </div>
                  <div className="hw-probe-row">
                    <span className="hw-probe-key">
                      {en ? "Memory & Disk" : "内存与磁盘"}
                    </span>
                    <span className="hw-probe-val tabular">
                      {overview.total_ram_mb} MiB · {overview.disk_type}
                    </span>
                  </div>
                  {overview.gpus.map((gpu) => (
                    <div
                      key={`${gpu.name}-${gpu.vram_mb}`}
                      className="hw-probe-row"
                    >
                      <span className="hw-probe-key">
                        {gpu.is_discrete
                          ? en
                            ? "Discrete GPU"
                            : "独立显卡"
                          : gpu.is_uma
                            ? en
                              ? "Integrated GPU"
                              : "集成核显"
                            : "GPU"}
                      </span>
                      <span className="hw-probe-val tabular">
                        {gpu.name} · {gpu.vram_mb} MiB
                      </span>
                    </div>
                  ))}
                </div>
              )}
            </div>
          )}

          {activeTab === "data" && (
            <div className="settings-group">
              <div className="privacy-banner">
                {en
                  ? "100% local offline analysis, zero telemetry, zero automatic uploads. Personal paths and usernames are stripped before any export."
                  : "100% 本地离线分析，零遥测、零联网上传。所有导出长图与回放包写入前均强制脱敏，不包含用户名或个人路径。"}
              </div>

              <div className="setting-row">
                <div className="setting-info">
                  <div className="setting-label">
                    {en ? "Local Archive Directory" : "本地数据目录"}
                  </div>
                  <div className="setting-desc tabular">
                    {en
                      ? `${historyCount} / 20 checkup reports retained locally`
                      : `本地已保留 ${historyCount} / 20 条体检记录`}
                  </div>
                </div>
                <button
                  type="button"
                  className="btn btn-tonal btn-sm"
                  onClick={onOpenDataDir}
                >
                  {en ? "Open Folder" : "打开目录"}
                </button>
              </div>

              <div className="setting-row">
                <div className="setting-info">
                  <div className="setting-label">
                    {en ? "Clear Checkup History" : "清空历史记录"}
                  </div>
                  <div className="setting-desc">
                    {en
                      ? "Removes saved reports and cached trace copies"
                      : "删除本地保存的所有诊断报告与回放缓存"}
                  </div>
                </div>
                {!confirmClear ? (
                  <button
                    type="button"
                    className="btn btn-danger-soft btn-sm"
                    disabled={busy || historyCount === 0}
                    onClick={() => setConfirmClear(true)}
                  >
                    {en ? "Clear All" : "清空记录"}
                  </button>
                ) : (
                  <div className="inline-input-group">
                    <button
                      type="button"
                      className="btn btn-danger-solid btn-sm"
                      disabled={busy}
                      onClick={() => {
                        setConfirmClear(false);
                        onClearHistory();
                      }}
                    >
                      {en ? `Confirm (${historyCount})` : `确认清空 (${historyCount})`}
                    </button>
                    <button
                      type="button"
                      className="btn btn-tonal btn-sm"
                      onClick={() => setConfirmClear(false)}
                    >
                      {en ? "Cancel" : "取消"}
                    </button>
                  </div>
                )}
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
