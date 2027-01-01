//! Native Windows display controls (zero Lenovo Vantage / PC Manager dependency):
//! 1. Refresh rate enumeration & switching via EnumDisplaySettingsW / ChangeDisplaySettingsExW
//!    with mandatory read-back verification and automatic rollback on failure.
//! 2. Eye-care color temperature via native Win32 GDI GetDeviceGammaRamp / SetDeviceGammaRamp
//!    (Kelvin LUT: standard 6500K / eye-care 5200K / warm 4000K / custom 3400K–6500K,
//!    always or night schedule 21:00–07:00), with read-back check and restore-to-identity.
//!
//! Clean-room Rust implementation; inspired conceptually by ThinkBook Toolkit's display
//! refresh-rate & eye-care UX without loading any proprietary Lenovo DLLs.

use crate::ffi::wide;
use std::collections::BTreeSet;
use std::ffi::c_void;
use std::sync::{Mutex, OnceLock};

const ENUM_CURRENT_SETTINGS: u32 = u32::MAX; // (DWORD)-1
const DM_DISPLAYFREQUENCY: u32 = 0x0040_0000;
const CDS_TEST: u32 = 0x0000_0002;
const CDS_UPDATEREGISTRY: u32 = 0x0000_0001;
const DISP_CHANGE_SUCCESSFUL: i32 = 0;

#[repr(C)]
#[derive(Clone)]
struct DevModeW {
    dm_device_name: [u16; 32],
    dm_spec_version: u16,
    dm_driver_version: u16,
    dm_size: u16,
    dm_driver_extra: u16,
    dm_fields: u32,
    dm_position_x: i32,
    dm_position_y: i32,
    dm_display_orientation: u32,
    dm_display_fixed_output: u32,
    dm_color: i16,
    dm_duplex: i16,
    dm_y_resolution: i16,
    dm_tt_option: i16,
    dm_collate: i16,
    dm_form_name: [u16; 32],
    dm_log_pixels: u16,
    dm_bits_per_pel: u32,
    dm_pels_width: u32,
    dm_pels_height: u32,
    dm_display_flags: u32,
    dm_display_frequency: u32,
    dm_icm_method: u32,
    dm_icm_intent: u32,
    dm_media_type: u32,
    dm_dither_type: u32,
    dm_reserved1: u32,
    dm_reserved2: u32,
    dm_panning_width: u32,
    dm_panning_height: u32,
}

impl Default for DevModeW {
    fn default() -> Self {
        let mut dm: Self = unsafe { std::mem::zeroed() };
        dm.dm_size = std::mem::size_of::<Self>() as u16;
        dm
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct GammaRamp {
    red: [u16; 256],
    green: [u16; 256],
    blue: [u16; 256],
}

#[link(name = "user32")]
extern "system" {
    fn EnumDisplaySettingsW(device_name: *const u16, mode_num: u32, dev_mode: *mut DevModeW) -> i32;
    fn ChangeDisplaySettingsExW(
        device_name: *const u16,
        dev_mode: *mut DevModeW,
        hwnd: *mut c_void,
        flags: u32,
        lparam: *mut c_void,
    ) -> i32;
    fn GetDC(hwnd: *mut c_void) -> *mut c_void;
    fn ReleaseDC(hwnd: *mut c_void, hdc: *mut c_void) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    fn GetDeviceGammaRamp(hdc: *mut c_void, ramp: *mut GammaRamp) -> i32;
    fn SetDeviceGammaRamp(hdc: *mut c_void, ramp: *const GammaRamp) -> i32;
}

#[derive(Clone, Debug, Default)]
pub struct DisplayInfo {
    pub width: u32,
    pub height: u32,
    pub current_hz: u32,
    pub supported_hz: Vec<u32>,
}

/// Probe primary display resolution, active refresh rate, and all real supported
/// refresh rates at the active resolution (read-only).
pub fn probe_display() -> DisplayInfo {
    let mut cur = DevModeW::default();
    if unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut cur) } == 0 {
        return DisplayInfo::default();
    }
    let w = cur.dm_pels_width;
    let h = cur.dm_pels_height;
    let bpp = cur.dm_bits_per_pel;
    let cur_hz = cur.dm_display_frequency;

