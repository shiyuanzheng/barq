//! System-level Light/Dark auto-switch (PowerToys Light Switch inspired).
//!
//! Writes HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize
//! (`AppsUseLightTheme` and/or `SystemUsesLightTheme`), broadcasts
//! `WM_SETTINGCHANGE` ("ImmersiveColorSet") via `SendMessageTimeoutW`, and
//! verifies the write via immediate registry readback.
//!
//! Supports three schedule modes:
//! - Fixed time (e.g. 07:00 light / 19:00 dark, midnight-wrap aware)
//! - Offline NOAA sunrise/sunset (city presets or timezone longitude fallback + offset)
//! - Follow Windows Night Light (only when CloudStore state blob is readable)
//!
//! Runs inside the headless tray daemon so scheduled switches work even when
//! the main GPUI window is closed, and recalibrates on boot, wake, and time change.
#![allow(non_snake_case)]

use crate::ffi::{
    GetTimeZoneInformation, HANDLE, KEY_READ, KEY_SET_VALUE, REG_DWORD, RegCloseKey,
    RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, SYSTEMTIME, TIME_ZONE_INFORMATION, wide,
};
use crate::{events, settings};

const HKCU: isize = 0x8000_0001u32 as i32 as isize;
const PERSONALIZE_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const NIGHTLIGHT_STATE_SUBKEY: &str = r"Software\Microsoft\Windows\CurrentVersion\CloudStore\Store\DefaultAccount\Current\default$windows.data.bluelightreduction.bluelightreductionstate\windows.data.bluelightreduction.bluelightreductionstate";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScheduleMode {
    Fixed,
    Sun,
    NightLight,
}

