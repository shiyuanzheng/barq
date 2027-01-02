// Copyright (C) 2026 Barq Contributors
// Adapted from Ray-lea/Argus (https://github.com/Ray-lea/Argus)
// Source commit: 71c9b3f3629536c971ca74f35474febe82596bb8
// Source files:
//   - crates/argus-core/src/hardware/disk.rs
//   - crates/argus-core/src/hardware/disk/discovery.rs
//   - crates/argus-core/src/hardware/disk/volumes.rs
//   - crates/argus-core/src/hardware/disk_details/io.rs
//   - crates/argus-core/src/hardware/disk_details/nvme.rs
// Adaptations (2026-12-31): Ported physical disk discovery, volume capacity
// mapping, per-disk PDH read/write/active sampling, and NVMe SMART / storage
// temperature queries to Barq's hand-written Win32 FFI.
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Per-physical-disk telemetry: model, capacity/usage, read/write/active rates,
//! and NVMe/storage temperature & SMART health (honest `None` when unreadable).

use crate::ffi::{CloseHandle, CreateFileW, DeviceIoControl, HANDLE, INVALID_HANDLE_VALUE, wide};
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::time::{Duration, Instant};

// 80 samples: the 60s chart window plus display lag needs samples older than
// the window's left edge, otherwise the left endpoint saw-tooths every second
// (oldest sample drops exactly at the edge) and the curve jitters there.
const CAP: usize = 80;
const HEALTH_REFRESH: Duration = Duration::from_secs(30);

const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
const IOCTL_DISK_GET_LENGTH_INFO: u32 = 0x0007_405C;
const IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS: u32 = 0x0056_0000;

const STORAGE_DEVICE_PROPERTY: u32 = 0;
const STORAGE_DEVICE_SEEK_PENALTY_PROPERTY: u32 = 7;
const STORAGE_DEVICE_TEMPERATURE_PROPERTY: u32 = 11;
const STORAGE_ADAPTER_PROTOCOL_SPECIFIC_PROPERTY: u32 = 49;
const STORAGE_DEVICE_PROTOCOL_SPECIFIC_PROPERTY: u32 = 50;
const PROPERTY_STANDARD_QUERY: u32 = 0;
const PROTOCOL_TYPE_NVME: u32 = 3;
const NVME_DATA_TYPE_LOG_PAGE: u32 = 2;

#[derive(Clone, Debug, Default)]
pub struct DiskSnapshot {
    pub index: u32,
    pub label: String,
    pub model: String,
    pub bus: &'static str,
    pub is_ssd: Option<bool>,
    pub letters: Vec<String>,
    pub total_bytes: u64,
    pub used_bytes: u64,
    pub read_bps: f32,
    pub write_bps: f32,
    pub active_pct: f32,
    pub temp_c: Option<f32>,
    pub remaining_life_pct: Option<u8>,
    pub available_spare_pct: Option<u8>,
    pub power_on_hours: Option<u64>,
    pub rw_hist: Vec<f32>,
    pub write_hist: Vec<f32>,
}

struct DiskEntry {
    index: u32,
    model: String,
    bus: &'static str,
    is_ssd: Option<bool>,
    letters: Vec<String>,
    total_bytes: u64,
    used_bytes: u64,
    temp_c: Option<f32>,
    remaining_life_pct: Option<u8>,
    available_spare_pct: Option<u8>,
    power_on_hours: Option<u64>,
    c_read: usize,
    c_write: usize,
    c_idle: usize,
    read_bps: f32,
    write_bps: f32,
    active_pct: f32,
    rw_hist: VecDeque<f32>,
    write_hist: VecDeque<f32>,
}

#[repr(C)]
struct PdhFmtCounterValue {
    status: u32,
    _pad: u32,
    val: f64,
}

#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(src: *const u16, ud: usize, q: *mut usize) -> u32;
    fn PdhAddEnglishCounterW(q: usize, path: *const u16, ud: usize, c: *mut usize) -> u32;
    fn PdhCollectQueryData(q: usize) -> u32;
    fn PdhGetFormattedCounterValue(c: usize, fmt: u32, ty: *mut u32, val: *mut c_void) -> u32;
    fn PdhExpandWildCardPathW(
        src: *const u16,
        wild: *const u16,
        list: *mut u16,
        len: *mut u32,
        flags: u32,
    ) -> u32;
}

