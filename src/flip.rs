//! Flip-to-Boot via UEFI variable FBSWIF (no Lenovo WMI dependency).
use crate::ffi::*;

const VAR: &str = "FBSWIF";
const GUID: &str = "{D743491E-F484-4952-A87D-8D5DD189B70C}";
const ATTRS: u32 = 0x1 | 0x2 | 0x4; // NV+BS+RT

fn enable_priv() -> Result<HANDLE, String> {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY, &mut token) == 0 {
            return Err(format!("OpenProcessToken err={}", last_err()));
        }
        let mut luid: LUID = std::mem::zeroed();
        if LookupPrivilegeValueW(std::ptr::null(), wide("SeSystemEnvironmentPrivilege").as_ptr(), &mut luid) == 0 {
            CloseHandle(token); return Err(format!("LookupPrivilege err={}", last_err()));
        }
        let mut tp = TOKEN_PRIVILEGES { PrivilegeCount: 1, Privileges: [LUID_AND_ATTRIBUTES { Luid: luid, Attributes: SE_PRIVILEGE_ENABLED }] };
        let ok = AdjustTokenPrivileges(token, 0, &mut tp, 0, std::ptr::null_mut(), std::ptr::null_mut());
        if ok == 0 || last_err() != 0 { CloseHandle(token); return Err(format!("AdjustTokenPrivileges err={}", last_err())); }
        Ok(token)
    }
}

pub fn read() -> Result<bool, String> {
    let token = enable_priv()?;
    let mut buf = [0u8; 4]; let mut attrs: u32 = 0;
    let n = unsafe { GetFirmwareEnvironmentVariableExW(wide(VAR).as_ptr(), wide(GUID).as_ptr(), buf.as_mut_ptr(), 4, &mut attrs) };
    unsafe { CloseHandle(token); }
    if n == 0 { return Err(format!("读取 UEFI 变量 FBSWIF 失败 err={}", last_err())); }
    // 本机实测 FBSWIF 为 4 字节、首字节是启用标志；长度不符说明固件布局变了，
    // 不能再按首字节解读，直接报错避免误读。
    if n != 4 { return Err(format!("FBSWIF 长度异常: {n} 字节（预期 4）")); }
    Ok(buf[0] != 0)
}

pub fn set(enabled: bool) -> Result<bool, String> {
    let prev = read().ok();
    let token = enable_priv()?;
    let buf = [if enabled { 1u8 } else { 0u8 }, 0, 0, 0];
    let ok = unsafe { SetFirmwareEnvironmentVariableExW(wide(VAR).as_ptr(), wide(GUID).as_ptr(), buf.as_ptr(), 4, ATTRS) };
    let err = last_err();
    unsafe { CloseHandle(token); }
    if ok == 0 { return Err(format!("写入 UEFI 变量 FBSWIF 失败 err={err}")); }
    let cur = read()?;
    if cur != enabled {
        if let Some(p) = prev {
            if let Ok(rtok) = enable_priv() {
                let rbuf = [if p { 1u8 } else { 0u8 }, 0, 0, 0];
                unsafe {
                    let _ = SetFirmwareEnvironmentVariableExW(wide(VAR).as_ptr(), wide(GUID).as_ptr(), rbuf.as_ptr(), 4, ATTRS);
                    CloseHandle(rtok);
                }
            }
        }
        return Err("开盖开机 UEFI 变量写入后回读不一致（已尝试恢复原状态）".into());
    }
    Ok(cur)
}
