//! Audio & display features backed by system components (Dolby APO / Intel driver).
use std::process::Command;
use std::sync::Mutex;
use std::time::SystemTime;


fn svc_ctl(name: &str, start: bool) -> bool {
    use std::os::windows::process::CommandExt;
    let action = if start { "start" } else { "stop" };
    // 1051 = service cannot accept control messages right now (stop still
    // pending) — retry instead of failing outright (#9-1)
    for _ in 0..5 {
        let out = Command::new("sc").args([action, name]).creation_flags(0x0800_0000).output();
        match out {
            // sc returns 1056 (already running) / 1062 (not started) — treat as success
            Ok(o) => {
                let s = String::from_utf8_lossy(&o.stdout);
                if o.status.success()
                    || s.contains("1056")
                    || s.contains("1062")
                    || s.contains("RUNNING") && start
                {
                    return true;
                }
                if s.contains("1051") {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                    continue;
                }
                return false;
            }
            Err(_) => return false,
        }
    }
    false
}

// ---- Dolby ----
//
// Real control surface (probe-verified on this machine, task #125):
//   C:\ProgramData\Dolby\DAX3\Runtime.xml — the DolbyDAXAPI service's runtime
//   config. HKLM\SOFTWARE\Dolby\DAX\DolbyEnable is an OUTPUT mirror written by
//   the service (writing it is reverted on service restart), NOT an input.
//   The service adopts Runtime.xml edits only while it is STOPPED; edits made
//   while running are overwritten from its in-memory state on restart.
//   Therefore every write here follows: stop DolbyDAXAPI -> edit XML -> start,
//   and the service is brought back to RUNNING even when the edit fails.

const DAX_RUNTIME: &str = r"C:\ProgramData\Dolby\DAX3\Runtime.xml";
const DAX_SERVICE: &str = "DolbyDAXAPI";

#[derive(Clone, Default)]
pub struct DolbyState {
    pub avail: bool,
    pub enabled: bool,
    pub profile: String,
    pub profiles: Vec<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileSig {
    mtime: Option<SystemTime>,
    len: u64,
}

static DAX_CACHE: Mutex<Option<(FileSig, DolbyState)>> = Mutex::new(None);

fn dax_sig() -> Option<FileSig> {
    let m = std::fs::metadata(DAX_RUNTIME).ok()?;
    Some(FileSig { mtime: m.modified().ok(), len: m.len() })
}

fn dax_read() -> Option<String> {
    std::fs::read_to_string(DAX_RUNTIME).ok()
}

fn parse_profiles(x: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = x;
    while let Some(p) = rest.find("<ProfileItem Name=\"") {
        rest = &rest[p + 19..];
        if let Some(e) = rest.find('"') {
            out.push(rest[..e].to_string());
            rest = &rest[e..];
        } else {
            break;
        }
    }
    out
}

/// Extract the `value` attribute of the first `<tag ...>` occurrence.
fn xml_attr_value(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}");
    let start = xml.find(&open)? + open.len();
    let rest = &xml[start..];
    let end = rest.find('>')?;
    let head = &rest[..end];
    let vpos = head.find("value=\"")? + 7;
    let vrest = &head[vpos..];
    let vend = vrest.find('"')?;
    Some(vrest[..vend].to_string())
}

/// Cached Dolby runtime snapshot keyed by Runtime.xml (mtime, len).
/// Replaces 3 full disk reads + parses per sampler tick with 1 stat call.
pub fn dolby_state() -> DolbyState {
    let Some(sig) = dax_sig() else {
        *DAX_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
        return DolbyState::default();
    };
    {
        let g = DAX_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((cached_sig, st)) = g.as_ref() {
            if *cached_sig == sig {
                return st.clone();
            }
        }
    }
    let Some(x) = dax_read() else {
        return DolbyState::default();
    };
    let ns = x.find("<ns>");
    let parseable = ns.is_some() && x.contains("SelectedMainProfile");
    let avail = parseable && svc_state(DAX_SERVICE) != "unknown";
    let enabled = ns
        .and_then(|i| xml_attr_value(&x[i..], "internal_speaker"))
        .map(|v| v == "true")
        .unwrap_or(false);
    let profile = xml_attr_value(&x, "SelectedMainProfile").unwrap_or_default();
    let profiles = if avail { parse_profiles(&x) } else { Vec::new() };
    let st = DolbyState { avail, enabled, profile, profiles };
    *DAX_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((sig, st.clone()));
    st
}

