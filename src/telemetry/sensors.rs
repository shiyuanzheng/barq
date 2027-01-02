// Copyright (C) 2026 Barq Contributors
// Adapted from Ray-lea/Argus (https://github.com/Ray-lea/Argus)
// Source commit: 71c9b3f3629536c971ca74f35474febe82596bb8
// Source files:
//   - crates/argus-core/src/hardware/sensors.rs
//   - crates/argus-core/src/hardware/sensors/energy.rs
//   - crates/argus-core/src/hardware/kernel_sensors.rs
// Adaptations (2026-12-31): Adapted PawnIO driver presence/authorization status
// detection, Intel MSR core VID decoding (IA32_PERF_STATUS 0x198), and 60s
// thermal/power history ring with range summaries for Barq's pawnio-rs runtime.
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Kernel sensor status (PawnIO) and 60-second CPU temperature/power history.

use crate::ffi::{CloseHandle, CreateFileW, INVALID_HANDLE_VALUE, wide};
use std::collections::VecDeque;

// 80 samples: the 60s chart window plus display lag needs samples older than
// the window's left edge, otherwise the left endpoint saw-tooths every second
// (oldest sample drops exactly at the edge) and the curve jitters there.
const CAP: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PawnIoStatus {
    /// Active and delivering readings.
    Active,
    /// Driver installed/present, awaiting user authorization or elevation.
    NeedsAuth,
    /// PawnIO driver not installed on this machine.
    NotInstalled,
    /// Runtime read failures triggered auto-disable.
    Error,
}

impl PawnIoStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::Active => "运行中",
            Self::NeedsAuth => "未授权",
            Self::NotInstalled => "未安装驱动",
            Self::Error => "读取异常",
        }
    }
}

/// Probe whether `\\.\PawnIO` device exists without opening it for I/O or failing silently.
pub fn probe_pawnio_driver_present() -> bool {
    let path = wide(r"\\.\PawnIO");
    let h = unsafe {
        CreateFileW(
            path.as_ptr(),
            0, // FILE_READ_ATTRIBUTES / metadata only
            3,
            std::ptr::null_mut(),
            3,
            0,
            std::ptr::null_mut(),
        )
    };
    if h != INVALID_HANDLE_VALUE && !h.is_null() {
        unsafe { CloseHandle(h) };
        return true;
    }
    // ERROR_ACCESS_DENIED (5) means the driver device DOES exist, just needs admin/auth!
    crate::ffi::last_err() == 5
}

/// Decode Intel core VID voltage from `IA32_PERF_STATUS` (MSR `0x198`) bits 47:32.
/// Per Intel SDM & Argus sensors.rs: `voltage = raw_vid / 8192.0`.
pub fn decode_intel_core_vid(msr_198: u64) -> Option<f32> {
    let raw = ((msr_198 >> 32) & 0xFFFF) as u16;
    if raw == 0 {
        return None;
    }
    let v = raw as f32 / 8192.0;
    (0.3..=2.0).contains(&v).then_some(v)
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct PowerLimits {
    pub pl1_w: Option<f32>,
    pub pl2_w: Option<f32>,
    pub tau_s: Option<f32>,
    pub locked: bool,
    pub throttle_reasons: Vec<&'static str>,
}

/// Decode Intel `MSR_PKG_POWER_LIMIT` (0x610) with `MSR_RAPL_POWER_UNIT` (0x606).
pub fn decode_pkg_power_limit(msr_610: u64, msr_606: u64) -> PowerLimits {
    let power_unit = 0.5f64.powi((msr_606 & 0xF) as i32);
    let time_unit = 0.5f64.powi(((msr_606 >> 16) & 0xF) as i32);

    let pl1_raw = (msr_610 & 0x7FFF) as f64 * power_unit;
    let pl1_w = (pl1_raw > 0.0 && pl1_raw < 500.0).then_some(pl1_raw as f32);

    let y = ((msr_610 >> 17) & 0x1F) as i32;
    let z = ((msr_610 >> 22) & 0x3) as f64;
    let tau = 2.0f64.powi(y) * (1.0 + z / 4.0) * time_unit;
    let tau_s = (tau.is_finite() && tau > 0.0 && tau <= 1000.0).then_some(tau as f32);

    let pl2_raw = ((msr_610 >> 32) & 0x7FFF) as f64 * power_unit;
    let pl2_w = (pl2_raw > 0.0 && pl2_raw < 500.0).then_some(pl2_raw as f32);

    let locked = ((msr_610 >> 63) & 1) != 0;

    PowerLimits {
        pl1_w,
        pl2_w,
        tau_s,
        locked,
        throttle_reasons: Vec::new(),
    }
}

/// Decode active throttling / limit reasons from `IA32_PACKAGE_THERM_STATUS` (0x1B1)
/// and `MSR_PERF_LIMIT_REASONS` (0x64F, status bits 15:0).
pub fn decode_throttle_reasons(msr_1b1: Option<u64>, msr_64f: Option<u64>) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    let mut push_uniq = |label: &'static str| {
        if !out.contains(&label) {
            out.push(label);
        }
    };
    if let Some(v) = msr_1b1 {
        if (v & (1 << 0)) != 0 {
            push_uniq("温度限频");
        }
        if (v & (1 << 2)) != 0 {
            push_uniq("PROCHOT");
        }
        if (v & (1 << 10)) != 0 {
            push_uniq("功耗上限");
        }
    }
    if let Some(v) = msr_64f {
        if (v & (1 << 0)) != 0 {
            push_uniq("PROCHOT");
        }
        if (v & (1 << 1)) != 0 {
            push_uniq("温度限频");
        }
        if (v & (1 << 6)) != 0 {
            push_uniq("VR 过热");
        }
        if (v & (1 << 10)) != 0 {
            push_uniq("功耗上限");
        }
        if (v & (1 << 11)) != 0 {
            push_uniq("电流上限");
        }
    }
    out
}