impl ScheduleMode {
    pub fn from_str(s: &str) -> Self {
        match s {
            "sun" => Self::Sun,
            "nightlight" => Self::NightLight,
            _ => Self::Fixed,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Fixed => "fixed",
            Self::Sun => "sun",
            Self::NightLight => "nightlight",
        }
    }
    pub fn idx(self) -> usize {
        match self {
            Self::Fixed => 0,
            Self::Sun => 1,
            Self::NightLight => 2,
        }
    }
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::Sun,
            2 => Self::NightLight,
            _ => Self::Fixed,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TargetScope {
    Both,
    AppsOnly,
    SystemOnly,
}

impl TargetScope {
    pub fn from_str(s: &str) -> Self {
        match s {
            "apps" => Self::AppsOnly,
            "system" => Self::SystemOnly,
            _ => Self::Both,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::AppsOnly => "apps",
            Self::SystemOnly => "system",
        }
    }
    pub fn idx(self) -> usize {
        match self {
            Self::Both => 0,
            Self::AppsOnly => 1,
            Self::SystemOnly => 2,
        }
    }
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::AppsOnly,
            2 => Self::SystemOnly,
            _ => Self::Both,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Both => "应用与系统",
            Self::AppsOnly => "仅应用",
            Self::SystemOnly => "仅系统",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyPreset {
    Off,
    AltShiftD,
    CtrlAltShiftD,
    WinCtrlShiftD,
}

impl HotkeyPreset {
    pub fn from_str(s: &str) -> Self {
        match s {
            "alt_shift_d" => Self::AltShiftD,
            "ctrl_alt_shift_d" => Self::CtrlAltShiftD,
            "win_ctrl_shift_d" => Self::WinCtrlShiftD,
            _ => Self::Off,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::AltShiftD => "alt_shift_d",
            Self::CtrlAltShiftD => "ctrl_alt_shift_d",
            Self::WinCtrlShiftD => "win_ctrl_shift_d",
        }
    }
    pub fn idx(self) -> usize {
        match self {
            Self::Off => 0,
            Self::AltShiftD => 1,
            Self::CtrlAltShiftD => 2,
            Self::WinCtrlShiftD => 3,
        }
    }
    pub fn from_idx(i: usize) -> Self {
        match i {
            1 => Self::AltShiftD,
            2 => Self::CtrlAltShiftD,
            3 => Self::WinCtrlShiftD,
            _ => Self::Off,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "关闭",
            Self::AltShiftD => "Alt+Shift+D",
            Self::CtrlAltShiftD => "Ctrl+Alt+Shift+D",
            Self::WinCtrlShiftD => "Win+Ctrl+Shift+D",
        }
    }
    /// Win32 `(fsModifiers, vk)` for `RegisterHotKey`. `None` when disabled.
    pub fn win32_spec(self) -> Option<(u32, u32)> {
        const MOD_ALT: u32 = 0x0001;
        const MOD_CONTROL: u32 = 0x0002;
        const MOD_SHIFT: u32 = 0x0004;
        const MOD_WIN: u32 = 0x0008;
        const MOD_NOREPEAT: u32 = 0x4000;
        const VK_D: u32 = 0x44;
        match self {
            Self::Off => None,
            Self::AltShiftD => Some((MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_D)),
            Self::CtrlAltShiftD => Some((MOD_CONTROL | MOD_ALT | MOD_SHIFT | MOD_NOREPEAT, VK_D)),
            Self::WinCtrlShiftD => Some((MOD_WIN | MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, VK_D)),
        }
    }
}

/// Offline city presets for NOAA sunrise/sunset calculation (zero network calls).
/// Index 0 = timezone longitude fallback.
pub const CITY_PRESETS: [(&str, &str, f64, f64); 11] = [
    ("tz", "按时区估算", 35.0, 0.0),
    ("beijing", "北京", 39.9042, 116.4074),
    ("shanghai", "上海", 31.2304, 121.4737),
    ("guangzhou", "广州", 23.1291, 113.2644),
    ("shenzhen", "深圳", 22.5431, 114.0579),
    ("hangzhou", "杭州", 30.2741, 120.1551),
    ("chengdu", "成都", 30.5728, 104.0668),
    ("wuhan", "武汉", 30.5928, 114.3055),
    ("xian", "西安", 34.3416, 108.9398),
    ("hongkong", "香港", 22.3193, 114.1694),
    ("taipei", "台北", 25.0330, 121.5654),
];

// ---- Settings accessors ----

pub fn is_enabled() -> bool {
    settings::get_bool("ls_enabled", false)
}

pub fn set_enabled(on: bool) {
    settings::set_bool("ls_enabled", on);
    if !on {
        clear_override();
    }
}

pub fn schedule_mode() -> ScheduleMode {
    ScheduleMode::from_str(&settings::get("ls_mode").unwrap_or_else(|| "fixed".into()))
}

pub fn set_schedule_mode(m: ScheduleMode) {
    settings::set("ls_mode", m.as_str());
    clear_override();
}

pub fn target_scope() -> TargetScope {
    TargetScope::from_str(&settings::get("ls_scope").unwrap_or_else(|| "both".into()))
}

pub fn set_target_scope(s: TargetScope) {
    settings::set("ls_scope", s.as_str());
}

/// Minutes from midnight (0..1440) when light mode starts. Default 07:00 (420).
pub fn light_start_min() -> i32 {
    (settings::get_u64("ls_light_min", 420) as i32).clamp(0, 1439)
}

pub fn set_light_start_min(m: i32) {
    settings::set_u64("ls_light_min", m.clamp(0, 1439) as u64);
    clear_override();
}

/// Minutes from midnight (0..1440) when dark mode starts. Default 19:00 (1140).
pub fn dark_start_min() -> i32 {
    (settings::get_u64("ls_dark_min", 1140) as i32).clamp(0, 1439)
}

pub fn set_dark_start_min(m: i32) {
    settings::set_u64("ls_dark_min", m.clamp(0, 1439) as u64);
    clear_override();
}

pub fn city_idx() -> usize {
    let key = settings::get("ls_city").unwrap_or_else(|| "tz".into());
    CITY_PRESETS.iter().position(|(k, _, _, _)| *k == key).unwrap_or(0)
}

pub fn set_city_idx(idx: usize) {
    let (k, _, _, _) = CITY_PRESETS[idx.min(CITY_PRESETS.len() - 1)];
    settings::set("ls_city", k);
    clear_override();
}

/// Offset in minutes (-60..=60) applied to sunrise/sunset. Stored shifted by +120.
pub fn sunrise_offset_min() -> i32 {
    (settings::get_u64("ls_sunrise_off", 120) as i32 - 120).clamp(-60, 60)
}

pub fn set_sunrise_offset_min(off: i32) {
    settings::set_u64("ls_sunrise_off", (off.clamp(-60, 60) + 120) as u64);
    clear_override();
}

pub fn sunset_offset_min() -> i32 {
    (settings::get_u64("ls_sunset_off", 120) as i32 - 120).clamp(-60, 60)
}

pub fn set_sunset_offset_min(off: i32) {
    settings::set_u64("ls_sunset_off", (off.clamp(-60, 60) + 120) as u64);
    clear_override();
}

pub fn hotkey_preset() -> HotkeyPreset {
    HotkeyPreset::from_str(&settings::get("ls_hotkey").unwrap_or_else(|| "off".into()))
}

pub fn set_hotkey_preset(p: HotkeyPreset) {
    settings::set("ls_hotkey", p.as_str());
}

pub fn set_hotkey_status(err: Option<&str>) {
    match err {
        Some(msg) => settings::set("ls_hotkey_err", msg),
        None => settings::set("ls_hotkey_err", ""),
    }
}

pub fn hotkey_status() -> Option<String> {
    settings::get("ls_hotkey_err").filter(|s| !s.trim().is_empty())
}

pub fn fmt_hm(mins: i32) -> String {
    let m = mins.rem_euclid(1440);
    format!("{:02}:{:02}", m / 60, m % 60)
}

// ---- Registry read / write + WM_SETTINGCHANGE broadcast ----

fn read_reg_dword(subkey: &str, name: &str) -> Option<u32> {
    unsafe {
        let mut key: HANDLE = std::ptr::null_mut();
        let sub = wide(subkey);
        if RegOpenKeyExW(HKCU as HANDLE, sub.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return None;
        }
        let mut ty = 0u32;
        let mut data = 0u32;
        let mut size = 4u32;
        let wn = wide(name);
        let r = RegQueryValueExW(
            key,
            wn.as_ptr(),
            std::ptr::null_mut(),
            &mut ty,
            &mut data as *mut u32 as *mut u8,
            &mut size,
        );
        RegCloseKey(key);
        if r == 0 { Some(data) } else { None }
    }
}

fn write_reg_dword(subkey: &str, name: &str, val: u32) -> Result<(), String> {
    unsafe {
        let mut key: HANDLE = std::ptr::null_mut();
        let sub = wide(subkey);
        let rc = RegOpenKeyExW(HKCU as HANDLE, sub.as_ptr(), 0, KEY_SET_VALUE | KEY_READ, &mut key);
        if rc != 0 {
            return Err(format!("打开注册表失败 (rc={rc})"));
        }
        let wn = wide(name);
        let rc2 = RegSetValueExW(
            key,
            wn.as_ptr(),
            0,
            REG_DWORD,
            &val as *const u32 as *const u8,
            4,
        );
        RegCloseKey(key);
        if rc2 != 0 {
            return Err(format!("写入 {name} 失败 (rc={rc2})"));
        }
        Ok(())
    }
}

/// Returns `(apps_is_light, system_is_light)`. Defaults to `(false, false)` if unreadable.
pub fn read_personalize() -> (bool, bool) {
    let apps = read_reg_dword(PERSONALIZE_SUBKEY, "AppsUseLightTheme").unwrap_or(0) != 0;
    let sys = read_reg_dword(PERSONALIZE_SUBKEY, "SystemUsesLightTheme").unwrap_or(0) != 0;
    (apps, sys)
}

/// Returns true when the configured scope is currently in dark mode.
pub fn is_scope_dark(scope: TargetScope) -> bool {
    let (apps_light, sys_light) = read_personalize();
    match scope {
        TargetScope::Both | TargetScope::AppsOnly => !apps_light,
        TargetScope::SystemOnly => !sys_light,
    }
}

/// True if every value covered by `scope` already equals `dark`.
pub fn scope_matches(dark: bool, scope: TargetScope) -> bool {
    let (apps_light, sys_light) = read_personalize();
    let want_light = !dark;
    match scope {
        TargetScope::Both => apps_light == want_light && sys_light == want_light,
        TargetScope::AppsOnly => apps_light == want_light,
        TargetScope::SystemOnly => sys_light == want_light,
    }
}

fn broadcast_theme_change() {
    #[link(name = "user32")]
    extern "system" {
        fn SendMessageTimeoutW(
            hwnd: HANDLE,
            msg: u32,
            wparam: usize,
            lparam: isize,
            flags: u32,
            timeout_ms: u32,
            result: *mut usize,
        ) -> isize;
    }
    const HWND_BROADCAST: isize = 0xFFFF;
    const WM_SETTINGCHANGE: u32 = 0x001A;
    const SMTO_ABORTIFHUNG: u32 = 0x0002;
    let param = wide("ImmersiveColorSet");
    let mut res: usize = 0;
    unsafe {
        let _ = SendMessageTimeoutW(
            HWND_BROADCAST as HANDLE,
            WM_SETTINGCHANGE,
            0,
            param.as_ptr() as isize,
            SMTO_ABORTIFHUNG,
            1000,
            &mut res,
        );
    }
}

/// Write Personalize registry values for `scope`, broadcast `WM_SETTINGCHANGE`,
/// and verify via immediate readback.
pub fn apply_system_theme(dark: bool, scope: TargetScope, source: &str) -> Result<(), String> {
    let val: u32 = if dark { 0 } else { 1 };
    match scope {
        TargetScope::Both => {
            write_reg_dword(PERSONALIZE_SUBKEY, "AppsUseLightTheme", val)?;
            write_reg_dword(PERSONALIZE_SUBKEY, "SystemUsesLightTheme", val)?;
        }
        TargetScope::AppsOnly => {
            write_reg_dword(PERSONALIZE_SUBKEY, "AppsUseLightTheme", val)?;
        }
        TargetScope::SystemOnly => {
            write_reg_dword(PERSONALIZE_SUBKEY, "SystemUsesLightTheme", val)?;
        }
    }
    broadcast_theme_change();

    // Readback verification
    if !scope_matches(dark, scope) {
        let (a, s) = read_personalize();
        let msg = format!(
            "回读校验不一致 (目标={}, apps_light={a}, system_light={s})",
            if dark { "深色" } else { "浅色" }
        );
        events::log(events::Level::Err, "light_switch", msg.clone());
        return Err(msg);
    }

    // Keep Barq's own theme state synchronized when Barq is set to follow system.
    crate::barq::theme::resolve_theme_from_settings();
    crate::tray::wake_ui();

    let mode_label = if dark { "深色" } else { "浅色" };
    events::log(
        events::Level::Acc,
        "light_switch",
        format!("{source}: 系统主题 → {mode_label}（{}，回读已验证）", scope.label()),
    );
    if settings::get_bool("osd", true) {
        let title = if dark { "系统已切换深色" } else { "系统已切换浅色" };
        let sub = format!("{} · {}", scope.label(), source_label(source));
        let glyph = if dark { "月" } else { "日" };
        crate::tray::spawn_ui(&["--osd", title, &sub, glyph], crate::tray::daemon_pid());
    }
    Ok(())
}

fn source_label(src: &str) -> &'static str {
    match src {
        "hotkey" => "全局热键",
        "tray" => "托盘飞出",
        "palette" => "命令面板",
        "settings" => "手动切换",
        "schedule" => "定时计划",
        "wake" => "唤醒校准",
        "startup" => "启动校准",
        _ => "自动切换",
    }
}

// ---- Local time & offline NOAA sunrise/sunset ----

#[derive(Clone, Copy, Debug)]
pub struct LocalNow {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub minute_of_day: i32,
    pub tz_offset_min: i32, // East of UTC is positive (e.g. UTC+8 = +480)
    pub ymd_key: u64,
}

pub fn local_now() -> LocalNow {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(st: *mut SYSTEMTIME);
    }
    unsafe {
        let mut st: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut st);
        let mut tzi: TIME_ZONE_INFORMATION = std::mem::zeroed();
        let tz_id = GetTimeZoneInformation(&mut tzi);
        let bias = tzi.Bias
            + match tz_id {
                1 => tzi.StandardBias,
                2 => tzi.DaylightBias,
                _ => 0,
            };
        // Windows Bias: UTC = local + Bias => local - UTC = -Bias
        let tz_offset_min = -bias;
        let y = st.wYear as i32;
        let m = st.wMonth as u32;
        let d = st.wDay as u32;
        let minute_of_day = (st.wHour as i32) * 60 + (st.wMinute as i32);
        let ymd_key = (y as u64) * 10_000 + (m as u64) * 100 + (d as u64);
        LocalNow { year: y, month: m, day: d, minute_of_day, tz_offset_min, ymd_key }
    }
}

