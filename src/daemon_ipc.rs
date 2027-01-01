//! Named-pipe IPC between the UI child process and the elevated headless daemon.
//! All hardware write operations execute on the daemon side; the UI only sends
//! concise text commands and receives `OK` / `ERR <reason>`.
//!
//! Security hardening:
//! 1. Pipe is created with a protected SDDL DACL (`D:P(A;;GA;;;{current_user_sid})`)
//!    so only the current Windows user can open it (no other users, no AppContainer).
//! 2. `PIPE_REJECT_REMOTE_CLIENTS` blocks SMB/network clients.
//! 3. `FILE_FLAG_FIRST_PIPE_INSTANCE` prevents pipe squatting.
//! 4. After accepting a connection, `GetNamedPipeClientProcessId` +
//!    `QueryFullProcessImageNameW` verifies the peer executable path matches our
//!    own `barq.exe`, rejecting any other local process from sending hardware commands.
use crate::ffi::{
    CloseHandle, CreateFileW, GetCurrentProcess, OpenProcessToken, HANDLE, INVALID_HANDLE_VALUE,
    GENERIC_READ, GENERIC_WRITE, OPEN_EXISTING, TOKEN_QUERY, last_err, wide,
};
use std::ffi::c_void;
use std::path::Path;

const PIPE_NAME: &str = r"\\.\pipe\barq-hw-daemon-v1";
const PIPE_ACCESS_DUPLEX: u32 = 0x0000_0003;
const FILE_FLAG_FIRST_PIPE_INSTANCE: u32 = 0x0008_0000;
const PIPE_TYPE_BYTE: u32 = 0x0000_0000;
const PIPE_READMODE_BYTE: u32 = 0x0000_0000;
const PIPE_WAIT: u32 = 0x0000_0000;
const PIPE_REJECT_REMOTE_CLIENTS: u32 = 0x0000_0008;
const ERROR_PIPE_CONNECTED: u32 = 535;
const SDDL_REVISION_1: u32 = 1;
const TOKEN_USER_INFO_CLASS: u32 = 1;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

#[repr(C)]
struct SECURITY_ATTRIBUTES {
    n_length: u32,
    lp_security_descriptor: *mut c_void,
    b_inherit_handle: i32,
}

#[repr(C)]
struct SID_AND_ATTRIBUTES {
    sid: *mut c_void,
    attributes: u32,
}

#[repr(C)]
struct TOKEN_USER {
    user: SID_AND_ATTRIBUTES,
}

#[link(name = "kernel32")]
extern "system" {
    fn CreateNamedPipeW(
        name: *const u16,
        open_mode: u32,
        pipe_mode: u32,
        max_instances: u32,
        out_buf: u32,
        in_buf: u32,
        default_timeout: u32,
        sa: *mut SECURITY_ATTRIBUTES,
    ) -> HANDLE;
    fn ConnectNamedPipe(pipe: HANDLE, ov: *mut c_void) -> i32;
    fn DisconnectNamedPipe(pipe: HANDLE) -> i32;
    fn ReadFile(h: HANDLE, buf: *mut u8, len: u32, read: *mut u32, ov: *mut c_void) -> i32;
    fn WriteFile(h: HANDLE, buf: *const u8, len: u32, written: *mut u32, ov: *mut c_void) -> i32;
    fn FlushFileBuffers(h: HANDLE) -> i32;
    fn WaitNamedPipeW(name: *const u16, timeout_ms: u32) -> i32;
    fn LocalFree(hmem: *mut c_void) -> *mut c_void;
    fn GetNamedPipeClientProcessId(pipe: HANDLE, client_pid: *mut u32) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> HANDLE;
    fn QueryFullProcessImageNameW(proc: HANDLE, flags: u32, name: *mut u16, size: *mut u32) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    fn GetTokenInformation(
        token: HANDLE,
        class: u32,
        info: *mut c_void,
        len: u32,
        ret_len: *mut u32,
    ) -> i32;
    fn ConvertSidToStringSidW(sid: *mut c_void, str_sid: *mut *mut u16) -> i32;
    fn ConvertStringSecurityDescriptorToSecurityDescriptorW(
        sddl: *const u16,
        rev: u32,
        sd: *mut *mut c_void,
        sd_size: *mut u32,
    ) -> i32;
}

