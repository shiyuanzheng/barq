#![allow(non_snake_case, non_camel_case_types)]
//! Minimal Win32 FFI (zero external crates).
use std::ffi::c_void;

pub type HANDLE = *mut c_void;
pub const INVALID_HANDLE_VALUE: HANDLE = -1isize as HANDLE;

pub const GENERIC_READ: u32 = 0x8000_0000;
pub const GENERIC_WRITE: u32 = 0x4000_0000;
pub const OPEN_EXISTING: u32 = 3;
pub const FILE_SHARE_READ: u32 = 1;
pub const FILE_SHARE_WRITE: u32 = 2;

#[repr(C)]
pub struct SERVICE_STATUS {
    pub dwServiceType: u32,
    pub dwCurrentState: u32,
    pub dwControlsAccepted: u32,
    pub dwWin32ExitCode: u32,
    pub dwServiceSpecificExitCode: u32,
    pub dwCheckPoint: u32,
    pub dwWaitHint: u32,
}

#[repr(C)]
pub struct LUID { pub LowPart: u32, pub HighPart: i32 }
#[repr(C)]
pub struct LUID_AND_ATTRIBUTES { pub Luid: LUID, pub Attributes: u32 }
#[repr(C)]
pub struct TOKEN_PRIVILEGES { pub PrivilegeCount: u32, pub Privileges: [LUID_AND_ATTRIBUTES; 1] }

pub const TOKEN_ADJUST_PRIVILEGES: u32 = 0x0020;
pub const TOKEN_QUERY: u32 = 0x0008;
pub const SE_PRIVILEGE_ENABLED: u32 = 2;
pub const SC_MANAGER_CONNECT: u32 = 1;
pub const SERVICE_QUERY_STATUS: u32 = 4;
pub const SERVICE_USER_DEFINED_CONTROL: u32 = 0x0100;

// ---- ICMP & routing (net.rs in-process ping and default-route lookup) ----
#[repr(C)]
pub struct ICMP_ECHO_REPLY {
    pub Address: u32,
    pub Status: u32,
    pub RoundTripTime: u32,
    pub DataSize: u16,
    pub Reserved: u16,
    pub Data: *mut c_void,
    pub Options: *mut c_void,
}
#[repr(C)]
pub struct MIB_IPFORWARDROW {
    pub dwDestAddr: u32,
    pub dwMask: u32,
    pub dwForwardPolicy: u32,
    pub dwNextHop: u32,
    pub dwIfIndex: u32,
    pub dwType: u32,
    pub dwProto: u32,
    pub dwAge: u32,
    pub dwNextHopAS: u32,
    pub dwMetric1: u32,
    pub dwMetric2: u32,
    pub dwMetric3: u32,
    pub dwMetric4: u32,
    pub dwMetric5: u32,
}

#[repr(C)]
pub struct SYSTEMTIME {
    pub wYear: u16,
    pub wMonth: u16,
    pub wDayOfWeek: u16,
    pub wDay: u16,
    pub wHour: u16,
    pub wMinute: u16,
    pub wSecond: u16,
    pub wMilliseconds: u16,
}

#[repr(C)]
pub struct TIME_ZONE_INFORMATION {
    pub Bias: i32,
    pub StandardName: [u16; 32],
    pub StandardDate: SYSTEMTIME,
    pub StandardBias: i32,
    pub DaylightName: [u16; 32],
    pub DaylightDate: SYSTEMTIME,
    pub DaylightBias: i32,
}

pub const DRIVE_FIXED: u32 = 3;

