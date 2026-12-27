//! Static host hardware profiling (`CPU`, `RAM`, `GPU` adapters, display mode, and disk type).
//!
//! Uses `DXGI` `EnumAdapters1` strictly for static adapter enumeration — never for cross-process
//! `VRAM` queries (which are forbidden by `ADR-0002`).

use std::path::Path;

use whylag_schema::{DiskType, GpuAdapterInfo, HardwareProfile};

use crate::error::CollectorError;

/// Classifies whether a GPU adapter is a Unified Memory Architecture (`UMA`) integrated GPU
/// or a discrete GPU based on vendor ID and memory segment sizes.
#[must_use]
pub(crate) const fn classify_gpu_uma_discrete(
    vendor_id: u32,
    dedicated_vram_mb: u64,
    shared_sys_mb: u64,
) -> (bool, bool) {
    // Vendor IDs: Intel = 0x8086, AMD = 0x1002, NVIDIA = 0x10DE.
    const VENDOR_INTEL: u32 = 0x8086;
    const VENDOR_AMD: u32 = 0x1002;

    if dedicated_vram_mb == 0 {
        return (true, false);
    }

    // Intel integrated GPUs typically expose <= 128 MiB..1 GiB dedicated stub; Arc dGPUs have >= 4 GiB.
    if vendor_id == VENDOR_INTEL && dedicated_vram_mb < 2_048 {
        return (true, false);
    }

    // AMD APUs (e.g., 780M / handhelds) typically carve out 512 MiB..2 GiB UMA with large shared RAM.
    if vendor_id == VENDOR_AMD && dedicated_vram_mb <= 1_024 && shared_sys_mb >= 2_048 {
        return (true, false);
    }

    (false, true)
}

/// Formats a Windows `LUID` into a stable, sanitized identifier compatible with `PDH` GPU counters.
#[must_use]
pub(crate) fn format_adapter_luid(high_part: i32, low_part: u32) -> String {
    let high_u32 = u32::from_ne_bytes(high_part.to_ne_bytes());
    format!("luid:0x{high_u32:08X}_0x{low_part:08X}")
}

/// Probes static host hardware characteristics for [`whylag_schema::TraceHeader`].
///
/// `game_path` is optionally used to identify the drive hosting the target game for SSD/HDD
/// classification; when `None`, falls back to the drive hosting the current executable.
///
/// # Errors
///
/// Returns [`CollectorError`] if critical host information (`GlobalMemoryStatusEx`) cannot be
/// queried, or [`CollectorError::UnsupportedPlatform`] on non-Windows targets.
#[cfg(windows)]
pub fn probe_hardware(game_path: Option<&Path>) -> Result<HardwareProfile, CollectorError> {
    let cpu_model = read_cpu_brand_string().unwrap_or_else(|| "Unknown CPU".to_owned());
    let (physical_cores, logical_cores) = query_cpu_core_counts();
    let total_ram_mb = query_total_ram_mb()?;
    let gpus = enumerate_dxgi_gpus();
    let (display_width, display_height, display_refresh_hz) = query_primary_display_mode();
    let game_disk_type = probe_disk_type(game_path);

    Ok(HardwareProfile {
        cpu_model,
        physical_cores,
        logical_cores,
        total_ram_mb,
        gpus,
        display_refresh_hz,
        display_width,
        display_height,
        game_disk_type,
    })
}