fn build_user_only_sddl(user_sid: &str) -> String {
    // Protected DACL granting GENERIC_ALL exclusively to the current user SID.
    format!("D:P(A;;GA;;;{user_sid})")
}

fn current_user_sid_string() -> Result<String, String> {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return Err(format!("OpenProcessToken err={}", last_err()));
        }
        let mut needed = 0u32;
        let _ = GetTokenInformation(token, TOKEN_USER_INFO_CLASS, std::ptr::null_mut(), 0, &mut needed);
        if needed == 0 {
            CloseHandle(token);
            return Err(format!("GetTokenInformation size err={}", last_err()));
        }
        let mut buf = vec![0u8; needed as usize];
        let ok = GetTokenInformation(
            token,
            TOKEN_USER_INFO_CLASS,
            buf.as_mut_ptr() as *mut c_void,
            needed,
            &mut needed,
        );
        CloseHandle(token);
        if ok == 0 {
            return Err(format!("GetTokenInformation err={}", last_err()));
        }
        let tu = &*(buf.as_ptr() as *const TOKEN_USER);
        let mut wide_sid: *mut u16 = std::ptr::null_mut();
        if ConvertSidToStringSidW(tu.user.sid, &mut wide_sid) == 0 || wide_sid.is_null() {
            return Err(format!("ConvertSidToStringSidW err={}", last_err()));
        }
        let mut len = 0usize;
        while *wide_sid.add(len) != 0 {
            len += 1;
        }
        let slice = std::slice::from_raw_parts(wide_sid, len);
        let s = String::from_utf16_lossy(slice);
        LocalFree(wide_sid as *mut c_void);
        Ok(s)
    }
}

struct OwnedSd(*mut c_void);
impl Drop for OwnedSd {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe { LocalFree(self.0); }
        }
    }
}

fn build_pipe_sd() -> Result<OwnedSd, String> {
    let sid = current_user_sid_string()?;
    let sddl = build_user_only_sddl(&sid);
    let wsddl = wide(&sddl);
    let mut sd: *mut c_void = std::ptr::null_mut();
    let ok = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            wsddl.as_ptr(),
            SDDL_REVISION_1,
            &mut sd,
            std::ptr::null_mut(),
        )
    };
    if ok == 0 || sd.is_null() {
        return Err(format!("构建管道 ACL 失败 err={}", last_err()));
    }
    Ok(OwnedSd(sd))
}

fn normalize_exe_path(p: &Path) -> String {
    let s = p.to_string_lossy().to_ascii_lowercase();
    s.strip_prefix(r"\\?\").unwrap_or(&s).to_string()
}

fn same_exe_path(a: &Path, b: &Path) -> bool {
    let na = normalize_exe_path(a);
    let nb = normalize_exe_path(b);
    !na.is_empty() && na == nb
}

fn verify_peer_is_barq(pipe: HANDLE, self_exe: &Path) -> Result<u32, String> {
    let mut pid = 0u32;
    let ok = unsafe { GetNamedPipeClientProcessId(pipe, &mut pid) };
    if ok == 0 || pid == 0 {
        return Err(format!("无法获取客户端 PID (err={})", last_err()));
    }
    if pid == std::process::id() {
        return Ok(pid);
    }
    let proc = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if proc.is_null() {
        return Err(format!("拒绝无法验证身份的进程 pid={pid} (err={})", last_err()));
    }
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    let qok = unsafe { QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut len) };
    unsafe { CloseHandle(proc); }
    if qok == 0 || len == 0 {
        return Err(format!("无法查询客户端路径 pid={pid}"));
    }
    let peer_path = std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len as usize]));
    if !same_exe_path(&peer_path, self_exe) {
        return Err(format!(
            "拒绝未授权进程 pid={pid} ({})",
            peer_path.file_name().and_then(|s| s.to_str()).unwrap_or("unknown")
        ));
    }
    Ok(pid)
}

