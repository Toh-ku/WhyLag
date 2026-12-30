import { useState } from "react";
import { ProTimelineChart } from "../components/ProTimelineChart";
import {
  actionPriorityClass,
  confidenceLabel,
  formatDuration,
  formatMetricMiBFromGb,
  formatMetricNumber,
  isEnglish,
  severityLabel,
  stutterCauseLabel,
  type HistoryRecord,
  type ReportLocale,
} from "../types";

interface ReportViewProps {
  locale: ReportLocale;
  record: HistoryRecord;
  busy: boolean;
  onBack: () => void;
  onExportPng: (historyId: string) => void;
  onExportArchive: (historyId: string) => void;
}

export function ReportView({
  locale,
  record,
  busy,
  onBack,
  onExportPng,
  onExportArchive,
}: ReportViewProps) {
  const [proExpanded, setProExpanded] = useState(false);
  const { report, summary } = record;
  const en = isEnglish(locale);
  const na = en ? "N/A" : "未提供";

  const totalBreakdown = report.stutter_breakdown.reduce(
    (acc, item) => acc + item.count,
    0,
  );

  const vramDedicatedDisplay =
    report.pro_metrics.vram_dedicated_gb.status === "available" &&
    report.pro_metrics.vram_total_gb.status === "available"
      ? `${formatMetricMiBFromGb(report.pro_metrics.vram_dedicated_gb, locale)} / ${formatMetricMiBFromGb(report.pro_metrics.vram_total_gb, locale)}`
      : formatMetricMiBFromGb(report.pro_metrics.vram_dedicated_gb, locale);

  const gpuFreqDisplay =
    report.pro_metrics.gpu_effective_freq_mhz.status === "available"
      ? report.pro_metrics.gpu_freq_ratio_to_nominal_pct.status === "available"
        ? `${Math.round(report.pro_metrics.gpu_effective_freq_mhz.value)} MHz (${Math.round(report.pro_metrics.gpu_freq_ratio_to_nominal_pct.value)}%)`
        : `${Math.round(report.pro_metrics.gpu_effective_freq_mhz.value)} MHz`
      : na;

  const gpuTempDisplay =
    report.pro_metrics.gpu_temp_c.status === "available"
      ? report.pro_metrics.gpu_temp_limited_pct.status === "available"
        ? en
          ? `${report.pro_metrics.gpu_temp_c.value.toFixed(0)}°C (${report.pro_metrics.gpu_temp_limited_pct.value.toFixed(0)}% throttled)`
          : `${report.pro_metrics.gpu_temp_c.value.toFixed(0)}°C（温限 ${report.pro_metrics.gpu_temp_limited_pct.value.toFixed(0)}%）`
        : `${report.pro_metrics.gpu_temp_c.value.toFixed(0)}°C`
      : na;

  return (
    <>
      <div className="report-toolbar">
        <button type="button" className="btn" onClick={onBack}>
          {en ? "← Back to Home" : "← 返回首页"}
        </button>
        <div style={{ display: "flex", gap: 10, flexWrap: "wrap" }}>
          <button
            type="button"
            className="btn btn-emerald"
            disabled={busy}
            onClick={() => onExportPng(summary.id)}
          >
            {busy
              ? en
                ? "Exporting..."
                : "正在导出..."
              : en
                ? "Save HiDPI PNG Card"
                : "保存高清 PNG 长图"}
          </button>
          <button
            type="button"
            className="btn"
            disabled={busy || !summary.has_archive}
            onClick={() => onExportArchive(summary.id)}
          >
            {en
              ? "Export Sanitized Archive (.whylag.jsonl.zst)"
              : "导出脱敏回放包 (.whylag.jsonl.zst)"}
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
              {en ? "Effective" : "有效时长"}{" "}
              {formatDuration(report.effective_duration_secs)}
            </span>
            <span
              className={`pill ${report.frame_gen_detected ? "pill-warn" : "pill-neutral"}`}
            >
              {en
                ? `Frame Gen: ${report.frame_gen_detected ? "ON" : "OFF"}`
                : `帧生成：${report.frame_gen_detected ? "已开启" : "未开启"}`}
            </span>
          </div>
        </div>
        <div className="card-subtitle tabular">{report.hardware_summary}</div>
      </section>

      {/* Severity & Verdict Hero */}
      <section className={`verdict-card verdict-${report.severity}`}>
        <div className="verdict-headline">
          <span className={`dot dot-${report.severity}`} />
          <span>{severityLabel(report.severity, locale)}</span>
          <span style={{ color: "var(--text-muted)" }}>·</span>
          <span>
            {en
              ? `Primary: ${report.primary.label} (${confidenceLabel(report.primary.confidence, locale)})`
              : `主因：${report.primary.label}（${confidenceLabel(report.primary.confidence, locale)}）`}
          </span>
          {report.secondary && (
            <>
              <span style={{ color: "var(--text-muted)" }}>·</span>
              <span>
                {en
                  ? `Secondary: ${report.secondary.label} (${confidenceLabel(report.secondary.confidence, locale)})`
                  : `次因：${report.secondary.label}（${confidenceLabel(report.secondary.confidence, locale)}）`}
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
            {en ? "Secondary note: " : "次因补充："}
            {report.secondary.summary}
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
          <div className="kpi-label">
            {en ? "Effective Avg FPS (Display Pacing)" : "有效平均帧（显示节奏）"}
          </div>
          <div className="kpi-value tabular">
            {report.metrics.avg_fps.toFixed(1)}{" "}
            <span style={{ fontSize: 14, color: "var(--text-secondary)" }}>
              FPS
            </span>
          </div>
          <div className="kpi-sub">
            {en
              ? "Based on actual screen display change intervals"
              : "基于实际屏幕换帧间隔统计"}
          </div>
        </div>

        <div className="kpi-card">
          <div className="kpi-label">
            {en ? "1% Low FPS Floor" : "流畅底线（1% Low）"}
          </div>
          <div className="kpi-value tabular">
            {report.metrics.one_percent_low_fps.toFixed(1)}{" "}
            <span style={{ fontSize: 14, color: "var(--text-secondary)" }}>
              FPS
            </span>
          </div>
          <div className="kpi-sub">
            {en
              ? "Slowest 1% display interval equivalent FPS"
              : "最差 1% 帧间隔折算帧率"}
          </div>
        </div>

        <div className="kpi-card">
          <div className="kpi-label">
            {en ? "Noticeable Stutter Rate" : "明显卡顿频率"}
          </div>
          <div className="kpi-value tabular">
            {report.metrics.stutters_per_min.toFixed(1)}{" "}
            <span style={{ fontSize: 14, color: "var(--text-secondary)" }}>
              {en ? "/min" : "次/分钟"}
            </span>
          </div>
          <div className="kpi-sub tabular">
            {en
              ? `${report.metrics.total_stutters} noticeable frame spikes in effective gameplay`
              : `有效段共捕获 ${report.metrics.total_stutters} 次明显掉帧卡顿`}
          </div>
        </div>
      </section>

      {/* Stutter Breakdown */}
      <section className="card">
        <div className="card-title-row">
          <div>
            <h3 className="card-title">
              {en ? "Stutter Breakdown" : "卡顿元凶拆解"}
            </h3>
            <span className="card-subtitle tabular">
              {en
                ? `${report.metrics.total_stutters} noticeable stutters · filtered ${report.filtered_dirty_secs.toFixed(1)}s of menus / loading / Alt-Tab`
                : `有效段共 ${report.metrics.total_stutters} 次明显卡顿，已自动过滤 ${report.filtered_dirty_secs.toFixed(1)}s 菜单 / 加载 / 切屏片段`}
            </span>
          </div>
        </div>

        {report.stutter_breakdown.length === 0 ? (
          <div className="empty-state" style={{ padding: "18px 14px" }}>
            {en
              ? "Smooth effective gameplay — no noticeable transient stutters crossed the spike threshold."
              : "本次有效游玩段未观测到达到阈值的明显瞬时卡顿。"}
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
                      {stutterCauseLabel(item.cause, locale)}
                    </span>
                    <span className="stutter-count tabular">
                      {en ? `${item.count}x (${pct}%)` : `${item.count} 次（${pct}%）`}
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
            <h3 className="card-title">
              {en ? "Recommended Actions" : "行动清单"}
            </h3>
            <span className="card-subtitle">
              {en
                ? "Always prioritizes free tuning and cooling/background checks before paid hardware upgrades"
                : "始终优先免费可调与散热/后台排查，最后再考虑花钱升级"}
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
          <span>
            {proExpanded
              ? en
                ? "▼ Hide Pro Telemetry"
                : "▼ 收起专业数据"
              : en
                ? "▶ Show Pro Telemetry"
                : "▶ 展开专业数据"}
          </span>
          <span className="card-subtitle">
            {en
              ? "For enthusiasts & forum support (unavailable sensors are marked N/A honestly)"
              : "供进阶玩家与论坛硬件大佬交叉复核（缺失指标诚实标注“未提供”）"}
          </span>
        </button>

        {proExpanded && (
          <>
            <div className="pro-grid">
              <div className="pro-tile">
                <div className="pro-tile-label">
                  {en ? "GPU Busy Ratio" : "GPU Busy 占比（显卡干活比例）"}
                </div>
                <div className="pro-tile-val tabular">
                  {formatMetricNumber(
                    report.pro_metrics.gpu_bound_ratio_pct,
                    1,
                    "%",
                    locale,
                  )}
                </div>
              </div>

              <div className="pro-tile">
                <div className="pro-tile-label">
                  {en ? "Effective GPU Clock" : "GPU 有效频率"}
                </div>
                <div className="pro-tile-val tabular">{gpuFreqDisplay}</div>
              </div>

              <div className="pro-tile">
                <div className="pro-tile-label">
                  {en ? "GPU Core Temperature" : "GPU 核心温度"}
                </div>
                <div className="pro-tile-val tabular">{gpuTempDisplay}</div>
              </div>

              <div className="pro-tile">
                <div className="pro-tile-label">
                  {en ? "Peak / Total Dedicated VRAM" : "专用显存峰值 / 容量"}
                </div>
                <div className="pro-tile-val tabular">
                  {vramDedicatedDisplay}
                </div>
              </div>

              <div className="pro-tile">
                <div className="pro-tile-label">
                  {en ? "WDDM Shared VRAM Peak Surge" : "WDDM 共享显存峰值增量"}
                </div>
                <div className="pro-tile-val tabular">
                  {formatMetricMiBFromGb(
                    report.pro_metrics.vram_shared_peak_delta_gb,
                    locale,
                  )}
                </div>
              </div>

              <div className="pro-tile">
                <div className="pro-tile-label">
                  {en ? "Filtered Dirty Segments" : "自动过滤脏片段"}
                </div>
                <div className="pro-tile-val tabular">
                  {report.filtered_dirty_secs.toFixed(1)} {en ? "s" : "秒"}
                </div>
              </div>
            </div>

            {report.timeline && report.timeline.points.length >= 2 && (
              <ProTimelineChart timeline={report.timeline} locale={locale} />
            )}
          </>
        )}
      </section>

      <div className="report-footer">
        {en
          ? "100% Local Analysis · Zero Telemetry · Privacy Sanitized · Diagnosed by WhyLag"
          : "100% 本地分析 · 零联网上传 · 已通过脱敏校验 · Diagnosed by WhyLag"}
      </div>
    </>
  );
}
