import { useState } from "react";
import {
  isEnglish,
  type FixtureShortcut,
  type RecordingStatus,
  type ReportLocale,
  type SystemOverview,
} from "../types";

interface HomeViewProps {
  locale: ReportLocale;
  overview: SystemOverview | null;
  recording: RecordingStatus;
  fixtures: FixtureShortcut[];
  hotkey: string;
  busy: boolean;
  onArmRecording: () => void;
  onStopOrCancelRecording: () => void;
  onRelaunchAsAdmin: () => void;
  onPickArchive: () => void;
  onDiagnoseFixture: (path: string) => void;
  onOpenEnvironmentSettings: () => void;
}

export function HomeView({
  locale,
  overview,
  recording,
  fixtures,
  hotkey,
  busy,
  onArmRecording,
  onStopOrCancelRecording,
  onRelaunchAsAdmin,
  onPickArchive,
  onDiagnoseFixture,
  onOpenEnvironmentSettings,
}: HomeViewProps) {
  const [fixturesOpen, setFixturesOpen] = useState(false);
  const en = isEnglish(locale);

  const canLiveRecord = Boolean(
    overview?.presentmon.available && overview.presentmon.service_found,
  );
  const isRecordingActive = recording.phase !== "idle";

  const hardwareLine = overview
    ? `${overview.hardware_summary}${overview.display_resolution ? ` · ${overview.display_resolution}${overview.display_refresh_hz ? `@${overview.display_refresh_hz}Hz` : ""}` : ""}`
    : en
      ? "Probing local hardware..."
      : "正在读取本机配置...";

  return (
    <div className="start-canvas">
      <div className="start-inner">
        <div className="start-header">
          <h1 className="start-title">
            {en ? "Check Your Game Performance" : "开始游戏体检"}
          </h1>
          <p className="start-hardware tabular">{hardwareLine}</p>
        </div>

        {/* Single Primary Action Stage */}
        {isRecordingActive ? (
          <div
            className={`live-stage ${
              recording.capture_guard_alert
                ? "live-stage-alert"
                : recording.phase === "recording"
                  ? "live-stage-recording"
                  : ""
            }`}
          >
            <div className="live-stage-status">
              <span
                className={`dot dot-pulse ${
                  recording.capture_guard_alert
                    ? "dot-red"
                    : recording.phase === "recording"
                      ? "dot-green"
                      : "dot-yellow"
                }`}
              />
              <span className="live-stage-msg">{recording.status_message}</span>
            </div>

            {(recording.target_process ||
              recording.first_frame_captured ||
              recording.kernel_etw_active) && (
              <div className="live-stage-tags">
                {recording.target_process && (
                  <span className="soft-badge tabular">
                    {recording.target_process}
                    {recording.target_pid ? ` · ${recording.target_pid}` : ""}
                  </span>
                )}
                {recording.phase === "recording" &&
                  recording.first_frame_captured && (
                    <span className="soft-badge soft-badge-ok">
                      {en ? "Frame Locked" : "首帧已确认"}
                    </span>
                  )}
                {recording.phase === "recording" &&
                  recording.kernel_etw_active && (
                    <span className="soft-badge soft-badge-ok">
                      {en ? "Kernel ETW" : "内核 ETW"}
                    </span>
                  )}
              </div>
            )}

            <button
              type="button"
              className="btn btn-danger-solid btn-lg"
              disabled={recording.phase === "analyzing"}
              onClick={onStopOrCancelRecording}
            >
              {recording.phase === "armed"
                ? en
                  ? "Cancel Standby"
                  : "取消待命"
                : recording.phase === "recording"
                  ? en
                    ? "Stop & Diagnose"
                    : "停止录制并分析"
                  : en
                    ? "Analyzing..."
                    : "正在分析..."}
            </button>
          </div>
        ) : (
          <div className="start-cta-stage">
            {canLiveRecord ? (
              <button
                type="button"
                className="btn btn-primary btn-hero"
                disabled={busy}
                onClick={onArmRecording}
              >
                <span className="record-dot" aria-hidden="true" />
                <span>{en ? "Arm Capture" : "准备录制"}</span>
                <kbd className="cta-kbd tabular">{hotkey}</kbd>
              </button>
            ) : (
              <button
                type="button"
                className="btn btn-primary btn-hero"
                disabled={busy}
                onClick={onOpenEnvironmentSettings}
              >
                <span>
                  {en
                    ? "Check PresentMon Environment"
                    : "检查 PresentMon 采集环境"}
                </span>
              </button>
            )}

            <p className="start-hint">
              {canLiveRecord
                ? en
                  ? `Hides to tray · press ${hotkey} in-game (chime confirms lock) · press ${hotkey} again for report`
                  : `最小化至托盘 · 游戏内按 ${hotkey} 开录（滴声确认）· 再按 ${hotkey} 生成报告`
                : en
                  ? "PresentMon SDK unavailable — offline trace analysis remains ready below"
                  : "暂未就绪实时录制，下方可直接导入离线回放包进行诊断"}
            </p>
          </div>
        )}

        {/* Quiet Secondary Links (Progressive Disclosure for Fixtures) */}
        <div className="start-secondary">
          <div className="start-links">
            <button
              type="button"
              className="quiet-link"
              disabled={busy || isRecordingActive}
              onClick={onPickArchive}
            >
              {busy
                ? en
                  ? "Analyzing archive..."
                  : "正在分析回放包..."
                : en
                  ? "Open offline archive (.whylag.jsonl.zst)"
                  : "导入离线回放包"}
            </button>

            {fixtures.length > 0 && (
              <>
                <span className="link-sep" aria-hidden="true">
                  ·
                </span>
                <button
                  type="button"
                  className="quiet-link"
                  aria-expanded={fixturesOpen}
                  disabled={busy || isRecordingActive}
                  onClick={() => setFixturesOpen((v) => !v)}
                >
                  {en ? "Try sample fixtures" : "试看示例样本"}
                  <span className="link-chevron" aria-hidden="true">
                    {fixturesOpen ? "▴" : "▾"}
                  </span>
                </button>
              </>
            )}
          </div>

          {fixturesOpen && fixtures.length > 0 && (
            <div className="fixtures-drawer">
              {fixtures.map((fx) => (
                <button
                  key={fx.path}
                  type="button"
                  className="fixture-pill"
                  disabled={busy || isRecordingActive}
                  onClick={() => onDiagnoseFixture(fx.path)}
                >
                  {fx.label}
                </button>
              ))}
            </div>
          )}

          {overview && !overview.is_elevated && !isRecordingActive && (
            <div className="privilege-whisper">
              <span>
                {en
                  ? "Standard user mode · for admin-elevated games,"
                  : "普通权限运行 · 若目标游戏以管理员启动，可"}
              </span>
              <button
                type="button"
                className="whisper-action"
                disabled={busy}
                onClick={onRelaunchAsAdmin}
              >
                {en ? "relaunch as Admin" : "以管理员重启"}
              </button>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
