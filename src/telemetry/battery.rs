// Copyright (C) 2026 Barq Contributors
// Adapted from Ray-lea/Argus (https://github.com/Ray-lea/Argus)
// Source commit: 71c9b3f3629536c971ca74f35474febe82596bb8
// Source file: crates/argus-core/src/hardware/battery.rs
// Adaptations (2026-12-31): Ported native SetupDi battery device enumeration and
// IOCTL_BATTERY_QUERY_INFORMATION / IOCTL_BATTERY_QUERY_STATUS queries to Barq's
// hand-written Win32 FFI, preserving ThinkBook EnergyDrv charge limit integration.
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Native Windows battery telemetry via IOCTL_BATTERY_QUERY_*.

use crate::ffi::{CloseHandle, CreateFileW, DeviceIoControl, HANDLE, INVALID_HANDLE_VALUE};
use std::ffi::c_void;
use std::mem::size_of;

#[derive(Clone, Debug, Default)]
pub struct BatteryTelemetry {
    pub present: bool,
    pub name: String,
    pub manufacturer: String,
    pub chemistry: String,
    pub designed_mwh: Option<u32>,
    pub full_mwh: Option<u32>,
    pub remaining_mwh: Option<u32>,
    pub cycle_count: Option<u32>,
    pub voltage_mv: Option<u32>,
    /// Positive = charging, negative = discharging, in milliwatts.
    pub rate_mw: Option<i32>,
    /// Battery temperature in Celsius (BatteryTemperature level=2, tenths of Kelvin).
    pub temp_c: Option<f32>,
    /// Battery manufacture date (YYYY-MM-DD).
    pub manufacture_date: Option<String>,
    /// Battery first-use date from Lenovo EnergyDrv (YYYY-MM-DD), if available.
    pub first_use_date: Option<String>,
    pub power_state: u32,
}

impl BatteryTelemetry {
    pub fn health_pct(&self) -> Option<f32> {
        match (self.full_mwh, self.designed_mwh) {
            (Some(f), Some(d)) if d > 0 => Some((f as f64 / d as f64 * 100.0) as f32),
            _ => None,
        }
    }

    pub fn watts(&self) -> Option<f32> {
        self.rate_mw.map(|mw| mw as f32 / 1000.0)
    }

    pub fn is_charging(&self) -> bool {
        (self.power_state & BATTERY_CHARGING) != 0
    }

    pub fn is_discharging(&self) -> bool {
        (self.power_state & BATTERY_DISCHARGING) != 0
    }

    pub fn is_power_online(&self) -> bool {
        (self.power_state & BATTERY_POWER_ON_LINE) != 0
    }
}

const BATTERY_POWER_ON_LINE: u32 = 0x0000_0001;
const BATTERY_DISCHARGING: u32 = 0x0000_0002;
const BATTERY_CHARGING: u32 = 0x0000_0004;
const BATTERY_CAPACITY_RELATIVE: u32 = 0x4000_0000;
const BATTERY_UNKNOWN_CAPACITY: u32 = 0xFFFF_FFFF;
const BATTERY_UNKNOWN_VOLTAGE: u32 = 0xFFFF_FFFF;
const BATTERY_UNKNOWN_RATE: u32 = 0x8000_0000;

const IOCTL_BATTERY_QUERY_TAG: u32 = 0x0029_4040;
const IOCTL_BATTERY_QUERY_INFORMATION: u32 = 0x0029_4044;
const IOCTL_BATTERY_QUERY_STATUS: u32 = 0x0029_404C;

const DIGCF_PRESENT: u32 = 0x0000_0002;
const DIGCF_DEVICEINTERFACE: u32 = 0x0000_0010;
const GENERIC_READ: u32 = 0x8000_0000;
const GENERIC_WRITE: u32 = 0x4000_0000;
const FILE_SHARE_READ: u32 = 1;
const FILE_SHARE_WRITE: u32 = 2;
const OPEN_EXISTING: u32 = 3;
const FILE_ATTRIBUTE_NORMAL: u32 = 0x80;