fn day_of_year(year: i32, month: u32, day: u32) -> i32 {
    let leap = (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0);
    let cum = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];
    let idx = (month.clamp(1, 12) - 1) as usize;
    cum[idx] + day as i32 + if leap && month > 2 { 1 } else { 0 }
}

/// Offline NOAA solar-zenith calculation.
/// Returns `(sunrise_min, sunset_min)` in local minutes from midnight (`0..1440`).
pub fn noaa_sun_times_min(
    year: i32,
    month: u32,
    day: u32,
    lat_deg: f64,
    lon_deg: f64,
    tz_offset_min: i32,
) -> Option<(i32, i32)> {
    let doy = day_of_year(year, month, day) as f64;
    let gamma = 2.0 * std::f64::consts::PI / 365.0 * (doy - 1.0);

    // Equation of time (minutes)
    let eqtime = 229.18
        * (0.000075
            + 0.001868 * gamma.cos()
            - 0.032077 * gamma.sin()
            - 0.014615 * (2.0 * gamma).cos()
            - 0.040849 * (2.0 * gamma).sin());

    // Solar declination angle (radians)
    let decl = 0.006918
        - 0.399912 * gamma.cos()
        + 0.070257 * gamma.sin()
        - 0.006758 * (2.0 * gamma).cos()
        + 0.000907 * (2.0 * gamma).sin()
        - 0.002697 * (3.0 * gamma).cos()
        + 0.00148 * (3.0 * gamma).sin();

    let lat = lat_deg.to_radians();
    // Official sunrise/sunset zenith = 90.833 deg (accounts for atmospheric refraction)
    let zenith = 90.833_f64.to_radians();
    let cos_ha = (zenith.cos() / (lat.cos() * decl.cos())) - lat.tan() * decl.tan();
    if !cos_ha.is_finite() || cos_ha.abs() > 1.0 {
        return None;
    }
    let ha_deg = cos_ha.acos().to_degrees();
    let solar_noon_utc = 720.0 - 4.0 * lon_deg - eqtime;
    let sunrise_local = solar_noon_utc - 4.0 * ha_deg + tz_offset_min as f64;
    let sunset_local = solar_noon_utc + 4.0 * ha_deg + tz_offset_min as f64;

    Some((
        (sunrise_local.round() as i32).rem_euclid(1440),
        (sunset_local.round() as i32).rem_euclid(1440),
    ))
}

