import { useState } from "react";
import {
  bottleneckKindLabel,
  confidenceLabel,
  formatDuration,
  formatUnixTime,
  isEnglish,
  type FixtureShortcut,
  type HistorySummary,
  type RecordingStatus,
  type ReportLocale,
  type SystemOverview,
} from "../types";

interface HomeViewProps {
  locale: ReportLocale;
  overview: SystemOverview | null;
  recording: RecordingStatus;
  history: HistorySummary[];
  fixtures: FixtureShortcut[];
  hotkey: string;
  busy: boolean;
  onArmRecording: () => void;
  onStopOrCancelRecording: () => void;
  onRelaunchAsAdmin: () => void;
  onPickArchive: () => void;
  onDiagnoseFixture: (path: string) => void;
  onOpenHistory: (id: string) => void;
  onDeleteHistory: (id: string) => void;
}

export function HomeView({
  locale,
  overview,
  recording,
  history,
  fixtures,
  hotkey,
  busy,
  onArmRecording,
  onStopOrCancelRecording,
  onRelaunchAsAdmin,
  onPickArchive,
  onDiagnoseFixture,
  onOpenHistory,
  onDeleteHistory,
}: HomeViewProps) {
  const [showAllHistory, setShowAllHistory] = useState(false);
  const en = isEnglish(locale);

  const visibleHistory = showAllHistory ? history : history.slice(0, 5);
  const canLiveRecord = Boolean(
    overview?.presentmon.available && overview.presentmon.service_found,
  );
  const isRecordingFlowActive = recording.phase !== "idle";

  const bannerClass = recording.capture_guard_alert
    ? "recording-banner-alert"
    : recording.phase === "recording"
      ? "recording-banner-recording"
      : recording.phase === "analyzing"
        ? "recording-banner-analyzing"
        : "recording-banner-armed";

  return (
    <>
      <section className="hero-card">
        <div className="hero-top">
          <div>
            <h2 className="hero-heading">
              {en ? "Start Full Checkup" : "开始全面体检"}
            </h2>
            <p className="hero-desc">
              {en ? (
                <>
                  Zero overlay injection, zero anti-cheat risk. Minimize to the
                  system tray and press <strong>{hotkey}</strong> in-game for
                  low-overhead capture, or open an offline trace archive (
                  <code>.whylag.jsonl.zst</code>) to generate a diagnosis card
                  and shareable PNG.
                </>
              ) : (
                <>
                  零画面注入、零反作弊风险。最小化至系统托盘并在游戏内按{" "}
                  <strong>{hotkey}</strong>{" "}
                  即可低开销录制真机数据，或直接导入离线回放包（
                  <code>.whylag.jsonl.zst</code>）生成诊断卡与求助 PNG 长图。
                </>
              )}
            </p>
          </div>
          {overview && (
            <div className="hero-badges">
              <span
                className={`pill ${overview.is_elevated ? "pill-ok" : "pill-neutral"}`}
                title={
                  overview.is_elevated
                    ? en
                      ? "Elevated: supports global hotkeys in elevated anti-cheat games and kernel ETW DiskIO/HardFault events"
                      : "已具备管理员权限：支持提权游戏全局热键与内核 ETW 磁盘/硬分页事件"
                    : en
                      ? "Standard user: works for standard games and offline analysis; Windows UIPI blocks hotkeys inside elevated games"
                      : "普通权限：常规游戏与离线分析可用；若游戏自身以管理员启动，热键会被 Windows UIPI 拦截"
                }
              >
                <span
                  className={`dot ${overview.is_elevated ? "dot-green" : "dot-gray_uncertain"}`}
                />
                {overview.is_elevated
                  ? en
                    ? "Administrator"
                    : "管理员权限"
                  : en
                    ? "Standard User"
                    : "普通权限"}
              </span>
              <span
                className={`pill ${canLiveRecord ? "pill-ok" : "pill-warn"}`}
                title={overview.presentmon.detail}
              >
                <span
                  className={`dot ${canLiveRecord ? "dot-green" : "dot-yellow"}`}
                />
                {canLiveRecord
                  ? en
                    ? `PresentMon v${overview.presentmon.api_version ?? "2"} Ready`
                    : `PresentMon v${overview.presentmon.api_version ?? "2"} 就绪`
                  : en
                    ? "Offline Mode"
                    : "离线分析模式"}
              </span>
            </div>
          )}
        </div>

        {overview && !overview.is_elevated && (
          <div className="elevation-notice">
            <span>
              {en ? (
                <>
                  Running as standard user: normal games and offline analysis
                  work out of the box. If your game runs elevated or uses
                  kernel anti-cheat, Windows UIPI blocks{" "}
                  <strong>{hotkey}</strong> hotkeys and kernel ETW degrades
                  gracefully (WhyLag is strictly read-only, zero injection, zero
                  telemetry).
                </>
              ) : (
                <>
                  当前为普通权限：常规游戏与离线分析可直接运行。若目标游戏本身以管理员/反作弊提权启动（如《鸣潮》），Windows
                  UIPI 会拦截普通权限的 <strong>{hotkey}</strong>{" "}
                  热键且内核 ETW 将降级（WhyLag 严格只读、不注入、不联网）。
                </>
              )}
            </span>
            <button
              type="button"
              className="btn"
              style={{ flexShrink: 0 }}
              disabled={busy || isRecordingFlowActive}
              onClick={onRelaunchAsAdmin}
            >
              {en ? "Relaunch as Admin" : "以管理员身份重启"}
            </button>
          </div>
        )}

        {isRecordingFlowActive && (
          <div className={`recording-banner ${bannerClass}`}>
            <div className="recording-meta">
              <span
                className={`dot dot-pulse ${
                  recording.capture_guard_alert
                    ? "dot-red"
                    : recording.phase === "recording"
                      ? "dot-green"
                      : "dot-yellow"
                }`}
              />
              <strong>{recording.status_message}</strong>
              {recording.target_process && (
                <span className="pill pill-neutral tabular">
                  {recording.target_process}
                  {recording.target_pid ? ` (PID ${recording.target_pid})` : ""}
                </span>
              )}
              {recording.phase === "recording" &&
                recording.first_frame_captured && (
                  <span className="pill pill-ok">
                    {en ? "First Frame Confirmed" : "首帧已确认"}
                  </span>
                )}
              {recording.phase === "recording" &&
                recording.kernel_etw_active && (
                  <span className="pill pill-ok">
                    {en ? "Kernel ETW Active" : "内核 ETW 已开启"}
                  </span>
                )}
            </div>
            {recording.phase !== "analyzing" && (
              <button
                type="button"
                className="btn btn-danger"
                onClick={onStopOrCancelRecording}
              >
                {recording.phase === "recording"
                  ? en
                    ? "Stop & Diagnose"
                    : "停止录制并分析"
                  : en
                    ? "Cancel Standby"
                    : "取消待命"}
              </button>
            )}
          </div>
        )}

        <div className="hero-cta-row">
          {recording.phase === "idle" ? (
            <button
              type="button"
              className="btn btn-primary"
              disabled={busy || !canLiveRecord}
              title={
                canLiveRecord
                  ? en
                    ? `Register global hotkey ${hotkey} and hide to system tray`
                    : `注册全局热键 ${hotkey} 并隐藏至系统托盘`
                  : overview?.presentmon.detail ??
                    (en
                      ? "Check PresentMon SDK status in Settings"
                      : "请先检查 PresentMon SDK 状态")
              }
              onClick={onArmRecording}
            >
              {en
                ? `Arm Capture (Hide to Tray, Press ${hotkey} In-Game)`
                : `准备录制（最小化至托盘，按 ${hotkey} 开录）`}
            </button>
          ) : (
            <button
              type="button"
              className="btn btn-danger"
              disabled={recording.phase === "analyzing"}
              onClick={onStopOrCancelRecording}
            >
              {recording.phase === "armed"
                ? en
                  ? "Cancel Tray Standby"
                  : "取消托盘待命"
                : recording.phase === "recording"
                  ? en
                    ? "Stop Capture & Generate Report"
                    : "停止录制并生成报告"
                  : en
                    ? "Analyzing Capture..."
                    : "正在分析录制数据..."}
            </button>
          )}

          <button
            type="button"
            className="btn"
            disabled={busy || isRecordingFlowActive}
            onClick={onPickArchive}
          >
            {busy
              ? en
                ? "Analyzing Archive..."
                : "正在分析回放包..."
              : en
                ? "Open Offline Trace Archive (.whylag.jsonl.zst)"
                : "打开离线回放包体检 (.whylag.jsonl.zst)"}
          </button>
        </div>

        <div className="steps-grid">
          <div className="step-box">
            <div className="step-num">
              {en ? "Step 1 · Zero-Overhead Tray Standby" : "Step 1 · 托盘零开销待命"}
            </div>
            <div className="step-text">
              {en ? (
                <>
                  Click Arm Capture to hide to the tray and register{" "}
                  <strong>{hotkey}</strong> safely via Win32{" "}
                  <code>RegisterHotKey</code>.
                </>
              ) : (
                <>
                  点击【准备录制】自动隐藏至托盘，使用安全 Win32{" "}
                  <code>RegisterHotKey</code> 注册 <strong>{hotkey}</strong>
                </>
              )}
            </div>
          </div>
          <div className="step-box">
            <div className="step-num">
              {en ? "Step 2 · 3s Blind-Capture Guard" : "Step 2 · 3 秒防盲录守卫"}
            </div>
            <div className="step-text">
              {en ? (
                <>
                  Press <strong>{hotkey}</strong> in-game: a single chime
                  confirms frame lock; 3 short beeps alert if 0 frames arrive
                  after 3s.
                </>
              ) : (
                <>
                  切入游戏按 <strong>{hotkey}</strong>，首帧确认响“滴”一声，3
                  秒无帧流响三短音立即提醒
                </>
              )}
            </div>
          </div>
          <div className="step-box">
            <div className="step-num">
              {en ? "Step 3 · Diagnose & Share PNG" : "Step 3 · 诊断与一键出图"}
            </div>
            <div className="step-text">
              {en ? (
                <>
                  Play 1–3 minutes, press <strong>{hotkey}</strong> to finish,
                  review the report card, and export a crisp 2x PNG card.
                </>
              ) : (
                <>
                  实战 1~3 分钟后再按 <strong>{hotkey}</strong> 结束，自动弹出报告卡并导出
                  2x 高清求助 PNG
                </>
              )}
            </div>
          </div>
        </div>

        {fixtures.length > 0 && (
          <div className="fixtures-bar">
            <span className="fixtures-label">
              {en ? "Try Bundled Real Fixtures:" : "仓库真实样本一键体验："}
            </span>
            {fixtures.map((fx) => (
              <button
                key={fx.path}
                type="button"
                className="fixture-chip"
                disabled={busy || isRecordingFlowActive}
                onClick={() => onDiagnoseFixture(fx.path)}
              >
                {fx.label}
              </button>
            ))}
          </div>
        )}
      </section>

      <section className="card">
        <div className="card-title-row">
          <div>
            <h3 className="card-title">
              {en ? "Recent Checkups" : "最近体检记录"}
            </h3>
            <span className="card-subtitle">
              {en
                ? `100% local — retains up to 20 sanitized reports (${history.length} stored)`
                : `100% 本地保留最近 20 条脱敏诊断报告（当前 ${history.length} 条）`}
            </span>
          </div>
          {history.length > 5 && (
            <button
              type="button"
              className="btn btn-ghost"
              onClick={() => setShowAllHistory((v) => !v)}
            >
              {showAllHistory
                ? en
                  ? "Show Latest 5"
                  : "仅看最近 5 条"
                : en
                  ? `Show All ${history.length}`
                  : `展开全部 ${history.length} 条`}
            </button>
          )}
        </div>

        {visibleHistory.length === 0 ? (
          <div className="empty-state">
            {en
              ? "No local reports yet. Click Arm Capture or Open Offline Trace Archive above to run your first diagnosis."
              : "暂无本地体检记录。点击上方【准备录制】或【打开离线回放包体检】即可开始第一次诊断。"}
          </div>
        ) : (
          <div className="history-list">
            {visibleHistory.map((item) => {
              const displayPrimaryLabel = item.primary_kind
                ? bottleneckKindLabel(item.primary_kind, locale)
                : item.primary_label;
              return (
                <div
                  key={item.id}
                  className="history-row"
                  role="button"
                  tabIndex={0}
                  onClick={() => onOpenHistory(item.id)}
                  onKeyDown={(e) => {
                    if (e.key === "Enter" || e.key === " ") {
                      e.preventDefault();
                      onOpenHistory(item.id);
                    }
                  }}
                >
                  <div className="history-main">
                    <span className={`dot dot-${item.severity}`} />
                    <div style={{ minWidth: 0 }}>
                      <div className="history-game">{item.game_name}</div>
                      <div className="history-time tabular">
                        {formatUnixTime(item.created_at_unix_secs, locale)} ·{" "}
                        {en ? "Valid" : "有效"}{" "}
                        {formatDuration(item.effective_duration_secs)}
                      </div>
                    </div>
                  </div>

                  <div className="history-finding">
                    <span className="pill pill-neutral">
                      {displayPrimaryLabel}
                    </span>
                    <span className="card-subtitle">
                      {confidenceLabel(item.primary_confidence, locale)}
                    </span>
                  </div>

                  <div className="history-fps tabular">
                    {en ? "Avg" : "均值"}{" "}
                    <strong>{item.avg_fps.toFixed(1)}</strong> · 1% Low{" "}
                    <strong>{item.one_percent_low_fps.toFixed(1)}</strong>
                  </div>

                  <button
                    type="button"
                    className="btn btn-ghost"
                    title={en ? "Delete this entry" : "删除该条记录"}
                    onClick={(e) => {
                      e.stopPropagation();
                      onDeleteHistory(item.id);
                    }}
                  >
                    {en ? "Delete" : "删除"}
                  </button>
                </div>
              );
            })}
          </div>
        )}
      </section>
    </>
  );
}
