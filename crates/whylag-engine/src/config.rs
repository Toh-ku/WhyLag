//! Calibratable threshold parameters for `whylag-engine`.
//!
//! Initial values mirror `docs/spec/design_spec.md` and are intentionally grouped here so
//! real-world fixture calibration (`Q04`) can tune thresholds without altering rule logic.

/// Configurable thresholds controlling dirty-segment cleaning and Dimension A/B rules.
#[derive(Debug, Clone, PartialEq)]
pub struct EngineThresholds {
    /// Leading seconds trimmed from recording start (hotkey transition guard).
    pub trim_start_secs: f64,
    /// Trailing seconds trimmed before recording end (hotkey transition guard).
    pub trim_end_secs: f64,
    /// Padding seconds excluded around focus loss, resolution, or present mode transitions.
    pub marker_padding_secs: f64,
    /// Minimum contiguous duration in seconds for a static menu or loading segment to be filtered.
    pub static_menu_min_secs: f64,
    /// Maximum average FPS considered a static/loading menu when paired with low GPU load.
    pub static_menu_max_fps: f64,
    /// Maximum median `msGPUBusy` (ms) considered idle/static menu rendering.
    pub static_menu_max_gpu_busy_ms: f64,
    /// Minimum effective gameplay duration in seconds required to produce a diagnosis report.
    pub min_effective_duration_secs: f64,

    /// Maximum frame-time coefficient of variation (`stddev / mean`) for `D1` FPS-cap detection.
    pub fps_cap_max_cv: f64,
    /// Relative tolerance when matching display refresh rate or common integer FPS caps.
    pub fps_cap_tolerance_ratio: f64,
    /// Minimum FPS offset below refresh rate for `G-Sync` / `FreeSync` + `Reflex` auto-capping.
    pub gsync_reflex_offset_min_fps: f64,
    /// Maximum FPS offset below refresh rate for `G-Sync` / `FreeSync` + `Reflex` auto-capping.
    pub gsync_reflex_offset_max_fps: f64,

    /// Minimum fraction (`0.0..=1.0`) of telemetry samples with `GPUTemperatureLimited` for `D2`.
    pub thermal_limited_min_ratio: f64,
    /// Maximum margin in degrees Celsius below CPU `TJMax` considered thermal throttling (`D2`).
    pub cpu_tjmax_margin_c: f64,

    /// Minimum dedicated `VRAM` utilization ratio (`0.0..=1.0`) required for `D3` `VRAM` spill.
    pub vram_dedicated_ratio_min: f64,
    /// Minimum sustained `WDDM` shared `VRAM` increase above baseline (MiB) for `D3`.
    pub vram_shared_delta_min_mb: f64,

    /// Minimum physical `RAM` utilization ratio (`0.0..=1.0`) required for `D4` `RAM` paging.
    pub ram_used_ratio_min: f64,
    /// Minimum sustained hard page reads per second (`\Memory\Page Reads/sec`) for `D4`.
    pub ram_page_reads_min_per_sec: f64,

    /// `GPU_Bound_Ratio` threshold above which GPU compute pressure is high (`D5`).
    pub gpu_bound_ratio_high: f64,
    /// `GPU_Bound_Ratio` threshold below which the GPU is waiting (`D6` / `D7`).
    pub gpu_bound_ratio_low: f64,
    /// Minimum ratio of `GPUEffectiveFrequency / nominal_frequency` confirming active boost (`D5`).
    pub gpu_freq_nominal_min_ratio: f64,
    /// Minimum ratio of `GPUPower / GPUSustainedPowerLimit` confirming active GPU load (`D5`).
    pub gpu_power_limit_min_ratio: f64,

    /// Minimum median `max_core_utilization_pct` confirming CPU pressure (`D6`).
    pub cpu_max_core_bound_pct: f64,
    /// Minimum median `msCPUBusy / EffectiveFrameInterval` confirming CPU pressure (`D6`).
    pub cpu_busy_ratio_min: f64,