/// Resolve today's `(light_start_min, dark_start_min)` for the current Sun city preset.
pub fn today_sun_window(now: LocalNow) -> (i32, i32) {
    let idx = city_idx();
    let (key, _, lat, lon) = CITY_PRESETS[idx];
    let (lat_eff, lon_eff) = if key == "tz" {
        (35.0, (now.tz_offset_min as f64 / 60.0) * 15.0)
    } else {
        (lat, lon)
    };
    let (sr, ss) = noaa_sun_times_min(
        now.year,
        now.month,
        now.day,
        lat_eff,
        lon_eff,
        now.tz_offset_min,
    )
    .unwrap_or((390, 1110)); // 06:30 / 18:30 safe fallback
    let light_m = (sr + sunrise_offset_min()).clamp(0, 1439);
    let dark_m = (ss + sunset_offset_min()).clamp(0, 1439);
    (light_m, dark_m)
}

/// Pure function: given `now_min`, `light_start`, `dark_start`, return whether dark should be active.
pub fn should_be_dark_for_window(now_min: i32, light_start: i32, dark_start: i32) -> bool {
    if light_start == dark_start {
        return false;
    }
    if light_start < dark_start {
        // Normal day: light in [light_start, dark_start), dark outside
        !(now_min >= light_start && now_min < dark_start)
    } else {
        // Wrapped: dark in [dark_start, light_start)
        now_min >= dark_start && now_min < light_start
    }
}

