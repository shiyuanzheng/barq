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

const CAP: usize = 60;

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

    pub fn summary(&self, core_vid_v: f32, tjmax_c: f32, pl1_w: f32) -> ThermalPowerSummary {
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
}
