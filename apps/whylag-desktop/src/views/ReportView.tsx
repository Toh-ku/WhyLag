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
  type StutterCause,
} from "../types";

interface ReportViewProps {
  locale: ReportLocale;
  record: HistoryRecord;
}

function stutterBarColor(cause: StutterCause): string {
  switch (cause) {
    case "vram_spill":
      return "#e11d48";
    case "ram_paging":
      return "#ea580c";
    case "disk_read_latency":
      return "#d97706";
    case "background_process":
      return "#7c3aed";
    case "cpu_spike_or_shader_compile":
      return "#2563eb";
    case "no_hardware_anomaly":
      return "#64748b";
  }
}

export function ReportView({ locale, record }: ReportViewProps) {
  const [proExpanded, setProExpanded] = useState(false);
  const { report } = record;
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

  const avgTone =
    report.metrics.avg_fps >= 60
      ? "kpi-good"
      : report.metrics.avg_fps >= 40
        ? "kpi-warn"
        : "kpi-bad";
  const lowTone =
    report.metrics.one_percent_low_fps >= 50
      ? "kpi-good"
      : report.metrics.one_percent_low_fps >= 30
        ? "kpi-warn"
        : "kpi-bad";
  const stutterTone =
    report.metrics.total_stutters === 0 || report.metrics.stutters_per_min < 2
      ? "kpi-good"
      : report.metrics.stutters_per_min < 6
        ? "kpi-warn"
        : "kpi-bad";

  return (
    <article className="report-canvas">
      {/* De-chromed Report Title */}
      <header className="report-head">
        <div className="report-head-top">
          <h1 className="report-game-name">{report.game_name}</h1>
          <div className="report-meta-inline tabular">
            {report.resolution && (
              <span>
                {report.resolution.width}×{report.resolution.height}
              </span>
            )}
            <span>
              {en ? "Valid" : "有效"}{" "}
              {formatDuration(report.effective_duration_secs)}
            </span>
            {report.frame_gen_detected && (
              <span className="soft-badge soft-badge-indigo">
                {en ? "Frame Gen ON" : "帧生成已开"}
              </span>
            )}
          </div>
        </div>
        <div className="report-hw-line tabular">{report.hardware_summary}</div>
      </header>

      {/* Semantic Tonal Verdict */}
      <section className={`verdict-block verdict-${report.severity}`}>
        <div className="verdict-top">
          <h2 className="verdict-title">{report.primary.label}</h2>
          <div className="verdict-badges">
            <span className="verdict-pill">
              {severityLabel(report.severity, locale)}
            </span>
            <span className="verdict-pill">
              {confidenceLabel(report.primary.confidence, locale)}
            </span>
          </div>
        </div>

        {report.secondary && (
          <div className="verdict-secondary">
            {en
              ? `Secondary: ${report.secondary.label} (${confidenceLabel(report.secondary.confidence, locale)})`
              : `次因：${report.secondary.label}（${confidenceLabel(report.secondary.confidence, locale)}）`}
          </div>
        )}

        <p className="verdict-summary">{report.primary.summary}</p>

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

      {/* 3-Column Fluency KPIs */}
      <section className="kpi-grid">
        <div className="kpi-tile">
          <div className="kpi-label">
            {en ? "Effective Avg FPS" : "有效平均帧"}
          </div>
          <div className={`kpi-value tabular ${avgTone}`}>
            {report.metrics.avg_fps.toFixed(1)}
            <span className="kpi-unit">FPS</span>
          </div>
          <div className="kpi-sub tabular">
            {en
              ? `Filtered ${report.filtered_dirty_secs.toFixed(1)}s menus`
              : `已过滤 ${report.filtered_dirty_secs.toFixed(1)}s 菜单/切屏`}
          </div>
        </div>

        <div className="kpi-tile">
          <div className="kpi-label">
            {en ? "1% Low Floor" : "流畅底线 (1% Low)"}
          </div>
          <div className={`kpi-value tabular ${lowTone}`}>
            {report.metrics.one_percent_low_fps.toFixed(1)}
            <span className="kpi-unit">FPS</span>
          </div>
          <div className="kpi-sub">
            {en ? "Slowest 1% pacing" : "最慢 1% 帧节奏下限"}
          </div>
        </div>

        <div className="kpi-tile">
          <div className="kpi-label">
            {en ? "Noticeable Stutters" : "明显卡顿"}
          </div>
          <div className={`kpi-value tabular ${stutterTone}`}>
            {report.metrics.total_stutters}
            <span className="kpi-unit">{en ? "×" : "次"}</span>
          </div>
          <div className="kpi-sub tabular">
            {report.metrics.stutters_per_min.toFixed(1)}{" "}
            {en ? "/min" : "次/分钟"}
          </div>
        </div>
      </section>

      {/* Stutter Breakdown */}
      <section className="tonal-section">
        <div className="section-head">
          <h3 className="section-title">
            {en ? "Stutter Breakdown" : "卡顿元凶拆解"}
          </h3>
          <span className="section-meta tabular">
            {en
              ? `${report.metrics.total_stutters} spikes`
              : `共 ${report.metrics.total_stutters} 次`}
          </span>
        </div>

        {report.stutter_breakdown.length === 0 ? (
          <div className="section-empty-ok">
            {en
              ? "Smooth effective gameplay — no noticeable stutters observed."
              : "有效游玩段流畅平稳，未观测到明显卡顿。"}
          </div>
        ) : (
          <div className="stutter-list">
            {report.stutter_breakdown.map((item) => {
              const pct =
                totalBreakdown > 0
                  ? Math.round((item.count / totalBreakdown) * 100)
                  : 0;
              const color = stutterBarColor(item.cause);
              return (
                <div key={item.cause} className="stutter-item">
                  <div className="stutter-row-head">
                    <div className="stutter-name-wrap">
                      <span
                        className="stutter-count-pill tabular"
                        style={{ color }}
                      >
                        {item.count}×
                      </span>
                      <span className="stutter-name">
                        {stutterCauseLabel(item.cause, locale)}
                      </span>
                    </div>
                    <span className="stutter-pct tabular">{pct}%</span>
                  </div>
                  <div className="bar-track">
                    <div
                      className="bar-fill"
                      style={{
                        width: `${Math.max(4, pct)}%`,
                        background: color,
                      }}
                    />
                  </div>
                  <div className="stutter-detail">{item.detail}</div>
                </div>
              );
            })}
          </div>
        )}
      </section>

      {/* Recommended Actions */}
      <section className="tonal-section">
        <div className="section-head">
          <h3 className="section-title">
            {en ? "Recommended Actions" : "优先行动清单"}
          </h3>
          <span className="section-meta">
            {en ? "Free tuning first" : "先免费调优，最后考虑升级"}
          </span>
        </div>

        <div className="action-list">
          {report.actions.map((action, idx) => (
            <div
              key={`${action.badge}-${idx}`}
              className={`action-row ${actionPriorityClass(action.priority)}`}
            >
              <span className="action-num tabular">{idx + 1}</span>
              <div className="action-content">
                <span className="action-badge">{action.badge}</span>
                <div className="action-detail">{action.detail}</div>
              </div>
            </div>
          ))}
        </div>
      </section>

      {/* Progressive Disclosure: Pro Telemetry & Timeline */}
      <section className="tonal-section">
        <button
          type="button"
          className="pro-toggle"
          aria-expanded={proExpanded}
          onClick={() => setProExpanded((v) => !v)}
        >
          <span className="pro-toggle-label">
            <svg
              className={`pro-chevron ${proExpanded ? "is-open" : ""}`}
              width="14"
              height="14"
              viewBox="0 0 24 24"
              fill="none"
            >
              <path
                d="M9 6l6 6-6 6"
                stroke="currentColor"
                strokeWidth="2.2"
                strokeLinecap="round"
                strokeLinejoin="round"
              />
            </svg>
            {en ? "Pro Telemetry & Timeline" : "专业硬件数据与时间轴"}
          </span>
          <span className="section-meta">
            {proExpanded
              ? en
                ? "Hide"
                : "收起"
              : en
                ? "Expand"
                : "展开"}
          </span>
        </button>

        {proExpanded && (
          <div className="pro-body">
            <div className="pro-grid">
              <div className="pro-tile">
                <div className="pro-tile-label">
                  {en ? "GPU Busy Ratio" : "GPU Busy 占比"}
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
                  {en ? "GPU Temperature" : "GPU 核心温度"}
                </div>
                <div className="pro-tile-val tabular">{gpuTempDisplay}</div>
              </div>

              <div className="pro-tile">
                <div className="pro-tile-label">
                  {en ? "Dedicated VRAM" : "专用显存峰值 / 总量"}
                </div>
                <div className="pro-tile-val tabular">
                  {vramDedicatedDisplay}
                </div>
              </div>

              <div className="pro-tile">
                <div className="pro-tile-label">
                  {en ? "Shared VRAM Surge" : "共享显存跃升 (WDDM)"}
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
                  {en ? "Filtered Segments" : "过滤脏片段"}
                </div>
                <div className="pro-tile-val tabular">
                  {report.filtered_dirty_secs.toFixed(1)} {en ? "s" : "秒"}
                </div>
              </div>
            </div>

            {report.timeline && report.timeline.points.length >= 2 && (
              <ProTimelineChart timeline={report.timeline} locale={locale} />
            )}
          </div>
        )}
      </section>

      <footer className="report-footer">
        {en
          ? "100% Local & Offline · Privacy Sanitized · Diagnosed by WhyLag"
          : "100% 本地离线分析 · 已脱敏处理 · Diagnosed by WhyLag"}
      </footer>
    </article>
  );
}