#[derive(Clone, Debug, Default)]
pub struct ThermalPowerSummary {
    pub temp_hist: Vec<f32>,
    pub power_hist: Vec<f32>,
    pub temp_min: f32,
    pub temp_max: f32,
    pub power_min: f32,
    pub power_max: f32,
    pub core_vid_v: f32,
    pub tjmax_c: f32,
    pub pl1_w: f32,
    pub power_limits: PowerLimits,
}

pub struct SensorHistory {
    temp: VecDeque<f32>,
    power: VecDeque<f32>,
}

impl SensorHistory {
    pub fn new() -> Self {
        Self {
            temp: VecDeque::new(),
            power: VecDeque::new(),
        }
    }

    pub fn push(&mut self, temp_c: f32, power_w: f32) {
        if self.temp.len() == CAP {
            self.temp.pop_front();
        }
        self.temp.push_back(temp_c);
        if self.power.len() == CAP {
            self.power.pop_front();
        }
        self.power.push_back(power_w);
    }

    pub fn summary(
        &self,
        core_vid_v: f32,
        tjmax_c: f32,
        pl1_w: f32,
        power_limits: PowerLimits,
    ) -> ThermalPowerSummary {
        let (tmin, tmax) = min_max(&self.temp);
        let (pmin, pmax) = min_max(&self.power);
        ThermalPowerSummary {
            temp_hist: self.temp.iter().copied().collect(),
            power_hist: self.power.iter().copied().collect(),
            temp_min: tmin,
            temp_max: tmax,
            power_min: pmin,
            power_max: pmax,
            core_vid_v,
            tjmax_c,
            pl1_w,
            power_limits,
        }
    }
}

fn min_max(dq: &VecDeque<f32>) -> (f32, f32) {
    let mut mn = f32::INFINITY;
    let mut mx = f32::NEG_INFINITY;
    for &v in dq {
        if v.is_finite() {
            if v < mn { mn = v; }
            if v > mx { mx = v; }
        }
    }
    if mn.is_finite() && mx.is_finite() {
        (mn, mx)
    } else {
        (f32::NAN, f32::NAN)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_intel_core_vid_from_msr_198() {
        // 1.125 V = 9216 / 8192
        let msr = (9216u64 << 32) | 0x1A00;
        let v = decode_intel_core_vid(msr).unwrap();
        assert!((v - 1.125).abs() < 0.001);
        assert!(decode_intel_core_vid(0).is_none());
    }

    #[test]
    fn decodes_pkg_power_limit_pl1_pl2_tau_and_lock() {
        // power_unit = 1/8 W (bits 3:0 = 3), time_unit = 1/1024 s (bits 19:16 = 10)
        let msr_606: u64 = 3 | (10 << 16);
        // PL1 = 45 W => 360, PL2 = 64 W => 512, tau = 2^14 * (1 + 3/4) / 1024 = 28s (Y=14, Z=3), lock=1
        let msr_610: u64 = 360 | (1 << 15) | (14 << 17) | (3 << 22) | (512 << 32) | (1 << 47) | (1 << 63);
        let lim = decode_pkg_power_limit(msr_610, msr_606);
        assert!((lim.pl1_w.unwrap() - 45.0).abs() < 0.01);
        assert!((lim.pl2_w.unwrap() - 64.0).abs() < 0.01);
        assert!((lim.tau_s.unwrap() - 28.0).abs() < 0.1);
        assert!(lim.locked);
    }

    #[test]
    fn decodes_throttle_reasons_without_duplicates() {
        let reasons = decode_throttle_reasons(Some((1 << 0) | (1 << 10)), Some((1 << 1) | (1 << 11)));
        assert_eq!(reasons, vec!["温度限频", "功耗上限", "电流上限"]);
        assert!(decode_throttle_reasons(Some(0), Some(0)).is_empty());
    }
}
