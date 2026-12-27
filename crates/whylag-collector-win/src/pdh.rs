//! RAII `PDH` collector for `CPU` effective frequency, per-core peak utilization,
//! hard page reads/sec, and cross-process `WDDM` dedicated/shared `VRAM` usage.
//!
//! Uses `PdhAddEnglishCounterW` so counter queries remain locale-independent across
//! non-English Windows installations. Individual counter failures degrade gracefully
//! to [`MetricValue::Unavailable`] without interrupting collection.

use whylag_schema::MetricValue;

#[cfg(not(windows))]
use crate::error::CollectorError;

/// Snapshot returned by a single [`PdhCollector::sample`] tick.
#[derive(Debug, Clone, Default)]
pub struct PdhSample {
    /// Total `CPU` utilization percentage (`0.0..=100.0`).
    pub cpu_total_util_pct: MetricValue<f64>,
    /// Highest single logical core utilization percentage (`0.0..=100.0`).
    pub cpu_max_core_util_pct: MetricValue<f64>,
    /// Effective `CPU` frequency in MHz (`Processor Frequency * % Processor Performance / 100`).
    pub cpu_effective_freq_mhz: MetricValue<f64>,
    /// System hard page reads per second (`\Memory\Page Reads/sec`).
    pub page_reads_per_sec: MetricValue<f64>,
    /// Target process `WDDM` dedicated `VRAM` usage in MiB.
    pub gpu_wddm_dedicated_mb: MetricValue<f64>,
    /// Target process `WDDM` shared `VRAM` usage in MiB.
    pub gpu_wddm_shared_mb: MetricValue<f64>,
    /// Dominant adapter `LUID` observed for the target process in `PDH` GPU memory counters.
    pub gpu_luid: Option<String>,
}

/// Computes effective `CPU` frequency in MHz from base frequency and `% Processor Performance`.
#[must_use]
pub fn effective_cpu_freq_mhz(base_freq_mhz: f64, perf_pct: f64) -> Option<f64> {
    if !base_freq_mhz.is_finite() || !perf_pct.is_finite() || base_freq_mhz <= 0.0 || perf_pct < 0.0
    {
        return None;
    }
    Some(base_freq_mhz * (perf_pct / 100.0))
}

/// Parses a `PDH` `\GPU Process Memory(*)` instance string into `(pid, normalized_luid)`.
///
/// Typical Windows instance format: `pid_4242_luid_0x00000000_0x00012345_phys_0`.
#[must_use]
pub fn parse_gpu_process_instance(instance: &str) -> Option<(u32, String)> {
    let rest = instance.strip_prefix("pid_")?;
    let (pid_str, after_pid) = rest.split_once("_luid_")?;
    let pid: u32 = pid_str.parse().ok()?;

    let mut parts = after_pid.split('_');
    let high_raw = parts.next()?;
    let low_raw = parts.next()?;
    let high = u32::from_str_radix(
        high_raw
            .strip_prefix("0x")
            .or_else(|| high_raw.strip_prefix("0X"))?,
        16,
    )
    .ok()?;
    let low = u32::from_str_radix(
        low_raw
            .strip_prefix("0x")
            .or_else(|| low_raw.strip_prefix("0X"))?,
        16,
    )
    .ok()?;

    Some((pid, format!("luid:0x{high:08X}_0x{low:08X}")))
}