/// Start the daemon-side hardware command server thread.
pub fn start_server() {
    std::thread::spawn(|| {
        let sd = match build_pipe_sd() {
            Ok(sd) => sd,
            Err(e) => {
                crate::events::log(
                    crate::events::Level::Err,
                    "daemon",
                    format!("daemon_ipc 未启动（ACL 构建失败）: {e}"),
                );
                return;
            }
        };
        let self_exe = match std::env::current_exe() {
            Ok(p) => p,
            Err(e) => {
                crate::events::log(
                    crate::events::Level::Err,
                    "daemon",
                    format!("daemon_ipc 未启动（无法获取自身路径）: {e}"),
                );
                return;
            }
        };
        let pname = wide(PIPE_NAME);
        loop {
            let mut sa = SECURITY_ATTRIBUTES {
                n_length: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
                lp_security_descriptor: sd.0,
                b_inherit_handle: 0,
            };
            let pipe = unsafe {
                CreateNamedPipeW(
                    pname.as_ptr(),
                    PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
                    PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                    1,
                    4096,
                    4096,
                    5000,
                    &mut sa,
                )
            };
            if pipe == INVALID_HANDLE_VALUE || pipe.is_null() {
                std::thread::sleep(std::time::Duration::from_millis(500));
                continue;
            }
            let connected = unsafe {
                ConnectNamedPipe(pipe, std::ptr::null_mut()) != 0
                    || last_err() == ERROR_PIPE_CONNECTED
            };
            if connected {
                let reply = match verify_peer_is_barq(pipe, &self_exe) {
                    Ok(_) => {
                        let mut buf = [0u8; 1024];
                        let mut n = 0u32;
                        let ok = unsafe {
                            ReadFile(
                                pipe,
                                buf.as_mut_ptr(),
                                buf.len() as u32,
                                &mut n,
                                std::ptr::null_mut(),
                            ) != 0
                        };
                        if ok && n > 0 {
                            let cmd = String::from_utf8_lossy(&buf[..n as usize]).trim().to_string();
                            match dispatch_local(&cmd) {
                                Ok(()) => "OK\n".to_string(),
                                Err(e) => format!("ERR {}\n", e.replace('\n', " ")),
                            }
                        } else {
                            "ERR 空指令\n".to_string()
                        }
                    }
                    Err(e) => {
                        crate::events::log(crate::events::Level::Warn, "daemon", format!("ipc: {e}"));
                        format!("ERR {e}\n")
                    }
                };
                let mut written = 0u32;
                unsafe {
                    WriteFile(
                        pipe,
                        reply.as_ptr(),
                        reply.len() as u32,
                        &mut written,
                        std::ptr::null_mut(),
                    );
                    FlushFileBuffers(pipe);
                }
            }
            unsafe {
                DisconnectNamedPipe(pipe);
                CloseHandle(pipe);
            }
        }
    });
}