#[repr(C)]
pub(crate) struct GUID {
    d1: u32,
    d2: u16,
    d3: u16,
    d4: [u8; 8],
}

// {72631E54-78A4-11D0-BCF7-00AA00B7B32A}
const GUID_DEVICE_BATTERY: GUID = GUID {
    d1: 0x7263_1E54,
    d2: 0x78A4,
    d3: 0x11D0,
    d4: [0xBC, 0xF7, 0x00, 0xAA, 0x00, 0xB7, 0xB3, 0x2A],
};

#[repr(C)]
struct SpDeviceInterfaceData {
    cb_size: u32,
    interface_class_guid: GUID,
    flags: u32,
    reserved: usize,
}

#[repr(C)]
struct BatteryQueryInformation {
    battery_tag: u32,
    information_level: u32,
    at_rate: i32,
}

#[repr(C)]
#[derive(Default)]
struct BatteryInformation {
    capabilities: u32,
    technology: u8,
    reserved: [u8; 3],
    chemistry: [u8; 4],
    designed_capacity: u32,
    full_charged_capacity: u32,
    default_alert1: u32,
    default_alert2: u32,
    critical_bias: u32,
    cycle_count: u32,
}

#[repr(C)]
#[derive(Default)]
struct BatteryManufactureDate {
    day: u8,
    month: u8,
    year: u16,
}

#[repr(C)]
struct BatteryWaitStatus {
    battery_tag: u32,
    timeout: u32,
    power_state: u32,
    low_capacity: u32,
    high_capacity: u32,
}

#[repr(C)]
#[derive(Default)]
struct BatteryStatus {
    power_state: u32,
    capacity: u32,
    voltage: u32,
    rate: i32,
}

#[link(name = "setupapi")]
extern "system" {
    fn SetupDiGetClassDevsW(
        class_guid: *const GUID,
        enumerator: *const u16,
        hwnd_parent: HANDLE,
        flags: u32,
    ) -> HANDLE;
    fn SetupDiEnumDeviceInterfaces(
        dev_info_set: HANDLE,
        dev_info_data: *const c_void,
        interface_class_guid: *const GUID,
        member_index: u32,
        dev_interface_data: *mut SpDeviceInterfaceData,
    ) -> i32;
    fn SetupDiGetDeviceInterfaceDetailW(
        dev_info_set: HANDLE,
        dev_interface_data: *const SpDeviceInterfaceData,
        dev_interface_detail_data: *mut c_void,
        dev_interface_detail_data_size: u32,
        required_size: *mut u32,
        dev_info_data: *mut c_void,
    ) -> i32;
    fn SetupDiDestroyDeviceInfoList(dev_info_set: HANDLE) -> i32;
}

