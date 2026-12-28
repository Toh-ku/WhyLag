import { useState } from "react";
import {
  confidenceLabel,
  formatDuration,
  formatUnixTime,
  type FixtureShortcut,
  type HistorySummary,
  type SystemOverview,
} from "../types";

interface HomeViewProps {
  overview: SystemOverview | null;
  history: HistorySummary[];
  fixtures: FixtureShortcut[];
  hotkey: string;
  busy: boolean;
  onPickArchive: () => void;
  onDiagnoseFixture: (path: string) => void;
  onOpenHistory: (id: string) => void;
  onDeleteHistory: (id: string) => void;
}

export function HomeView({
  overview,
  history,
  fixtures,
  hotkey,
  busy,
  onPickArchive,
  onDiagnoseFixture,
  onOpenHistory,
  onDeleteHistory,
}: HomeViewProps) {
  const [showAllHistory, setShowAllHistory] = useState(false);

  const visibleHistory = showAllHistory ? history : history.slice(0, 5);

  return (
    <>
      <section className="hero-card">
        <div className="hero-top">
          <div>
            <h2 className="hero-heading">开始全面体检</h2>
            <p className="hero-desc">
              无需注入游戏画面、零反作弊风险。导入离线录制包（
              <code>.whylag.jsonl.zst</code>
              ）即可生成人话瓶颈归因、卡顿元凶拆解与一键论坛求助 PNG 长图。
            </p>
          </div>
          {overview && (
            <span
              className={`pill ${overview.presentmon.available ? "pill-ok" : "pill-warn"}`}
              title={overview.presentmon.detail}
            >
              <span
                className={`dot ${overview.presentmon.available ? "dot-green" : "dot-yellow"}`}
              />
              {overview.presentmon.available
                ? `PresentMon v${overview.presentmon.api_version ?? "2"} 就绪`
                : "离线分析模式"}
            </span>
          )}
        </div>

        <div className="hero-cta-row">
          <button
            type="button"
            className="btn btn-primary"
            disabled={busy}
            onClick={onPickArchive}
          >
            {busy ? "正在分析回放包..." : "打开离线回放包体检 (.whylag.jsonl.zst)"}
          </button>
          <button
            type="button"
            className="btn"
            disabled
            title="全局热键录制、系统托盘驻留与 3 秒帧流守卫将在 Plan 009 接入"
          >
            实时热键录制（{hotkey} · Plan 009 接入）
          </button>
        </div>

        <div className="steps-grid">
          <div className="step-box">
            <div className="step-num">Step 1 · 零注入录制</div>
            <div className="step-text">
              通过 CLI <code>whylag-cli record</code> 或下一阶段全局热键{" "}
              <strong>{hotkey}</strong> 录制 1~3 分钟真实游玩
            </div>
          </div>
          <div className="step-box">
            <div className="step-num">Step 2 · 多维证据诊断</div>
            <div className="step-text">
              自动过滤切屏/菜单脏片段，交叉验证 GPU / CPU / 显存 / 内存与内核
              ETW 卡顿事件
            </div>
          </div>
          <div className="step-box">
            <div className="step-num">Step 3 · 一键求助出图</div>
            <div className="step-text">
              查看主/次因与行动清单，导出 2x 高清脱敏 PNG 长图直接发帖问配置
            </div>
          </div>
        </div>

        {fixtures.length > 0 && (
          <div className="fixtures-bar">
            <span className="fixtures-label">仓库真实样本一键体验：</span>
            {fixtures.map((fx) => (
              <button
                key={fx.path}
                type="button"
                className="fixture-chip"
                disabled={busy}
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
            <h3 className="card-title">最近体检记录</h3>
            <span className="card-subtitle">
              100% 本地保留最近 20 条脱敏诊断报告（当前 {history.length} 条）
            </span>
          </div>
          {history.length > 5 && (
            <button
              type="button"
              className="btn btn-ghost"
              onClick={() => setShowAllHistory((v) => !v)}
            >
              {showAllHistory
                ? "仅看最近 5 条"
                : `展开全部 ${history.length} 条`}
            </button>
          )}
        </div>

        {visibleHistory.length === 0 ? (
          <div className="empty-state">
            暂无本地体检记录。点击上方【打开离线回放包体检】即可开始第一次诊断。
          </div>
        ) : (
          <div className="history-list">
            {visibleHistory.map((item) => (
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
                      {formatUnixTime(item.created_at_unix_secs)} · 有效{" "}
                      {formatDuration(item.effective_duration_secs)}
                    </div>
                  </div>
                </div>

                <div className="history-finding">
                  <span className="pill pill-neutral">{item.primary_label}</span>
                  <span className="card-subtitle">
                    {confidenceLabel(item.primary_confidence)}
                  </span>
                </div>

                <div className="history-fps tabular">
                  均值 <strong>{item.avg_fps.toFixed(1)}</strong> · 1% Low{" "}
                  <strong>{item.one_percent_low_fps.toFixed(1)}</strong>
                </div>

                <button
                  type="button"
                  className="btn btn-ghost"
                  title="删除该条记录"
                  onClick={(e) => {
                    e.stopPropagation();
                    onDeleteHistory(item.id);
                  }}
                >
                  删除
                </button>
              </div>
            ))}
          </div>
        )}
      </section>
    </>
  );
}