    /// Absolute minimum display interval (ms) to qualify as a noticeable stutter.
    pub stutter_abs_min_ms: f64,
    /// Multiplier over the 1-second rolling median display interval to qualify as a stutter.
    pub stutter_rolling_multiplier: f64,
    /// Rolling window size in seconds for dynamic stutter baseline calculation.
    pub stutter_rolling_window_secs: f64,
    /// Pre-stutter window in milliseconds for kernel `ETW` event alignment (`[T - pre, T + post]`).
    pub stutter_etw_pre_ms: f64,
    /// Post-stutter window in milliseconds for kernel `ETW` event alignment.
    pub stutter_etw_post_ms: f64,
    /// Half-width window in milliseconds for aligning periodic state snapshots around a stutter.
    pub stutter_state_window_ms: f64,
    /// Minimum `WDDM` shared `VRAM` jump (MiB) inside a stutter window to attribute `VramSpill`.
    pub stutter_shared_vram_jump_mb: f64,
    /// Minimum `ETW` `HardFault` count inside a stutter window to attribute `RamPaging`.
    pub stutter_hard_fault_min_count: u32,
    /// Minimum `ETW` `DiskIo` latency (ms) inside a stutter window to attribute `DiskReadLatency`.
    pub stutter_disk_latency_min_ms: f64,
    /// Minimum non-game background CPU percentage to attribute `BackgroundProcess`.
    pub stutter_bg_cpu_min_pct: f64,
    /// Minimum non-game background disk read rate (bytes/s) to attribute `BackgroundProcess`.
    pub stutter_bg_disk_min_bytes_per_sec: u64,
    /// Minimum target CPU core spike percentage for `CpuSpikeOrShaderCompile`.
    pub stutter_cpu_spike_min_pct: f64,
    /// Maximum `msGPUBusy` ratio vs rolling median GPU busy indicating GPU starvation on CPU spike.
    pub stutter_gpu_drop_ratio_max: f64,
}

impl Default for EngineThresholds {
    fn default() -> Self {
        Self {
            trim_start_secs: 2.0,
            trim_end_secs: 1.0,
            marker_padding_secs: 1.0,
            static_menu_min_secs: 3.0,
            static_menu_max_fps: 10.0,
            static_menu_max_gpu_busy_ms: 2.0,
            min_effective_duration_secs: 15.0,

            fps_cap_max_cv: 0.04,
            fps_cap_tolerance_ratio: 0.03,
            gsync_reflex_offset_min_fps: 3.0,
            gsync_reflex_offset_max_fps: 6.0,

            thermal_limited_min_ratio: 0.20,
            cpu_tjmax_margin_c: 5.0,

            vram_dedicated_ratio_min: 0.92,
            vram_shared_delta_min_mb: 512.0,

            ram_used_ratio_min: 0.85,
            ram_page_reads_min_per_sec: 50.0,

            gpu_bound_ratio_high: 0.85,
            gpu_bound_ratio_low: 0.65,
            gpu_freq_nominal_min_ratio: 0.85,
            gpu_power_limit_min_ratio: 0.85,

            cpu_max_core_bound_pct: 85.0,
            cpu_busy_ratio_min: 0.80,

            stutter_abs_min_ms: 33.3,
            stutter_rolling_multiplier: 2.5,
            stutter_rolling_window_secs: 1.0,
            stutter_etw_pre_ms: 150.0,
            stutter_etw_post_ms: 50.0,
            stutter_state_window_ms: 250.0,
            stutter_shared_vram_jump_mb: 128.0,
            stutter_hard_fault_min_count: 16,
            stutter_disk_latency_min_ms: 30.0,
            stutter_bg_cpu_min_pct: 25.0,
            stutter_bg_disk_min_bytes_per_sec: 20_000_000,
            stutter_cpu_spike_min_pct: 95.0,
            stutter_gpu_drop_ratio_max: 0.50,
        }
    }
}