/// Compute the next boundary minute (0..1440) and whether it falls on tomorrow.
pub fn next_boundary(now_min: i32, light_start: i32, dark_start: i32) -> (i32, bool, bool) {
    // Returns (boundary_min, is_tomorrow, target_is_dark)
    let mut cands = [(light_start, false), (dark_start, true)];
    cands.sort_by_key(|(m, _)| *m);
    for (m, dark) in cands {
        if m > now_min {
            return (m, false, dark);
        }
    }
    (cands[0].0, true, cands[0].1)
}

// ---- Windows Night Light read-only probe ----

/// Read-only probe of Windows 10/11 Night Light active state from CloudStore.
/// Returns `Some(true)` if Night Light is currently ON, `Some(false)` if OFF,
/// or `None` if the registry key is absent or has an unrecognized format.
pub fn probe_night_light_active() -> Option<bool> {
    unsafe {
        let mut key: HANDLE = std::ptr::null_mut();
        let sub = wide(NIGHTLIGHT_STATE_SUBKEY);
        if RegOpenKeyExW(HKCU as HANDLE, sub.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return None;
        }
        let mut ty = 0u32;
        let mut size = 0u32;
        let wn = wide("Data");
        if RegQueryValueExW(key, wn.as_ptr(), std::ptr::null_mut(), &mut ty, std::ptr::null_mut(), &mut size) != 0
            || size < 24
            || size > 512
        {
            RegCloseKey(key);
            return None;
        }
        let mut buf = vec![0u8; size as usize];
        let rc = RegQueryValueExW(key, wn.as_ptr(), std::ptr::null_mut(), &mut ty, buf.as_mut_ptr(), &mut size);
        RegCloseKey(key);
        if rc != 0 {
            return None;
        }
        parse_night_light_blob(&buf)
    }
}

