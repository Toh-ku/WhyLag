import { useMemo, useState } from "react";
import {
  formatDuration,
  isEnglish,
  stutterCauseLabel,
  type ReportLocale,
  type ReportTimeline,
  type StutterCause,
  type TimelinePoint,
  type TimelineStutterMarker,
} from "../types";

interface ProTimelineChartProps {
  timeline: ReportTimeline;
  locale: ReportLocale;
}

const CHART_W = 860;
const PAD_L = 50;
const PAD_R = 16;
const PAD_T = 14;
const PAD_B = 26;
const PLOT_W = CHART_W - PAD_L - PAD_R;

const TOP_H = 182;
const TOP_PLOT_H = TOP_H - PAD_T - PAD_B;

const BOT_H = 124;
const BOT_PLOT_H = BOT_H - PAD_T - PAD_B;

function stutterColor(cause: StutterCause): string {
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

function niceAxisMax(rawMax: number, floor: number): number {
  const safe = Math.max(rawMax, floor);
  if (safe <= 20) return Math.ceil(safe / 5) * 5;
  if (safe <= 60) return Math.ceil(safe / 10) * 10;
  if (safe <= 150) return Math.ceil(safe / 20) * 20;
  return Math.ceil(safe / 50) * 50;
}

function buildPolyline(coords: Array<[number, number]>): string {
  return coords.map(([x, y]) => `${x.toFixed(1)},${y.toFixed(1)}`).join(" ");
}

function buildAreaPath(
  coords: Array<[number, number]>,
  baselineY: number,
): string {
  if (coords.length < 2) return "";
  const first = coords[0];
  const last = coords[coords.length - 1];
  const line = coords
    .map(
      ([x, y], idx) =>
        `${idx === 0 ? "M" : "L"}${x.toFixed(1)},${y.toFixed(1)}`,
    )
    .join(" ");
  return `${line} L${last[0].toFixed(1)},${baselineY.toFixed(1)} L${first[0].toFixed(1)},${baselineY.toFixed(1)} Z`;
}

export function ProTimelineChart({ timeline, locale }: ProTimelineChartProps) {
  const en = isEnglish(locale);
  const [hoverIdx, setHoverIdx] = useState<number | null>(null);

  const computed = useMemo(() => {
    const pts = timeline.points;
    const span = Math.max(
      timeline.span_secs,
      pts.length > 0 ? pts[pts.length - 1].t_secs : 1,
      1,
    );

    const sortedDisp = [...pts]
      .map((p) => p.display_ms)
      .sort((a, b) => a - b);
    const p95Disp =
      sortedDisp[
        Math.min(sortedDisp.length - 1, Math.floor(sortedDisp.length * 0.95))
      ] ?? 33.3;
    const maxGpuBusy = pts.reduce(
      (acc, p) =>
        p.gpu_busy_ms != null && p.gpu_busy_ms > acc ? p.gpu_busy_ms : acc,
      0,
    );
    const frameMaxMs = niceAxisMax(
      Math.max(p95Disp * 1.35, maxGpuBusy * 1.2),
      20,
    );

    const xOf = (t: number) =>
      PAD_L + (Math.min(Math.max(t, 0), span) / span) * PLOT_W;
    const yFrameOf = (ms: number) =>
      PAD_T +
      TOP_PLOT_H -
      (Math.min(Math.max(ms, 0), frameMaxMs) / frameMaxMs) * TOP_PLOT_H;

    const dispCoords: Array<[number, number]> = pts.map((p) => [
      xOf(p.t_secs),
      yFrameOf(p.display_ms),
    ]);
    const gpuBusyCoords: Array<[number, number]> = pts
      .filter((p) => p.gpu_busy_ms != null)
      .map((p) => [xOf(p.t_secs), yFrameOf(p.gpu_busy_ms!)]);

    const freqPoints = pts.filter((p) => p.gpu_freq_mhz != null);
    let freqMin = 0;
    let freqMax = 0;
    let freqCoords: Array<[number, number]> = [];
    if (freqPoints.length >= 2) {
      const rawMin = Math.min(...freqPoints.map((p) => p.gpu_freq_mhz!));
      const rawMax = Math.max(...freqPoints.map((p) => p.gpu_freq_mhz!));
      const pad = Math.max(150, (rawMax - rawMin) * 0.18);
      freqMin = Math.max(0, Math.floor((rawMin - pad) / 100) * 100);
      freqMax = Math.ceil((rawMax + pad) / 100) * 100;
      const denom = Math.max(freqMax - freqMin, 100);
      freqCoords = freqPoints.map((p) => [
        xOf(p.t_secs),
        PAD_T +
          BOT_PLOT_H -
          ((p.gpu_freq_mhz! - freqMin) / denom) * BOT_PLOT_H,
      ]);
    }

    const tickCount = 5;
    const xTicks = Array.from({ length: tickCount }, (_, i) => {
      const t = (span * i) / (tickCount - 1);
      return { t, x: xOf(t), label: formatDuration(t) };
    });

    return {
      span,
      frameMaxMs,
      xOf,
      yFrameOf,
      dispCoords,
      gpuBusyCoords,
      freqPoints,
      freqMin,
      freqMax,
      freqCoords,
      xTicks,
    };
  }, [timeline]);

  if (timeline.points.length < 2) {
    return null;
  }

  const activePoint: TimelinePoint | null =
    hoverIdx != null ? (timeline.points[hoverIdx] ?? null) : null;

  const nearbyStutters: TimelineStutterMarker[] = activePoint
    ? timeline.stutters.filter(
        (s) =>
          Math.abs(s.t_secs - activePoint.t_secs) <=
          Math.max(timeline.bucket_secs * 0.75, 0.75),
      )
    : [];

  const handleMouseMove = (e: React.MouseEvent<SVGSVGElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    if (rect.width <= 0) return;
    const svgX = ((e.clientX - rect.left) / rect.width) * CHART_W;
    const ratio = Math.min(Math.max((svgX - PAD_L) / PLOT_W, 0), 1);
    const targetT = ratio * computed.span;

    let bestIdx = 0;
    let bestDist = Infinity;
    for (let i = 0; i < timeline.points.length; i++) {
      const dist = Math.abs(timeline.points[i].t_secs - targetT);
      if (dist < bestDist) {
        bestDist = dist;
        bestIdx = i;
      }
    }
    setHoverIdx(bestIdx);
  };

  const activeX = activePoint ? computed.xOf(activePoint.t_secs) : null;
  const frameYLabels = [
    computed.frameMaxMs,
    Math.round(computed.frameMaxMs / 2),
    0,
  ];

  return (
    <div className="timeline-box">
      <div className="timeline-header">
        <div className="timeline-title">
          {en ? "Timeline" : "时序曲线"}
          <span className="timeline-bucket tabular">
            {timeline.bucket_secs.toFixed(0)}s
          </span>
        </div>
        <div className="timeline-legend">
          <span className="legend-item">
            <span className="legend-swatch" style={{ background: "#2563eb" }} />
            Frametime
          </span>
          <span className="legend-item">
            <span className="legend-swatch" style={{ background: "#059669" }} />
            GPU Busy
          </span>
          {computed.freqCoords.length >= 2 && (
            <span className="legend-item">
              <span
                className="legend-swatch"
                style={{ background: "#d97706" }}
              />
              {en ? "GPU Clock" : "GPU 频率"}
            </span>
          )}
          {timeline.stutters.length > 0 && (
            <span className="legend-item">
              <span className="legend-dot" style={{ background: "#e11d48" }} />
              {en
                ? `Spikes (${timeline.stutters.length})`
                : `卡顿 (${timeline.stutters.length})`}
            </span>
          )}
        </div>
      </div>

      {/* Hover readout bar */}
      <div className="timeline-readout tabular">
        {activePoint ? (
          <>
            <span>
              <strong>{formatDuration(activePoint.t_secs)}</strong>
            </span>
            <span>
              Frametime{" "}
              <strong style={{ color: "#2563eb" }}>
                {activePoint.display_ms.toFixed(1)} ms
              </strong>{" "}
              ({(1000 / Math.max(activePoint.display_ms, 0.1)).toFixed(0)} FPS)
            </span>
            <span>
              GPU Busy{" "}
              <strong style={{ color: "#059669" }}>
                {activePoint.gpu_busy_ms != null
                  ? `${activePoint.gpu_busy_ms.toFixed(1)} ms`
                  : en
                    ? "N/A"
                    : "未提供"}
              </strong>
            </span>
            {activePoint.gpu_freq_mhz != null && (
              <span>
                {en ? "Clock" : "频率"}{" "}
                <strong style={{ color: "#d97706" }}>
                  {Math.round(activePoint.gpu_freq_mhz)} MHz
                </strong>
              </span>
            )}
            {nearbyStutters.length > 0 && (
              <span style={{ color: "#be123c" }}>
                {Math.max(...nearbyStutters.map((s) => s.display_ms)).toFixed(
                  0,
                )}{" "}
                ms · {stutterCauseLabel(nearbyStutters[0].cause, locale)}
              </span>
            )}
          </>
        ) : (
          <span className="timeline-hint">
            {en
              ? "Hover to inspect per-second Frametime, GPU Busy, clock, and stutters."
              : "悬停曲线可逐秒查看 Frametime、GPU Busy、频率与卡顿打点。"}
          </span>
        )}
      </div>

      {/* Top Track: Frametime & GPU Busy + Stutter markers */}
      <div className="timeline-track">
        <div className="timeline-track-label">
          {en ? "Frametime vs GPU Busy (ms)" : "Frametime vs GPU Busy (ms)"}
        </div>
        <svg
          className="timeline-svg"
          viewBox={`0 0 ${CHART_W} ${TOP_H}`}
          onMouseMove={handleMouseMove}
          onMouseLeave={() => setHoverIdx(null)}
          role="img"
          aria-label={
            en
              ? "Frametime and GPU Busy timeline chart"
              : "帧时间与 GPU Busy 时间轴图"
          }
        >
          {frameYLabels.map((val) => {
            const y = computed.yFrameOf(val);
            return (
              <g key={val}>
                <line
                  x1={PAD_L}
                  y1={y}
                  x2={CHART_W - PAD_R}
                  y2={y}
                  stroke="#e5e7eb"
                  strokeDasharray={val === 0 ? undefined : "3 4"}
                />
                <text
                  x={PAD_L - 8}
                  y={y + 4}
                  textAnchor="end"
                  fill="#9ca3af"
                  fontSize="10.5"
                >
                  {val}ms
                </text>
              </g>
            );
          })}

          {computed.frameMaxMs > 18 && (
            <line
              x1={PAD_L}
              y1={computed.yFrameOf(16.67)}
              x2={CHART_W - PAD_R}
              y2={computed.yFrameOf(16.67)}
              stroke="#d1d5db"
              strokeDasharray="2 4"
            />
          )}

          {computed.gpuBusyCoords.length >= 2 && (
            <>
              <path
                d={buildAreaPath(computed.gpuBusyCoords, PAD_T + TOP_PLOT_H)}
                fill="rgba(5, 150, 105, 0.1)"
              />
              <polyline
                fill="none"
                stroke="#059669"
                strokeWidth="1.8"
                strokeLinejoin="round"
                points={buildPolyline(computed.gpuBusyCoords)}
              />
            </>
          )}

          <polyline
            fill="none"
            stroke="#2563eb"
            strokeWidth="2"
            strokeLinejoin="round"
            points={buildPolyline(computed.dispCoords)}
          />

          {timeline.stutters.map((st, idx) => {
            const x = computed.xOf(st.t_secs);
            const clampedY = computed.yFrameOf(st.display_ms);
            const color = stutterColor(st.cause);
            return (
              <g key={`${st.t_secs}-${idx}`}>
                <line
                  x1={x}
                  y1={clampedY}
                  x2={x}
                  y2={PAD_T + TOP_PLOT_H}
                  stroke={color}
                  strokeOpacity="0.28"
                  strokeWidth="1.2"
                />
                <circle
                  cx={x}
                  cy={clampedY}
                  r="3.2"
                  fill={color}
                  stroke="#ffffff"
                  strokeWidth="1.2"
                />
              </g>
            );
          })}

          {activeX != null && activePoint && (
            <g>
              <line
                x1={activeX}
                y1={PAD_T}
                x2={activeX}
                y2={PAD_T + TOP_PLOT_H}
                stroke="#9ca3af"
                strokeDasharray="3 3"
              />
              <circle
                cx={activeX}
                cy={computed.yFrameOf(activePoint.display_ms)}
                r="4"
                fill="#2563eb"
                stroke="#ffffff"
                strokeWidth="1.6"
              />
              {activePoint.gpu_busy_ms != null && (
                <circle
                  cx={activeX}
                  cy={computed.yFrameOf(activePoint.gpu_busy_ms)}
                  r="3.5"
                  fill="#059669"
                  stroke="#ffffff"
                  strokeWidth="1.6"
                />
              )}
            </g>
          )}

          {computed.xTicks.map((tk) => (
            <text
              key={tk.t}
              x={tk.x}
              y={TOP_H - 6}
              textAnchor="middle"
              fill="#9ca3af"
              fontSize="10.5"
            >
              {tk.label}
            </text>
          ))}
        </svg>
      </div>

      {/* Bottom Track: GPU Effective Frequency */}
      {computed.freqCoords.length >= 2 ? (
        <div className="timeline-track">
          <div className="timeline-track-label">
            {en ? "Effective GPU Clock (MHz)" : "GPU 有效频率 (MHz)"}
          </div>
          <svg
            className="timeline-svg"
            viewBox={`0 0 ${CHART_W} ${BOT_H}`}
            onMouseMove={handleMouseMove}
            onMouseLeave={() => setHoverIdx(null)}
            role="img"
            aria-label={
              en ? "Effective GPU clock timeline" : "显卡有效频率时间轴图"
            }
          >
            {[
              computed.freqMax,
              Math.round((computed.freqMax + computed.freqMin) / 2),
              computed.freqMin,
            ].map((val, idx) => {
              const denom = Math.max(computed.freqMax - computed.freqMin, 100);
              const y =
                PAD_T +
                BOT_PLOT_H -
                ((val - computed.freqMin) / denom) * BOT_PLOT_H;
              return (
                <g key={`${val}-${idx}`}>
                  <line
                    x1={PAD_L}
                    y1={y}
                    x2={CHART_W - PAD_R}
                    y2={y}
                    stroke="#e5e7eb"
                    strokeDasharray={idx === 2 ? undefined : "3 4"}
                  />
                  <text
                    x={PAD_L - 8}
                    y={y + 4}
                    textAnchor="end"
                    fill="#9ca3af"
                    fontSize="10.5"
                  >
                    {val}
                  </text>
                </g>
              );
            })}

            <path
              d={buildAreaPath(computed.freqCoords, PAD_T + BOT_PLOT_H)}
              fill="rgba(217, 119, 6, 0.09)"
            />
            <polyline
              fill="none"
              stroke="#d97706"
              strokeWidth="1.9"
              strokeLinejoin="round"
              points={buildPolyline(computed.freqCoords)}
            />

            {activeX != null && activePoint?.gpu_freq_mhz != null && (
              <g>
                <line
                  x1={activeX}
                  y1={PAD_T}
                  x2={activeX}
                  y2={PAD_T + BOT_PLOT_H}
                  stroke="#9ca3af"
                  strokeDasharray="3 3"
                />
                <circle
                  cx={activeX}
                  cy={
                    PAD_T +
                    BOT_PLOT_H -
                    ((activePoint.gpu_freq_mhz - computed.freqMin) /
                      Math.max(computed.freqMax - computed.freqMin, 100)) *
                      BOT_PLOT_H
                  }
                  r="4"
                  fill="#d97706"
                  stroke="#ffffff"
                  strokeWidth="1.6"
                />
              </g>
            )}

            {computed.xTicks.map((tk) => (
              <text
                key={tk.t}
                x={tk.x}
                y={BOT_H - 6}
                textAnchor="middle"
                fill="#9ca3af"
                fontSize="10.5"
              >
                {tk.label}
              </text>
            ))}
          </svg>
        </div>
      ) : (
        <div className="timeline-empty-note">
          {en
            ? "GPU clock telemetry unavailable in this capture."
            : "本次录制未提供 GPU 频率时序数据。"}
        </div>
      )}
    </div>
  );
}