pub fn dolby_available() -> bool {
    dolby_state().avail
}

/// True when DAX processing is enabled for the internal speakers
/// (Runtime.xml ns/internal_speaker — the switch the service actually honors).
pub fn dolby_enabled() -> bool {
    dolby_state().enabled
}

/// Profile names actually present in the service's ProfileList.
pub fn dolby_profiles() -> Vec<String> {
    dolby_state().profiles
}

fn svc_state(name: &str) -> String {
    use std::os::windows::process::CommandExt;
    let out = Command::new("sc").args(["query", name]).creation_flags(0x0800_0000).output();
    match out {
        Ok(o) => {
            let s = String::from_utf8_lossy(&o.stdout);
            for line in s.lines() {
                if line.contains("STATE") {
                    if line.contains("STOPPED") { return "stopped".into(); }
                    if line.contains("RUNNING") { return "running".into(); }
                    return "pending".into();
                }
            }
            "unknown".into()
        }
        Err(_) => "unknown".into(),
    }
}

fn svc_wait(name: &str, want: &str, timeout_ms: u64) -> bool {
    let start = std::time::Instant::now();
    loop {
        if svc_state(name) == want { return true; }
        if start.elapsed().as_millis() as u64 > timeout_ms { return false; }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// Stop the DAX service, apply an edit to Runtime.xml, then start it again.
/// The service is always brought back to RUNNING, even when the edit fails.
fn dax_edit<F: FnOnce(&str) -> Result<String, String>>(edit: F) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    let sc = |action: &str| {
        let _ = Command::new("sc").args([action, DAX_SERVICE]).creation_flags(0x0800_0000).output();
    };
    // Read + compute the new XML BEFORE stopping the service: a parse/edit
    // failure must not touch the service at all (#127-3).
    let original = dax_read().ok_or("读取 Dolby 运行时配置失败")?;
    let new_xml = edit(&original)?;
    sc("stop");
    let stopped = svc_wait(DAX_SERVICE, "stopped", 8000);
    let result = (|| -> Result<(), String> {
        if !stopped {
            return Err("停止 Dolby 服务超时，请稍后重试".into());
        }
        std::fs::write(DAX_RUNTIME, &new_xml)
            .map_err(|_| "写入 Dolby 配置失败（需管理员权限）".to_string())
    })();
    if result.is_err() && stopped {
        // Roll back to the in-memory original so the service restarts with the
        // exact prior state even if a partial write landed.
        let _ = std::fs::write(DAX_RUNTIME, &original);
    }
    sc("start");
    let running = svc_wait(DAX_SERVICE, "running", 8000);
    *DAX_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    match result {
        Err(e) => Err(e),
        Ok(()) if !running => Err("Dolby 服务未能恢复运行，请检查服务状态".into()),
        Ok(()) => Ok(()),
    }
}

/// Replace `value="..."` inside the first `<tag ...>` after position `from`.
fn replace_attr(xml: &str, from: usize, tag: &str, new_val: &str) -> Result<String, String> {
    let open = format!("<{tag}");
    let rel = xml[from..].find(&open).ok_or(format!("Dolby 配置缺少 {tag} 节点"))?;
    let tag_start = from + rel;
    let head_end = tag_start + xml[tag_start..].find('>').ok_or("Dolby 配置格式异常")?;
    let head = &xml[tag_start..head_end];
    let vrel = head.find("value=\"").ok_or(format!("{tag} 缺少 value 属性"))? + 7;
    let vstart = tag_start + vrel;
    let vend = vstart + xml[vstart..head_end].find('"').ok_or("Dolby 配置格式异常")?;
    Ok(format!("{}{}{}", &xml[..vstart], new_val, &xml[vend..]))
}

/// Toggle DAX processing for internal speakers. Takes effect after the DAX
/// service reloads the config (stop -> edit -> start, done here).
pub fn dolby_set(on: bool) -> Result<(), String> {
    dax_edit(|xml| {
        let ns = xml.find("<ns>").ok_or("Dolby 配置缺少 ns 节点")?;
        replace_attr(xml, ns, "internal_speaker", if on { "true" } else { "false" })
    })
}

/// Select a main profile that exists in the service's ProfileList.
pub fn dolby_set_profile(p: &str) -> Result<(), String> {
    if !dolby_profiles().iter().any(|n| n == p) {
        return Err(format!("本机 Dolby 无「{p}」档位"));
    }
    dax_edit(|xml| replace_attr(xml, 0, "SelectedMainProfile", p))
}

pub fn open_dolby_access() {
    use std::os::windows::process::CommandExt;
    let _ = Command::new("explorer.exe")
        .arg("shell:AppsFolder\\DolbyLaboratories.DolbyAccess_rz1tebttyb220!App")
        .creation_flags(0x0800_0000).spawn();
}
// ---- Intel Video Super Resolution ----

fn intel_class_key() -> Option<String> {
    use crate::ffi::{
        HANDLE, HKEY_LOCAL_MACHINE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW, wide,
    };
    const BASE: &str = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    // Direct registry read avoids spawning up to 16 reg.exe subprocesses at startup.
    for i in 0u32..0x10 {
        let sub = format!("{BASE}\\{i:04x}");
        unsafe {
            let mut key: HANDLE = std::ptr::null_mut();
            if RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(&sub).as_ptr(), 0, KEY_READ, &mut key) != 0 {
                continue;
            }
            let mut ty: u32 = 0;
            let mut buf = [0u8; 512];
            let mut size = buf.len() as u32;
            let r = RegQueryValueExW(
                key,
                wide("DriverDesc").as_ptr(),
                std::ptr::null_mut(),
                &mut ty,
                buf.as_mut_ptr(),
                &mut size,
            );
            RegCloseKey(key);
            if r == 0 && (ty == 1 || ty == 2) {
                let u: Vec<u16> = buf[..(size as usize & !1)]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                let s = String::from_utf16_lossy(&u);
                if s.contains("Intel") && s.contains("Graphics") {
                    return Some(sub);
                }
            }
        }
    }
    None
}

