//! Lightweight Windows kernel `ETW` (`DiskIO` and `HardFault`) event decoding, burst
//! aggregation, and real-time system logger session management (`ADR-0002`).
//!
//! Uses an isolated named `EVENT_TRACE_SYSTEM_LOGGER_MODE` session (`ClientContext = 1` for
//! `QPC` timestamps) so `WhyLag` never hijacks the global `"NT Kernel Logger"` session and stays
//! strictly aligned to the `PresentMon` / `QpcClock` monotonic clock domain.

use std::collections::HashMap;
use std::num::NonZeroU64;

use whylag_schema::{KernelStutterEvent, QpcTick, sanitize_process_name};

/// `ETW` provider GUID for Windows kernel `DiskIo` (`{3D6FA8D4-FE05-11D0-9DDA-00C04FD7BA7C}`).
pub const KERNEL_DISK_IO_GUID_BYTES: (u32, u16, u16, [u8; 8]) = (
    0x3D6F_A8D4,
    0xFE05,
    0x11D0,
    [0x9D, 0xDA, 0x00, 0xC0, 0x4F, 0xD7, 0xBA, 0x7C],
);

/// `ETW` provider GUID for Windows kernel `PageFault` (`{3D6FA8D3-FE05-11D0-9DDA-00C04FD7BA7C}`).
pub const KERNEL_PAGE_FAULT_GUID_BYTES: (u32, u16, u16, [u8; 8]) = (
    0x3D6F_A8D3,
    0xFE05,
    0x11D0,
    [0x9D, 0xDA, 0x00, 0xC0, 0x4F, 0xD7, 0xBA, 0x7C],
);

/// `DiskIo` read completion opcode (`EVENT_TRACE_TYPE_IO_READ`).
pub const OPCODE_DISK_IO_READ: u8 = 10;
/// `DiskIo` write completion opcode (`EVENT_TRACE_TYPE_IO_WRITE`).
pub const OPCODE_DISK_IO_WRITE: u8 = 11;
/// `PageFault` hard page fault opcode (`PageFault_HardFault`).
pub const OPCODE_PAGE_FAULT_HARD_FAULT: u8 = 32;

/// Sentinel PID (`0xFFFF_FFFF`) emitted by kernel DPC/ISR completion callbacks when the
/// owning process must be resolved via `IssuingThreadId`.
pub const INVALID_ETW_PID: u32 = u32::MAX;

/// Decoded raw fields from a kernel `DiskIo_TypeGroup1` (v2/v3) `ETW` payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodedDiskIo {
    /// Physical disk index.
    pub disk_number: u32,
    /// Number of bytes transferred in this physical I/O operation.
    pub transfer_size: u32,
    /// Elapsed I/O completion duration in raw `QPC` ticks (`HighResResponseTime`).
    pub high_res_response_ticks: u64,
    /// Thread ID that originally issued the I/O (present in `DiskIo_TypeGroup1` v3+).
    pub issuing_thread_id: Option<u32>,
}

/// Decoded raw fields from a kernel `PageFault_HardFault` `ETW` payload.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodedHardFault {
    /// Initial `QPC` timestamp when the hard page fault started.
    pub initial_time_qpc: u64,
    /// Thread ID that triggered the hard fault (`TThreadId`).
    pub thread_id: u32,
    /// Number of bytes faulted from backing storage (`ByteCount`).
    pub byte_count: u32,
}

/// Single `QPC`-timestamped [`KernelStutterEvent`] ready to be written into a `TelemetrySample`.
#[derive(Debug, Clone, PartialEq)]
pub struct TimestampedKernelEvent {
    /// Exact monotonic `QPC` tick aligned with `PresentMon` frame timestamps.
    pub qpc_tick: QpcTick,
    /// Sanitized kernel stutter event payload.
    pub event: KernelStutterEvent,
}

/// Noise-filtering and burst-aggregation configuration for kernel `ETW` events.
#[derive(Debug, Clone, Copy)]
pub struct EtwFilterConfig {
    /// Minimum physical `DiskIO` completion latency (ms) retained unconditionally.
    pub min_disk_latency_ms: f64,
    /// Minimum physical `DiskIO` transfer size (bytes) retained even at lower latency.
    pub min_disk_bytes: u64,
    /// Aggregation window (ms) for batching per-process `HardFault` bursts.
    pub hard_fault_bucket_ms: f64,
}

