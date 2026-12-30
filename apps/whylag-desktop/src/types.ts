export type ReportLocale = "zh-cn" | "en-us";

export type MetricValue<T> =
  | { status: "available"; value: T }
  | { status: "unavailable" };

export type SeverityLight = "green" | "yellow" | "red" | "gray_uncertain";

export type Confidence = "low" | "medium" | "high";

export type BottleneckKind =
  | "igpu_fallback"
  | "frame_rate_capped"
  | "thermal_throttling"
  | "vram_spill"
  | "ram_paging"
  | "gpu_bound"
  | "cpu_or_memory_bound"
  | "underutilized_hardware"
  | "balanced";

export type StutterCause =
  | "vram_spill"
  | "ram_paging"
  | "disk_read_latency"
  | "background_process"
  | "cpu_spike_or_shader_compile"
  | "no_hardware_anomaly";

export type ActionPriority =
  | "free_immediate"
  | "maintenance_or_background"
  | "hardware_upgrade";

export interface Resolution {
  width: number;
  height: number;
}

export interface FluencyMetrics {
  avg_fps: number;
  one_percent_low_fps: number;
  stutters_per_min: number;
  total_stutters: number;
}

export interface BottleneckFinding {
  kind: BottleneckKind;
  confidence: Confidence;
  label: string;
  summary: string;
  evidence: string[];
}

export interface StutterCategorySummary {
  cause: StutterCause;
  count: number;
  detail: string;
}

export interface ActionRecommendation {
  priority: ActionPriority;
  badge: string;
  detail: string;
}

export interface ProMetricsSummary {
  gpu_bound_ratio_pct: MetricValue<number>;
  gpu_effective_freq_mhz: MetricValue<number>;
  gpu_freq_ratio_to_nominal_pct: MetricValue<number>;
  gpu_temp_c: MetricValue<number>;
  gpu_temp_limited_pct: MetricValue<number>;
  vram_dedicated_gb: MetricValue<number>;
  vram_total_gb: MetricValue<number>;
  vram_shared_peak_delta_gb: MetricValue<number>;
}

export interface TimelinePoint {
  t_secs: number;
  display_ms: number;
  gpu_busy_ms?: number | null;
  gpu_freq_mhz?: number | null;
}

export interface TimelineStutterMarker {
  t_secs: number;
  display_ms: number;
  cause: StutterCause;
}

export interface ReportTimeline {
  bucket_secs: number;
  span_secs: number;
  points: TimelinePoint[];
  stutters: TimelineStutterMarker[];
}

export interface DiagnosisReport {
  schema_version: number;
  locale: ReportLocale;
  game_name: string;
  resolution: Resolution | null;
  effective_duration_secs: number;
  filtered_dirty_secs: number;
  frame_gen_detected: boolean;
  hardware_summary: string;
  severity: SeverityLight;
  metrics: FluencyMetrics;
  primary: BottleneckFinding;
  secondary: BottleneckFinding | null;
  stutter_breakdown: StutterCategorySummary[];
  actions: ActionRecommendation[];
  pro_metrics: ProMetricsSummary;
  timeline?: ReportTimeline | null;
}

export interface GpuOverviewItem {
  name: string;
  vram_mb: number;
  is_discrete: boolean;
  is_uma: boolean;
}

export interface PresentMonStatus {
  available: boolean;
  api_version: string | null;
  service_found: boolean;
  detail: string;
}

export interface SystemOverview {
  hardware_summary: string;
  cpu_model: string;
  physical_cores: number;
  logical_cores: number;
  total_ram_mb: number;
  gpus: GpuOverviewItem[];
  display_resolution: string | null;
  display_refresh_hz: number | null;
  disk_type: string;
  presentmon: PresentMonStatus;
  is_elevated: boolean;
  app_version: string;
}

export interface HistorySummary {
  id: string;
  created_at_unix_secs: number;
  game_name: string;
  severity: SeverityLight;
  primary_label: string;
  primary_kind?: BottleneckKind | null;
  primary_confidence: Confidence;
  avg_fps: number;
  one_percent_low_fps: number;
  effective_duration_secs: number;
  has_archive: boolean;
}

export interface HistoryRecord {
  summary: HistorySummary;
  report: DiagnosisReport;
}

export interface DesktopSettings {
  hotkey: string;
  sound_enabled: boolean;
  sound_volume: number;
  notifications_enabled: boolean;
  presentmon_sdk_dir: string | null;
  language: ReportLocale;
}

export interface ExportResult {
  saved: boolean;
  file_name: string | null;
  width: number | null;
  height: number | null;
  size_bytes: number | null;
}

export interface FixtureShortcut {
  label: string;
  path: string;
}

export interface SmokeStatus {
  smoke_test_mode: boolean;
}

export type RecordingPhase = "idle" | "armed" | "recording" | "analyzing";

