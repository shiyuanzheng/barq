// Copyright (C) 2026 Barq Contributors
// Adapted from Ray-lea/Argus (https://github.com/Ray-lea/Argus)
// Source commit: 71c9b3f3629536c971ca74f35474febe82596bb8
// Source files:
//   - crates/argus-core/src/hardware/gpu.rs
//   - crates/argus-core/src/hardware/gpu/metadata.rs
//   - crates/argus-core/src/hardware/vendor_gpu/nvml.rs
// Adaptations (2026-12-31): Optional dynamic NVML power/temperature probe and
// GPU telemetry snapshot struct complementing Barq's crash-safe PDH GPU engine
// utilization and dedicated memory sampler.
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Supplemental GPU telemetry (optional NVML power/temp probe; honest `None`
//! on integrated Intel GPUs when vendor telemetry is unavailable).

use crate::ffi::wide;
use std::ffi::c_void;
use std::sync::OnceLock;

#[derive(Clone, Debug, Default)]
pub struct GpuExtra {
    pub power_w: Option<f32>,
    pub temp_c: Option<f32>,
    pub clock_mhz: Option<u32>,
}

struct NvmlApi {
    device: *mut c_void,
    get_power_mw: unsafe extern "C" fn(*mut c_void, *mut u32) -> i32,
    get_temp: unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32,
    get_clock: Option<unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32>,
}

unsafe impl Send for NvmlApi {}
unsafe impl Sync for NvmlApi {}

#[link(name = "kernel32")]
extern "system" {
    fn LoadLibraryW(name: *const u16) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

fn nvml() -> Option<&'static NvmlApi> {
    static API: OnceLock<Option<NvmlApi>> = OnceLock::new();
    API.get_or_init(|| unsafe {
        let lib = LoadLibraryW(wide("nvml.dll").as_ptr());
        if lib.is_null() {
            return None;
        }
        let init_p = GetProcAddress(lib, b"nvmlInit_v2\0".as_ptr());
        let get_dev_p = GetProcAddress(lib, b"nvmlDeviceGetHandleByIndex_v2\0".as_ptr());
        let get_pow_p = GetProcAddress(lib, b"nvmlDeviceGetPowerUsage\0".as_ptr());
        let get_tmp_p = GetProcAddress(lib, b"nvmlDeviceGetTemperature\0".as_ptr());
        let get_clk_p = GetProcAddress(lib, b"nvmlDeviceGetClockInfo\0".as_ptr());
        if init_p.is_null() || get_dev_p.is_null() || get_pow_p.is_null() || get_tmp_p.is_null() {
            return None;
        }
        let init: unsafe extern "C" fn() -> i32 = std::mem::transmute(init_p);
        if init() != 0 {
            return None;
        }
        let get_dev: unsafe extern "C" fn(u32, *mut *mut c_void) -> i32 = std::mem::transmute(get_dev_p);
        let mut dev: *mut c_void = std::ptr::null_mut();
        if get_dev(0, &mut dev) != 0 || dev.is_null() {
            return None;
        }
        Some(NvmlApi {
            device: dev,
            get_power_mw: std::mem::transmute(get_pow_p),
            get_temp: std::mem::transmute(get_tmp_p),
            get_clock: (!get_clk_p.is_null()).then(|| std::mem::transmute(get_clk_p)),
        })
    })
    .as_ref()
}

pub fn sample_gpu_extra() -> GpuExtra {
    let Some(api) = nvml() else {
        return GpuExtra::default();
    };
    let mut mw = 0u32;
    let power_w = if unsafe { (api.get_power_mw)(api.device, &mut mw) } == 0 && mw > 0 {
        Some(mw as f32 / 1000.0)
    } else {
        None
    };
    let mut tc = 0u32;
    let temp_c = if unsafe { (api.get_temp)(api.device, 0, &mut tc) } == 0 && tc > 0 && tc < 130 {
        Some(tc as f32)
    } else {
        None
    };
    let clock_mhz = api.get_clock.and_then(|f| {
        let mut mhz = 0u32;
        if unsafe { f(api.device, 0, &mut mhz) } == 0 && mhz > 0 {
            Some(mhz)
        } else {
            None
        }
    });
    GpuExtra { power_w, temp_c, clock_mhz }
}