fn parse_night_light_blob(data: &[u8]) -> Option<bool> {
    // Windows CloudStore bluelightreductionstate blob:
    // Header starts with 0x43, 0x42, 0x01, 0x00 and contains marker [0x02, 0x01, ...]
    // When Night Light is ON, bytes 23..25 carry [0x10, 0x00] (length 43); when OFF, length 41.
    // More reliably, check the state byte at index 18 (0x15 = ON, 0x13 = OFF) after verifying magic.
    if data.len() < 25 || data[0] != 0x43 || data[1] != 0x42 {
        return None;
    }
    match data[18] {
        0x15 => Some(true),
        0x13 => Some(false),
        _ => None,
    }
}

// ---- PowerToys Light Switch conflict detection (read-only) ----

#[derive(Clone, Debug, Default)]
pub struct PowerToysStatus {
    pub installed: bool,
    pub light_switch_enabled: bool,
}

pub fn detect_powertoys_light_switch() -> PowerToysStatus {
    let mut st = PowerToysStatus::default();
    let Ok(local) = std::env::var("LOCALAPPDATA") else {
        return st;
    };
    let path = std::path::Path::new(&local)
        .join("Microsoft")
        .join("PowerToys")
        .join("settings.json");
    let Ok(txt) = std::fs::read_to_string(path) else {
        return st;
    };
    st.installed = true;
    st.light_switch_enabled = parse_powertoys_light_switch_json(&txt);
    st
}