#[link(name = "kernel32")]
extern "system" {
    fn GetLogicalDriveStringsW(len: u32, buf: *mut u16) -> u32;
    fn GetDiskFreeSpaceExW(
        dir: *const u16,
        free_avail: *mut u64,
        total_bytes: *mut u64,
        total_free: *mut u64,
    ) -> i32;
}

pub struct DiskTracker {
    query: usize,
    pdh_ticks: u32,
    disks: Vec<DiskEntry>,
    last_health_at: Option<Instant>,
    initialized: bool,
}

impl DiskTracker {
    pub fn new() -> Self {
        Self {
            query: 0,
            pdh_ticks: 0,
            disks: Vec::new(),
            last_health_at: None,
            initialized: false,
        }
    }

    pub fn sample(&mut self) -> Vec<DiskSnapshot> {
        if !self.initialized {
            self.initialized = true;
            self.discover_and_attach_pdh();
        }
        if self.last_health_at.map(|t| t.elapsed() >= HEALTH_REFRESH).unwrap_or(true) {
            self.last_health_at = Some(Instant::now());
            self.refresh_volumes_and_health();
        }
        if self.query != 0 && unsafe { PdhCollectQueryData(self.query) } == 0 {
            self.pdh_ticks = self.pdh_ticks.saturating_add(1);
            if self.pdh_ticks >= 2 {
                for d in &mut self.disks {
                    let r = fmt_counter(d.c_read).map(|v| v.max(0.0) as f32).unwrap_or(f32::NAN);
                    let w = fmt_counter(d.c_write).map(|v| v.max(0.0) as f32).unwrap_or(f32::NAN);
                    let act = fmt_counter(d.c_idle)
                        .map(|idle| (100.0 - idle as f32).clamp(0.0, 100.0))
                        .unwrap_or(f32::NAN);
                    d.read_bps = r;
                    d.write_bps = w;
                    d.active_pct = act;
                    let rw = if r.is_finite() && w.is_finite() { r + w } else { f32::NAN };
                    push_cap(&mut d.write_hist, w);
                    push_cap(&mut d.rw_hist, rw);
                }
            }
        }
        self.snapshot()
    }

    pub fn snapshot(&self) -> Vec<DiskSnapshot> {
        self.disks
            .iter()
            .map(|d| {
                let letters_str = if d.letters.is_empty() {
                    String::new()
                } else {
                    format!(" ({})", d.letters.join(" "))
                };
                DiskSnapshot {
                    index: d.index,
                    label: format!("磁盘 {}{}", d.index, letters_str),
                    model: d.model.clone(),
                    bus: d.bus,
                    is_ssd: d.is_ssd,
                    letters: d.letters.clone(),
                    total_bytes: d.total_bytes,
                    used_bytes: d.used_bytes,
                    read_bps: d.read_bps,
                    write_bps: d.write_bps,
                    active_pct: d.active_pct,
                    temp_c: d.temp_c,
                    remaining_life_pct: d.remaining_life_pct,
                    available_spare_pct: d.available_spare_pct,
                    power_on_hours: d.power_on_hours,
                    rw_hist: d.rw_hist.iter().copied().collect(),
                    write_hist: d.write_hist.iter().copied().collect(),
                }
            })
            .collect()
    }