impl Default for EtwFilterConfig {
    fn default() -> Self {
        Self {
            // Keep >= 5 ms disk I/O (well below Dimension B's 30 ms stutter threshold) while
            // dropping sub-millisecond NVMe metadata noise.
            min_disk_latency_ms: 5.0,
            min_disk_bytes: 256 * 1024,
            // 25 ms buckets compress 5000 faults/s into <= 40 records/s while remaining accurate
            // inside Dimension B's [-150ms, +50ms] stutter window.
            hard_fault_bucket_ms: 25.0,
        }
    }
}

/// Decodes a Windows kernel `DiskIo_TypeGroup1` (v2/v3) `UserData` payload.
///
/// Layout (`ptr = 8` on 64-bit events, `ptr = 4` on 32-bit events):
/// - `0..4`: `DiskNumber: u32`
/// - `4..8`: `IrpFlags: u32`
/// - `8..12`: `TransferSize: u32`
/// - `12..16`: `Reserved: u32`
/// - `16..24`: `ByteOffset: u64`
/// - `24..24+ptr`: `FileObject: usize`
/// - `24+ptr..24+2*ptr`: `Irp: usize`
/// - `24+2*ptr..32+2*ptr`: `HighResResponseTime: u64` (`QPC` ticks)
/// - `32+2*ptr..36+2*ptr`: `IssuingThreadId: u32` (v3+)
#[must_use]
pub fn decode_disk_io_payload(user_data: &[u8], pointer_size: usize) -> Option<DecodedDiskIo> {
    if pointer_size != 4 && pointer_size != 8 {
        return None;
    }
    let resp_offset = 24usize.checked_add(pointer_size.checked_mul(2)?)?;
    let min_v2_len = resp_offset.checked_add(8)?;
    if user_data.len() < min_v2_len {
        return None;
    }

    let disk_number = read_u32_le(user_data, 0)?;
    let transfer_size = read_u32_le(user_data, 8)?;
    let high_res_response_ticks = read_u64_le(user_data, resp_offset)?;

    let tid_offset = min_v2_len;
    let issuing_thread_id = if user_data.len() >= tid_offset + 4 {
        read_u32_le(user_data, tid_offset).filter(|&tid| tid != 0 && tid != INVALID_ETW_PID)
    } else {
        None
    };

    Some(DecodedDiskIo {
        disk_number,
        transfer_size,
        high_res_response_ticks,
        issuing_thread_id,
    })
}

/// Decodes a Windows kernel `PageFault_HardFault` `UserData` payload.
///
/// Layout (`ptr = 8` on 64-bit events, `ptr = 4` on 32-bit events):
/// - `0..8`: `InitialTime: u64`
/// - `8..16`: `ReadOffset: u64`
/// - `16..16+ptr`: `VirtualAddress: usize`
/// - `16+ptr..16+2*ptr`: `FileObject: usize`
/// - `16+2*ptr..20+2*ptr`: `TThreadId: u32`
/// - `20+2*ptr..24+2*ptr`: `ByteCount: u32`
#[must_use]
pub fn decode_hard_fault_payload(
    user_data: &[u8],
    pointer_size: usize,
) -> Option<DecodedHardFault> {
    if pointer_size != 4 && pointer_size != 8 {
        return None;
    }
    let tid_offset = 16usize.checked_add(pointer_size.checked_mul(2)?)?;
    let min_len = tid_offset.checked_add(8)?;
    if user_data.len() < min_len {
        return None;
    }

    let initial_time_qpc = read_u64_le(user_data, 0)?;
    let thread_id = read_u32_le(user_data, tid_offset)?;
    let byte_count = read_u32_le(user_data, tid_offset + 4)?;

    Some(DecodedHardFault {
        initial_time_qpc,
        thread_id,
        byte_count,
    })
}

/// Converts a raw `HighResResponseTime` `QPC` tick delta to finite non-negative milliseconds.
#[must_use]
#[allow(clippy::cast_precision_loss)]
pub fn qpc_ticks_to_ms(ticks: u64, qpc_frequency_hz: NonZeroU64) -> f64 {
    let ms = (ticks as f64) * 1_000.0 / (qpc_frequency_hz.get() as f64);
    if ms.is_finite() && ms >= 0.0 {
        ms.min(60_000.0)
    } else {
        0.0
    }
}

