//! Smart battery saver: applies a power plan + caps background CPU when on AC removal.
//! Uses powercfg (built into Windows) so it keeps working without PCManager.
use crate::ffi::{HANDLE, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW, wide};
use std::process::Command;

const BALANCED: &str = "381b4222-f694-41f0-9685-ff5bb260df2e";
const SAVER: &str = "a1841308-3541-4fab-bc81-f71556f20b4a";

fn pc(args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    Command::new("powercfg").args(args).creation_flags(0x0800_0000).output()
        .map(|o| o.status.success()).unwrap_or(false)
}

pub fn on_battery() -> bool {
    unsafe {
        let mut st: SYSTEM_POWER_STATUS = std::mem::zeroed();
        // ACLineStatus：0=电池，1=交流，255=未知；只有明确的 0 才算在用电池。
        if GetSystemPowerStatus(&mut st) != 0 { st.ACLineStatus == 0 } else { false }
    }
}

#[repr(C)]
#[allow(non_snake_case)]
struct SYSTEM_POWER_STATUS {
    ACLineStatus: u8, BatteryFlag: u8, BatteryLifePercent: u8, SystemStatusFlag: u8,
    BatteryLifeTime: u32, BatteryFullLifeTime: u32,
}
#[link(name = "kernel32")]
extern "system" { fn GetSystemPowerStatus(st: *mut SYSTEM_POWER_STATUS) -> i32; }

const REG_SZ: u32 = 1;
const REG_EXPAND_SZ: u32 = 2;
const POWER_USER: &str = r"SYSTEM\CurrentControlSet\Control\Power\User\PowerSchemes";

fn reg_sz(sub: &str, name: &str) -> Option<String> {
    unsafe {
        let mut key: HANDLE = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(sub).as_ptr(), 0, KEY_READ, &mut key) != 0 { return None; }
        let mut ty: u32 = 0;
        let mut buf = [0u8; 256];
        let mut size: u32 = buf.len() as u32;
        let r = RegQueryValueExW(key, wide(name).as_ptr(), std::ptr::null_mut(), &mut ty, buf.as_mut_ptr(), &mut size);
        RegCloseKey(key);
        if r != 0 || (ty != REG_SZ && ty != REG_EXPAND_SZ) { return None; }
        let u: Vec<u16> = buf[..(size as usize & !1)].chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        Some(String::from_utf16_lossy(&u).trim_end_matches('\0').to_string())
    }
}

// 注册表直读当前计划 GUID（值带花括号，剥掉），失败时回退 powercfg /getactivescheme（P2-4）。
fn active_scheme() -> (String, String) {
    if let Some(v) = reg_sz(POWER_USER, "ActiveScheme") {
        let g = v.trim().trim_matches(|c| c == '{' || c == '}');
        if !g.is_empty() { return (g.to_ascii_lowercase(), String::new()); }
    }
    use std::os::windows::process::CommandExt;
    if let Ok(out) = Command::new("powercfg")
        .args(["/getactivescheme"])
        .creation_flags(0x0800_0000)
        .output()
    {
        if out.status.success() {
            let s = String::from_utf8_lossy(&out.stdout);
            let guid = s
                .split_whitespace()
                .find(|tok| tok.len() == 36 && tok.chars().filter(|&c| c == '-').count() == 4)
                .map(|g| g.to_ascii_lowercase())
                .unwrap_or_default();
            let friendly = s
                .rfind('(')
                .and_then(|start| s[start + 1..].find(')').map(|end| s[start + 1..start + 1 + end].trim().to_string()))
                .unwrap_or_default();
            if !guid.is_empty() || !friendly.is_empty() {
                return (guid, friendly);
            }
        }
    }
    (String::new(), String::new())
}