/// Probes static host hardware characteristics (unsupported on non-Windows targets).
///
/// # Errors
///
/// Always returns [`CollectorError::UnsupportedPlatform`] on non-Windows targets.
#[cfg(not(windows))]
pub fn probe_hardware(_game_path: Option<&Path>) -> Result<HardwareProfile, CollectorError> {
    Err(CollectorError::UnsupportedPlatform)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn read_cpu_brand_string() -> Option<String> {
    use windows::Win32::System::Registry::{HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ, RegGetValueW};
    use windows::core::w;

    let mut buf = [0u16; 256];
    #[allow(clippy::cast_possible_truncation)]
    let mut byte_len = (buf.len() * std::mem::size_of::<u16>()) as u32;

    // SAFETY: `buf` is valid writable memory of size `byte_len` bytes, and all string pointers are
    // null-terminated static UTF-16 literals.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0"),
            w!("ProcessorNameString"),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&raw mut byte_len),
        )
    };

    if status.is_err() {
        return None;
    }

    let u16_len = (byte_len as usize) / std::mem::size_of::<u16>();
    let slice = &buf[..u16_len.min(buf.len())];
    let nul_pos = slice.iter().position(|&c| c == 0).unwrap_or(slice.len());
    let text = String::from_utf16_lossy(&slice[..nul_pos])
        .trim()
        .to_owned();
    if text.is_empty() { None } else { Some(text) }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn query_cpu_core_counts() -> (u32, u32) {
    use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
    use windows::Win32::System::SystemInformation::{
        GetLogicalProcessorInformationEx, GetSystemInfo, RelationProcessorCore, SYSTEM_INFO,
        SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
    };

    let mut needed_bytes: u32 = 0;
    // SAFETY: First call with `None` buffer queries required size in `needed_bytes`.
    let first = unsafe {
        GetLogicalProcessorInformationEx(RelationProcessorCore, None, &raw mut needed_bytes)
    };
    if first.is_ok()
        || (first.is_err() && needed_bytes == 0)
        || windows::core::Error::from_win32() != ERROR_INSUFFICIENT_BUFFER.into()
            && needed_bytes == 0
    {
        return fallback_core_counts();
    }

    let word_count = (needed_bytes as usize).div_ceil(std::mem::size_of::<u64>());
    let mut aligned_buf = vec![0u64; word_count];
    let buf_bytes_len = aligned_buf.len() * std::mem::size_of::<u64>();
    // SAFETY: `aligned_buf` is 8-byte aligned and holds at least `needed_bytes` bytes;
    // `GetLogicalProcessorInformationEx` writes variable-length entries sequentially.
    let res = unsafe {
        GetLogicalProcessorInformationEx(
            RelationProcessorCore,
            Some(
                aligned_buf
                    .as_mut_ptr()
                    .cast::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>(),
            ),
            &raw mut needed_bytes,
        )
    };

    if res.is_err() {
        return fallback_core_counts();
    }

    let mut physical = 0u32;
    let mut logical = 0u32;
    let mut offset = 0usize;
    let limit = (needed_bytes as usize).min(buf_bytes_len);
    let base_ptr = aligned_buf.as_ptr().cast::<u8>();

    // Header of `SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX` is `(Relationship: i32, Size: u32)` = 8 bytes.
    // Individual `RelationProcessorCore` entries are smaller than the full tagged union size, so we must
    // bound-check against `entry_size`, NOT `size_of::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>()`.
    let header_size = 8usize;
    let proc_rel_size =
        std::mem::size_of::<windows::Win32::System::SystemInformation::PROCESSOR_RELATIONSHIP>();

    while offset + header_size <= limit {
        // SAFETY: `offset + 8 <= limit`; reads the leading `(Relationship, Size)` header unaligned.
        let relationship = unsafe { base_ptr.add(offset).cast::<i32>().read_unaligned() };
        // SAFETY: `offset + 8 <= limit`; reads `Size` at offset + 4 unaligned.
        let entry_size =
            unsafe { base_ptr.add(offset + 4).cast::<u32>().read_unaligned() } as usize;
        if entry_size < header_size || offset + entry_size > limit {
            break;
        }
        if relationship == RelationProcessorCore.0 && entry_size >= header_size + proc_rel_size {
            physical = physical.saturating_add(1);
            // SAFETY: `offset + header_size + proc_rel_size <= limit`; reads `PROCESSOR_RELATIONSHIP`.
            let proc = unsafe {
                base_ptr
                    .add(offset + header_size)
                    .cast::<windows::Win32::System::SystemInformation::PROCESSOR_RELATIONSHIP>()
                    .read_unaligned()
            };
            let mask = proc.GroupMask[0].Mask;
            logical = logical.saturating_add(mask.count_ones());
        }
        offset += entry_size;
    }

    if physical == 0 || logical == 0 {
        let mut sys_info = SYSTEM_INFO::default();
        // SAFETY: `sys_info` is a valid mutable stack struct.
        unsafe { GetSystemInfo(&raw mut sys_info) };
        let count = sys_info.dwNumberOfProcessors.max(1);
        return (count, count);
    }

    (physical, logical)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn fallback_core_counts() -> (u32, u32) {
    use windows::Win32::System::SystemInformation::{GetSystemInfo, SYSTEM_INFO};

    let mut sys_info = SYSTEM_INFO::default();
    // SAFETY: `sys_info` is a valid mutable stack struct.
    unsafe { GetSystemInfo(&raw mut sys_info) };
    let count = sys_info.dwNumberOfProcessors.max(1);
    (count, count)
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn query_total_ram_mb() -> Result<u64, CollectorError> {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    #[allow(clippy::cast_possible_truncation)]
    let mut status = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };

    // SAFETY: `status` has `dwLength` initialized to `size_of::<MEMORYSTATUSEX>()`.
    unsafe { GlobalMemoryStatusEx(&raw mut status) }.map_err(|e| CollectorError::Win32 {
        api: "GlobalMemoryStatusEx",
        message: e.to_string(),
    })?;

    Ok(status.ullTotalPhys / (1024 * 1024))
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn enumerate_dxgi_gpus() -> Vec<GpuAdapterInfo> {
    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
    };

    // SAFETY: Standard COM factory creation with no external pointer invariants.
    let Ok(factory) = (unsafe { CreateDXGIFactory1::<IDXGIFactory1>() }) else {
        return Vec::new();
    };

    let mut gpus = Vec::new();
    let mut idx = 0u32;

    loop {
        // SAFETY: `factory` is a valid COM interface pointer returned by `CreateDXGIFactory1`.
        let Ok(adapter) = (unsafe { factory.EnumAdapters1(idx) }) else {
            break;
        };
        idx = idx.saturating_add(1);

        // SAFETY: `adapter` is a valid `IDXGIAdapter1` COM interface.
        let Ok(desc) = (unsafe { adapter.GetDesc1() }) else {
            continue;
        };

        // Skip Microsoft Basic Render Driver (software rasterizer).
        #[allow(clippy::cast_sign_loss)]
        if (desc.Flags & (DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32)) != 0 {
            continue;
        }

        let nul_pos = desc
            .Description
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(desc.Description.len());
        let name = String::from_utf16_lossy(&desc.Description[..nul_pos])
            .trim()
            .to_owned();

        let vram_mb = (desc.DedicatedVideoMemory as u64) / (1024 * 1024);
        let shared_mb = (desc.SharedSystemMemory as u64) / (1024 * 1024);
        let (is_uma, is_discrete) = classify_gpu_uma_discrete(desc.VendorId, vram_mb, shared_mb);
        let pci_bus_id = format_adapter_luid(desc.AdapterLuid.HighPart, desc.AdapterLuid.LowPart);

        gpus.push(GpuAdapterInfo {
            name: if name.is_empty() {
                "Unknown GPU".to_owned()
            } else {
                name
            },
            pci_bus_id,
            vram_mb,
            is_uma,
            is_discrete,
        });
    }

    gpus
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn query_primary_display_mode() -> (Option<u32>, Option<u32>, Option<u32>) {
    use windows::Win32::Graphics::Gdi::{DEVMODEW, ENUM_CURRENT_SETTINGS, EnumDisplaySettingsW};
    use windows::core::PCWSTR;

    #[allow(clippy::cast_possible_truncation)]
    let mut mode = DEVMODEW {
        dmSize: std::mem::size_of::<DEVMODEW>() as u16,
        ..Default::default()
    };

    // SAFETY: `mode.dmSize` is properly initialized and `PCWSTR::null()` selects the primary display.
    let ok = unsafe { EnumDisplaySettingsW(PCWSTR::null(), ENUM_CURRENT_SETTINGS, &raw mut mode) };
    if !ok.as_bool() {
        return (None, None, None);
    }

    let width = (mode.dmPelsWidth > 0).then_some(mode.dmPelsWidth);
    let height = (mode.dmPelsHeight > 0).then_some(mode.dmPelsHeight);
    let refresh = (mode.dmDisplayFrequency > 1).then_some(mode.dmDisplayFrequency);
    (width, height, refresh)
}

#[cfg(windows)]
#[allow(unsafe_code)]
struct OwnedWinHandle(windows::Win32::Foundation::HANDLE);

#[cfg(windows)]
#[allow(unsafe_code)]
impl Drop for OwnedWinHandle {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;

        if !self.0.is_invalid() {
            // SAFETY: Handle is uniquely owned by `OwnedWinHandle` and closed once on drop.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn probe_disk_type(game_path: Option<&Path>) -> DiskType {
    use std::ffi::OsStr;
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::Storage::FileSystem::{
        CreateFileW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
    };
    use windows::Win32::System::IO::DeviceIoControl;
    use windows::Win32::System::Ioctl::{
        DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, PropertyStandardQuery,
        STORAGE_ADAPTER_DESCRIPTOR, STORAGE_PROPERTY_QUERY, StorageAdapterProperty,
        StorageDeviceSeekPenaltyProperty,
    };
    use windows::core::PCWSTR;

    // Windows `winioctl.h` `STORAGE_BUS_TYPE::BusTypeNvme` (= 0x11 = 17).
    const STORAGE_BUS_TYPE_NVME: u8 = 17;

    let drive_letter = extract_drive_letter(game_path).or_else(|| {
        std::env::current_exe()
            .ok()
            .and_then(|p| extract_drive_letter(Some(p.as_path())))
    });

    let Some(letter) = drive_letter else {
        return DiskType::Unknown;
    };

    let volume_path = format!(r"\\.\{letter}:");
    let wide: Vec<u16> = OsStr::new(&volume_path)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();

    // SAFETY: `wide` is null-terminated UTF-16; `dwDesiredAccess = 0` performs metadata-only query.
    let handle = unsafe {
        CreateFileW(
            PCWSTR::from_raw(wide.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
    };
    let Ok(raw_handle) = handle else {
        return DiskType::Unknown;
    };
    let owned = OwnedWinHandle(raw_handle);

    // 1. Check storage bus type for NVMe.
    let adapter_query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageAdapterProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut adapter_desc = STORAGE_ADAPTER_DESCRIPTOR::default();
    let mut returned = 0u32;

    #[allow(clippy::cast_possible_truncation)]
    // SAFETY: Input/output pointers reference valid stack structs with matching byte sizes.
    let bus_ok = unsafe {
        DeviceIoControl(
            owned.0,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const adapter_query).cast()),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some((&raw mut adapter_desc).cast()),
            std::mem::size_of::<STORAGE_ADAPTER_DESCRIPTOR>() as u32,
            Some(&raw mut returned),
            None,
        )
    };
    if bus_ok.is_ok() && adapter_desc.BusType == STORAGE_BUS_TYPE_NVME {
        return DiskType::NvmeSsd;
    }

    // 2. Check nominal seek penalty to distinguish SATA SSD vs mechanical HDD.
    let seek_query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    let mut seek_desc = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    returned = 0;

    #[allow(clippy::cast_possible_truncation)]
    // SAFETY: Input/output pointers reference valid stack structs with matching byte sizes.
    let seek_ok = unsafe {
        DeviceIoControl(
            owned.0,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&raw const seek_query).cast()),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some((&raw mut seek_desc).cast()),
            std::mem::size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32,
            Some(&raw mut returned),
            None,
        )
    };
    if seek_ok.is_ok() {
        return if seek_desc.IncursSeekPenalty {
            DiskType::Hdd
        } else {
            DiskType::SataSsd
        };
    }

    DiskType::Unknown
}

#[cfg(windows)]
fn extract_drive_letter(path: Option<&Path>) -> Option<char> {
    let text = path?.to_str()?;
    let bytes = text.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some((bytes[0] as char).to_ascii_uppercase())
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_uma_classification_handles_igpu_apu_and_dgpu() {
        assert_eq!(classify_gpu_uma_discrete(0x8086, 128, 8192), (true, false));
        assert_eq!(classify_gpu_uma_discrete(0x8086, 8192, 8192), (false, true));
        assert_eq!(classify_gpu_uma_discrete(0x1002, 512, 8192), (true, false));
        assert_eq!(classify_gpu_uma_discrete(0x10DE, 8192, 8192), (false, true));
    }

    #[test]
    fn formats_adapter_luid_cleanly() {
        assert_eq!(
            format_adapter_luid(0, 0x0001_2345),
            "luid:0x00000000_0x00012345"
        );
    }

    #[cfg(windows)]
    #[test]
    fn probe_hardware_returns_valid_sanitized_profile_on_live_host() {
        use std::num::NonZeroU64;
        use whylag_schema::{SCHEMA_VERSION, TargetProcessInfo, TraceHeader, validate_header};

        let hw = probe_hardware(None).expect("hardware probe succeeds on Windows");
        assert_ne!(hw.cpu_model, "");
        assert!(hw.physical_cores >= 1);
        assert!(hw.logical_cores >= hw.physical_cores);
        assert!(hw.total_ram_mb >= 512);

        let header = TraceHeader {
            schema_version: SCHEMA_VERSION,
            collector_version: "0.1.0".to_owned(),
            presentmon_version: None,
            qpc_frequency_hz: NonZeroU64::new(10_000_000).expect("non-zero"),
            hardware: hw,
            target: TargetProcessInfo {
                pid: std::process::id(),
                process_name: "whylag_test.exe".to_owned(),
                display_name: None,
            },
        };
        assert!(validate_header(&header).is_ok());
    }
}