fn parse_powertoys_light_switch_json(txt: &str) -> bool {
    // Look for "LightSwitch": true (case-insensitive whitespace) inside settings.json
    let compact: String = txt.chars().filter(|c| !c.is_whitespace()).collect();
    compact.contains("\"LightSwitch\":true") || compact.contains("\"Light Switch\":true")
}

// ---- Manual override state ----

fn clear_override() {
    settings::set_u64("ls_override_ymd", 0);
    settings::set_u64("ls_override_min", 0);
}

fn set_override_until(now: LocalNow) {
    let (light_m, dark_m) = match schedule_mode() {
        ScheduleMode::Fixed => (light_start_min(), dark_start_min()),
        ScheduleMode::Sun => today_sun_window(now),
        ScheduleMode::NightLight => {
            // For Night Light mode, hold manual override for 60 minutes.
            let target = now.minute_of_day + 60;
            let ymd = if target >= 1440 { now.ymd_key + 1 } else { now.ymd_key };
            settings::set_u64("ls_override_ymd", ymd);
            settings::set_u64("ls_override_min", (target % 1440) as u64);
            return;
        }
    };
    let (boundary_m, is_tomorrow, _) = next_boundary(now.minute_of_day, light_m, dark_m);
    let ymd = if is_tomorrow { now.ymd_key + 1 } else { now.ymd_key };
    settings::set_u64("ls_override_ymd", ymd);
    settings::set_u64("ls_override_min", boundary_m as u64);
}

fn is_override_active(now: LocalNow) -> bool {
    let o_ymd = settings::get_u64("ls_override_ymd", 0);
    if o_ymd == 0 {
        return false;
    }
    let o_min = settings::get_u64("ls_override_min", 0) as i32;
    if now.ymd_key < o_ymd {
        return true;
    }
    if now.ymd_key == o_ymd && now.minute_of_day < o_min {
        return true;
    }
    // Boundary crossed -> clear override
    clear_override();
    false
}

// ---- Public actions & daemon tick ----

/// Manual toggle (hotkey / tray flyout / command palette / settings button).
/// Always works even if automatic scheduling is disabled; if scheduling is on,
/// sets a manual override until the next scheduled transition boundary.
pub fn toggle_manual(source: &str) -> Result<bool, String> {
    let scope = target_scope();
    let next_dark = !is_scope_dark(scope);
    force_theme(next_dark, source)?;
    Ok(next_dark)
}

/// Explicitly set system theme to dark (`true`) or light (`false`).
pub fn force_theme(dark: bool, source: &str) -> Result<(), String> {
    let scope = target_scope();
    apply_system_theme(dark, scope, source)?;
    if is_enabled() {
        set_override_until(local_now());
    }
    Ok(())
}

/// Evaluated by the headless tray daemon on startup, every 30s timer tick,
/// wake from sleep (`WM_POWERBROADCAST`), time/timezone change (`WM_TIMECHANGE`),
/// and settings sync (`LIGHT_SWITCH_SYNC_MSG`).
pub fn tick_daemon(source: &str) {
    if !is_enabled() {
        return;
    }
    let now = local_now();
    if source == "schedule" && is_override_active(now) {
        return;
    }
    if source != "schedule" {
        // Explicit wake/startup/sync respects active override unless already expired
        if is_override_active(now) {
            return;
        }
    }

    let want_dark = match schedule_mode() {
        ScheduleMode::Fixed => should_be_dark_for_window(now.minute_of_day, light_start_min(), dark_start_min()),
        ScheduleMode::Sun => {
            let (lm, dm) = today_sun_window(now);
            should_be_dark_for_window(now.minute_of_day, lm, dm)
        }
        ScheduleMode::NightLight => match probe_night_light_active() {
            Some(on) => on,
            None => return, // Never guess when CloudStore is unreadable
        },
    };

    let scope = target_scope();
    if !scope_matches(want_dark, scope) {
        let _ = apply_system_theme(want_dark, scope, source);
    }
}

