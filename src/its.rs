//! ITS performance mode via legacy LITSSVC service control + registry read.
use crate::ffi::*;

const MMC: &str = "SYSTEM\\CurrentControlSet\\Services\\LITSSVC\\LNBITS\\IC\\MMC";

fn reg_dword(sub: &str, name: &str) -> Option<u32> {
    unsafe {
        let mut key: HANDLE = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(sub).as_ptr(), 0, KEY_READ, &mut key) != 0 { return None; }
        let mut ty: u32 = 0; let mut data: u32 = 0; let mut size: u32 = 4;
        let r = RegQueryValueExW(key, wide(name).as_ptr(), std::ptr::null_mut(), &mut ty, &mut data as *mut u32 as *mut u8, &mut size);
        RegCloseKey(key);
        // 只有 ty==REG_DWORD(4) 且 size==4 才采信；值被写成其他类型/长度时不能误读。
        if r == 0 && ty == 4 && size == 4 { Some(data) } else { None }
    }
}

pub fn read_mode() -> &'static str {
    let auto = reg_dword(MMC, "AutomaticModeSetting").unwrap_or(u32::MAX);
    let cur = reg_dword(MMC, "CurrentSetting").unwrap_or(u32::MAX);
    match (auto, cur) {
        (2, 0) => "intelligent",
        (1, 1) => "saving",
        (1, 3) => "performance",
        (1, 4) => "geek",
        _ => "unknown",
    }
}

fn send_control(code: u32) -> Result<(), String> {
    unsafe {
        let mgr = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if mgr.is_null() { return Err(format!("OpenSCManager err={}", last_err())); }
        let svc = OpenServiceW(mgr, wide("LITSSVC").as_ptr(), SERVICE_QUERY_STATUS | SERVICE_USER_DEFINED_CONTROL);
        if svc.is_null() { CloseServiceHandle(mgr); return Err(format!("OpenService(LITSSVC) err={}", last_err())); }
        let mut st: SERVICE_STATUS = std::mem::zeroed();
        let ok = ControlService(svc, code, &mut st);
        CloseServiceHandle(svc); CloseServiceHandle(mgr);
        if ok == 0 { return Err(format!("ControlService(0x{code:X}) err={}", last_err())); }
        Ok(())
    }
}

pub fn set_mode(mode: &str, energy: Option<&crate::energy::Energy>) -> Result<(), String> {
    let codes: &[u32] = match mode {
        "intelligent" => &[0x87],
        "saving" => &[0x86, 0x92],
        "performance" | "geek" => &[0x86, 0x94],
        _ => return Err(format!("未知性能模式: {mode}")),
    };
    if mode != "geek" {
        if let Some(e) = energy { let _ = e.set_geek_overlay(false); }
    }
    for c in codes { send_control(*c)?; }
    if mode == "geek" {
        // wait for performance base then enable full-speed overlay
        for _ in 0..50 {
            if matches!(read_mode(), "performance" | "geek") { break; }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if let Some(e) = energy { e.set_geek_overlay(true)?; }
    }
    Ok(())
}