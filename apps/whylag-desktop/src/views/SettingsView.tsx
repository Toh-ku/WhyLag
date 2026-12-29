import { useEffect, useState } from "react";
import { extractErrorMessage, validateHotkey } from "../api";
import {
  isEnglish,
  type DesktopSettings,
  type ReportLocale,
  type SystemOverview,
} from "../types";

interface SettingsViewProps {
  locale: ReportLocale;
  settings: DesktopSettings;
  overview: SystemOverview | null;
  historyCount: number;
  busy: boolean;
  onBack: () => void;
  onSaveSettings: (next: DesktopSettings) => void;
  onRefreshOverview: () => void;
  onRelaunchAsAdmin: () => void;
  onOpenDataDir: () => void;
  onClearHistory: () => void;
}

export function SettingsView({
  locale,
  settings,
  overview,
  historyCount,
  busy,
  onBack,
  onSaveSettings,
  onRefreshOverview,
  onRelaunchAsAdmin,
  onOpenDataDir,
  onClearHistory,
}: SettingsViewProps) {
  const [draft, setDraft] = useState<DesktopSettings>(settings);
  const [confirmClear, setConfirmClear] = useState(false);
  const [hotkeyError, setHotkeyError] = useState<string | null>(null);

  const en = isEnglish(locale);

  useEffect(() => {
    setDraft(settings);
    setHotkeyError(null);
  }, [settings]);

  const handleSubmit = async (e: React.FormEvent) => {
    e.preventDefault();
    try {
      const canonical = await validateHotkey(draft.hotkey);
      setHotkeyError(null);
      onSaveSettings({ ...draft, hotkey: canonical });
    } catch (err) {
      setHotkeyError(extractErrorMessage(err, locale));
    }
  };

  return (
    <div className="settings-stack">
      <div className="report-toolbar">
        <button type="button" className="btn" onClick={onBack}>
          {en ? "← Back to Home" : "← 返回首页"}
        </button>
        <span className="card-subtitle">
          WhyLag v{overview?.app_version ?? "0.1.0"} ·{" "}
          {en ? "Local Settings" : "本地设置"}
        </span>
      </div>

      {/* Capture & Feedback Settings */}
      <form className="card" onSubmit={handleSubmit}>
        <div className="card-title-row">
          <div>
            <h3 className="card-title">
              {en ? "Capture, Language & Feedback" : "录制、语言与反馈偏好"}
            </h3>
            <span className="card-subtitle">
              {en
                ? "Global shortcuts use safe Win32 RegisterHotKey (never low-level keyboard hooks)"
                : "全局热键使用安全 Win32 RegisterHotKey，严禁低级键盘钩子"}
            </span>
          </div>
          <button type="submit" className="btn btn-primary" disabled={busy}>
            {en ? "Save Settings" : "保存设置"}
          </button>
        </div>

        <div className="field-row">
          <div>
            <div className="field-label">
              {en ? "Display & Report Language" : "界面与诊断报告语言"}
            </div>
            <div className="field-help">
              {en
                ? "Applies to UI, system tray, diagnosis reports, and exported PNG cards"
                : "同时应用于界面、托盘菜单、诊断结论文案与导出的高清 PNG 长图"}
            </div>
          </div>
          <select
            className="text-input"
            value={draft.language}
            onChange={(e) =>
              setDraft({
                ...draft,
                language: e.target.value as ReportLocale,
              })
            }
          >
            <option value="zh-cn">简体中文 (zh-CN)</option>
            <option value="en-us">English (en-US)</option>
          </select>
        </div>

        <div className="field-row">
          <div>
            <div className="field-label">
              {en ? "Capture Toggle Hotkey" : "启停录制快捷键"}
            </div>
            <div className="field-help">
              {en
                ? "Supports F1–F12, Insert, Pause, ScrollLock, or Ctrl/Alt/Shift + key (default F9)"
                : "支持 F1~F12、Insert、Pause、ScrollLock 或 Ctrl/Alt/Shift + 键（默认 F9）"}
            </div>
            {hotkeyError && (
              <div
                className="field-help"
                style={{ color: "#fda4af", fontWeight: 600 }}
              >
                {hotkeyError}
              </div>
            )}
          </div>
          <input
            type="text"
            className="text-input"
            value={draft.hotkey}
            maxLength={24}
            onChange={(e) => {
              setHotkeyError(null);
              setDraft({ ...draft, hotkey: e.target.value });
            }}
          />
        </div>

        <div className="field-row">
          <div>
            <div className="field-label">
              {en ? "Audio Cues" : "捕获提示音开关"}
            </div>
            <div className="field-help">
              {en
                ? "Plays confirm chime on first frame, 3-beep alert if no frames after 3s, and stop chime"
                : "开始确认音（滴）、3 秒无帧流告警音与结束提示音"}
            </div>
          </div>
          <input
            type="checkbox"
            checked={draft.sound_enabled}
            onChange={(e) =>
              setDraft({ ...draft, sound_enabled: e.target.checked })
            }
          />
        </div>

        <div className="field-row">
          <div>
            <div className="field-label">
              {en ? "Audio Cue Volume" : "提示音音量"}
            </div>
            <div className="field-help">
              {en ? "Range 0% – 100%" : "范围 0% ~ 100%"}
            </div>
          </div>
          <div className="range-wrap">
            <input
              type="range"
              min={0}
              max={100}
              disabled={!draft.sound_enabled}
              value={draft.sound_volume}
              onChange={(e) =>
                setDraft({ ...draft, sound_volume: Number(e.target.value) })
              }
            />
            <span className="tabular" style={{ minWidth: 38 }}>
              {draft.sound_volume}%
            </span>
          </div>
        </div>

        <div className="field-row">
          <div>
            <div className="field-label">
              {en ? "System Status Notifications" : "系统状态通知"}
            </div>
            <div className="field-help">
              {en
                ? "Notify if no foreground game frames arrive within 3 seconds"
                : "3 秒未捕获到前台游戏画面时弹出 Windows 通知提醒"}
            </div>
          </div>
          <input
            type="checkbox"
            checked={draft.notifications_enabled}
            onChange={(e) =>
              setDraft({ ...draft, notifications_enabled: e.target.checked })
            }
          />
        </div>

        <div className="field-row">
          <div>
            <div className="field-label">
              {en
                ? "PresentMon SDK Directory Override (Optional)"
                : "PresentMon SDK 目录覆盖（可选）"}
            </div>
            <div className="field-help">
              {en
                ? "Leave empty to auto-detect bundled SDK or third_party/presentmon-sdk"
                : "留空则自动探测应用同目录与仓库 third_party/presentmon-sdk"}
            </div>
          </div>
          <input
            type="text"
            className="text-input text-input-wide"
            placeholder={
              en ? "Auto-detect default path" : "留空使用默认探测路径"
            }
            value={draft.presentmon_sdk_dir ?? ""}
            onChange={(e) =>
              setDraft({
                ...draft,
                presentmon_sdk_dir: e.target.value || null,
              })
            }
          />
        </div>
      </form>

      {/* Telemetry Backend & Hardware */}
      <section className="card">
        <div className="card-title-row">
          <div>
            <h3 className="card-title">
              {en ? "Telemetry Backend & Hardware Probe" : "遥测后端与本机硬件探测"}
            </h3>
            <span className="card-subtitle">
              {en
                ? "Cross-vendor GPU telemetry powered by Intel PresentMon SDK v2 (strictly read-only)"
                : "跨厂商 GPU 指标统一复用 Intel PresentMon SDK v2，严格只读"}
            </span>
          </div>
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={onRefreshOverview}
          >
            {en ? "Re-check Environment" : "重新检测环境"}
          </button>
        </div>

        {overview ? (
          <>
            <div
              style={{
                display: "flex",
                alignItems: "center",
                gap: 10,
                flexWrap: "wrap",
              }}
            >
              <span
                className={`pill ${overview.presentmon.available ? "pill-ok" : "pill-warn"}`}
              >
                <span
                  className={`dot ${overview.presentmon.available ? "dot-green" : "dot-yellow"}`}
                />
                {overview.presentmon.available
                  ? en
                    ? "Ready"
                    : "已就绪"
                  : en
                    ? "SDK Not Found"
                    : "未检测到 SDK"}
              </span>
              <span
                className={`pill ${overview.is_elevated ? "pill-ok" : "pill-neutral"}`}
              >
                <span
                  className={`dot ${overview.is_elevated ? "dot-green" : "dot-gray_uncertain"}`}
                />
                {overview.is_elevated
                  ? en
                    ? "Administrator (elevated game hotkeys & kernel ETW enabled)"
                    : "管理员权限（支持提权游戏热键与内核 ETW）"
                  : en
                    ? "Standard User (UIPI blocks hotkeys in elevated games)"
                    : "普通权限（提权游戏热键会被 UIPI 拦截）"}
              </span>
              {!overview.is_elevated && (
                <button
                  type="button"
                  className="btn"
                  disabled={busy}
                  onClick={onRelaunchAsAdmin}
                >
                  {en ? "Relaunch as Admin" : "以管理员身份重启"}
                </button>
              )}
              <span className="card-subtitle">{overview.presentmon.detail}</span>
            </div>

            <div className="gpu-list">
              <div className="gpu-row">
                <span>{en ? "CPU & Memory" : "处理器与内存"}</span>
                <span className="tabular">
                  {overview.cpu_model} ({overview.physical_cores}C /{" "}
                  {overview.logical_cores}T) · {overview.total_ram_mb} MiB RAM ·{" "}
                  {overview.disk_type}
                </span>
              </div>
              {overview.gpus.map((gpu) => (
                <div key={`${gpu.name}-${gpu.vram_mb}`} className="gpu-row">
                  <span>
                    {gpu.name}{" "}
                    <span className="card-subtitle">
                      (
                      {gpu.is_discrete
                        ? en
                          ? "Discrete"
                          : "独显"
                        : gpu.is_uma
                          ? en
                            ? "iGPU / UMA"
                            : "核显 / UMA"
                          : en
                            ? "Adapter"
                            : "适配器"}
                      )
                    </span>
                  </span>
                  <span className="tabular">{gpu.vram_mb} MiB VRAM</span>
                </div>
              ))}
            </div>
          </>
        ) : (
          <div className="card-subtitle">
            {en ? "Probing local hardware info..." : "正在读取本机硬件信息..."}
          </div>
        )}
      </section>

      {/* Privacy & Local Data */}
      <section className="card">
        <div className="card-title-row">
          <div>
            <h3 className="card-title">
              {en ? "Privacy Commitment & Local Data" : "隐私承诺与本地数据管理"}
            </h3>
            <span className="card-subtitle">
              {en
                ? `${historyCount} / 20 local checkup records stored`
                : `当前本地保留 ${historyCount} / 20 条体检记录`}
            </span>
          </div>
        </div>

        <div className="privacy-box">
          {en ? (
            <>
              WhyLag guarantees{" "}
              <strong>
                100% local offline analysis, zero telemetry, and zero automatic
                uploads
              </strong>
              . Exported PNG cards and trace archives enforce path sanitization
              before writing so Windows usernames and local paths are never
              included.
            </>
          ) : (
            <>
              WhyLag 承诺{" "}
              <strong>100% 本地离线分析、零遥测、零自动上传</strong>
              。导出的诊断长图与回放包在写入前均经过脱敏路径拦截，不会包含
              Windows 用户名或个人绝对路径。
            </>
          )}
        </div>

        <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
          <button type="button" className="btn" onClick={onOpenDataDir}>
            {en ? "Open Local Data Folder" : "打开本地数据目录"}
          </button>

          {!confirmClear ? (
            <button
              type="button"
              className="btn btn-danger"
              disabled={busy || historyCount === 0}
              onClick={() => setConfirmClear(true)}
            >
              {en ? "Clear All History" : "清空全部历史记录"}
            </button>
          ) : (
            <>
              <button
                type="button"
                className="btn btn-danger"
                disabled={busy}
                onClick={() => {
                  setConfirmClear(false);
                  onClearHistory();
                }}
              >
                {en
                  ? `Confirm Clear (${historyCount})`
                  : `确认清空 ${historyCount} 条记录`}
              </button>
              <button
                type="button"
                className="btn"
                onClick={() => setConfirmClear(false)}
              >
                {en ? "Cancel" : "取消"}
              </button>
            </>
          )}
        </div>
      </section>
    </div>
  );
}