/// Human-readable summary of the next scheduled transition for Settings UI.
pub fn schedule_summary() -> String {
    let now = local_now();
    match schedule_mode() {
        ScheduleMode::Fixed => {
            let lm = light_start_min();
            let dm = dark_start_min();
            let (bm, tomorrow, to_dark) = next_boundary(now.minute_of_day, lm, dm);
            let day_tag = if tomorrow { "明日 " } else { "今日 " };
            let target = if to_dark { "深色" } else { "浅色" };
            format!(
                "浅色 {} · 深色 {} · 下次切换：{}{} → {}",
                fmt_hm(lm),
                fmt_hm(dm),
                day_tag,
                fmt_hm(bm),
                target
            )
        }
        ScheduleMode::Sun => {
            let (lm, dm) = today_sun_window(now);
            let (bm, tomorrow, to_dark) = next_boundary(now.minute_of_day, lm, dm);
            let day_tag = if tomorrow { "明日 " } else { "今日 " };
            let target = if to_dark { "深色" } else { "浅色" };
            let (_, city, _, _) = CITY_PRESETS[city_idx()];
            format!(
                "{city} 日出 {} · 日落 {} · 下次：{}{} → {}",
                fmt_hm(lm),
                fmt_hm(dm),
                day_tag,
                fmt_hm(bm),
                target
            )
        }
        ScheduleMode::NightLight => match probe_night_light_active() {
            Some(true) => "当前系统夜间模式：已开启（跟随为深色）".into(),
            Some(false) => "当前系统夜间模式：未开启（跟随为浅色）".into(),
            None => "当前系统夜间模式状态不可读取（该模式暂不可用）".into(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noaa_beijing_winter_and_summer() {
        // Beijing (39.9042N, 116.4074E, UTC+8 = +480)
        let (sr_jan, ss_jan) = noaa_sun_times_min(2027, 1, 1, 39.9042, 116.4074, 480).unwrap();
        // Jan 1 sunrise ~07:36 (456), sunset ~17:00 (1020)
        assert!((440..=470).contains(&sr_jan), "jan sunrise {sr_jan}");
        assert!((1005..=1035).contains(&ss_jan), "jan sunset {ss_jan}");

        let (sr_jun, ss_jun) = noaa_sun_times_min(2027, 6, 21, 39.9042, 116.4074, 480).unwrap();
        // Jun 21 sunrise ~04:46 (286), sunset ~19:46 (1186)
        assert!((275..=305).contains(&sr_jun), "jun sunrise {sr_jun}");
        assert!((1170..=1205).contains(&ss_jun), "jun sunset {ss_jun}");
    }

    #[test]
    fn fixed_window_normal_and_wrapped() {
        // 07:00 light (420), 19:00 dark (1140)
        assert!(should_be_dark_for_window(360, 420, 1140)); // 06:00 -> dark
        assert!(!should_be_dark_for_window(420, 420, 1140)); // 07:00 -> light
        assert!(!should_be_dark_for_window(1139, 420, 1140)); // 18:59 -> light
        assert!(should_be_dark_for_window(1140, 420, 1140)); // 19:00 -> dark

        // Wrapped: dark 01:00 (60) to light 05:00 (300)
        assert!(!should_be_dark_for_window(30, 300, 60));
        assert!(should_be_dark_for_window(120, 300, 60));
        assert!(!should_be_dark_for_window(300, 300, 60));
    }

    #[test]
    fn next_boundary_picks_upcoming() {
        assert_eq!(next_boundary(300, 420, 1140), (420, false, false));
        assert_eq!(next_boundary(600, 420, 1140), (1140, false, true));
        assert_eq!(next_boundary(1200, 420, 1140), (420, true, false));
    }

    #[test]
    fn powertoys_json_detection() {
        let on = r#"{"enabled": {"FancyZones": true, "LightSwitch": true}}"#;
        let off = r#"{"enabled": {"FancyZones": true, "LightSwitch": false}}"#;
        assert!(parse_powertoys_light_switch_json(on));
        assert!(!parse_powertoys_light_switch_json(off));
    }
}