fn ioctl_pod<In, Out>(h: HANDLE, code: u32, inp: &In, out: &mut Out) -> Option<u32> {
    let mut returned = 0u32;
    let ok = unsafe {
        DeviceIoControl(
            h,
            code,
            inp as *const In as *mut c_void,
            size_of::<In>() as u32,
            out as *mut Out as *mut c_void,
            size_of::<Out>() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok != 0 { Some(returned) } else { None }
}

fn query_string(h: HANDLE, tag: u32, level: u32) -> String {
    let q = BatteryQueryInformation {
        battery_tag: tag,
        information_level: level,
        at_rate: 0,
    };
    let mut buf = [0u16; 128];
    match ioctl_pod(h, IOCTL_BATTERY_QUERY_INFORMATION, &q, &mut buf) {
        Some(bytes) => {
            let len = (bytes as usize / 2).min(buf.len());
            let end = buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
            String::from_utf16_lossy(&buf[..end]).trim().to_string()
        }
        None => String::new(),
    }
}

fn first_battery_path() -> Option<Vec<u16>> {
    unsafe {
        let set = SetupDiGetClassDevsW(
            &GUID_DEVICE_BATTERY,
            std::ptr::null(),
            std::ptr::null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        );
        if set == INVALID_HANDLE_VALUE || set.is_null() {
            return None;
        }
        let mut found = None;
        for index in 0..4 {
            let mut iface = SpDeviceInterfaceData {
                cb_size: size_of::<SpDeviceInterfaceData>() as u32,
                interface_class_guid: GUID { d1: 0, d2: 0, d3: 0, d4: [0; 8] },
                flags: 0,
                reserved: 0,
            };
            if SetupDiEnumDeviceInterfaces(set, std::ptr::null(), &GUID_DEVICE_BATTERY, index, &mut iface) == 0 {
                break;
            }
            let mut needed = 0u32;
            SetupDiGetDeviceInterfaceDetailW(set, &iface, std::ptr::null_mut(), 0, &mut needed, std::ptr::null_mut());
            if needed <= 4 || needed > 4096 {
                continue;
            }
            // Align buffer to 8 bytes; cbSize for SP_DEVICE_INTERFACE_DETAIL_DATA_W on x64 is 8.
            let mut buf = vec![0u64; (needed as usize + 7) / 8];
            let ptr = buf.as_mut_ptr() as *mut u8;
            let cb_size: u32 = if size_of::<usize>() == 8 { 8 } else { 6 };
            *(ptr as *mut u32) = cb_size;
            if SetupDiGetDeviceInterfaceDetailW(set, &iface, ptr as *mut c_void, needed, std::ptr::null_mut(), std::ptr::null_mut()) != 0 {
                let wptr = ptr.add(4) as *const u16;
                let max_w = (needed as usize - 4) / 2;
                let mut path = Vec::new();
                for i in 0..max_w {
                    let ch = *wptr.add(i);
                    path.push(ch);
                    if ch == 0 {
                        break;
                    }
                }
                if path.last() != Some(&0) {
                    path.push(0);
                }
                found = Some(path);
                break;
            }
        }
        SetupDiDestroyDeviceInfoList(set);
        found
    }
}

/// Probe primary battery info & live status via native Windows battery IOCTLs.
pub fn sample_battery() -> BatteryTelemetry {
    let Some(path) = first_battery_path() else {
        return BatteryTelemetry::default();
    };
    let h = unsafe {
        CreateFileW(
            path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return BatteryTelemetry::default();
    }
    let out = read_from_handle(h);
    unsafe { CloseHandle(h) };
    out
}

fn read_from_handle(h: HANDLE) -> BatteryTelemetry {
    let wait_tag = 0u32;
    let mut tag = 0u32;
    if ioctl_pod(h, IOCTL_BATTERY_QUERY_TAG, &wait_tag, &mut tag).is_none() || tag == 0 {
        return BatteryTelemetry::default();
    }

    let mut info = BatteryInformation::default();
    let q_info = BatteryQueryInformation {
        battery_tag: tag,
        information_level: 0, // BatteryInformation
        at_rate: 0,
    };
    if ioctl_pod(h, IOCTL_BATTERY_QUERY_INFORMATION, &q_info, &mut info).is_none() {
        return BatteryTelemetry::default();
    }

    let relative = (info.capabilities & BATTERY_CAPACITY_RELATIVE) != 0;
    let mwh = |v: u32| (!relative && v != 0 && v != BATTERY_UNKNOWN_CAPACITY).then_some(v);

    let mut st = BatteryStatus::default();
    let wait_st = BatteryWaitStatus {
        battery_tag: tag,
        timeout: 0,
        power_state: 0,
        low_capacity: 0,
        high_capacity: 0,
    };
    let st_ok = ioctl_pod(h, IOCTL_BATTERY_QUERY_STATUS, &wait_st, &mut st).is_some();

    let chemistry = String::from_utf8_lossy(&info.chemistry)
        .trim_matches(['\0', ' '])
        .to_string();

    // BatteryTemperature (level = 2): returns ULONG in tenths of Kelvin.
    let mut raw_temp_dk = 0u32;
    let q_temp = BatteryQueryInformation {
        battery_tag: tag,
        information_level: 2,
        at_rate: 0,
    };
    let temp_c = ioctl_pod(h, IOCTL_BATTERY_QUERY_INFORMATION, &q_temp, &mut raw_temp_dk)
        .and_then(|_| {
            let c = raw_temp_dk as f32 / 10.0 - 273.15;
            if (-20.0..=110.0).contains(&c) { Some(c) } else { None }
        });

    // BatteryManufactureDate (level = 5): { day: u8, month: u8, year: u16 }.
    let mut mfg = BatteryManufactureDate::default();
    let q_mfg = BatteryQueryInformation {
        battery_tag: tag,
        information_level: 5,
        at_rate: 0,
    };
    let manufacture_date = ioctl_pod(h, IOCTL_BATTERY_QUERY_INFORMATION, &q_mfg, &mut mfg)
        .and_then(|_| {
            if (2000..=2099).contains(&mfg.year)
                && (1..=12).contains(&mfg.month)
                && (1..=31).contains(&mfg.day)
            {
                Some(format!("{:04}-{:02}-{:02}", mfg.year, mfg.month, mfg.day))
            } else {
                None
            }
        });

    // Standard Windows IOCTL_BATTERY_QUERY_INFORMATION level=2/5 often returns
    // unsupported on ThinkBook EC; fall back to read-only Lenovo EnergyDrv
    // LENOVO_BATTERY_INFORMATION (IOCTL 0x8310_2138) when missing.
    let (ext_temp, ext_mfg, ext_first) = if temp_c.is_none() || manufacture_date.is_none() {
        probe_lenovo_battery_ext()
    } else {
        (None, None, None)
    };

    BatteryTelemetry {
        present: true,
        name: query_string(h, tag, 4),         // BatteryDeviceName
        manufacturer: query_string(h, tag, 6), // BatteryManufactureName
        chemistry,
        designed_mwh: mwh(info.designed_capacity),
        full_mwh: mwh(info.full_charged_capacity),
        remaining_mwh: if st_ok { mwh(st.capacity) } else { None },
        cycle_count: (info.cycle_count > 0).then_some(info.cycle_count),
        voltage_mv: if st_ok && st.voltage != 0 && st.voltage != BATTERY_UNKNOWN_VOLTAGE {
            Some(st.voltage)
        } else {
            None
        },
        rate_mw: if st_ok && (st.rate as u32) != BATTERY_UNKNOWN_RATE {
            Some(st.rate)
        } else {
            None
        },
        temp_c: temp_c.or(ext_temp),
        manufacture_date: manufacture_date.or(ext_mfg),
        first_use_date: ext_first,
        power_state: if st_ok { st.power_state } else { 0 },
    }
}

/// Read-only query to Lenovo `\\.\EnergyDrv` (IOCTL `0x8310_2138`,
/// `LENOVO_BATTERY_INFORMATION`, packed byte offsets: 13=temp 0.1K,
/// 15=manufacture date SMBus, 17=first-use date SMBus).
/// Strictly bounds-checked; returns `(None, None, None)` if driver is absent
/// or bytes fail plausibility checks.
fn probe_lenovo_battery_ext() -> (Option<f32>, Option<String>, Option<String>) {
    const IOCTL_LENOVO_BATTERY_INFO: u32 = 0x8310_2138;
    let dev_path: Vec<u16> = "\\\\.\\EnergyDrv\0".encode_utf16().collect();
    let h = unsafe {
        CreateFileW(
            dev_path.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            FILE_ATTRIBUTE_NORMAL,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        return (None, None, None);
    }

    let mut out = [0u8; 64];
    let mut returned = 0u32;
    let in_val: u32 = 0;
    let mut ok = unsafe {
        DeviceIoControl(
            h,
            IOCTL_LENOVO_BATTERY_INFO,
            &in_val as *const u32 as *mut c_void,
            size_of::<u32>() as u32,
            out.as_mut_ptr() as *mut c_void,
            out.len() as u32,
            &mut returned,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 || returned < 19 {
        returned = 0;
        ok = unsafe {
            DeviceIoControl(
                h,
                IOCTL_LENOVO_BATTERY_INFO,
                std::ptr::null_mut(),
                0,
                out.as_mut_ptr() as *mut c_void,
                out.len() as u32,
                &mut returned,
                std::ptr::null_mut(),
            )
        };
    }
    unsafe { CloseHandle(h) };
    if ok == 0 || returned < 19 {
        return (None, None, None);
    }

    let raw_temp = u16::from_le_bytes([out[13], out[14]]);
    let temp_c = if raw_temp > 0 {
        let c = raw_temp as f32 / 10.0 - 273.15;
        if (0.0..=85.0).contains(&c) {
            Some(c)
        } else {
            None
        }
    } else {
        None
    };

    let decode_smbus_date = |lo: u8, hi: u8| -> Option<String> {
        let raw = u16::from_le_bytes([lo, hi]);
        if raw == 0 || raw == 0xFFFF {
            return None;
        }
        let year = 1980 + (raw >> 9);
        let month = (raw >> 5) & 0x0F;
        let day = raw & 0x1F;
        if (2015..=2035).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day) {
            Some(format!("{year:04}-{month:02}-{day:02}"))
        } else {
            None
        }
    };

    let mfg = decode_smbus_date(out[15], out[16]);
    let first_use = decode_smbus_date(out[17], out[18]);
    (temp_c, mfg, first_use)
}

/// Update session battery min/max power extremes while rejecting non-finite
/// values, physically implausible readings (`|w| > 150W` or outside laptop
/// `-55..=110W`), and single-tick EC/SMBus transient spikes (`|w - prev| > 20W`).
pub fn update_battery_power_extremes(
    min_w: &mut Option<f32>,
    max_w: &mut Option<f32>,
    last_w: &mut Option<f32>,
    sample_w: f32,
) {
    if !sample_w.is_finite() || sample_w.abs() > 150.0 {
        return;
    }
    if !(-55.0..=110.0).contains(&sample_w) {
        return;
    }
    if let Some(prev) = *last_w {
        if (sample_w - prev).abs() <= 20.0 {
            *min_w = Some(min_w.map_or(sample_w, |m| m.min(sample_w)));
            *max_w = Some(max_w.map_or(sample_w, |m| m.max(sample_w)));
        }
    }
    *last_w = Some(sample_w);
}

#[cfg(test)]
mod tests {
    use super::update_battery_power_extremes;

    #[test]
    fn battery_power_extremes_filter_nan_outliers_and_spikes() {
        let mut min_w = None;
        let mut max_w = None;
        let mut last_w = None;

        // Non-finite and physically implausible readings are ignored
        update_battery_power_extremes(&mut min_w, &mut max_w, &mut last_w, f32::NAN);
        update_battery_power_extremes(&mut min_w, &mut max_w, &mut last_w, f32::INFINITY);
        update_battery_power_extremes(&mut min_w, &mut max_w, &mut last_w, -200.0);
        update_battery_power_extremes(&mut min_w, &mut max_w, &mut last_w, 180.0);
        assert_eq!(min_w, None);
        assert_eq!(max_w, None);

        // First plausible sample seeds continuity; second corroborates
        update_battery_power_extremes(&mut min_w, &mut max_w, &mut last_w, -12.0);
        update_battery_power_extremes(&mut min_w, &mut max_w, &mut last_w, -14.5);
        assert_eq!(min_w, Some(-14.5));
        assert_eq!(max_w, Some(-14.5));

        // Single-tick transient glitch (-60.5W out of laptop range, and -42W sudden jump)
        update_battery_power_extremes(&mut min_w, &mut max_w, &mut last_w, -60.5);
        update_battery_power_extremes(&mut min_w, &mut max_w, &mut last_w, -42.0);
        assert_eq!(min_w, Some(-14.5));
        assert_eq!(max_w, Some(-14.5));

        // Return to normal charging corroborated over 2 ticks
        update_battery_power_extremes(&mut min_w, &mut max_w, &mut last_w, 28.0);
        update_battery_power_extremes(&mut min_w, &mut max_w, &mut last_w, 30.5);
        assert_eq!(min_w, Some(-14.5));
        assert_eq!(max_w, Some(30.5));
    }
}