    fn discover_and_attach_pdh(&mut self) {
        let mut q = 0usize;
        if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut q) } == 0 {
            self.query = q;
        }
        // Discover PDH PhysicalDisk instance names (e.g. "0 C:", "1 D:")
        let mut pdh_instances: HashMap<u32, String> = HashMap::new();
        for path in expand_wildcard("\\PhysicalDisk(*)\\Disk Read Bytes/sec") {
            if let Some(inst) = extract_pdh_instance(&path) {
                if inst == "_Total" {
                    continue;
                }
                if let Some(num_str) = inst.split_whitespace().next() {
                    if let Ok(idx) = num_str.parse::<u32>() {
                        pdh_instances.insert(idx, inst.to_string());
                    }
                }
            }
        }

        // Probe PhysicalDrive0..7
        for idx in 0..8u32 {
            let meta = probe_disk_identity(idx);
            let has_pdh = pdh_instances.contains_key(&idx);
            if meta.is_none() && !has_pdh {
                continue;
            }
            let (model, bus, is_ssd, total_bytes) = meta.unwrap_or_else(|| {
                (format!("PhysicalDrive{idx}"), "未知", None, 0)
            });
            let (mut c_read, mut c_write, mut c_idle) = (0usize, 0usize, 0usize);
            if self.query != 0 {
                if let Some(inst) = pdh_instances.get(&idx) {
                    let pr = format!("\\PhysicalDisk({inst})\\Disk Read Bytes/sec");
                    let pw = format!("\\PhysicalDisk({inst})\\Disk Write Bytes/sec");
                    let pi = format!("\\PhysicalDisk({inst})\\% Idle Time");
                    unsafe {
                        let _ = PdhAddEnglishCounterW(self.query, wide(&pr).as_ptr(), 0, &mut c_read);
                        let _ = PdhAddEnglishCounterW(self.query, wide(&pw).as_ptr(), 0, &mut c_write);
                        let _ = PdhAddEnglishCounterW(self.query, wide(&pi).as_ptr(), 0, &mut c_idle);
                    }
                }
            }
            self.disks.push(DiskEntry {
                index: idx,
                model,
                bus,
                is_ssd,
                letters: Vec::new(),
                total_bytes,
                used_bytes: 0,
                temp_c: None,
                remaining_life_pct: None,
                available_spare_pct: None,
                power_on_hours: None,
                c_read,
                c_write,
                c_idle,
                read_bps: f32::NAN,
                write_bps: f32::NAN,
                active_pct: f32::NAN,
                rw_hist: VecDeque::new(),
                write_hist: VecDeque::new(),
            });
        }
    }

    fn refresh_volumes_and_health(&mut self) {
        let vol_map = probe_volume_usage_by_disk();
        for d in &mut self.disks {
            if let Some((letters, used, vol_total)) = vol_map.get(&d.index) {
                d.letters = letters.clone();
                d.used_bytes = *used;
                if d.total_bytes == 0 {
                    d.total_bytes = *vol_total;
                }
            }
            let (temp, life, spare, poh) = probe_disk_health(d.index);
            if temp.is_some() { d.temp_c = temp; }
            if life.is_some() { d.remaining_life_pct = life; }
            if spare.is_some() { d.available_spare_pct = spare; }
            if poh.is_some() { d.power_on_hours = poh; }
        }
    }
}

fn push_cap(dq: &mut VecDeque<f32>, v: f32) {
    if dq.len() == CAP {
        dq.pop_front();
    }
    dq.push_back(v);
}

fn fmt_counter(h: usize) -> Option<f64> {
    if h == 0 {
        return None;
    }
    let mut v = PdhFmtCounterValue { status: 0, _pad: 0, val: 0.0 };
    if unsafe { PdhGetFormattedCounterValue(h, 0x200, std::ptr::null_mut(), &mut v as *mut PdhFmtCounterValue as *mut c_void) } == 0
        && (v.status == 0 || v.status == 1)
    {
        Some(v.val)
    } else {
        None
    }
}

