//! Low-overhead background process CPU spike collector backed by
//! `NtQuerySystemInformation(SystemProcessInformation)`.
//!
//! Strictly avoids high-overhead `PDH` `Process(*)` wildcard polling (`ADR-0002`).

use std::collections::HashMap;

use whylag_schema::{BackgroundProcessSpike, MetricValue, QpcTick, sanitize_process_name};

use crate::error::CollectorError;

/// Raw snapshot entry for one Windows process.
#[derive(Debug, Clone)]
pub(crate) struct RawProcessEntry {
    pub pid: u32,
    pub process_name: String,
    pub total_cpu_100ns: u64,
}

/// Computes normalized multi-core process `CPU` utilization percentage (`0.0..=100.0`).
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn compute_cpu_delta_pct(
    delta_proc_100ns: u64,
    delta_wall_secs: f64,
    logical_cores: u32,
) -> f64 {
    if !delta_wall_secs.is_finite() || delta_wall_secs <= 0.0 {
        return 0.0;
    }
    let cores = f64::from(logical_cores.max(1));
    let capacity_100ns = delta_wall_secs * 10_000_000.0 * cores;
    if capacity_100ns <= 0.0 {
        return 0.0;
    }
    ((delta_proc_100ns as f64 / capacity_100ns) * 100.0).clamp(0.0, 100.0)
}

/// Stateful collector tracking per-process `CPU` time deltas across `QPC`-aligned ticks.
#[derive(Debug)]
pub struct ProcessSnapshotCollector {
    logical_cores: u32,
    qpc_frequency_hz: u64,
    last_tick: Option<QpcTick>,
    last_totals: HashMap<u32, u64>,
}

impl ProcessSnapshotCollector {
    /// Creates a new [`ProcessSnapshotCollector`] normalized by `logical_cores` and `qpc_frequency_hz`.
    #[must_use]
    pub fn new(logical_cores: u32, qpc_frequency_hz: u64) -> Self {
        Self {
            logical_cores: logical_cores.max(1),
            qpc_frequency_hz: qpc_frequency_hz.max(1),
            last_tick: None,
            last_totals: HashMap::new(),
        }
    }

    /// Samples all running Windows processes and returns the top `top_n` non-game processes by `CPU` %.
    ///
    /// The first invocation establishes the baseline and returns an empty vector.
    ///
    /// # Errors
    ///
    /// Returns [`CollectorError::NtStatus`] on Windows query failure or
    /// [`CollectorError::UnsupportedPlatform`] on non-Windows targets.
    #[cfg(windows)]
    pub fn sample(
        &mut self,
        now_tick: QpcTick,
        target_pid: Option<u32>,
        top_n: usize,
    ) -> Result<Vec<BackgroundProcessSpike>, CollectorError> {
        let entries = query_system_processes()?;
        Ok(self.update_and_rank(now_tick, target_pid, top_n, &entries))
    }

    /// Samples all running processes (unsupported on non-Windows targets).
    ///
    /// # Errors
    ///
    /// Always returns [`CollectorError::UnsupportedPlatform`].
    #[cfg(not(windows))]
    pub fn sample(
        &mut self,
        _now_tick: QpcTick,
        _target_pid: Option<u32>,
        _top_n: usize,
    ) -> Result<Vec<BackgroundProcessSpike>, CollectorError> {
        Err(CollectorError::UnsupportedPlatform)
    }

    #[allow(clippy::cast_precision_loss)]
    pub(crate) fn update_and_rank(
        &mut self,
        now_tick: QpcTick,
        target_pid: Option<u32>,
        top_n: usize,
        entries: &[RawProcessEntry],
    ) -> Vec<BackgroundProcessSpike> {
        let prev_tick = self.last_tick.replace(now_tick);
        let mut next_totals = HashMap::with_capacity(entries.len());
        let mut spikes = Vec::new();

        let delta_wall_secs = prev_tick.map_or(0.0, |prev| {
            let delta_ticks = now_tick.raw().saturating_sub(prev.raw());
            delta_ticks as f64 / self.qpc_frequency_hz as f64
        });

        for entry in entries {
            next_totals.insert(entry.pid, entry.total_cpu_100ns);

            // Exclude System Idle Process (PID 0) and the target game process itself.
            if entry.pid == 0 || target_pid == Some(entry.pid) || delta_wall_secs <= 0.0 {
                continue;
            }

            if let Some(&prev_cpu) = self.last_totals.get(&entry.pid) {
                let delta_cpu = entry.total_cpu_100ns.saturating_sub(prev_cpu);
                let cpu_pct = compute_cpu_delta_pct(delta_cpu, delta_wall_secs, self.logical_cores);
                if cpu_pct > 0.0 {
                    spikes.push(BackgroundProcessSpike {
                        pid: entry.pid,
                        process_name: sanitize_process_name(&entry.process_name),
                        cpu_pct,
                        disk_read_bytes_per_sec: MetricValue::Unavailable,
                    });
                }
            }
        }

        self.last_totals = next_totals;

        spikes.sort_by(|a, b| b.cpu_pct.total_cmp(&a.cpu_pct));
        spikes.truncate(top_n);
        spikes
    }
}

