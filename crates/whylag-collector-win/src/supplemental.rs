//! Unified supplemental telemetry collector facade combining `QPC` timestamps,
//! `GlobalMemoryStatusEx`, `PDH` counters, and `NtQuerySystemInformation` process snapshots.

use whylag_schema::{CpuTelemetry, GpuTelemetry, MemoryTelemetry, MetricValue, TelemetrySample};

use crate::error::CollectorError;
use crate::pdh::PdhCollector;
use crate::process::ProcessSnapshotCollector;
use crate::qpc::QpcClock;

/// Unified Windows supplemental collector (Layer 3 in `design_spec.md`).
pub struct SupplementalCollector {
    clock: QpcClock,
    pdh: Option<PdhCollector>,
    processes: ProcessSnapshotCollector,
}

impl SupplementalCollector {
    /// Initializes the supplemental collector using `logical_cores` for CPU normalization.
    ///
    /// If `PDH` initialization fails on a stripped Windows image, `PDH`-backed metrics degrade
    /// gracefully to [`MetricValue::Unavailable`] rather than failing initialization.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError`] if the monotonic [`QpcClock`] cannot be initialized.
    pub fn new(logical_cores: u32) -> Result<Self, CollectorError> {
        let clock = QpcClock::new()?;
        let pdh = PdhCollector::new().ok();
        let processes = ProcessSnapshotCollector::new(logical_cores, clock.frequency_hz().get());
        Ok(Self {
            clock,
            pdh,
            processes,
        })
    }

    /// Returns the monotonic [`QpcClock`] shared by this collector.
    #[must_use]
    pub const fn clock(&self) -> QpcClock {
        self.clock
    }

    /// Returns `true` when `PDH` `\GPU Process Memory(*)` counters are available on this host.
    #[must_use]
    pub fn has_gpu_memory_counters(&self) -> bool {
        self.pdh
            .as_ref()
            .is_some_and(PdhCollector::has_gpu_memory_counters)
    }

    /// Captures one `QPC`-aligned [`TelemetrySample`] for an optional `target_pid`.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError`] if reading the `QPC` timestamp fails.
    pub fn sample(
        &mut self,
        target_pid: Option<u32>,
        top_background: usize,
    ) -> Result<TelemetrySample, CollectorError> {
        let qpc_tick = self.clock.now()?;
        let pdh_sample = self.pdh.as_ref().map(|p| p.sample(target_pid));
        let (ram_used_mb, ram_total_mb) = sample_system_memory();

        let page_reads_per_sec = pdh_sample
            .as_ref()
            .map_or(MetricValue::Unavailable, |s| s.page_reads_per_sec);

        let memory = Some(MemoryTelemetry {
            ram_used_mb,
            ram_total_mb,
            page_reads_per_sec,
        });

        let cpu = pdh_sample.as_ref().map(|s| CpuTelemetry {
            total_utilization_pct: s.cpu_total_util_pct,
            max_core_utilization_pct: s.cpu_max_core_util_pct,
            effective_frequency_mhz: s.cpu_effective_freq_mhz,
            temperature_c: MetricValue::Unavailable,
            tjmax_c: MetricValue::Unavailable,
        });

        let gpu = pdh_sample.as_ref().and_then(|s| {
            if s.gpu_wddm_dedicated_mb.is_available() || s.gpu_wddm_shared_mb.is_available() {
                Some(GpuTelemetry {
                    pci_bus_id: s.gpu_luid.clone(),
                    wddm_dedicated_mb: s.gpu_wddm_dedicated_mb,
                    wddm_shared_mb: s.gpu_wddm_shared_mb,
                    ..GpuTelemetry::default()
                })
            } else {
                None
            }
        });

        let background_spikes = self
            .processes
            .sample(qpc_tick, target_pid, top_background)
            .unwrap_or_default();

        Ok(TelemetrySample {
            qpc_tick,
            gpu,
            cpu,
            memory,
            background_spikes,
            kernel_events: Vec::new(),
        })
    }
}

#[cfg(windows)]
#[allow(unsafe_code, clippy::cast_precision_loss)]
fn sample_system_memory() -> (MetricValue<f64>, MetricValue<f64>) {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    #[allow(clippy::cast_possible_truncation)]
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };

    // SAFETY: `status.dwLength` is initialized to `size_of::<MEMORYSTATUSEX>()`.
    if unsafe { GlobalMemoryStatusEx(&raw mut status) }.is_err() {
        return (MetricValue::Unavailable, MetricValue::Unavailable);
    }

    let total_mb = (status.ullTotalPhys as f64) / (1024.0 * 1024.0);
    let used_bytes = status.ullTotalPhys.saturating_sub(status.ullAvailPhys);
    let used_mb = (used_bytes as f64) / (1024.0 * 1024.0);
    (
        MetricValue::Available(used_mb),
        MetricValue::Available(total_mb),
    )
}

#[cfg(not(windows))]
fn sample_system_memory() -> (MetricValue<f64>, MetricValue<f64>) {
    (MetricValue::Unavailable, MetricValue::Unavailable)
}

#[cfg(all(test, windows))]
mod tests {
    use whylag_schema::validate_telemetry;

    use super::*;
    use crate::hardware::probe_hardware;

    #[test]
    fn supplemental_collector_produces_schema_valid_telemetry_on_live_host() {
        let hw = probe_hardware(None).expect("hardware probe");
        let mut collector =
            SupplementalCollector::new(hw.logical_cores).expect("collector initializes");

        // Prime process delta baseline, then take a real sample.
        let _ = collector
            .sample(Some(std::process::id()), 3)
            .expect("prime");
        std::thread::sleep(std::time::Duration::from_millis(200));
        let sample = collector
            .sample(Some(std::process::id()), 3)
            .expect("second sample");

        assert!(validate_telemetry(&sample).is_ok());
        assert!(
            sample
                .memory
                .as_ref()
                .is_some_and(|m| m.ram_total_mb.is_available())
        );
    }
}