pub fn vsr_available() -> bool { intel_class_key().is_some() }

pub fn open_intel_graphics() {
    use std::os::windows::process::CommandExt;
    let exe = r"C:\Program Files\Intel\Intel Graphics Software\IntelGraphicsSoftware.exe";
    if std::path::Path::new(exe).exists() {
        let _ = Command::new(exe).creation_flags(0x0800_0000).spawn();
    } else {
        let _ = Command::new("explorer.exe")
            .arg("shell:AppsFolder\\AppUp.IntelGraphicsExperience_8j3eq9eme6ctt!App")
            .creation_flags(0x0800_0000).spawn();
    }
}

/// Restart Audiosrv so endpoint FX properties are re-read (used by denoise).
/// Waits until the service is really stopped before starting (no fixed sleep)
/// and verifies RUNNING; on any failure it still tries to bring the service
/// back to RUNNING before returning Err — same policy as dax_edit (#9-1, #31-N5).
fn restart_audio() -> Result<(), String> {
    if !svc_ctl("Audiosrv", false) {
        return Err("停止音频服务失败，请稍后重试".into());
    }
    let stopped = svc_wait("Audiosrv", "stopped", 8000);
    if stopped && svc_ctl("Audiosrv", true) && svc_wait("Audiosrv", "running", 8000) {
        return Ok(());
    }
    // Best-effort recovery: never leave Audiosrv stopped. Retry start once
    // more, then verify running; report whether recovery succeeded.
    std::thread::sleep(std::time::Duration::from_millis(500));
    let recovered = svc_ctl("Audiosrv", true) && svc_wait("Audiosrv", "running", 8000);
    let reason = if stopped { "启动音频服务失败" } else { "停止音频服务超时" };
    if recovered {
        Err(format!("{reason}；已自动恢复运行，但重启未完成，请重试"))
    } else {
        Err(format!("{reason}；已尝试恢复运行仍失败，请手动启动 Windows Audio 服务"))
    }
}