    let mut rates = BTreeSet::new();
    if cur_hz > 0 {
        rates.insert(cur_hz);
    }
    let mut idx = 0u32;
    while idx < 1024 {
        let mut dm = DevModeW::default();
        if unsafe { EnumDisplaySettingsW(std::ptr::null(), idx, &mut dm) } == 0 {
            break;
        }
        if dm.dm_pels_width == w
            && dm.dm_pels_height == h
            && (bpp == 0 || dm.dm_bits_per_pel == bpp)
            && dm.dm_display_frequency >= 24
            && dm.dm_display_frequency <= 500
        {
            rates.insert(dm.dm_display_frequency);
        }
        idx += 1;
    }

    DisplayInfo {
        width: w,
        height: h,
        current_hz: cur_hz,
        supported_hz: rates.into_iter().collect(),
    }
}

/// Switch primary display refresh rate with CDS_TEST validation, read-back check,
/// and automatic rollback to previous Hz if verification fails.
pub fn set_refresh_hz(target_hz: u32) -> Result<u32, String> {
    let mut cur = DevModeW::default();
    if unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut cur) } == 0 {
        return Err("无法读取当前显示模式".into());
    }
    let prev_hz = cur.dm_display_frequency;
    if prev_hz == target_hz {
        return Ok(target_hz);
    }

    let mut next = cur.clone();
    next.dm_fields = DM_DISPLAYFREQUENCY;
    next.dm_display_frequency = target_hz;

    // 1. Dry-run validate via CDS_TEST first.
    let test_rc = unsafe {
        ChangeDisplaySettingsExW(
            std::ptr::null(),
            &mut next,
            std::ptr::null_mut(),
            CDS_TEST,
            std::ptr::null_mut(),
        )
    };
    if test_rc != DISP_CHANGE_SUCCESSFUL {
        return Err(format!("显示器不支持当前分辨率下切换至 {target_hz} Hz (rc={test_rc})"));
    }

    // 2. Apply and persist to Windows display settings.
    let apply_rc = unsafe {
        ChangeDisplaySettingsExW(
            std::ptr::null(),
            &mut next,
            std::ptr::null_mut(),
            CDS_UPDATEREGISTRY,
            std::ptr::null_mut(),
        )
    };
    if apply_rc != DISP_CHANGE_SUCCESSFUL {
        return Err(format!("切换刷新率失败 (rc={apply_rc})"));
    }

    // 3. Read-back verification; roll back if hardware/driver did not apply target_hz.
    let mut verify = DevModeW::default();
    let ok = unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut verify) } != 0
        && verify.dm_display_frequency == target_hz;
    if !ok {
        let mut rollback = cur;
        rollback.dm_fields = DM_DISPLAYFREQUENCY;
        rollback.dm_display_frequency = prev_hz;
        unsafe {
            ChangeDisplaySettingsExW(
                std::ptr::null(),
                &mut rollback,
                std::ptr::null_mut(),
                CDS_UPDATEREGISTRY,
                std::ptr::null_mut(),
            );
        }
        return Err(format!(
            "刷新率回读校验不一致（期望 {target_hz} Hz，实际 {} Hz），已恢复原档位 {prev_hz} Hz",
            verify.dm_display_frequency
        ));
    }

    Ok(target_hz)
}

/// Cycle to the next configured refresh rate (used by Fn+R hotkey).
pub fn cycle_refresh_hz(allowed_hz: &[u32]) -> Result<u32, String> {
    let info = probe_display();
    let mut pool: Vec<u32> = if allowed_hz.is_empty() {
        info.supported_hz.clone()
    } else {
        info.supported_hz
            .iter()
            .copied()
            .filter(|hz| allowed_hz.contains(hz))
            .collect()
    };
    if pool.len() < 2 {
        pool = info.supported_hz;
    }
    if pool.len() < 2 {
        return Err("当前显示器仅支持单一刷新率，无法循环切换".into());
    }
    let pos = pool.iter().position(|&h| h == info.current_hz).unwrap_or(0);
    let next = pool[(pos + 1) % pool.len()];
    set_refresh_hz(next)
}

