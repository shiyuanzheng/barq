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
    let prev = read_mode();
    if mode != "geek" {
        if let Some(e) = energy {
            if prev == "geek" {
                e.set_geek_overlay(false)?;
            } else {
                let _ = e.set_geek_overlay(false);
            }
        } else if prev == "geek" {
            return Err("无法关闭极速散热叠加：EnergyDrv 驱动不可用（需管理员权限）".into());
        }
    }
    for c in codes {
        send_control(*c)?;
    }
    if mode == "geek" {
        let e = energy.ok_or_else(|| {
            "无法开启极速模式：EnergyDrv 驱动不可用（需管理员权限且已安装联想电源驱动）".to_string()
        })?;
        // Wait for LITSSVC to settle on performance base before enabling full-speed overlay.
        let mut base_ready = false;
        for _ in 0..50 {
            if matches!(read_mode(), "performance" | "geek") {
                base_ready = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        if !base_ready {
            return Err(format!("切入野兽基线超时（当前状态：{}），未触发极速叠加", read_mode()));
        }
        e.set_geek_overlay(true)?;
        // Verify read-back: wait up to 2s for LITSSVC/firmware to reflect geek (CurrentSetting=4).
        for _ in 0..20 {
            if read_mode() == "geek" {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        // Roll back full-speed overlay if firmware/LITSSVC did not confirm geek.
        let _ = e.set_geek_overlay(false);
        return Err(format!(
            "已下发极速叠加指令，但回读状态仍为「{}」（已回滚；请确认已接通电源适配器）",
            read_mode()
        ));
    }
    // Verify non-geek target mode read-back (up to 2s).
    for _ in 0..20 {
        if read_mode() == mode {
            return Ok(());
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    Ok(())
}