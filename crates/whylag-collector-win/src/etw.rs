//! Lightweight Windows kernel `ETW` (`DiskIO` and `HardFault`) event decoding, burst
//! aggregation, and real-time system logger session management (`ADR-0002`).
//!
//! Uses an isolated named `EVENT_TRACE_SYSTEM_LOGGER_MODE` session (`ClientContext = 1` for
//! `QPC` timestamps) so `WhyLag` never hijacks the global `"NT Kernel Logger"` session and stays
//! strictly aligned to the `PresentMon` / `QpcClock` monotonic clock domain.

use std::collections::HashMap;
use std::num::NonZeroU64;

use whylag_schema::{KernelStutterEvent, QpcTick, sanitize_process_name};

#[cfg(not(windows))]
use crate::error::CollectorError;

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

#[cfg(windows)]
mod win_impl {
    use std::collections::HashMap;
    use std::ffi::{OsStr, c_void};
    use std::num::NonZeroU64;
    use std::os::windows::ffi::OsStrExt;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::sync::mpsc::{self, Receiver, SyncSender};
    use std::thread::{self, JoinHandle};
    use std::time::{Duration, Instant};

    use whylag_schema::QpcTick;
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE,
    };
    use windows::Win32::System::Diagnostics::Etw::{
        CONTROLTRACE_HANDLE, CloseTrace, ControlTraceW, EVENT_HEADER_FLAG_64_BIT_HEADER,
        EVENT_RECORD, EVENT_TRACE_CONTROL_STOP, EVENT_TRACE_FLAG_DISK_IO,
        EVENT_TRACE_FLAG_MEMORY_HARD_FAULTS, EVENT_TRACE_LOGFILEW, EVENT_TRACE_PROPERTIES,
        EVENT_TRACE_REAL_TIME_MODE, EVENT_TRACE_SYSTEM_LOGGER_MODE, OpenTraceW,
        PROCESS_TRACE_MODE_EVENT_RECORD, PROCESS_TRACE_MODE_RAW_TIMESTAMP,
        PROCESS_TRACE_MODE_REAL_TIME, PROCESSTRACE_HANDLE, ProcessTrace, StartTraceW,
        WNODE_FLAG_TRACED_GUID,
    };
    use windows::Win32::System::Threading::{
        GetProcessIdOfThread, OpenThread, THREAD_QUERY_LIMITED_INFORMATION,
    };
    use windows::core::{GUID, PCWSTR, PWSTR};

    use super::{
        EtwEventAggregator, EtwFilterConfig, INVALID_ETW_PID, KERNEL_DISK_IO_GUID_BYTES,
        KERNEL_PAGE_FAULT_GUID_BYTES, OPCODE_DISK_IO_READ, OPCODE_DISK_IO_WRITE,
        OPCODE_PAGE_FAULT_HARD_FAULT, TimestampedKernelEvent, decode_disk_io_payload,
        decode_hard_fault_payload,
    };
    use crate::error::CollectorError;
    use crate::process::snapshot_process_names;

    const CHANNEL_CAPACITY: usize = 8192;
    const NAME_CACHE_REFRESH_INTERVAL: Duration = Duration::from_secs(2);
    const INVALID_PROCESSTRACE_HANDLE_VALUE: u64 = u64::MAX;

    static SESSION_SEQ: AtomicU64 = AtomicU64::new(1);

    const fn make_guid(parts: (u32, u16, u16, [u8; 8])) -> GUID {
        GUID::from_values(parts.0, parts.1, parts.2, parts.3)
    }

    const DISK_IO_GUID: GUID = make_guid(KERNEL_DISK_IO_GUID_BYTES);
    const PAGE_FAULT_GUID: GUID = make_guid(KERNEL_PAGE_FAULT_GUID_BYTES);

    struct EtwPropertiesBuffer {
        // 8-byte aligned backing storage holding `EVENT_TRACE_PROPERTIES` + trailing logger name.
        words: Vec<u64>,
    }

    impl EtwPropertiesBuffer {
        fn new(session_name_wide_len: usize) -> Self {
            let header_bytes = std::mem::size_of::<EVENT_TRACE_PROPERTIES>();
            let name_bytes =
                (session_name_wide_len + 32).saturating_mul(std::mem::size_of::<u16>());
            let total_bytes = header_bytes
                .saturating_add(name_bytes)
                .max(header_bytes + 512);
            let words = vec![0u64; total_bytes.div_ceil(std::mem::size_of::<u64>())];
            let mut buf = Self { words };

            let byte_len = buf.byte_len();
            let props = buf.as_mut_props();
            #[allow(clippy::cast_possible_truncation)]
            {
                props.Wnode.BufferSize = byte_len as u32;
                props.LoggerNameOffset = header_bytes as u32;
            }
            buf
        }

        fn for_system_logger(session_name_wide_len: usize) -> Self {
            let mut buf = Self::new(session_name_wide_len);
            let props = buf.as_mut_props();
            props.Wnode.Flags = WNODE_FLAG_TRACED_GUID;
            // ClientContext = 1 selects QueryPerformanceCounter (QPC) timestamps.
            props.Wnode.ClientContext = 1;
            props.LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_SYSTEM_LOGGER_MODE;
            props.EnableFlags = EVENT_TRACE_FLAG_DISK_IO | EVENT_TRACE_FLAG_MEMORY_HARD_FAULTS;
            props.BufferSize = 64;
            props.MinimumBuffers = 4;
            props.MaximumBuffers = 16;
            props.FlushTimer = 1;
            buf
        }

        fn byte_len(&self) -> usize {
            self.words.len() * std::mem::size_of::<u64>()
        }

        #[allow(unsafe_code)]
        fn as_mut_props(&mut self) -> &mut EVENT_TRACE_PROPERTIES {
            // SAFETY: `self.words` is 8-byte aligned and larger than `size_of::<EVENT_TRACE_PROPERTIES>()`,
            // initialized to zeroes, which is a valid bit pattern for `EVENT_TRACE_PROPERTIES`.
            unsafe { &mut *self.words.as_mut_ptr().cast::<EVENT_TRACE_PROPERTIES>() }
        }

        fn as_mut_ptr(&mut self) -> *mut EVENT_TRACE_PROPERTIES {
            self.words.as_mut_ptr().cast::<EVENT_TRACE_PROPERTIES>()
        }
    }

    struct ProcessNameCache {
        pid_to_name: HashMap<u32, String>,
        tid_to_pid: HashMap<u32, u32>,
        last_refresh: Instant,
    }

    impl ProcessNameCache {
        fn new() -> Self {
            Self {
                pid_to_name: snapshot_process_names(),
                tid_to_pid: HashMap::new(),
                last_refresh: Instant::now(),
            }
        }

        fn maybe_refresh(&mut self) {
            if self.last_refresh.elapsed() >= NAME_CACHE_REFRESH_INTERVAL {
                self.pid_to_name = snapshot_process_names();
                if self.tid_to_pid.len() > 4096 {
                    self.tid_to_pid.clear();
                }
                self.last_refresh = Instant::now();
            }
        }

        fn resolve_tid_to_pid(&mut self, tid: u32) -> Option<u32> {
            if tid == 0 || tid == INVALID_ETW_PID {
                return None;
            }
            if let Some(&pid) = self.tid_to_pid.get(&tid) {
                return (pid != 0).then_some(pid);
            }
            let pid = query_pid_of_thread(tid).unwrap_or(0);
            if self.tid_to_pid.len() < 8192 {
                self.tid_to_pid.insert(tid, pid);
            }
            (pid != 0).then_some(pid)
        }

        fn resolve_name(&mut self, pid: Option<u32>) -> &str {
            let Some(pid) = pid else {
                return "unknown";
            };
            if pid == 0 {
                return "System Idle";
            }
            if pid == 4 {
                return "System";
            }
            if !self.pid_to_name.contains_key(&pid) {
                self.maybe_refresh();
            }
            self.pid_to_name.get(&pid).map_or("unknown", String::as_str)
        }
    }

    #[allow(unsafe_code)]
    fn query_pid_of_thread(tid: u32) -> Option<u32> {
        struct OwnedThread(HANDLE);
        impl Drop for OwnedThread {
            fn drop(&mut self) {
                if !self.0.is_invalid() {
                    // SAFETY: Handle is uniquely owned and closed once on drop.
                    let _ = unsafe { CloseHandle(self.0) };
                }
            }
        }

        // SAFETY: Opening a thread with `THREAD_QUERY_LIMITED_INFORMATION` is read-only.
        let handle = unsafe { OpenThread(THREAD_QUERY_LIMITED_INFORMATION, false, tid) }.ok()?;
        let owned = OwnedThread(handle);
        // SAFETY: `owned.0` is a valid open thread handle.
        let pid = unsafe { GetProcessIdOfThread(owned.0) };
        (pid != 0).then_some(pid)
    }

    struct ConsumerContext {
        aggregator: EtwEventAggregator,
        names: ProcessNameCache,
        tx: SyncSender<TimestampedKernelEvent>,
    }

    impl ConsumerContext {
        fn handle_record(&mut self, record: &EVENT_RECORD) {
            self.names.maybe_refresh();

            let provider = record.EventHeader.ProviderId;
            let opcode = record.EventHeader.EventDescriptor.Opcode;
            let is_disk_io = provider == DISK_IO_GUID
                && (opcode == OPCODE_DISK_IO_READ || opcode == OPCODE_DISK_IO_WRITE);
            let is_hard_fault =
                provider == PAGE_FAULT_GUID && opcode == OPCODE_PAGE_FAULT_HARD_FAULT;

            if !is_disk_io && !is_hard_fault {
                return;
            }

            if record.UserData.is_null() || record.UserDataLength == 0 {
                return;
            }
            let Ok(raw_qpc) = u64::try_from(record.EventHeader.TimeStamp) else {
                return;
            };
            let qpc_tick = QpcTick::new(raw_qpc);

            #[allow(clippy::cast_possible_truncation)]
            let is_64bit =
                (record.EventHeader.Flags & (EVENT_HEADER_FLAG_64_BIT_HEADER as u16)) != 0;
            let pointer_size = if is_64bit { 8 } else { 4 };

            // SAFETY: Checked `UserData` is non-null and `UserDataLength > 0` for the callback slice.
            #[allow(unsafe_code)]
            let user_data = unsafe {
                std::slice::from_raw_parts(
                    record.UserData.cast::<u8>(),
                    usize::from(record.UserDataLength),
                )
            };

            let header_pid = (record.EventHeader.ProcessId != INVALID_ETW_PID)
                .then_some(record.EventHeader.ProcessId);

            if is_disk_io {
                let Some(decoded) = decode_disk_io_payload(user_data, pointer_size) else {
                    return;
                };
                let pid = header_pid.or_else(|| {
                    decoded
                        .issuing_thread_id
                        .and_then(|tid| self.names.resolve_tid_to_pid(tid))
                });
                let proc_name = self.names.resolve_name(pid).to_owned();
                if let Some(ev) = self
                    .aggregator
                    .ingest_disk_io(qpc_tick, pid, &proc_name, decoded)
                {
                    let _ = self.tx.try_send(ev);
                }
            } else if is_hard_fault {
                let Some(decoded) = decode_hard_fault_payload(user_data, pointer_size) else {
                    return;
                };
                let pid = header_pid.or_else(|| self.names.resolve_tid_to_pid(decoded.thread_id));
                let proc_name = self.names.resolve_name(pid).to_owned();
                if let Some(ev) = self.aggregator.ingest_hard_fault(qpc_tick, pid, &proc_name) {
                    let _ = self.tx.try_send(ev);
                }
                for expired in self.aggregator.flush_expired(qpc_tick) {
                    let _ = self.tx.try_send(expired);
                }
            }
        }
    }

    #[allow(unsafe_code)]
    unsafe extern "system" fn etw_event_record_callback(record: *mut EVENT_RECORD) {
        if record.is_null() {
            return;
        }
        // SAFETY: ETW passes a valid `EVENT_RECORD` pointer for the duration of the callback.
        let rec = unsafe { &*record };
        if rec.UserContext.is_null() {
            return;
        }
        // SAFETY: `UserContext` points to our consumer-thread-owned `ConsumerContext` which
        // remains alive until `ProcessTrace` returns; ETW invokes callbacks serially on the
        // `ProcessTrace` thread.
        let ctx = unsafe { &mut *rec.UserContext.cast::<ConsumerContext>() };
        ctx.handle_record(rec);
    }

    /// RAII lightweight Windows kernel `ETW` session subscribing exclusively to `DiskIO` and
    /// `HardFault` events with `QPC` timestamps.
    ///
    /// Automatically stops the isolated named ETW session and joins the background consumer
    /// thread on [`Drop`].
    pub struct KernelEtwCollector {
        session_name: String,
        session_name_wide: Vec<u16>,
        rx: Receiver<TimestampedKernelEvent>,
        thread: Option<JoinHandle<()>>,
        stopped: bool,
    }

    impl KernelEtwCollector {
        /// Starts an isolated named `EVENT_TRACE_SYSTEM_LOGGER_MODE` kernel session (`DiskIO` +
        /// `HardFault`) for `target_pid`.
        ///
        /// # Errors
        ///
        /// Returns [`CollectorError::PermissionDenied`] when the current token lacks privileges to
        /// start a kernel system logger (typically requires Administrator), or
        /// [`CollectorError::Win32`] on other `ETW` errors.
        #[allow(unsafe_code)]
        pub fn start(
            target_pid: u32,
            qpc_frequency_hz: NonZeroU64,
            filter: EtwFilterConfig,
        ) -> Result<Self, CollectorError> {
            let seq = SESSION_SEQ.fetch_add(1, Ordering::Relaxed);
            let session_name = format!("WhyLagKernelETW_{}_{seq}", std::process::id());
            let session_name_wide: Vec<u16> = OsStr::new(&session_name)
                .encode_wide()
                .chain(std::iter::once(0))
                .collect();

            let mut props_buf = EtwPropertiesBuffer::for_system_logger(session_name_wide.len());
            let mut session_handle = CONTROLTRACE_HANDLE::default();

            // SAFETY: `session_handle` is a valid out-pointer, `session_name_wide` is null-terminated
            // UTF-16, and `props_buf` is 8-byte aligned with `Wnode.BufferSize` initialized.
            let mut status = unsafe {
                StartTraceW(
                    &raw mut session_handle,
                    PCWSTR::from_raw(session_name_wide.as_ptr()),
                    props_buf.as_mut_ptr(),
                )
            };

            if status == ERROR_ALREADY_EXISTS {
                stop_session_by_name(&session_name_wide);
                props_buf = EtwPropertiesBuffer::for_system_logger(session_name_wide.len());
                // SAFETY: Retrying after stopping any stale session with the same isolated name.
                status = unsafe {
                    StartTraceW(
                        &raw mut session_handle,
                        PCWSTR::from_raw(session_name_wide.as_ptr()),
                        props_buf.as_mut_ptr(),
                    )
                };
            }

            if status == ERROR_ACCESS_DENIED {
                return Err(CollectorError::PermissionDenied {
                    context: "Windows Kernel ETW (DiskIO/HardFault)",
                    detail: "StartTraceW returned ERROR_ACCESS_DENIED; kernel DiskIO/HardFault ETW requires an Administrator terminal.".to_owned(),
                });
            }
            if status != ERROR_SUCCESS {
                return Err(CollectorError::Win32 {
                    api: "StartTraceW",
                    message: format!("WIN32_ERROR({})", status.0),
                });
            }

            let (tx, rx) = mpsc::sync_channel::<TimestampedKernelEvent>(CHANNEL_CAPACITY);
            let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<(), CollectorError>>(1);

            let thread_name_wide = session_name_wide.clone();
            let thread = thread::Builder::new()
                .name("whylag-kernel-etw".to_owned())
                .spawn(move || {
                    run_etw_consumer_loop(
                        thread_name_wide,
                        target_pid,
                        qpc_frequency_hz,
                        filter,
                        tx,
                        &ready_tx,
                    );
                })
                .map_err(|e| {
                    stop_session_by_name(&session_name_wide);
                    CollectorError::Io(e)
                })?;

            match ready_rx.recv_timeout(Duration::from_secs(3)) {
                Ok(Ok(())) => Ok(Self {
                    session_name,
                    session_name_wide,
                    rx,
                    thread: Some(thread),
                    stopped: false,
                }),
                Ok(Err(err)) => {
                    stop_session_by_name(&session_name_wide);
                    let _ = thread.join();
                    Err(err)
                }
                Err(_) => {
                    stop_session_by_name(&session_name_wide);
                    let _ = thread.join();
                    Err(CollectorError::Win32 {
                        api: "OpenTraceW",
                        message: "timed out waiting for ETW consumer thread to open trace"
                            .to_owned(),
                    })
                }
            }
        }

        /// Returns the isolated Windows `ETW` session name managed by this collector.
        #[must_use]
        pub fn session_name(&self) -> &str {
            &self.session_name
        }

        /// Non-blockingly drains all queued [`TimestampedKernelEvent`] records captured so far.
        #[must_use]
        pub fn drain_events(&self) -> Vec<TimestampedKernelEvent> {
            let mut out = Vec::new();
            while let Ok(ev) = self.rx.try_recv() {
                out.push(ev);
            }
            out
        }

        /// Stops the kernel `ETW` session, joins the consumer thread to flush remaining
        /// `HardFault` buckets, and returns all remaining queued events.
        #[must_use]
        pub fn stop_and_drain(mut self) -> Vec<TimestampedKernelEvent> {
            self.stop_internal();
            self.drain_events()
        }

        fn stop_internal(&mut self) {
            if self.stopped {
                return;
            }
            self.stopped = true;
            stop_session_by_name(&self.session_name_wide);
            if let Some(handle) = self.thread.take() {
                let _ = handle.join();
            }
        }
    }

    impl Drop for KernelEtwCollector {
        fn drop(&mut self) {
            self.stop_internal();
        }
    }

    #[allow(unsafe_code)]
    fn run_etw_consumer_loop(
        mut session_name_wide: Vec<u16>,
        target_pid: u32,
        qpc_frequency_hz: NonZeroU64,
        filter: EtwFilterConfig,
        tx: SyncSender<TimestampedKernelEvent>,
        ready_tx: &SyncSender<Result<(), CollectorError>>,
    ) {
        let mut ctx = Box::new(ConsumerContext {
            aggregator: EtwEventAggregator::new(target_pid, qpc_frequency_hz, filter),
            names: ProcessNameCache::new(),
            tx,
        });

        let mut logfile = EVENT_TRACE_LOGFILEW {
            LoggerName: PWSTR::from_raw(session_name_wide.as_mut_ptr()),
            Context: (&raw mut *ctx).cast::<c_void>(),
            ..Default::default()
        };
        // PROCESS_TRACE_MODE_RAW_TIMESTAMP preserves raw QPC ticks (`ClientContext = 1`)
        // instead of letting ProcessTrace convert EventHeader.TimeStamp into 1601 FILETIME.
        logfile.Anonymous1.ProcessTraceMode = PROCESS_TRACE_MODE_REAL_TIME
            | PROCESS_TRACE_MODE_EVENT_RECORD
            | PROCESS_TRACE_MODE_RAW_TIMESTAMP;
        logfile.Anonymous2.EventRecordCallback = Some(etw_event_record_callback);

        // SAFETY: `logfile` references `session_name_wide` and `ctx`, both owned by this thread
        // and kept alive until after `ProcessTrace` and `CloseTrace`.
        let trace_handle = unsafe { OpenTraceW(&raw mut logfile) };
        if trace_handle.Value == INVALID_PROCESSTRACE_HANDLE_VALUE {
            let _ = ready_tx.send(Err(CollectorError::Win32 {
                api: "OpenTraceW",
                message: "OpenTraceW returned INVALID_PROCESSTRACE_HANDLE".to_owned(),
            }));
            return;
        }

        let _ = ready_tx.send(Ok(()));

        let handles = [trace_handle];
        // SAFETY: `trace_handle` is a valid real-time trace handle from `OpenTraceW`;
        // `ctx` remains pinned on the heap for all callbacks during `ProcessTrace`.
        let _ = unsafe { ProcessTrace(&handles, None, None) };

        // Flush any buffered HardFault buckets before exiting.
        for ev in ctx.aggregator.flush_all() {
            let _ = ctx.tx.try_send(ev);
        }

        // SAFETY: `trace_handle` was opened by `OpenTraceW` and closed once here.
        let _ = unsafe { CloseTrace(trace_handle) };
    }

    #[allow(unsafe_code)]
    fn stop_session_by_name(session_name_wide: &[u16]) {
        let mut props_buf = EtwPropertiesBuffer::new(session_name_wide.len());
        // SAFETY: `session_name_wide` is null-terminated UTF-16 and `props_buf` is valid writable
        // storage sized for `EVENT_TRACE_PROPERTIES` plus the logger name.
        let _ = unsafe {
            ControlTraceW(
                CONTROLTRACE_HANDLE::default(),
                PCWSTR::from_raw(session_name_wide.as_ptr()),
                props_buf.as_mut_ptr(),
                EVENT_TRACE_CONTROL_STOP,
            )
        };
    }

    #[allow(dead_code)]
    const fn _assert_handle_size() {
        let _ = std::mem::size_of::<PROCESSTRACE_HANDLE>();
    }
}