#[derive(Debug, Clone)]
struct HardFaultBucket {
    start_qpc: QpcTick,
    count: u32,
    is_target_process: bool,
    process_name: String,
}

/// Stateful noise filter and burst aggregator transforming raw kernel `ETW` `DiskIO` and
/// `HardFault` events into compact, `QPC`-aligned [`TimestampedKernelEvent`] records.
#[derive(Debug)]
pub struct EtwEventAggregator {
    target_pid: u32,
    qpc_frequency_hz: NonZeroU64,
    config: EtwFilterConfig,
    bucket_ticks: u64,
    hard_fault_buckets: HashMap<(u32, bool), HardFaultBucket>,
}

impl EtwEventAggregator {
    /// Creates a new [`EtwEventAggregator`] for `target_pid` under `qpc_frequency_hz`.
    #[must_use]
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        clippy::cast_precision_loss
    )]
    pub fn new(target_pid: u32, qpc_frequency_hz: NonZeroU64, config: EtwFilterConfig) -> Self {
        let bucket_ms =
            if config.hard_fault_bucket_ms.is_finite() && config.hard_fault_bucket_ms > 0.0 {
                config.hard_fault_bucket_ms
            } else {
                25.0
            };
        let bucket_ticks = ((bucket_ms / 1_000.0) * (qpc_frequency_hz.get() as f64))
            .round()
            .max(1.0) as u64;

        Self {
            target_pid,
            qpc_frequency_hz,
            config,
            bucket_ticks,
            hard_fault_buckets: HashMap::new(),
        }
    }

    /// Processes a single physical `DiskIO` completion event, returning `Some` if it passes
    /// latency or transfer-size significance filtering.
    #[must_use]
    pub fn ingest_disk_io(
        &self,
        qpc_tick: QpcTick,
        pid: Option<u32>,
        raw_process_name: &str,
        decoded: DecodedDiskIo,
    ) -> Option<TimestampedKernelEvent> {
        let latency_ms = qpc_ticks_to_ms(decoded.high_res_response_ticks, self.qpc_frequency_hz);
        let bytes = u64::from(decoded.transfer_size);

        if latency_ms < self.config.min_disk_latency_ms && bytes < self.config.min_disk_bytes {
            return None;
        }

        let is_target_process = pid == Some(self.target_pid);
        let process_name = sanitize_process_name(raw_process_name);

        Some(TimestampedKernelEvent {
            qpc_tick,
            event: KernelStutterEvent::DiskIo {
                latency_ms,
                bytes,
                is_target_process,
                process_name,
            },
        })
    }

    /// Processes a single `HardFault` event into the active per-process burst bucket.
    ///
    /// Returns a completed [`TimestampedKernelEvent`] if the previous bucket for this process
    /// expired and was rotated out.
    pub fn ingest_hard_fault(
        &mut self,
        qpc_tick: QpcTick,
        pid: Option<u32>,
        raw_process_name: &str,
    ) -> Option<TimestampedKernelEvent> {
        let resolved_pid = pid.unwrap_or(0);
        let is_target_process = pid == Some(self.target_pid);
        let key = (resolved_pid, is_target_process);

        if let Some(existing) = self.hard_fault_buckets.get_mut(&key) {
            let elapsed = qpc_tick.raw().saturating_sub(existing.start_qpc.raw());
            if elapsed < self.bucket_ticks {
                existing.count = existing.count.saturating_add(1);
                return None;
            }
            let emitted = TimestampedKernelEvent {
                qpc_tick: existing.start_qpc,
                event: KernelStutterEvent::HardFault {
                    count: existing.count,
                    is_target_process: existing.is_target_process,
                    process_name: existing.process_name.clone(),
                },
            };
            existing.start_qpc = qpc_tick;
            existing.count = 1;
            existing.process_name = sanitize_process_name(raw_process_name);
            return Some(emitted);
        }

        self.hard_fault_buckets.insert(
            key,
            HardFaultBucket {
                start_qpc: qpc_tick,
                count: 1,
                is_target_process,
                process_name: sanitize_process_name(raw_process_name),
            },
        );
        None
    }

    /// Flushes all `HardFault` buckets whose aggregation window has elapsed relative to `now_qpc`.
    pub fn flush_expired(&mut self, now_qpc: QpcTick) -> Vec<TimestampedKernelEvent> {
        let mut expired_keys = Vec::new();
        for (&key, bucket) in &self.hard_fault_buckets {
            if now_qpc.raw().saturating_sub(bucket.start_qpc.raw()) >= self.bucket_ticks {
                expired_keys.push(key);
            }
        }

        let mut out = Vec::with_capacity(expired_keys.len());
        for key in expired_keys {
            if let Some(bucket) = self.hard_fault_buckets.remove(&key) {
                out.push(TimestampedKernelEvent {
                    qpc_tick: bucket.start_qpc,
                    event: KernelStutterEvent::HardFault {
                        count: bucket.count,
                        is_target_process: bucket.is_target_process,
                        process_name: bucket.process_name,
                    },
                });
            }
        }
        out.sort_by_key(|ev| ev.qpc_tick);
        out
    }

    /// Flushes all pending `HardFault` buckets unconditionally (used at session stop).
    pub fn flush_all(&mut self) -> Vec<TimestampedKernelEvent> {
        let mut out: Vec<TimestampedKernelEvent> = self
            .hard_fault_buckets
            .drain()
            .map(|(_, bucket)| TimestampedKernelEvent {
                qpc_tick: bucket.start_qpc,
                event: KernelStutterEvent::HardFault {
                    count: bucket.count,
                    is_target_process: bucket.is_target_process,
                    process_name: bucket.process_name,
                },
            })
            .collect();
        out.sort_by_key(|ev| ev.qpc_tick);
        out
    }
}