#[cfg(windows)]
mod win_impl {
    use windows::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE, PDH_HCOUNTER,
        PDH_HQUERY, PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData,
        PdhGetFormattedCounterArrayW, PdhGetFormattedCounterValue, PdhOpenQueryW,
    };
    use windows::core::{PCWSTR, w};

    use super::{PdhSample, effective_cpu_freq_mhz, parse_gpu_process_instance};
    use crate::error::CollectorError;
    use whylag_schema::MetricValue;

    const PDH_MORE_DATA: u32 = 0x8000_07D2;

    #[allow(unsafe_code)]
    struct PdhQueryHandle(PDH_HQUERY);

    #[allow(unsafe_code)]
    impl Drop for PdhQueryHandle {
        fn drop(&mut self) {
            if !self.0.is_invalid() {
                // SAFETY: `self.0` is uniquely owned and closed exactly once on drop.
                let _ = unsafe { PdhCloseQuery(self.0) };
            }
        }
    }

    /// RAII Windows `PDH` collector with graceful per-counter degradation.
    pub struct PdhCollector {
        query: PdhQueryHandle,
        cpu_base_freq: Option<PDH_HCOUNTER>,
        cpu_perf_pct: Option<PDH_HCOUNTER>,
        cpu_total_util: Option<PDH_HCOUNTER>,
        cpu_per_core_util: Option<PDH_HCOUNTER>,
        page_reads_per_sec: Option<PDH_HCOUNTER>,
        gpu_dedicated: Option<PDH_HCOUNTER>,
        gpu_shared: Option<PDH_HCOUNTER>,
    }

    impl PdhCollector {
        /// Opens a `PDH` query, registers all supported English counters, and primes rate counters.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::Pdh`] only if opening the root `PDH` query itself fails.
        /// Individual missing counters degrade gracefully to `Unavailable`.
        #[allow(unsafe_code)]
        pub fn new() -> Result<Self, CollectorError> {
            let mut query = PDH_HQUERY::default();
            // SAFETY: `query` is a valid aligned out-pointer; `PCWSTR::null()` selects live system.
            let status = unsafe { PdhOpenQueryW(PCWSTR::null(), 0, &raw mut query) };
            if status != 0 {
                return Err(CollectorError::Pdh {
                    api: "PdhOpenQueryW",
                    status,
                });
            }
            let handle = PdhQueryHandle(query);

            let cpu_base_freq = add_counter(
                handle.0,
                w!(r"\Processor Information(_Total)\Processor Frequency"),
            );
            let cpu_perf_pct = add_counter(
                handle.0,
                w!(r"\Processor Information(_Total)\% Processor Performance"),
            );
            let cpu_total_util = add_counter(
                handle.0,
                w!(r"\Processor Information(_Total)\% Processor Utility"),
            );
            let cpu_per_core_util = add_counter(
                handle.0,
                w!(r"\Processor Information(*, *)\% Processor Utility"),
            );
            let page_reads_per_sec = add_counter(handle.0, w!(r"\Memory\Page Reads/sec"));
            let gpu_dedicated =
                add_counter(handle.0, w!(r"\GPU Process Memory(*)\Dedicated Usage"));
            let gpu_shared = add_counter(handle.0, w!(r"\GPU Process Memory(*)\Shared Usage"));

            // Prime rate counters so the next sample can yield cooked deltas.
            // SAFETY: `handle.0` is a valid open PDH query handle.
            let _ = unsafe { PdhCollectQueryData(handle.0) };

            Ok(Self {
                query: handle,
                cpu_base_freq,
                cpu_perf_pct,
                cpu_total_util,
                cpu_per_core_util,
                page_reads_per_sec,
                gpu_dedicated,
                gpu_shared,
            })
        }

        /// Returns `true` when both `PDH` `\GPU Process Memory(*)` counters registered cleanly.
        #[must_use]
        pub const fn has_gpu_memory_counters(&self) -> bool {
            self.gpu_dedicated.is_some() && self.gpu_shared.is_some()
        }

        /// Collects one `PDH` sample, optionally filtering `WDDM` `VRAM` counters to `target_pid`.
        #[allow(unsafe_code)]
        pub fn sample(&self, target_pid: Option<u32>) -> PdhSample {
            // SAFETY: `self.query.0` is a valid open PDH query handle.
            let status = unsafe { PdhCollectQueryData(self.query.0) };
            if status != 0 {
                return PdhSample::default();
            }

            let base_freq = self.cpu_base_freq.and_then(read_scalar_f64);
            let perf_pct = self.cpu_perf_pct.and_then(read_scalar_f64);
            let cpu_effective_freq_mhz = match (base_freq, perf_pct) {
                (Some(b), Some(p)) => MetricValue::from_option(effective_cpu_freq_mhz(b, p)),
                _ => MetricValue::Unavailable,
            };

            let cpu_total_util_pct = MetricValue::from_option(
                self.cpu_total_util
                    .and_then(read_scalar_f64)
                    .map(|v| v.clamp(0.0, 100.0)),
            );

            let cpu_max_core_util_pct =
                MetricValue::from_option(self.cpu_per_core_util.and_then(read_max_core_util_pct));

            let page_reads_per_sec = MetricValue::from_option(
                self.page_reads_per_sec
                    .and_then(read_scalar_f64)
                    .filter(|v| v.is_finite() && *v >= 0.0),
            );

            let (gpu_wddm_dedicated_mb, gpu_wddm_shared_mb, gpu_luid) =
                if let Some(pid) = target_pid {
                    let (ded, ded_luid) = self
                        .gpu_dedicated
                        .and_then(|c| read_gpu_mem_mb_for_pid(c, pid))
                        .map_or((MetricValue::Unavailable, None), |(mb, luid)| {
                            (MetricValue::Available(mb), luid)
                        });
                    let (shared, shared_luid) = self
                        .gpu_shared
                        .and_then(|c| read_gpu_mem_mb_for_pid(c, pid))
                        .map_or((MetricValue::Unavailable, None), |(mb, luid)| {
                            (MetricValue::Available(mb), luid)
                        });
                    (ded, shared, ded_luid.or(shared_luid))
                } else {
                    (MetricValue::Unavailable, MetricValue::Unavailable, None)
                };

            PdhSample {
                cpu_total_util_pct,
                cpu_max_core_util_pct,
                cpu_effective_freq_mhz,
                page_reads_per_sec,
                gpu_wddm_dedicated_mb,
                gpu_wddm_shared_mb,
                gpu_luid,
            }
        }
    }

    #[allow(unsafe_code)]
    fn add_counter(query: PDH_HQUERY, path: PCWSTR) -> Option<PDH_HCOUNTER> {
        let mut counter = PDH_HCOUNTER::default();
        // SAFETY: `query` is open, `path` is a valid static null-terminated UTF-16 counter path,
        // and `counter` is a valid mutable out-pointer.
        let status = unsafe { PdhAddEnglishCounterW(query, path, 0, &raw mut counter) };
        if status == 0 { Some(counter) } else { None }
    }

    #[allow(unsafe_code)]
    fn read_scalar_f64(counter: PDH_HCOUNTER) -> Option<f64> {
        let mut value = PDH_FMT_COUNTERVALUE::default();
        // SAFETY: `counter` belongs to the open query and `value` is a valid out-pointer.
        let status =
            unsafe { PdhGetFormattedCounterValue(counter, PDH_FMT_DOUBLE, None, &raw mut value) };
        if status != 0 {
            return None;
        }
        // SAFETY: Requested `PDH_FMT_DOUBLE`, so `doubleValue` is the active union member.
        let v = unsafe { value.Anonymous.doubleValue };
        v.is_finite().then_some(v)
    }

    #[allow(unsafe_code)]
    fn read_counter_array(counter: PDH_HCOUNTER) -> Option<Vec<(String, f64)>> {
        let mut buf_size = 0u32;
        let mut item_count = 0u32;

        // SAFETY: Sizing call with `None` buffer populates `buf_size` and `item_count`.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &raw mut buf_size,
                &raw mut item_count,
                None,
            )
        };
        if status != PDH_MORE_DATA || buf_size == 0 || item_count == 0 {
            return None;
        }

        let word_count = (buf_size as usize).div_ceil(std::mem::size_of::<u64>());
        let mut aligned_buf = vec![0u64; word_count];
        let buf_bytes_len = aligned_buf.len() * std::mem::size_of::<u64>();
        // SAFETY: `aligned_buf` is 8-byte aligned and holds at least `buf_size` bytes for the
        // array plus trailing UTF-16 instance names.
        let status = unsafe {
            PdhGetFormattedCounterArrayW(
                counter,
                PDH_FMT_DOUBLE,
                &raw mut buf_size,
                &raw mut item_count,
                Some(
                    aligned_buf
                        .as_mut_ptr()
                        .cast::<PDH_FMT_COUNTERVALUE_ITEM_W>(),
                ),
            )
        };
        if status != 0 {
            return None;
        }

        let count = item_count as usize;
        let mut out = Vec::with_capacity(count);
        let item_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
        if count.saturating_mul(item_size) > buf_bytes_len {
            return None;
        }

        let base_ptr = aligned_buf.as_ptr().cast::<u8>();
        for i in 0..count {
            // SAFETY: Bounds checked against `buf_bytes_len`; read via `read_unaligned`.
            let item = unsafe {
                base_ptr
                    .add(i * item_size)
                    .cast::<PDH_FMT_COUNTERVALUE_ITEM_W>()
                    .read_unaligned()
            };
            // SAFETY: `szName` points to a null-terminated UTF-16 string inside `buffer`.
            let name = unsafe { item.szName.to_string() }.ok()?;
            // SAFETY: Requested `PDH_FMT_DOUBLE`, so `doubleValue` is active.
            let val = unsafe { item.FmtValue.Anonymous.doubleValue };
            if val.is_finite() {
                out.push((name, val));
            }
        }

        Some(out)
    }

    fn read_max_core_util_pct(counter: PDH_HCOUNTER) -> Option<f64> {
        let items = read_counter_array(counter)?;
        items
            .into_iter()
            .filter(|(name, _)| !name.contains("_Total"))
            .map(|(_, val)| val.clamp(0.0, 100.0))
            .max_by(f64::total_cmp)
    }

    fn read_gpu_mem_mb_for_pid(
        counter: PDH_HCOUNTER,
        target_pid: u32,
    ) -> Option<(f64, Option<String>)> {
        let items = read_counter_array(counter)?;
        let mut total_bytes = 0.0_f64;
        let mut matched = false;
        let mut top_luid: Option<(String, f64)> = None;

        for (name, val) in items {
            if let Some((pid, luid)) = parse_gpu_process_instance(&name)
                && pid == target_pid
                && val >= 0.0
            {
                matched = true;
                total_bytes += val;
                if top_luid.as_ref().is_none_or(|(_, best)| val > *best) {
                    top_luid = Some((luid, val));
                }
            }
        }

        matched.then(|| (total_bytes / (1024.0 * 1024.0), top_luid.map(|(l, _)| l)))
    }
}