#[cfg(windows)]
pub use win_impl::KernelEtwCollector;

/// Non-Windows stub for [`KernelEtwCollector`].
#[cfg(not(windows))]
pub struct KernelEtwCollector;

#[cfg(not(windows))]
impl KernelEtwCollector {
    /// Unsupported on non-Windows targets.
    ///
    /// # Errors
    ///
    /// Always returns [`CollectorError::UnsupportedPlatform`].
    pub fn start(
        _target_pid: u32,
        _qpc_frequency_hz: NonZeroU64,
        _filter: EtwFilterConfig,
    ) -> Result<Self, CollectorError> {
        Err(CollectorError::UnsupportedPlatform)
    }

    /// Always returns an empty slice on non-Windows targets.
    #[must_use]
    pub const fn session_name(&self) -> &'static str {
        ""
    }

    /// Always returns an empty vector on non-Windows targets.
    #[must_use]
    pub fn drain_events(&self) -> Vec<TimestampedKernelEvent> {
        Vec::new()
    }

    /// Always returns an empty vector on non-Windows targets.
    #[must_use]
    pub fn stop_and_drain(self) -> Vec<TimestampedKernelEvent> {
        Vec::new()
    }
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

    #[cfg(windows)]
    #[test]
    fn live_kernel_etw_collector_starts_cleanly_or_reports_permission_denied() {
        use crate::error::CollectorError;
        use crate::qpc::QpcClock;

        let clock = QpcClock::new().expect("QPC clock");
        match KernelEtwCollector::start(
            std::process::id(),
            clock.frequency_hz(),
            EtwFilterConfig::default(),
        ) {
            Ok(collector) => {
                assert!(collector.session_name().starts_with("WhyLagKernelETW_"));
                let t_before = clock.now().expect("qpc before").raw();
                std::thread::sleep(std::time::Duration::from_millis(100));
                let events = collector.stop_and_drain();
                let t_after = clock.now().expect("qpc after").raw();
                let margin = clock.frequency_hz().get().saturating_mul(5);
                for ev in events {
                    // Guard against FILETIME (1601 epoch) mismatch: timestamps must live in QPC domain.
                    assert!(
                        ev.qpc_tick.raw() >= t_before.saturating_sub(margin)
                            && ev.qpc_tick.raw() <= t_after.saturating_add(margin),
                        "ETW event timestamp {} outside live QPC range [{t_before}, {t_after}]",
                        ev.qpc_tick.raw()
                    );
                    let sample = TelemetrySample {
                        qpc_tick: ev.qpc_tick,
                        gpu: None,
                        cpu: None,
                        memory: None,
                        background_spikes: Vec::new(),
                        kernel_events: vec![ev.event],
                    };
                    assert!(validate_telemetry(&sample).is_ok());
                }
            }
            Err(CollectorError::PermissionDenied { .. }) => {
                // Expected in non-elevated terminals (Administrator required for system logger).
            }
            Err(other) => {
                panic!("unexpected KernelEtwCollector error: {other}");
            }
        }
    }
}