fn read_u32_le(buf: &[u8], offset: usize) -> Option<u32> {
    let bytes: [u8; 4] = buf.get(offset..offset + 4)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

fn read_u64_le(buf: &[u8], offset: usize) -> Option<u64> {
    let bytes: [u8; 8] = buf.get(offset..offset + 8)?.try_into().ok()?;
    Some(u64::from_le_bytes(bytes))
}

#[cfg(test)]
mod tests {
    use whylag_schema::{TelemetrySample, validate_telemetry};

    use super::*;

    const QPC_HZ: u64 = 10_000_000;

    #[test]
    fn decodes_64bit_disk_io_v2_and_v3_payloads() {
        // 64-bit DiskIo_TypeGroup1 v3: 52 bytes.
        let mut v3 = vec![0u8; 52];
        v3[0..4].copy_from_slice(&1u32.to_le_bytes()); // DiskNumber
        v3[8..12].copy_from_slice(&131_072u32.to_le_bytes()); // TransferSize = 128 KiB
        v3[40..48].copy_from_slice(&420_000u64.to_le_bytes()); // HighResResponseTime = 42.0 ms @ 10 MHz
        v3[48..52].copy_from_slice(&7777u32.to_le_bytes()); // IssuingThreadId

        let decoded = decode_disk_io_payload(&v3, 8).expect("valid v3 payload");
        assert_eq!(decoded.disk_number, 1);
        assert_eq!(decoded.transfer_size, 131_072);
        assert_eq!(decoded.high_res_response_ticks, 420_000);
        assert_eq!(decoded.issuing_thread_id, Some(7777));

        let freq = NonZeroU64::new(QPC_HZ).expect("non-zero");
        assert!((qpc_ticks_to_ms(decoded.high_res_response_ticks, freq) - 42.0).abs() < 1e-6);

        // v2 payload (48 bytes, no IssuingThreadId).
        let decoded_v2 = decode_disk_io_payload(&v3[..48], 8).expect("valid v2 payload");
        assert_eq!(decoded_v2.issuing_thread_id, None);
        assert_eq!(decoded_v2.transfer_size, 131_072);

        // Truncated payload returns None safely.
        assert_eq!(decode_disk_io_payload(&v3[..40], 8), None);
        assert_eq!(decode_disk_io_payload(&v3, 16), None);
    }

    #[test]
    fn decodes_64bit_hard_fault_payload_and_rejects_truncated() {
        let mut buf = vec![0u8; 40];
        buf[0..8].copy_from_slice(&999_000_123u64.to_le_bytes()); // InitialTime
        buf[32..36].copy_from_slice(&5555u32.to_le_bytes()); // TThreadId
        buf[36..40].copy_from_slice(&4096u32.to_le_bytes()); // ByteCount

        let decoded = decode_hard_fault_payload(&buf, 8).expect("valid hard fault");
        assert_eq!(decoded.initial_time_qpc, 999_000_123);
        assert_eq!(decoded.thread_id, 5555);
        assert_eq!(decoded.byte_count, 4096);

        assert_eq!(decode_hard_fault_payload(&buf[..32], 8), None);
    }

    #[test]
    fn filters_low_latency_small_disk_io_and_sanitizes_significant_events() {
        let freq = NonZeroU64::new(QPC_HZ).expect("non-zero");
        let agg = EtwEventAggregator::new(4242, freq, EtwFilterConfig::default());

        // 0.4 ms, 4 KiB -> filtered out as noise.
        let noise = DecodedDiskIo {
            disk_number: 0,
            transfer_size: 4096,
            high_res_response_ticks: 4_000,
            issuing_thread_id: None,
        };
        assert!(
            agg.ingest_disk_io(QpcTick::new(100), Some(4242), "game.exe", noise)
                .is_none()
        );

        // 45 ms, 64 KiB -> kept and path sanitized.
        let spike = DecodedDiskIo {
            disk_number: 0,
            transfer_size: 65_536,
            high_res_response_ticks: 450_000,
            issuing_thread_id: Some(10),
        };
        let ev = agg
            .ingest_disk_io(
                QpcTick::new(200),
                Some(4242),
                r"C:\Users\Alice\Games\game.exe",
                spike,
            )
            .expect("high-latency spike kept");

        let sample = TelemetrySample {
            qpc_tick: ev.qpc_tick,
            gpu: None,
            cpu: None,
            memory: None,
            background_spikes: Vec::new(),
            kernel_events: vec![ev.event.clone()],
        };
        assert!(validate_telemetry(&sample).is_ok());

        match ev.event {
            KernelStutterEvent::DiskIo {
                latency_ms,
                bytes,
                is_target_process,
                process_name,
            } => {
                assert!((latency_ms - 45.0).abs() < 1e-6);
                assert_eq!(bytes, 65_536);
                assert!(is_target_process);
                assert_eq!(process_name, "game.exe");
            }
            KernelStutterEvent::HardFault { .. } => panic!("expected DiskIo"),
        }
    }

    #[test]
    fn aggregates_hard_faults_within_25ms_window_and_flushes_across_boundaries() {
        let freq = NonZeroU64::new(QPC_HZ).expect("non-zero");
        let mut agg = EtwEventAggregator::new(4242, freq, EtwFilterConfig::default());
        let ms = QPC_HZ / 1_000;

        // 3 faults within 20 ms -> buffered in one bucket.
        assert!(
            agg.ingest_hard_fault(QpcTick::new(1_000 * ms), Some(4242), r"D:\Games\game.exe")
                .is_none()
        );
        assert!(
            agg.ingest_hard_fault(QpcTick::new(1_010 * ms), Some(4242), r"D:\Games\game.exe")
                .is_none()
        );
        assert!(
            agg.ingest_hard_fault(QpcTick::new(1_020 * ms), Some(4242), r"D:\Games\game.exe")
                .is_none()
        );

        // Fault at +30 ms rotates out the previous bucket (count = 3).
        let flushed = agg
            .ingest_hard_fault(QpcTick::new(1_030 * ms), Some(4242), r"D:\Games\game.exe")
            .expect("bucket rotated");
        assert_eq!(flushed.qpc_tick, QpcTick::new(1_000 * ms));
        assert_eq!(
            flushed.event,
            KernelStutterEvent::HardFault {
                count: 3,
                is_target_process: true,
                process_name: "game.exe".to_owned(),
            }
        );

        // Flushing at +60 ms emits the remaining bucket (count = 1).
        let tail = agg.flush_expired(QpcTick::new(1_060 * ms));
        assert_eq!(tail.len(), 1);
        assert_eq!(
            tail[0].event,
            KernelStutterEvent::HardFault {
                count: 1,
                is_target_process: true,
                process_name: "game.exe".to_owned(),
            }
        );
    }
}