#[link(name = "kernel32")]
extern "system" {
    pub fn CreateFileW(name: *const u16, access: u32, share: u32, sa: *mut c_void, disp: u32, flags: u32, template: HANDLE) -> HANDLE;
    pub fn DeviceIoControl(h: HANDLE, ioctl: u32, inb: *mut c_void, insz: u32, outb: *mut c_void, outsz: u32, ret: *mut u32, ov: *mut c_void) -> i32;
    pub fn CloseHandle(h: HANDLE) -> i32;
    pub fn GetCurrentProcess() -> HANDLE;
    pub fn GetFirmwareEnvironmentVariableExW(name: *const u16, guid: *const u16, buf: *mut u8, size: u32, attrs: *mut u32) -> u32;
    pub fn SetFirmwareEnvironmentVariableExW(name: *const u16, guid: *const u16, buf: *const u8, size: u32, attrs: u32) -> i32;
    pub fn GetTickCount64() -> u64;
    pub fn GetLastError() -> u32;
    pub fn GetLogicalDrives() -> u32;
    pub fn GetDriveTypeW(root: *const u16) -> u32;
    pub fn GetDiskFreeSpaceExW(dir: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    pub fn GetTimeZoneInformation(tzi: *mut TIME_ZONE_INFORMATION) -> u32;
}

#[link(name = "iphlpapi")]
extern "system" {
    pub fn IcmpCreateFile() -> HANDLE;
    pub fn IcmpCloseHandle(handle: HANDLE) -> i32;
    pub fn IcmpSendEcho(handle: HANDLE, dest: u32, data: *const c_void, size: u16, opts: *mut c_void, reply: *mut c_void, reply_size: u32, timeout: u32) -> u32;
    pub fn GetBestRoute(dest: u32, source: u32, route: *mut MIB_IPFORWARDROW) -> u32;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn OpenSCManagerW(machine: *const u16, db: *const u16, access: u32) -> HANDLE;
    pub fn OpenServiceW(mgr: HANDLE, name: *const u16, access: u32) -> HANDLE;
    pub fn ControlService(svc: HANDLE, code: u32, status: *mut SERVICE_STATUS) -> i32;
    pub fn CloseServiceHandle(h: HANDLE) -> i32;
    pub fn OpenProcessToken(proc: HANDLE, access: u32, token: *mut HANDLE) -> i32;
    pub fn LookupPrivilegeValueW(system: *const u16, name: *const u16, luid: *mut LUID) -> i32;
    pub fn AdjustTokenPrivileges(token: HANDLE, disable_all: i32, new: *mut TOKEN_PRIVILEGES, buflen: u32, prev: *mut c_void, retlen: *mut u32) -> i32;
    pub fn RegOpenKeyExW(key: HANDLE, sub: *const u16, opts: u32, sam: u32, out: *mut HANDLE) -> i32;
    pub fn RegQueryValueExW(key: HANDLE, name: *const u16, reserved: *mut u32, ty: *mut u32, data: *mut u8, size: *mut u32) -> i32;
    pub fn RegSetValueExW(key: HANDLE, name: *const u16, reserved: u32, ty: u32, data: *const u8, size: u32) -> i32;
    pub fn RegEnumKeyExW(key: HANDLE, index: u32, name: *mut u16, len: *mut u32, reserved: *mut u32, class: *mut u16, class_len: *mut u32, last_write: *mut c_void) -> i32;
    pub fn RegCloseKey(key: HANDLE) -> i32;
    #[allow(dead_code)]
    pub fn RegNotifyChangeKeyValue(key: HANDLE, watch_subtree: i32, filter: u32, event: HANDLE, async_: i32) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    pub fn IsUserAnAdmin() -> i32;
    pub fn ShellExecuteW(hwnd: HANDLE, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> HANDLE;
}

pub const HKEY_LOCAL_MACHINE: HANDLE = 0x8000_0002isize as HANDLE;
pub const KEY_READ: u32 = 0x20019;
pub const KEY_SET_VALUE: u32 = 0x0002;
pub const REG_DWORD: u32 = 4;

pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub fn last_err() -> u32 { unsafe { GetLastError() } }

/// Open a folder or file in Explorer (settings “open config dir / log”).
#[allow(dead_code)]
pub fn open_in_explorer(path: &std::path::Path) {
    use std::os::windows::process::CommandExt;
    let _ = std::process::Command::new("explorer.exe")
        .arg(path)
        .creation_flags(0x0800_0000)
        .spawn();
}

/// Reveal and select a file or folder in Explorer.
/// Falls back to opening the parent directory if `path` no longer exists.
#[allow(dead_code)]
pub fn reveal_in_explorer(path: &std::path::Path) {
    if !path.exists() {
        if let Some(parent) = path.parent() {
            if parent.exists() {
                open_in_explorer(parent);
            }
        }
        return;
    }
    use std::os::windows::process::CommandExt;
    let s = path.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s).replace('"', "");
    let _ = std::process::Command::new("explorer.exe")
        .raw_arg(format!("/select,\"{s}\""))
        .creation_flags(0x0800_0000)
        .spawn();
}

/// Show a native Windows folder picker dialog via hidden STA PowerShell.
#[allow(dead_code)]
pub fn pick_folder(title: &str) -> Option<std::path::PathBuf> {
    use std::os::windows::process::CommandExt;
    let script = "[Console]::OutputEncoding=[Text.Encoding]::UTF8;\
Add-Type -AssemblyName System.Windows.Forms;\
$d=New-Object System.Windows.Forms.FolderBrowserDialog;\
$d.Description=$env:BARQ_PICK_TITLE;\
$d.ShowNewFolderButton=$false;\
if($d.ShowDialog() -eq [System.Windows.Forms.DialogResult]::OK){[Console]::Write($d.SelectedPath)}";
    let out = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-STA", "-Command", script])
        .env("BARQ_PICK_TITLE", title)
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if s.is_empty() {
        None
    } else {
        Some(std::path::PathBuf::from(s))
    }
}

/// Enumerate local fixed drives returning `(letter, root, total_bytes, free_bytes)`.
pub fn fixed_drives() -> Vec<(char, std::path::PathBuf, u64, u64)> {
    let mask = unsafe { GetLogicalDrives() };
    let mut out = Vec::new();
    for i in 0u32..26 {
        if mask & (1 << i) == 0 {
            continue;
        }
        let letter = (b'A' + i as u8) as char;
        let root_str = format!("{letter}:\\");
        let w = wide(&root_str);
        if unsafe { GetDriveTypeW(w.as_ptr()) } != DRIVE_FIXED {
            continue;
        }
        let mut avail = 0u64;
        let mut total = 0u64;
        let mut free = 0u64;
        let ok = unsafe { GetDiskFreeSpaceExW(w.as_ptr(), &mut avail, &mut total, &mut free) };
        if ok != 0 && total > 0 {
            out.push((letter, std::path::PathBuf::from(root_str), total, free));
        }
    }
    out
}