fn expand_wildcard(wild: &str) -> Vec<String> {
    let w = wide(wild);
    let mut len = 0u32;
    unsafe { PdhExpandWildCardPathW(std::ptr::null(), w.as_ptr(), std::ptr::null_mut(), &mut len, 0) };
    if len == 0 {
        return Vec::new();
    }
    let mut buf = vec![0u16; len as usize];
    if unsafe { PdhExpandWildCardPathW(std::ptr::null(), w.as_ptr(), buf.as_mut_ptr(), &mut len, 0) } != 0 {
        return Vec::new();
    }
    buf.split(|&c| c == 0)
        .filter(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

fn extract_pdh_instance(path: &str) -> Option<&str> {
    let start = path.find('(')? + 1;
    let end = path[start..].find(')')? + start;
    Some(&path[start..end])
}

fn open_physical_drive(index: u32, access: u32) -> Option<HANDLE> {
    let path = wide(&format!(r"\\.\PhysicalDrive{index}"));
    let h = unsafe {
        CreateFileW(
            path.as_ptr(),
            access,
            3, // FILE_SHARE_READ | FILE_SHARE_WRITE
            std::ptr::null_mut(),
            3, // OPEN_EXISTING
            0,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        None
    } else {
        Some(h)
    }
}

fn probe_disk_identity(index: u32) -> Option<(String, &'static str, Option<bool>, u64)> {
    // access = 0 (metadata query without requiring admin)
    let h = open_physical_drive(index, 0)?;
    let mut model = String::new();
    let mut bus: &'static str = "未知";

    // StorageDeviceProperty
    let mut q = [0u8; 12];
    q[0..4].copy_from_slice(&STORAGE_DEVICE_PROPERTY.to_le_bytes());
    q[4..8].copy_from_slice(&PROPERTY_STANDARD_QUERY.to_le_bytes());
    let mut out = vec![0u8; 1024];
    let mut ret = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            q.as_ptr() as *mut c_void,
            q.len() as u32,
            out.as_mut_ptr() as *mut c_void,
            out.len() as u32,
            &mut ret,
            std::ptr::null_mut(),
        )
    };
    if ok != 0 && (ret as usize) >= 36 {
        let vendor_off = u32::from_le_bytes(out[12..16].try_into().unwrap()) as usize;
        let prod_off = u32::from_le_bytes(out[16..20].try_into().unwrap()) as usize;
        let bus_code = u32::from_le_bytes(out[28..32].try_into().unwrap());
        bus = match bus_code {
            17 => "NVMe",
            11 => "SATA",
            7 => "USB",
            8 => "RAID",
            10 => "SAS",
            15 => "SD",
            _ => "存储",
        };
        let vendor = read_cstr(&out, vendor_off);
        let prod = read_cstr(&out, prod_off);
        model = if !vendor.is_empty() && !prod.to_ascii_lowercase().starts_with(&vendor.to_ascii_lowercase()) {
            format!("{vendor} {prod}")
        } else {
            prod
        };
    }

    // StorageDeviceSeekPenaltyProperty (SSD vs HDD)
    let mut is_ssd = if bus == "NVMe" { Some(true) } else { None };
    q[0..4].copy_from_slice(&STORAGE_DEVICE_SEEK_PENALTY_PROPERTY.to_le_bytes());
    let mut penalty = [0u8; 16];
    let mut ret2 = 0u32;
    let ok2 = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            q.as_ptr() as *mut c_void,
            q.len() as u32,
            penalty.as_mut_ptr() as *mut c_void,
            penalty.len() as u32,
            &mut ret2,
            std::ptr::null_mut(),
        )
    };
    if ok2 != 0 && ret2 >= 12 {
        is_ssd = Some(penalty[8] == 0);
    }

    // Disk length (requires GENERIC_READ if access=0 fails)
    let mut total_bytes = 0u64;
    let mut ret3 = 0u32;
    let ok3 = unsafe {
        DeviceIoControl(
            h,
            IOCTL_DISK_GET_LENGTH_INFO,
            std::ptr::null_mut(),
            0,
            &mut total_bytes as *mut u64 as *mut c_void,
            8,
            &mut ret3,
            std::ptr::null_mut(),
        )
    };
    unsafe { CloseHandle(h) };
    if ok3 == 0 {
        if let Some(hr) = open_physical_drive(index, 0x8000_0000) {
            let _ = unsafe {
                DeviceIoControl(
                    hr,
                    IOCTL_DISK_GET_LENGTH_INFO,
                    std::ptr::null_mut(),
                    0,
                    &mut total_bytes as *mut u64 as *mut c_void,
                    8,
                    &mut ret3,
                    std::ptr::null_mut(),
                )
            };
            unsafe { CloseHandle(hr) };
        }
    }
    if model.is_empty() {
        model = format!("PhysicalDrive{index}");
    }
    Some((model, bus, is_ssd, total_bytes))
}

fn read_cstr(buf: &[u8], off: usize) -> String {
    if off == 0 || off >= buf.len() {
        return String::new();
    }
    let slice = &buf[off..];
    let end = slice.iter().position(|&b| b == 0).unwrap_or(slice.len());
    String::from_utf8_lossy(&slice[..end]).trim().to_string()
}