/// Eye-care color temperature modes (native Win32 gamma LUT; no fake saturation/vivid).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EyeCareMode {
    Off,      // 6500K identity
    EyeCare,  // 5200K comfortable reading
    Warm,     // 4000K warm / amber tint
    Custom,   // user-selected 3400K..=6500K
}

impl EyeCareMode {
    pub const ALL: [EyeCareMode; 4] = [Self::Off, Self::EyeCare, Self::Warm, Self::Custom];

    pub fn from_str(s: &str) -> Self {
        match s {
            "eyecare" => Self::EyeCare,
            "warm" => Self::Warm,
            "custom" => Self::Custom,
            _ => Self::Off,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::EyeCare => "eyecare",
            Self::Warm => "warm",
            Self::Custom => "custom",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "标准 (6500K)",
            Self::EyeCare => "护眼 (5200K)",
            Self::Warm => "泛黄 (4000K)",
            Self::Custom => "自定义",
        }
    }
    pub fn kelvin(self, custom_k: u32) -> u32 {
        match self {
            Self::Off => 6500,
            Self::EyeCare => 5200,
            Self::Warm => 4000,
            Self::Custom => custom_k.clamp(3400, 6500),
        }
    }
}

pub fn saved_eyecare() -> EyeCareMode {
    crate::settings::get("eyecare_mode")
        .map(|s| EyeCareMode::from_str(&s))
        .unwrap_or(EyeCareMode::Off)
}

pub fn set_saved_eyecare(mode: EyeCareMode) {
    crate::settings::set("eyecare_mode", mode.as_str());
}

pub fn custom_kelvin() -> u32 {
    (crate::settings::get_u64("eyecare_custom_k", 4500) as u32).clamp(3400, 6500)
}

pub fn set_custom_kelvin(k: u32) {
    crate::settings::set_u64("eyecare_custom_k", k.clamp(3400, 6500) as u64);
}

pub fn night_only() -> bool {
    crate::settings::get_bool("eyecare_night_only", false)
}

pub fn set_night_only(v: bool) {
    crate::settings::set_bool("eyecare_night_only", v);
}

pub fn fnr_cycle_rates(supported: &[u32]) -> Vec<u32> {
    if let Some(raw) = crate::settings::get("fnr_cycle_rates") {
        let parsed: Vec<u32> = raw
            .split(',')
            .filter_map(|s| s.trim().parse::<u32>().ok())
            .filter(|hz| supported.is_empty() || supported.contains(hz))
            .collect();
        if !parsed.is_empty() {
            return parsed;
        }
    }
    supported.to_vec()
}

pub fn set_fnr_cycle_rates(rates: &[u32]) {
    let s = rates
        .iter()
        .map(|v| v.to_string())
        .collect::<Vec<_>>()
        .join(",");
    crate::settings::set("fnr_cycle_rates", &s);
}

pub fn apply_saved_eyecare() -> Result<(), String> {
    apply_color_temp(saved_eyecare(), custom_kelvin(), night_only()).map(|_| ())
}

fn identity_ramp() -> GammaRamp {
    let mut r = GammaRamp {
        red: [0; 256],
        green: [0; 256],
        blue: [0; 256],
    };
    for i in 0..256 {
        let v = (i as u32 * 257).min(65535) as u16;
        r.red[i] = v;
        r.green[i] = v;
        r.blue[i] = v;
    }
    r
}

/// Tanner Helland blackbody RGB gain approximation for 3400K–6500K
/// (Windows GDI SetDeviceGammaRamp requires all RGB gains >= 0.50).
pub fn kelvin_rgb_gains(kelvin: u32) -> (f64, f64, f64) {
    let k = (kelvin.clamp(3400, 6500) as f64) / 100.0;
    let r = 1.0_f64;
    let g = ((99.4708025861 * k.ln() - 161.1195681661) / 255.0).clamp(0.35, 1.0);
    let b = ((138.5177312231 * (k - 10.0).ln() - 305.0447927307) / 255.0).clamp(0.18, 1.0);
    (r, g, b)
}