export interface RecordingStatus {
  phase: RecordingPhase;
  hotkey: string;
  target_process: string | null;
  target_pid: number | null;
  first_frame_captured: boolean;
  capture_guard_alert: boolean;
  kernel_etw_active: boolean;
  status_message: string;
  last_error: string | null;
  completed_history_id: string | null;
  retained_failed_archive: string | null;
}

export function isEnglish(locale: ReportLocale): boolean {
  return locale === "en-us";
}

export function formatDuration(secs: number): string {
  const safe = Math.max(0, Math.round(secs));
  const mins = Math.floor(safe / 60);
  const rem = safe % 60;
  return `${String(mins).padStart(2, "0")}:${String(rem).padStart(2, "0")}`;
}

export function formatUnixTime(
  unixSecs: number,
  locale: ReportLocale = "zh-cn",
): string {
  if (!unixSecs) return isEnglish(locale) ? "Unknown time" : "未知时间";
  const d = new Date(unixSecs * 1000);
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}`;
}

export function formatBytes(bytes: number): string {
  if (bytes >= 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(2)} MiB`;
  }
  return `${(bytes / 1024).toFixed(1)} KiB`;
}

export function severityLabel(
  severity: SeverityLight,
  locale: ReportLocale = "zh-cn",
): string {
  const en = isEnglish(locale);
  switch (severity) {
    case "green":
      return en ? "Smooth" : "运行平稳";
    case "yellow":
      return en ? "Moderate Bottleneck" : "存在可调瓶颈";
    case "red":
      return en ? "Severe Bottleneck / Stutter" : "明显瓶颈 / 卡顿";
    case "gray_uncertain":
      return en ? "Uncertain (Low Evidence)" : "证据不足（谨慎结论）";
  }
}

export function confidenceLabel(
  confidence: Confidence,
  locale: ReportLocale = "zh-cn",
): string {
  const en = isEnglish(locale);
  switch (confidence) {
    case "high":
      return en ? "High Confidence" : "高置信度";
    case "medium":
      return en ? "Medium Confidence" : "中置信度";
    case "low":
      return en ? "Low Confidence" : "低置信度";
  }
}

export function bottleneckKindLabel(
  kind: BottleneckKind,
  locale: ReportLocale = "zh-cn",
): string {
  const en = isEnglish(locale);
  switch (kind) {
    case "igpu_fallback":
      return en ? "Running on Integrated GPU" : "游戏误跑在核显上";
    case "frame_rate_capped":
      return en ? "Frame Rate Capped / VSync" : "已开启锁帧或垂直同步";
    case "thermal_throttling":
      return en ? "Thermal Throttling" : "撞温度墙降频";
    case "vram_spill":
      return en ? "VRAM Exhausted (Spill)" : "爆显存（借用系统内存）";
    case "ram_paging":
      return en ? "System RAM Exhausted" : "系统内存不足（触发虚拟内存换页）";
    case "gpu_bound":
      return en ? "GPU Compute Bottleneck" : "显卡算力瓶颈";
    case "cpu_or_memory_bound":
      return en ? "CPU / Memory Bottleneck" : "CPU / 内存子系统瓶颈";
    case "underutilized_hardware":
      return en ? "Hardware Underutilized" : "硬件均未跑满（疑似非硬件瓶颈）";
    case "balanced":
      return en ? "Balanced Hardware Load" : "硬件负载基本均衡";
  }
}

export function stutterCauseLabel(
  cause: StutterCause,
  locale: ReportLocale = "zh-cn",
): string {
  const en = isEnglish(locale);
  switch (cause) {
    case "vram_spill":
      return en ? "VRAM Spill Paging" : "显存溢出换页";
    case "ram_paging":
      return en ? "System RAM Hard Paging" : "内存不足硬分页";
    case "disk_read_latency":
      return en ? "Disk Read Latency" : "硬盘高延迟读盘";
    case "background_process":
      return en ? "Background Contention" : "后台进程抢占";
    case "cpu_spike_or_shader_compile":
      return en ? "CPU Spike / Shader Compile" : "CPU 尖峰 / 着色器编译";
    case "no_hardware_anomaly":
      return en ? "No Hardware Anomaly" : "未见明显硬件异常";
  }
}

export function actionPriorityClass(priority: ActionPriority): string {
  switch (priority) {
    case "free_immediate":
      return "action-free";
    case "maintenance_or_background":
      return "action-maint";
    case "hardware_upgrade":
      return "action-upgrade";
  }
}

export function formatMetricNumber(
  metric: MetricValue<number>,
  digits: number,
  suffix: string,
  locale: ReportLocale = "zh-cn",
): string {
  if (metric.status === "unavailable") {
    return isEnglish(locale) ? "N/A" : "未提供";
  }
  return `${metric.value.toFixed(digits)}${suffix}`;
}

export function formatMetricMiBFromGb(
  metric: MetricValue<number>,
  locale: ReportLocale = "zh-cn",
): string {
  if (metric.status === "unavailable") {
    return isEnglish(locale) ? "N/A" : "未提供";
  }
  return `${Math.round(metric.value * 1024)} MiB`;
}