/// Snapshots all running Windows processes into a `pid -> sanitized_basename` map via
/// `NtQuerySystemInformation` (works without `OpenProcess`, even for anti-cheat protected processes).
#[cfg(windows)]
#[must_use]
pub fn snapshot_process_names() -> HashMap<u32, String> {
    let Ok(entries) = query_system_processes() else {
        return HashMap::new();
    };
    entries
        .into_iter()
        .map(|e| (e.pid, sanitize_process_name(&e.process_name)))
        .collect()
}

/// Returns an empty map on non-Windows targets.
#[cfg(not(windows))]
#[must_use]
pub fn snapshot_process_names() -> HashMap<u32, String> {
    HashMap::new()
}

/// Looks up a sanitized executable basename for `pid` via `NtQuerySystemInformation`
/// (works without `OpenProcess`, even for anti-cheat protected processes).
#[cfg(windows)]
#[must_use]
pub(crate) fn find_process_name_by_pid(pid: u32) -> Option<String> {
    let entries = query_system_processes().ok()?;
    entries
        .into_iter()
        .find(|e| e.pid == pid)
        .map(|e| sanitize_process_name(&e.process_name))
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn query_system_processes() -> Result<Vec<RawProcessEntry>, CollectorError> {
    use windows::Wdk::System::SystemInformation::{
        NtQuerySystemInformation, SystemProcessInformation,
    };
    use windows::Win32::Foundation::STATUS_INFO_LENGTH_MISMATCH;
    use windows::Win32::System::WindowsProgramming::SYSTEM_PROCESS_INFORMATION;

    const INITIAL_BUF_LEN: usize = 256 * 1024;
    const MAX_BUF_LEN: usize = 64 * 1024 * 1024;

    let mut buf_len = INITIAL_BUF_LEN;
    let mut aligned_buf = vec![0u64; buf_len.div_ceil(std::mem::size_of::<u64>())];
    let mut return_len = 0u32;

    loop {
        let byte_cap = aligned_buf.len() * std::mem::size_of::<u64>();
        #[allow(clippy::cast_possible_truncation)]
        // SAFETY: `aligned_buf` is 8-byte aligned writable memory of `byte_cap` bytes, and
        // `return_len` is a valid stack out-pointer.
        let status = unsafe {
            NtQuerySystemInformation(
                SystemProcessInformation,
                aligned_buf.as_mut_ptr().cast(),
                byte_cap as u32,
                &raw mut return_len,
            )
        };

        if status == STATUS_INFO_LENGTH_MISMATCH {
            let requested = (return_len as usize).saturating_add(64 * 1024);
            buf_len = requested.max(buf_len.saturating_mul(2));
            if buf_len > MAX_BUF_LEN {
                #[allow(clippy::cast_sign_loss)]
                return Err(CollectorError::NtStatus {
                    api: "NtQuerySystemInformation",
                    status: status.0 as u32,
                });
            }
            aligned_buf.resize(buf_len.div_ceil(std::mem::size_of::<u64>()), 0);
            continue;
        }

        if status.is_err() {
            #[allow(clippy::cast_sign_loss)]
            return Err(CollectorError::NtStatus {
                api: "NtQuerySystemInformation",
                status: status.0 as u32,
            });
        }
        break;
    }

    let byte_cap = aligned_buf.len() * std::mem::size_of::<u64>();
    let limit = (return_len as usize).min(byte_cap);
    let struct_size = std::mem::size_of::<SYSTEM_PROCESS_INFORMATION>();
    let base_ptr = aligned_buf.as_ptr().cast::<u8>();
    let buf_start = base_ptr as usize;
    let buf_end = buf_start.saturating_add(limit);

    let mut entries = Vec::new();
    let mut offset = 0usize;

    while offset + struct_size <= limit {
        // SAFETY: `offset + struct_size <= limit`, read via `read_unaligned` to avoid alignment UB.
        let info = unsafe {
            base_ptr
                .add(offset)
                .cast::<SYSTEM_PROCESS_INFORMATION>()
                .read_unaligned()
        };

        #[allow(clippy::cast_possible_truncation)]
        let pid = info.UniqueProcessId.0 as usize as u32;
        let total_cpu_100ns = extract_cpu_time_100ns(&info.Reserved1);

        let process_name = read_unicode_string(&info.ImageName, buf_start, buf_end)
            .unwrap_or_else(|| if pid == 0 { "System Idle" } else { "System" }.to_owned());

        entries.push(RawProcessEntry {
            pid,
            process_name,
            total_cpu_100ns,
        });

        let next = info.NextEntryOffset as usize;
        if next == 0 || offset.saturating_add(next) >= limit {
            break;
        }
        offset += next;
    }

    Ok(entries)
}

/// Extracts `UserTime + KernelTime` (100ns units) from `SYSTEM_PROCESS_INFORMATION::Reserved1`.
///
/// Per Windows NT `SYSTEM_PROCESS_INFORMATION` ABI (`ntexapi.h`), within the 48-byte `Reserved1`
/// block (struct offsets `0x08..0x38`), `UserTime` occupies bytes `32..40` (`0x28`) and
/// `KernelTime` occupies bytes `40..48` (`0x30`).
#[cfg(windows)]
fn extract_cpu_time_100ns(reserved1: &[u8; 48]) -> u64 {
    let mut user_bytes = [0u8; 8];
    user_bytes.copy_from_slice(&reserved1[32..40]);
    let mut kernel_bytes = [0u8; 8];
    kernel_bytes.copy_from_slice(&reserved1[40..48]);

    let user = u64::try_from(i64::from_le_bytes(user_bytes)).unwrap_or(0);
    let kernel = u64::try_from(i64::from_le_bytes(kernel_bytes)).unwrap_or(0);
    user.saturating_add(kernel)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn read_unicode_string(
    ustr: &windows::Win32::Foundation::UNICODE_STRING,
    buf_start: usize,
    buf_end: usize,
) -> Option<String> {
    if ustr.Buffer.0.is_null() || ustr.Length == 0 {
        return None;
    }
    let byte_len = usize::from(ustr.Length);
    let ptr_addr = ustr.Buffer.0 as usize;
    if ptr_addr < buf_start || ptr_addr.saturating_add(byte_len) > buf_end {
        return None;
    }
    let u16_len = byte_len / std::mem::size_of::<u16>();
    // SAFETY: Verified `ptr_addr..ptr_addr+byte_len` lies strictly inside the allocated `buffer`.
    let slice = unsafe { std::slice::from_raw_parts(ustr.Buffer.0, u16_len) };
    let text = String::from_utf16_lossy(slice);
    let trimmed = text.trim_end_matches('\0').trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_owned())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn computes_normalized_cpu_delta_and_ranks_top_n_excluding_target() {
        let mut collector = ProcessSnapshotCollector::new(4, 10_000_000);
        let base = vec![
            RawProcessEntry {
                pid: 0,
                process_name: "System Idle".to_owned(),
                total_cpu_100ns: 100_000_000,
            },
            RawProcessEntry {
                pid: 4242,
                process_name: r"C:\Users\Alice\Games\game.exe".to_owned(),
                total_cpu_100ns: 10_000_000,
            },
            RawProcessEntry {
                pid: 1001,
                process_name: r"C:\Users\Alice\AppData\WeChatBrowser.exe".to_owned(),
                total_cpu_100ns: 5_000_000,
            },
            RawProcessEntry {
                pid: 1002,
                process_name: "MsMpEng.exe".to_owned(),
                total_cpu_100ns: 2_000_000,
            },
        ];

        let first = collector.update_and_rank(QpcTick::new(10_000_000), Some(4242), 3, &base);
        assert_eq!(first.len(), 0);

        // Advance 1.0 second (4 cores => 40_000_000 100ns capacity).
        // WeChatBrowser uses 10_000_000 -> 25.0%; MsMpEng uses 4_000_000 -> 10.0%.
        let second_entries = vec![
            RawProcessEntry {
                pid: 0,
                process_name: "System Idle".to_owned(),
                total_cpu_100ns: 200_000_000,
            },
            RawProcessEntry {
                pid: 4242,
                process_name: r"C:\Users\Alice\Games\game.exe".to_owned(),
                total_cpu_100ns: 30_000_000,
            },
            RawProcessEntry {
                pid: 1001,
                process_name: r"C:\Users\Alice\AppData\WeChatBrowser.exe".to_owned(),
                total_cpu_100ns: 15_000_000,
            },
            RawProcessEntry {
                pid: 1002,
                process_name: "MsMpEng.exe".to_owned(),
                total_cpu_100ns: 6_000_000,
            },
        ];

        let spikes =
            collector.update_and_rank(QpcTick::new(20_000_000), Some(4242), 2, &second_entries);
        assert_eq!(spikes.len(), 2);
        assert_eq!(spikes[0].pid, 1001);
        assert_eq!(spikes[0].process_name, "WeChatBrowser.exe");
        assert!((spikes[0].cpu_pct - 25.0).abs() < 1e-6);
        assert_eq!(spikes[1].pid, 1002);
        assert!((spikes[1].cpu_pct - 10.0).abs() < 1e-6);
    }

    #[cfg(windows)]
    #[test]
    fn live_nt_query_system_processes_tracks_real_cpu_time_delta() {
        let my_pid = std::process::id();
        let before = query_system_processes().expect("NtQuerySystemInformation succeeds");
        let t0 = before
            .iter()
            .find(|e| e.pid == my_pid)
            .expect("current process present")
            .total_cpu_100ns;

        // Burn a small amount of CPU so UserTime measurably advances on the live kernel.
        let mut acc = 0u64;
        let start = std::time::Instant::now();
        while start.elapsed() < std::time::Duration::from_millis(60) {
            acc = acc.wrapping_add(1);
            std::hint::black_box(acc);
        }

        let after = query_system_processes().expect("second NtQuerySystemInformation succeeds");
        let t1 = after
            .iter()
            .find(|e| e.pid == my_pid)
            .expect("current process still present")
            .total_cpu_100ns;

        assert!(t1 > t0, "expected CPU time to increase: t0={t0}, t1={t1}");
    }
}