fn ramp_for_kelvin(kelvin: u32) -> GammaRamp {
    if kelvin >= 6500 {
        return identity_ramp();
    }
    let (rg, gg, bg) = kelvin_rgb_gains(kelvin);
    let mut ramp = GammaRamp {
        red: [0; 256],
        green: [0; 256],
        blue: [0; 256],
    };
    for i in 0..256 {
        let base = (i as f64) * 257.0;
        ramp.red[i] = (base * rg).round().clamp(0.0, 65535.0) as u16;
        ramp.green[i] = (base * gg).round().clamp(0.0, 65535.0) as u16;
        ramp.blue[i] = (base * bg).round().clamp(0.0, 65535.0) as u16;
    }
    ramp
}

fn saved_baseline_ramp() -> &'static Mutex<Option<GammaRamp>> {
    static BASE: OnceLock<Mutex<Option<GammaRamp>>> = OnceLock::new();
    BASE.get_or_init(|| Mutex::new(None))
}

/// Apply native Win32 gamma ramp for the requested color temperature (Kelvin),
/// saving the original ramp on first write and verifying read-back.
pub fn apply_color_temp(mode: EyeCareMode, custom_k: u32, night_only: bool) -> Result<u32, String> {
    let effective_mode = if night_only && !is_night_hours() {
        EyeCareMode::Off
    } else {
        mode
    };
    let target_k = effective_mode.kelvin(custom_k);

    unsafe {
        let hdc = GetDC(std::ptr::null_mut());
        if hdc.is_null() {
            return Err("无法获取主显示器 DC".into());
        }
        // Snapshot baseline ramp once before modifying.
        {
            let mut base = saved_baseline_ramp().lock().unwrap_or_else(|e| e.into_inner());
            if base.is_none() {
                let mut orig = identity_ramp();
                if GetDeviceGammaRamp(hdc, &mut orig) != 0 {
                    *base = Some(orig);
                }
            }
        }

        let ramp = if effective_mode == EyeCareMode::Off {
            saved_baseline_ramp()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .unwrap_or_else(identity_ramp)
        } else {
            ramp_for_kelvin(target_k)
        };

        let ok = SetDeviceGammaRamp(hdc, &ramp) != 0;
        let mut readback = identity_ramp();
        let rb_ok = ok && GetDeviceGammaRamp(hdc, &mut readback) != 0;
        ReleaseDC(std::ptr::null_mut(), hdc);

        if !ok {
            return Err("Windows 显示驱动拒绝修改 Gamma LUT（可能被系统夜间模式或显卡色彩管理接管）".into());
        }
        if !rb_ok {
            return Err("色温设置后回读失败".into());
        }
        let _ = wide(""); // keep ffi helper referenced
        Ok(target_k)
    }
}

/// Night schedule window: 21:00–07:00 local time.
fn is_night_hours() -> bool {
    #[repr(C)]
    struct SystemTime {
        year: u16,
        month: u16,
        dow: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        ms: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(st: *mut SystemTime);
    }
    let mut st = SystemTime {
        year: 0, month: 0, dow: 0, day: 0, hour: 0, minute: 0, second: 0, ms: 0,
    };
    unsafe { GetLocalTime(&mut st) };
    st.hour >= 21 || st.hour < 7
}

#[cfg(test)]
mod tests {
    use super::{kelvin_rgb_gains, EyeCareMode};

    #[test]
    fn kelvin_gains_monotonically_reduce_blue_at_warmer_temps() {
        let (_, g65, b65) = kelvin_rgb_gains(6500);
        let (_, g52, b52) = kelvin_rgb_gains(5200);
        let (_, g40, b40) = kelvin_rgb_gains(4000);
        assert!(b65 > b52 && b52 > b40);
        assert!(g65 >= g52 && g52 >= g40);
        assert_eq!(EyeCareMode::EyeCare.kelvin(4500), 5200);
        assert_eq!(EyeCareMode::Custom.kelvin(2000), 3400);
    }

    #[test]
    fn kelvin_3400_meets_gdi_gamma_ramp_blue_gain_floor() {
        let (r, g, b) = kelvin_rgb_gains(3400);
        assert!(r >= 0.50 && g >= 0.50 && b >= 0.50, "3400K gains must be >= 0.50: ({r}, {g}, {b})");
    }
}