/// Probe NVMe SMART / Health Log 02h and fallback StorageDeviceTemperatureProperty.
fn probe_disk_health(index: u32) -> (Option<f32>, Option<u8>, Option<u8>, Option<u64>) {
    // Try GENERIC_READ first (required for NVMe protocol query on Windows), fallback to access 0.
    let h = open_physical_drive(index, 0x8000_0000).or_else(|| open_physical_drive(index, 0));
    let Some(h) = h else {
        return (None, None, None, None);
    };

    // 1) Try NVMe Health Log 02h via StorageAdapterProtocolSpecificProperty (49), then Device (50)
    for prop_id in [
        STORAGE_ADAPTER_PROTOCOL_SPECIFIC_PROPERTY,
        STORAGE_DEVICE_PROTOCOL_SPECIFIC_PROPERTY,
    ] {
        if let Some(log) = query_nvme_health_log(h, prop_id) {
            unsafe { CloseHandle(h) };
            return parse_nvme_health_log(&log);
        }
    }

    // 2) Fallback: StorageDeviceTemperatureProperty (11) for temperature only
    let mut q = [0u8; 12];
    q[0..4].copy_from_slice(&STORAGE_DEVICE_TEMPERATURE_PROPERTY.to_le_bytes());
    q[4..8].copy_from_slice(&PROPERTY_STANDARD_QUERY.to_le_bytes());
    let mut out = vec![0u8; 512];
    let mut ret = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            q.as_ptr() as *mut c_void,
            q.len() as u32,
            out.as_mut_ptr() as *mut c_void,
            out.len() as u32,
            &mut ret,
            std::ptr::null_mut(),
        )
    };
    unsafe { CloseHandle(h) };
    if ok != 0 && (ret as usize) >= 36 {
        // STORAGE_TEMPERATURE_DATA_DESCRIPTOR:
        // header (24 bytes) + TemperatureInfo[0] at offset 24:
        // u16 Index, i16 Temperature (at offset 26)
        let temp_i16 = i16::from_le_bytes([out[26], out[27]]);
        if (-20..=120).contains(&temp_i16) {
            return (Some(temp_i16 as f32), None, None, None);
        }
    }
    (None, None, None, None)
}

fn query_nvme_health_log(h: HANDLE, property_id: u32) -> Option<Vec<u8>> {
    // STORAGE_PROPERTY_QUERY (8 bytes) + STORAGE_PROTOCOL_SPECIFIC_DATA (40 bytes) + 512 bytes payload
    const HEADER_LEN: usize = 8 + 40;
    const LOG_LEN: usize = 512;
    let mut buf = vec![0u8; HEADER_LEN + LOG_LEN];
    buf[0..4].copy_from_slice(&property_id.to_le_bytes());
    buf[4..8].copy_from_slice(&PROPERTY_STANDARD_QUERY.to_le_bytes());
    // STORAGE_PROTOCOL_SPECIFIC_DATA starts at offset 8:
    buf[8..12].copy_from_slice(&PROTOCOL_TYPE_NVME.to_le_bytes()); // ProtocolType
    buf[12..16].copy_from_slice(&NVME_DATA_TYPE_LOG_PAGE.to_le_bytes()); // DataType
    buf[16..20].copy_from_slice(&2u32.to_le_bytes()); // ProtocolDataRequestValue = Log Page 02h
    buf[20..24].copy_from_slice(&0u32.to_le_bytes()); // ProtocolDataRequestSubValue
    buf[24..28].copy_from_slice(&(40u32).to_le_bytes()); // ProtocolDataOffset (from start of STORAGE_PROTOCOL_SPECIFIC_DATA)
    buf[28..32].copy_from_slice(&(LOG_LEN as u32).to_le_bytes()); // ProtocolDataLength

    let mut ret = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_STORAGE_QUERY_PROPERTY,
            buf.as_ptr() as *mut c_void,
            buf.len() as u32,
            buf.as_mut_ptr() as *mut c_void,
            buf.len() as u32,
            &mut ret,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 || (ret as usize) < HEADER_LEN + 144 {
        return None;
    }
    let data_off = u32::from_le_bytes(buf[24..28].try_into().unwrap()) as usize;
    let data_len = u32::from_le_bytes(buf[28..32].try_into().unwrap()) as usize;
    let start = 8 + data_off;
    if data_len < 144 || start + data_len > buf.len() {
        return None;
    }
    Some(buf[start..start + data_len].to_vec())
}

