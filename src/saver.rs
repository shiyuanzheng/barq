//! Smart battery saver: applies a power plan + caps background CPU when on AC removal.
//! Uses powercfg (built into Windows) so it keeps working without PCManager.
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
        if GetSystemPowerStatus(&mut st) != 0 { st.ACLineStatus == 0 } else { false }
    }
}

#[repr(C)]
struct SYSTEM_POWER_STATUS {
    ACLineStatus: u8, BatteryFlag: u8, BatteryLifePercent: u8, SystemStatusFlag: u8,
    BatteryLifeTime: u32, BatteryFullLifeTime: u32,
}
#[link(name = "kernel32")]
extern "system" { fn GetSystemPowerStatus(st: *mut SYSTEM_POWER_STATUS) -> i32; }

fn active_guid() -> String {
    use std::os::windows::process::CommandExt;
    let out = Command::new("powercfg").args(["/getactivescheme"]).creation_flags(0x0800_0000).output();
    match out {
        Ok(o) => {
            let s = String::from_utf8_lossy(&o.stdout).to_string();
            // extract first GUID-looking token
            let mut g = String::new();
            for w in s.split(|c: char| c.is_whitespace() || c == '(' || c == ')') {
                if w.len() == 36 && w.chars().filter(|&c| c == '-').count() == 4 { g = w.to_string(); break; }
            }
            g
        }
        Err(_) => String::new(),
    }
}

/// mode: "balanced" (智能均衡) | "extreme" (极致续航)
pub fn apply(mode: &str) -> Result<(), String> {
    let guid = if mode == "extreme" { SAVER } else { BALANCED };
    if !pc(&["/setactive", guid]) { return Err("切换电源计划失败（powercfg）".into()); }
    // cap max processor state on battery for extreme mode
    let cap = if mode == "extreme" { "60" } else { "100" };
    // SUB_PROCESSOR / PROCTHROTTLEMAX, DC (battery)
    pc(&["/setdcvalueindex", guid, "54533251-82be-4824-96c1-47b60b740d00", "bc5038f7-23e0-4960-96da-33abaf5935ec", cap]);
    pc(&["/setactive", guid]);
    Ok(())
}

pub fn current_plan() -> String {
    let g = active_guid();
    if g == SAVER { "极致续航".into() } else if g == BALANCED { "智能均衡".into() } else { format!("自定义 ({g})") }
}

pub fn battery_percent() -> Option<u8> {
    unsafe {
        let mut st: SYSTEM_POWER_STATUS = std::mem::zeroed();
        if GetSystemPowerStatus(&mut st) != 0 && st.BatteryLifePercent != 255 { Some(st.BatteryLifePercent) } else { None }
    }
}

pub fn restore() { let _ = pc(&["/setactive", BALANCED]); }
