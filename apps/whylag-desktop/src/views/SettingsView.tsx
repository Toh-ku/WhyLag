import { useEffect, useState } from "react";
import { extractErrorMessage, validateHotkey } from "../api";
import type { DesktopSettings, SystemOverview } from "../types";

interface SettingsViewProps {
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
      setHotkeyError(extractErrorMessage(err));
    }
  };

  return (
    <div className="settings-stack">
      <div className="report-toolbar">
        <button type="button" className="btn" onClick={onBack}>
          ← 返回首页
        </button>
        <span className="card-subtitle">
          WhyLag v{overview?.app_version ?? "0.1.0"} · 本地设置
        </span>
      </div>

      {/* Capture & Feedback Settings */}
      <form className="card" onSubmit={handleSubmit}>
        <div className="card-title-row">
          <div>
            <h3 className="card-title">录制与反馈偏好</h3>
            <span className="card-subtitle">
              全局热键使用安全 Win32 RegisterHotKey，严禁低级键盘钩子
            </span>
          </div>
          <button type="submit" className="btn btn-primary" disabled={busy}>
            保存设置
          </button>
        </div>

        <div className="field-row">
          <div>
            <div className="field-label">启停录制快捷键</div>
            <div className="field-help">
              支持 F1~F12、Insert、Pause、ScrollLock 或 Ctrl/Alt/Shift + 键（默认 F9）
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
            <div className="field-label">捕获提示音开关</div>
            <div className="field-help">
              开始确认音（滴）、3 秒无帧流告警音与结束提示音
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
            <div className="field-label">提示音音量</div>
            <div className="field-help">范围 0% ~ 100%</div>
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
            <div className="field-label">系统状态通知</div>
            <div className="field-help">
              3 秒未捕获到前台游戏画面时弹出 Windows 通知提醒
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
            <div className="field-label">PresentMon SDK 目录覆盖（可选）</div>
            <div className="field-help">
              留空则自动探测应用同目录与仓库 third_party/presentmon-sdk
            </div>
          </div>
          <input
            type="text"
            className="text-input text-input-wide"
            placeholder="留空使用默认探测路径"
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
            <h3 className="card-title">遥测后端与本机硬件探测</h3>
            <span className="card-subtitle">
              跨厂商 GPU 指标统一复用 Intel PresentMon SDK v2，严格只读
            </span>
          </div>
          <button
            type="button"
            className="btn"
            disabled={busy}
            onClick={onRefreshOverview}
          >
            重新检测环境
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
                {overview.presentmon.available ? "已就绪" : "未检测到 SDK"}
              </span>
              <span
                className={`pill ${overview.is_elevated ? "pill-ok" : "pill-neutral"}`}
              >
                <span
                  className={`dot ${overview.is_elevated ? "dot-green" : "dot-gray_uncertain"}`}
                />
                {overview.is_elevated
                  ? "管理员权限（支持提权游戏热键与内核 ETW）"
                  : "普通权限（提权游戏热键会被 UIPI 拦截）"}
              </span>
              {!overview.is_elevated && (
                <button
                  type="button"
                  className="btn"
                  disabled={busy}
                  onClick={onRelaunchAsAdmin}
                >
                  以管理员身份重启
                </button>
              )}
              <span className="card-subtitle">{overview.presentmon.detail}</span>
            </div>

            <div className="gpu-list">
              <div className="gpu-row">
                <span>处理器与内存</span>
                <span className="tabular">
                  {overview.cpu_model}（{overview.physical_cores}C /{" "}
                  {overview.logical_cores}T）· {overview.total_ram_mb} MiB RAM ·{" "}
                  {overview.disk_type}
                </span>
              </div>
              {overview.gpus.map((gpu) => (
                <div key={`${gpu.name}-${gpu.vram_mb}`} className="gpu-row">
                  <span>
                    {gpu.name}{" "}
                    <span className="card-subtitle">
                      ({gpu.is_discrete ? "独显" : gpu.is_uma ? "核显 / UMA" : "适配器"})
                    </span>
                  </span>
                  <span className="tabular">{gpu.vram_mb} MiB VRAM</span>
                </div>
              ))}
            </div>
          </>
        ) : (
          <div className="card-subtitle">正在读取本机硬件信息...</div>
        )}
      </section>

      {/* Privacy & Local Data */}
      <section className="card">
        <div className="card-title-row">
          <div>
            <h3 className="card-title">隐私承诺与本地数据管理</h3>
            <span className="card-subtitle">
              当前本地保留 {historyCount} / 20 条体检记录
            </span>
          </div>
        </div>

        <div className="privacy-box">
          WhyLag 承诺 <strong>100% 本地离线分析、零遥测、零自动上传</strong>
          。导出的诊断长图与回放包在写入前均经过脱敏路径拦截，不会包含 Windows
          用户名或个人绝对路径。
        </div>

        <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
          <button type="button" className="btn" onClick={onOpenDataDir}>
            打开本地数据目录
          </button>

          {!confirmClear ? (
            <button
              type="button"
              className="btn btn-danger"
              disabled={busy || historyCount === 0}
              onClick={() => setConfirmClear(true)}
            >
              清空全部历史记录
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
                确认清空 {historyCount} 条记录
              </button>
              <button
                type="button"
                className="btn"
                onClick={() => setConfirmClear(false)}
              >
                取消
              </button>
            </>
          )}
        </div>
      </section>
    </div>
  );
}