/// Decode NVMe SMART/Health Log Page 02h (per NVMe spec & Argus nvme.rs).
pub fn parse_nvme_health_log(data: &[u8]) -> (Option<f32>, Option<u8>, Option<u8>, Option<u64>) {
    if data.len() < 144 || data.iter().all(|&b| b == 0) {
        return (None, None, None, None);
    }
    let kelvin = u16::from_le_bytes([data[1], data[2]]);
    let temp_c = if kelvin >= 200 && kelvin <= 450 {
        Some((kelvin as f32) - 273.15)
    } else {
        None
    };
    let spare = if data[3] <= 100 { Some(data[3]) } else { None };
    let pct_used = data[5];
    let remaining_life = Some(100u8.saturating_sub(pct_used));
    // Power On Hours: bytes 128..144 (128-bit little-endian; low 64 bits suffice)
    let poh = u64::from_le_bytes(data[128..136].try_into().unwrap());
    let power_on_hours = (poh > 0).then_some(poh);
    (temp_c, remaining_life, spare, power_on_hours)
}

fn probe_volume_usage_by_disk() -> HashMap<u32, (Vec<String>, u64, u64)> {
    let mut map: HashMap<u32, (Vec<String>, u64, u64)> = HashMap::new();
    let mut buf = [0u16; 256];
    let len = unsafe { GetLogicalDriveStringsW(buf.len() as u32, buf.as_mut_ptr()) } as usize;
    if len == 0 || len > buf.len() {
        return map;
    }
    for slice in buf[..len].split(|&c| c == 0).filter(|s| !s.is_empty()) {
        let root = String::from_utf16_lossy(slice);
        let letter = root.trim_end_matches('\\').to_string(); // e.g. "C:"
        if letter.len() < 2 {
            continue;
        }
        let vol_path = wide(&format!(r"\\.\{letter}"));
        let h = unsafe {
            CreateFileW(
                vol_path.as_ptr(),
                0,
                3,
                std::ptr::null_mut(),
                3,
                0,
                std::ptr::null_mut(),
            )
        };
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            continue;
        }
        // VOLUME_DISK_EXTENTS: u32 NumberOfDiskExtents, u32 pad, DISK_EXTENT { u32 DiskNumber, ... }
        let mut ext = [0u8; 64];
        let mut ret = 0u32;
        let ok = unsafe {
            DeviceIoControl(
                h,
                IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
                std::ptr::null_mut(),
                0,
                ext.as_mut_ptr() as *mut c_void,
                ext.len() as u32,
                &mut ret,
                std::ptr::null_mut(),
            )
        };
        unsafe { CloseHandle(h) };
        if ok == 0 || ret < 12 {
            continue;
        }
        let count = u32::from_le_bytes(ext[0..4].try_into().unwrap());
        if count == 0 {
            continue;
        }
        let disk_num = u32::from_le_bytes(ext[8..12].try_into().unwrap());
        let mut avail = 0u64;
        let mut total = 0u64;
        let mut free = 0u64;
        let root_w = wide(&root);
        let (used, tot) = if unsafe { GetDiskFreeSpaceExW(root_w.as_ptr(), &mut avail, &mut total, &mut free) } != 0 {
            (total.saturating_sub(free), total)
        } else {
            (0, 0)
        };
        let entry = map.entry(disk_num).or_insert_with(|| (Vec::new(), 0, 0));
        entry.0.push(letter);
        entry.1 = entry.1.saturating_add(used);
        entry.2 = entry.2.saturating_add(tot);
    }
    map
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_nvme_health_log_page_02h() {
        let mut log = vec![0u8; 512];
        let kelvin: u16 = 315; // ~41.85 C
        log[1..3].copy_from_slice(&kelvin.to_le_bytes());
        log[3] = 100; // 100% available spare
        log[5] = 4; // 4% used -> 96% remaining life
        log[128..136].copy_from_slice(&1234u64.to_le_bytes());
        let (temp, life, spare, poh) = parse_nvme_health_log(&log);
        assert!((temp.unwrap() - 41.85).abs() < 0.1);
        assert_eq!(life, Some(96));
        assert_eq!(spare, Some(100));
        assert_eq!(poh, Some(1234));
    }
}