// ---- Speaker voice isolation (approximation via Windows audio enhancements off) ----

pub fn denoise_enabled() -> bool { crate::settings::get_bool("spk_denoise", false) }

/// Registry value on each endpoint's FxProperties key: DisableEnhancements.
const FX_DISABLE_VALUE: &str = "{1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5";

/// Write the per-endpoint "disable audio enhancements" DWORD through the
/// registry API. Replaces the PowerShell script whose
/// $ErrorActionPreference='SilentlyContinue' swallowed every endpoint failure
/// and always exited 0 — failures are now collected and reported (#9-10).
fn fx_disable_write(on: bool) -> Result<(), String> {
    use crate::ffi::{
        RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegSetValueExW, HANDLE, HKEY_LOCAL_MACHINE,
        KEY_READ, KEY_SET_VALUE, REG_DWORD, wide,
    };
    const RENDER: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render";
    let data = (if on { 1u32 } else { 0u32 }).to_ne_bytes();
    unsafe {
        let mut root: HANDLE = std::ptr::null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, wide(RENDER).as_ptr(), 0, KEY_READ, &mut root) != 0 {
            return Err("无法打开音频端点注册表项（需管理员权限）".into());
        }
        let mut failed: Vec<String> = Vec::new();
        let mut idx = 0u32;
        loop {
            let mut name = [0u16; 100];
            let mut len = name.len() as u32;
            let rc = RegEnumKeyExW(root, idx, name.as_mut_ptr(), &mut len,
                std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            if rc == 259 { break; } // ERROR_NO_MORE_ITEMS: enumeration complete
            if rc != 0 {
                // unexpected error: record it and stop enumerating; the tail
                // below reports it together with any failed endpoint writes
                failed.push(format!("枚举第 {idx} 项失败(err={rc})"));
                break;
            }
            idx += 1;
            let endpoint = String::from_utf16_lossy(&name[..len as usize]);
            let mut fx: HANDLE = std::ptr::null_mut();
            let path = format!("{endpoint}\\FxProperties");
            match RegOpenKeyExW(root, wide(&path).as_ptr(), 0, KEY_SET_VALUE, &mut fx) {
                0 => {}
                2 => continue, // no FxProperties key on this endpoint — nothing to write
                _ => { failed.push(endpoint); continue; }
            }
            let ok = RegSetValueExW(fx, wide(FX_DISABLE_VALUE).as_ptr(), 0, REG_DWORD,
                data.as_ptr(), data.len() as u32) == 0;
            RegCloseKey(fx);
            if !ok { failed.push(endpoint); }
        }
        RegCloseKey(root);
        if failed.is_empty() {
            Ok(())
        } else {
            Err(format!("写入音频增强设置失败（需管理员权限），{} 项未完成: {}",
                failed.len(), failed.join(", ")))
        }
    }
}

/// Disables all audio enhancements on render endpoints (approximates voice-only playback).
/// Real per-app AI voice isolation needs the OEM APO; we do the system-level part.
/// Settings persist only after the system change fully succeeded (#9-9).
pub fn denoise_set(on: bool) -> Result<(), String> {
    fx_disable_write(on)?;
    restart_audio()?;
    crate::settings::set_bool("spk_denoise", on);
    Ok(())
}