/// mode: "balanced" (智能均衡) | "extreme" (极致续航)
pub fn apply(mode: &str) -> Result<(), String> {
    let guid = if mode == "extreme" { SAVER } else { BALANCED };
    if !pc(&["/setactive", guid]) { return Err("切换电源计划失败（powercfg）".into()); }
    // cap max processor state on battery for extreme mode
    let cap = if mode == "extreme" { "60" } else { "100" };
    // SUB_PROCESSOR / PROCTHROTTLEMAX, DC (battery)
    // cap 调优尽力而为：计划已切换成功，cap 写失败不做回滚（避免引入更多写操作）；
    // 但最后的重新激活必须成功，否则新模式未真正生效，不能报 Ok。
    pc(&["/setdcvalueindex", guid, "54533251-82be-4824-96c1-47b60b740d00", "bc5038f7-23e0-4960-96da-33abaf5935ec", cap]);
    if !pc(&["/setactive", guid]) { return Err("重新激活电源计划失败（powercfg）".into()); }
    Ok(())
}

pub fn current_plan() -> String {
    let (g, name) = active_scheme();
    if g.eq_ignore_ascii_case(SAVER) {
        "极致续航".into()
    } else if g.eq_ignore_ascii_case(BALANCED) {
        "智能均衡".into()
    } else if !name.is_empty() {
        name
    } else if !g.is_empty() {
        let short = g.chars().take(8).collect::<String>();
        format!("自定义 ({short})")
    } else {
        "自定义".into()
    }
}

pub fn battery_percent() -> Option<u8> {
    unsafe {
        let mut st: SYSTEM_POWER_STATUS = std::mem::zeroed();
        if GetSystemPowerStatus(&mut st) != 0 && st.BatteryLifePercent != 255 { Some(st.BatteryLifePercent) } else { None }
    }
}

pub fn restore() -> Result<(), String> {
    if pc(&["/setactive", BALANCED]) { Ok(()) } else { Err("恢复电源计划失败（powercfg）".into()) }
}

// ---- charge-to-full-once policy ----
// Temporarily switch to normal charging, watch for 100% while on AC, then
// restore the previous mode automatically. Lives on the sampler thread;
// state is in-memory only (a restart cancels the one-shot, previous mode
// stays in the driver anyway).

static FULL_ONCE: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn full_once_active() -> bool {
    FULL_ONCE.load(std::sync::atomic::Ordering::Relaxed)
}

/// Begin the one-shot. Caller must hold admin + the busy slot; the sampler
/// thread finishes it. Returns Err when the mode write fails.
/// `prev` is the charge mode to restore afterwards.
pub fn full_once_start(prev: &str) -> Result<(), String> {
    let e = crate::energy::Energy::open()?;
    e.set_charge_mode("normal")?;
    FULL_ONCE_PREV.lock().unwrap_or_else(|e| e.into_inner()).replace(prev.to_string());
    FULL_ONCE.store(true, std::sync::atomic::Ordering::Relaxed);
    Ok(())
}

static FULL_ONCE_PREV: std::sync::Mutex<Option<String>> = std::sync::Mutex::new(None);

/// Sampler-side tick: when full and still on AC, restore the previous mode.
pub fn full_once_tick() {
    if !full_once_active() { return; }
    let full = battery_percent().map(|p| p >= 100).unwrap_or(false);
    if !full || on_battery() { return; }
    let prev = FULL_ONCE_PREV.lock().unwrap_or_else(|e| e.into_inner()).take();
    FULL_ONCE.store(false, std::sync::atomic::Ordering::Relaxed);
    let mode = prev.unwrap_or_else(|| "conservation".into());
    match crate::energy::Energy::open().and_then(|e| e.set_charge_mode(&mode)) {
        Ok(()) => crate::events::log(
            crate::events::Level::Ok,
            "policy",
            format!("battery: full once done, limit restored ({mode})"),
        ),
        Err(e) => crate::events::log(
            crate::events::Level::Err,
            "policy",
            format!("battery: restore limit failed: {e}"),
        ),
    }
}

/// Cancel without restoring (user changed the mode manually meanwhile).
pub fn full_once_cancel() {
    FULL_ONCE.store(false, std::sync::atomic::Ordering::Relaxed);
    FULL_ONCE_PREV.lock().unwrap_or_else(|e| e.into_inner()).take();
}
