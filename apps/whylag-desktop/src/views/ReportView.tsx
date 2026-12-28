import { useState } from "react";
import {
  actionPriorityClass,
  confidenceLabel,
  formatDuration,
  formatMetricMiBFromGb,
  formatMetricNumber,
  severityLabel,
  stutterCauseLabel,
  type HistoryRecord,
} from "../types";

interface ReportViewProps {
  record: HistoryRecord;
  busy: boolean;
  onBack: () => void;
  onExportPng: (historyId: string) => void;
  onExportArchive: (historyId: string) => void;
}

export function ReportView({
  record,
  busy,
  onBack,
  onExportPng,
  onExportArchive,
}: ReportViewProps) {
  const [proExpanded, setProExpanded] = useState(false);
  const { report, summary } = record;

  const totalBreakdown = report.stutter_breakdown.reduce(
    (acc, item) => acc + item.count,
    0,
  );

  const vramDedicatedDisplay =
    report.pro_metrics.vram_dedicated_gb.status === "available" &&
    report.pro_metrics.vram_total_gb.status === "available"
      ? `${formatMetricMiBFromGb(report.pro_metrics.vram_dedicated_gb)} / ${formatMetricMiBFromGb(report.pro_metrics.vram_total_gb)}`
      : formatMetricMiBFromGb(report.pro_metrics.vram_dedicated_gb);

  const gpuFreqDisplay =
    report.pro_metrics.gpu_effective_freq_mhz.status === "available"
      ? report.pro_metrics.gpu_freq_ratio_to_nominal_pct.status === "available"
        ? `${Math.round(report.pro_metrics.gpu_effective_freq_mhz.value)} MHz (${Math.round(report.pro_metrics.gpu_freq_ratio_to_nominal_pct.value)}%)`
        : `${Math.round(report.pro_metrics.gpu_effective_freq_mhz.value)} MHz`
      : "未提供";

  const gpuTempDisplay =
    report.pro_metrics.gpu_temp_c.status === "available"
      ? report.pro_metrics.gpu_temp_limited_pct.status === "available"
        ? `${report.pro_metrics.gpu_temp_c.value.toFixed(0)}°C（温限 ${report.pro_metrics.gpu_temp_limited_pct.value.toFixed(0)}%）`
        : `${report.pro_metrics.gpu_temp_c.value.toFixed(0)}°C`
      : "未提供";

  return (
    <>
      <div className="report-toolbar">
        <button type="button" className="btn" onClick={onBack}>
          ← 返回首页
        </button>
        <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
          <button
            type="button"
            className="btn btn-emerald"
            disabled={busy}
            onClick={() => onExportPng(summary.id)}
          >
            {busy ? "正在导出..." : "保存高清 PNG 长图"}
          </button>
          <button
            type="button"
            className="btn"
            disabled={busy || !summary.has_archive}
            onClick={() => onExportArchive(summary.id)}
          >
            导出脱敏回放包 (.whylag.jsonl.zst)
          </button>
        </div>
      </div>

      {/* Report Header */}
      <section className="card report-header-card">
        <div className="report-title-line">
          <h2 className="report-game-name">{report.game_name}</h2>
          <div className="meta-badges">
            {report.resolution && (
              <span className="pill pill-neutral tabular">
                {report.resolution.width}×{report.resolution.height}
              </span>
            )}
            <span className="pill pill-neutral tabular">
              有效时长 {formatDuration(report.effective_duration_secs)}
            </span>
            <span
              className={`pill ${report.frame_gen_detected ? "pill-warn" : "pill-neutral"}`}
            >
              帧生成：{report.frame_gen_detected ? "已开启" : "未开启"}
            </span>
          </div>
        </div>
        <div className="card-subtitle tabular">{report.hardware_summary}</div>
      </section>

      {/* Severity & Verdict Hero */}
      <section className={`verdict-card verdict-${report.severity}`}>
        <div className="verdict-headline">
          <span className={`dot dot-${report.severity}`} />
          <span>{severityLabel(report.severity)}</span>
          <span style={{ color: "var(--text-muted)" }}>·</span>
          <span>
            主因：{report.primary.label}（
            {confidenceLabel(report.primary.confidence)}）
          </span>
          {report.secondary && (
            <>
              <span style={{ color: "var(--text-muted)" }}>·</span>
              <span>
                次因：{report.secondary.label}（
                {confidenceLabel(report.secondary.confidence)}）
              </span>
            </>
          )}
        </div>
        <p className="verdict-summary">{report.primary.summary}</p>
        {report.secondary && (
          <p
            className="verdict-summary"
            style={{ color: "var(--text-secondary)", fontSize: 13 }}
          >
            次因补充：{report.secondary.summary}
          </p>
        )}
        {report.primary.evidence.length > 0 && (
          <div className="evidence-list">
            {report.primary.evidence.map((ev) => (
              <span key={ev} className="evidence-chip tabular">
                {ev}
              </span>
            ))}
          </div>
        )}
      </section>

      {/* 3-column Fluency KPIs */}
      <section className="kpi-grid">
        <div className="kpi-card">
          <div className="kpi-label">有效平均帧（显示节奏）</div>
          <div className="kpi-value tabular">
            {report.metrics.avg_fps.toFixed(1)}{" "}
            <span style={{ fontSize: 14, color: "var(--text-secondary)" }}>
              FPS
            </span>
          </div>
          <div className="kpi-sub">基于实际屏幕换帧间隔统计</div>
        </div>

        <div className="kpi-card">
          <div className="kpi-label">流畅底线（1% Low）</div>
          <div className="kpi-value tabular">
            {report.metrics.one_percent_low_fps.toFixed(1)}{" "}
            <span style={{ fontSize: 14, color: "var(--text-secondary)" }}>
              FPS
            </span>
          </div>
          <div className="kpi-sub">最差 1% 帧间隔折算帧率</div>
        </div>

        <div className="kpi-card">
          <div className="kpi-label">明显卡顿频率</div>
          <div className="kpi-value tabular">
            {report.metrics.stutters_per_min.toFixed(1)}{" "}
            <span style={{ fontSize: 14, color: "var(--text-secondary)" }}>
              次/分钟
            </span>
          </div>
          <div className="kpi-sub tabular">
            有效段共捕获 {report.metrics.total_stutters} 次明显掉帧卡顿
          </div>
        </div>
      </section>

      {/* Stutter Breakdown */}
      <section className="card">
        <div className="card-title-row">
          <div>
            <h3 className="card-title">卡顿元凶拆解</h3>
            <span className="card-subtitle tabular">
              有效段共 {report.metrics.total_stutters} 次明显卡顿，已自动过滤{" "}
              {report.filtered_dirty_secs.toFixed(1)}s 菜单 / 加载 / 切屏片段
            </span>
          </div>
        </div>

        {report.stutter_breakdown.length === 0 ? (
          <div className="empty-state" style={{ padding: "18px 14px" }}>
            本次有效游玩段未观测到达到阈值的明显瞬时卡顿。
          </div>
        ) : (
          <div className="stutter-list">
            {report.stutter_breakdown.map((item) => {
              const pct =
                totalBreakdown > 0
                  ? Math.round((item.count / totalBreakdown) * 100)
                  : 0;
              return (
                <div key={item.cause} className="stutter-item">
                  <div className="stutter-row-head">
                    <span className="stutter-name">
                      {stutterCauseLabel(item.cause)}
                    </span>
                    <span className="stutter-count tabular">
                      {item.count} 次（{pct}%）
                    </span>
                  </div>
                  <div className="bar-track">
                    <div
                      className="bar-fill"
                      style={{ width: `${Math.max(4, pct)}%` }}
                    />
                  </div>
                  <div className="stutter-detail">{item.detail}</div>
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* Action Checklist */}
      <section className="card">
        <div className="card-title-row">
          <div>
            <h3 className="card-title">行动清单</h3>
            <span className="card-subtitle">
              始终优先免费可调与散热/后台排查，最后再考虑花钱升级
            </span>
          </div>
        </div>

        <div className="action-list">
          {report.actions.map((action, idx) => (
            <div
              key={`${action.badge}-${idx}`}
              className={`action-item ${actionPriorityClass(action.priority)}`}
            >
              <span className="action-index tabular">{idx + 1}</span>
              <div>
                <span className="action-badge">{action.badge}</span>
                <div className="action-detail">{action.detail}</div>
              </div>
            </div>
          ))}
        </div>
      </section>

      {/* Collapsible Pro Metrics */}
      <section className="card">
        <button
          type="button"
          className="pro-toggle"
          onClick={() => setProExpanded((v) => !v)}
        >
          <span>{proExpanded ? "▼ 收起专业数据" : "▶ 展开专业数据"}</span>
          <span className="card-subtitle">
            供进阶玩家与论坛硬件大佬交叉复核（缺失指标诚实标注“未提供”）
          </span>
        </button>

        {proExpanded && (
          <div className="pro-grid">
            <div className="pro-tile">
              <div className="pro-tile-label">GPU Busy 占比（显卡干活比例）</div>
              <div className="pro-tile-val tabular">
                {formatMetricNumber(
                  report.pro_metrics.gpu_bound_ratio_pct,
                  1,
                  "%",
                )}
              </div>
            </div>

            <div className="pro-tile">
              <div className="pro-tile-label">GPU 有效频率</div>
              <div className="pro-tile-val tabular">{gpuFreqDisplay}</div>
            </div>

            <div className="pro-tile">
              <div className="pro-tile-label">GPU 核心温度</div>
              <div className="pro-tile-val tabular">{gpuTempDisplay}</div>
            </div>

            <div className="pro-tile">
              <div className="pro-tile-label">专用显存峰值 / 容量</div>
              <div className="pro-tile-val tabular">{vramDedicatedDisplay}</div>
            </div>

            <div className="pro-tile">
              <div className="pro-tile-label">WDDM 共享显存峰值增量</div>
              <div className="pro-tile-val tabular">
                {formatMetricMiBFromGb(
                  report.pro_metrics.vram_shared_peak_delta_gb,
                )}
              </div>
            </div>

            <div className="pro-tile">
              <div className="pro-tile-label">自动过滤脏片段</div>
              <div className="pro-tile-val tabular">
                {report.filtered_dirty_secs.toFixed(1)} 秒
              </div>
            </div>
          </div>
        )}
      </section>

      <div className="report-footer">
        100% 本地分析 · 零联网上传 · 已通过脱敏校验 · Diagnosed by WhyLag
      </div>
    </>
  );
}