/// Send a hardware command to the live daemon when present, or execute locally
/// when running standalone without a daemon process.
pub fn execute_in_daemon(cmd: &str) -> Result<(), String> {
    if !crate::tray::has_live_daemon() {
        return dispatch_local(cmd);
    }
    let pname = wide(PIPE_NAME);
    unsafe {
        let _ = WaitNamedPipeW(pname.as_ptr(), 3000);
    }
    let h = unsafe {
        CreateFileW(
            pname.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            std::ptr::null_mut(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        )
    };
    if h == INVALID_HANDLE_VALUE || h.is_null() {
        // Fallback to local execution only if pipe is temporarily unreachable.
        return dispatch_local(cmd);
    }
    let payload = format!("{cmd}\n");
    let mut written = 0u32;
    let wok = unsafe {
        WriteFile(
            h,
            payload.as_ptr(),
            payload.len() as u32,
            &mut written,
            std::ptr::null_mut(),
        ) != 0
    };
    if !wok {
        unsafe { CloseHandle(h); }
        return Err(format!("向 daemon 发送硬件指令失败 (err={})", last_err()));
    }
    let mut buf = [0u8; 1024];
    let mut n = 0u32;
    let rok = unsafe {
        ReadFile(
            h,
            buf.as_mut_ptr(),
            buf.len() as u32,
            &mut n,
            std::ptr::null_mut(),
        ) != 0
    };
    unsafe { CloseHandle(h); }
    if !rok || n == 0 {
        return Err("等待 daemon 硬件执行结果超时".into());
    }
    let resp = String::from_utf8_lossy(&buf[..n as usize]).trim().to_string();
    if resp == "OK" {
        Ok(())
    } else if let Some(err) = resp.strip_prefix("ERR ") {
        Err(err.to_string())
    } else {
        Err(format!("daemon 返回异常响应: {resp}"))
    }
}

/// Execute a validated hardware command directly (runs inside the daemon process).
pub fn dispatch_local(cmd: &str) -> Result<(), String> {
    let mut parts = cmd.split_whitespace();
    let op = parts.next().unwrap_or("");
    let arg = parts.next().unwrap_or("");
    match op {
        "ping" => Ok(()),
        "perf" => {
            let cur = crate::its::read_mode();
            if arg == "geek" || cur == "geek" {
                let e = crate::energy::Energy::open()?;
                crate::its::set_mode(arg, Some(&e))
            } else {
                let e = crate::energy::Energy::open().ok();
                crate::its::set_mode(arg, e.as_ref())
            }
        }
        "charge" => crate::energy::Energy::open()?.set_charge_mode(arg),
        "usb" => crate::energy::Energy::open()?.set_usb_mode(arg),
        "fnlock" => {
            let on = match arg {
                "on" => true,
                "off" => false,
                _ => return Err(format!("无效 fnlock 参数: {arg}")),
            };
            crate::energy::Energy::open()?.set_fn_lock(on)
        }
        "kbd_bl" => crate::energy::Energy::open()?.set_kbd_backlight(arg),
        "flip" => {
            let on = match arg {
                "on" => true,
                "off" => false,
                _ => return Err(format!("无效 flip 参数: {arg}")),
            };
            crate::flip::set(on).map(|_| ())
        }
        "dolby_on" => {
            let on = match arg {
                "on" => true,
                "off" => false,
                _ => return Err(format!("无效 dolby_on 参数: {arg}")),
            };
            crate::media::dolby_set(on)
        }
        "dolby_profile" => crate::media::dolby_set_profile(arg),
        "denoise" => {
            let on = match arg {
                "on" => true,
                "off" => false,
                _ => return Err(format!("无效 denoise 参数: {arg}")),
            };
            crate::media::denoise_set(on)
        }
        "display_hz" => {
            let hz: u32 = arg
                .parse()
                .map_err(|_| format!("无效刷新率参数: {arg}"))?;
            crate::display::set_refresh_hz(hz).map(|_| ())
        }
        "eyecare" => {
            let mode = crate::display::EyeCareMode::from_str(arg);
            let k_opt = parts.next().and_then(|s| s.parse::<u32>().ok());
            if let Some(k) = k_opt {
                crate::display::set_custom_kelvin(k);
            }
            crate::display::set_saved_eyecare(mode);
            crate::display::apply_saved_eyecare()
        }
        _ => Err(format!("未知硬件指令: {cmd}")),
    }
}

#[cfg(test)]
mod tests {
    use super::{build_user_only_sddl, same_exe_path};
    use std::path::Path;

    #[test]
    fn build_user_only_sddl_formats_protected_dacl() {
        let sddl = build_user_only_sddl("S-1-5-21-100-200-300-1001");
        assert_eq!(sddl, "D:P(A;;GA;;;S-1-5-21-100-200-300-1001)");
    }

    #[test]
    fn same_exe_path_matches_case_insensitively_and_rejects_others() {
        assert!(same_exe_path(
            Path::new(r"\\?\D:\Projects\barq\target\release\barq.exe"),
            Path::new(r"d:\projects\barq\target\release\BARQ.EXE")
        ));
        assert!(!same_exe_path(
            Path::new(r"C:\Windows\System32\powershell.exe"),
            Path::new(r"D:\Projects\barq\target\release\barq.exe")
        ));
    }
}