#[cfg(windows)]
pub use win_impl::PdhCollector;

/// Non-Windows stub returning [`CollectorError::UnsupportedPlatform`].
#[cfg(not(windows))]
pub struct PdhCollector;

#[cfg(not(windows))]
impl PdhCollector {
    /// Unsupported on non-Windows targets.
    ///
    /// # Errors
    ///
    /// Always returns [`CollectorError::UnsupportedPlatform`].
    pub fn new() -> Result<Self, CollectorError> {
        Err(CollectorError::UnsupportedPlatform)
    }

    /// Always returns `false` on non-Windows targets.
    #[must_use]
    pub const fn has_gpu_memory_counters(&self) -> bool {
        false
    }

    /// Always returns empty unavailable metrics on non-Windows targets.
    #[must_use]
    pub fn sample(&self, _target_pid: Option<u32>) -> PdhSample {
        PdhSample::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_windows_gpu_process_memory_instance_names() {
        assert_eq!(
            parse_gpu_process_instance("pid_4242_luid_0x00000000_0x00012345_phys_0"),
            Some((4242, "luid:0x00000000_0x00012345".to_owned()))
        );
        assert_eq!(
            parse_gpu_process_instance("pid_99_luid_0x00000000_0x0000abcd_phys_0_part_0"),
            Some((99, "luid:0x00000000_0x0000ABCD".to_owned()))
        );
        assert_eq!(parse_gpu_process_instance("_Total"), None);
        assert_eq!(
            parse_gpu_process_instance("pid_notanumber_luid_0x0_0x1"),
            None
        );
    }

    #[test]
    fn computes_effective_cpu_frequency_for_turbo_and_throttle() {
        // Turbo boost: 2500 MHz base * 160% = 4000 MHz.
        let turbo = effective_cpu_freq_mhz(2500.0, 160.0).expect("valid");
        assert!((turbo - 4000.0).abs() < 1e-6);

        // Downclock: 2500 MHz base * 60% = 1500 MHz.
        let down = effective_cpu_freq_mhz(2500.0, 60.0).expect("valid");
        assert!((down - 1500.0).abs() < 1e-6);

        assert!(effective_cpu_freq_mhz(0.0, 100.0).is_none());
        assert!(effective_cpu_freq_mhz(2500.0, f64::NAN).is_none());
    }

    #[cfg(windows)]
    #[test]
    fn pdh_collector_samples_live_host_without_panic() {
        let collector = PdhCollector::new().expect("PDH query initializes on Windows");
        std::thread::sleep(std::time::Duration::from_millis(150));
        let sample = collector.sample(Some(std::process::id()));
        if let MetricValue::Available(pct) = sample.cpu_total_util_pct {
            assert!((0.0..=100.0).contains(&pct));
        }
        if let MetricValue::Available(freq) = sample.cpu_effective_freq_mhz {
            assert!(freq > 0.0);
        }
    }
}
