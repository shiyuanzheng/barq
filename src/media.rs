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
    /// Active custom subprofile under `<ProfileItem Name="personalize">` (e.g. `"user1"`, `"user2"`).
    pub subprofile: String,
    /// Existing `<SubProfileItem Name="...">` entries actually present in Runtime.xml.
    pub subprofiles: Vec<String>,
    /// `output-mode-partial-surround-virtualizer-enable` of the active custom subprofile.
    pub surround_virtualizer: Option<bool>,
    /// `volume-leveler-enable` of the active custom subprofile.
    pub volume_leveler: Option<bool>,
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

fn find_personalize_span(xml: &str) -> Option<(usize, usize)> {
    let start = xml.find("<ProfileItem Name=\"personalize\">")?;
    let end = start + xml[start..].find("</ProfileItem>")? + "</ProfileItem>".len();
    Some((start, end))
}

fn xml_tag_text(xml: &str, tag: &str) -> Option<String> {
    let open = format!("<{tag}>");
    let close = format!("</{tag}>");
    let s = xml.find(&open)? + open.len();
    let e = s + xml[s..].find(&close)?;
    Some(xml[s..e].trim().to_string())
}

fn find_subprofile_span(block: &str, sub: &str) -> Option<(usize, usize)> {
    let marker = format!("<SubProfileItem Name=\"{sub}\">");
    let start = block.find(&marker)?;
    let end = start + block[start..].find("</SubProfileItem>")? + "</SubProfileItem>".len();
    Some((start, end))
}

fn parse_setting_bool(block: &str, setting_name: &str) -> Option<bool> {
    let marker = format!("<Setting Name=\"{setting_name}\"");
    let start = block.find(&marker)? + marker.len();
    let rest = &block[start..];
    let end = rest.find('>')?;
    let head = &rest[..end];
    let vpos = head.find("Value=\"")? + 7;
    let vrest = &head[vpos..];
    let vend = vrest.find('"')?;
    match &vrest[..vend] {
        "1" | "true" => Some(true),
        "0" | "false" => Some(false),
        _ => None,
    }
}

fn parse_personalize_state(xml: &str) -> (String, Vec<String>, Option<bool>, Option<bool>) {
    let Some((ps, pe)) = find_personalize_span(xml) else {
        return (String::new(), Vec::new(), None, None);
    };
    let pblock = &xml[ps..pe];
    let selected = xml_tag_text(pblock, "SelectedSubProfile").unwrap_or_default();
    let mut subs = Vec::new();
    let mut rest = pblock;
    while let Some(pos) = rest.find("<SubProfileItem Name=\"") {
        rest = &rest[pos + 22..];
        if let Some(end) = rest.find('"') {
            subs.push(rest[..end].to_string());
            rest = &rest[end..];
        } else {
            break;
        }
    }
    let active_sub = if !selected.is_empty() {
        selected.as_str()
    } else {
        subs.first().map(|s| s.as_str()).unwrap_or("")
    };
    let (surround, leveler) = if let Some((ss, se)) = find_subprofile_span(pblock, active_sub) {
        let sblock = &pblock[ss..se];
        (
            parse_setting_bool(sblock, "output-mode-partial-surround-virtualizer-enable"),
            parse_setting_bool(sblock, "volume-leveler-enable"),
        )
    } else {
        (None, None)
    };
    (selected, subs, surround, leveler)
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
                let mut st = st.clone();
                drop(g);
                // Voice/Dynamic selection may not rewrite Runtime.xml, and the
                // first tick at startup may have cached only the 4-item XML
                // ProfileList before DAX RPC came online. Whenever DAX RPC
                // answers, upgrade both active profile AND all 6 canonical modes.
                if st.avail {
                    if let Some(rpc_enable) = dax_rpc::dolby_enable() {
                        st.enabled = rpc_enable;
                    }
                    if let Some(rpc_profile) = dax_rpc::active_profile() {
                        st.profile = rpc_profile.to_string();
                        let needs_upgrade = st.profiles.len() < 6;
                        if needs_upgrade {
                            st.profiles = ["dynamic", "game", "movie", "music", "voice", "personalize"]
                                .iter()
                                .map(|p| (*p).to_string())
                                .collect();
                            *DAX_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((sig, st.clone()));
                        }
                    }
                }
                return st;
            }
        }
    }
    let Some(x) = dax_read() else {
        return DolbyState::default();
    };
    let ns = x.find("<ns>");
    let parseable = ns.is_some() && x.contains("SelectedMainProfile");
    let avail = parseable && svc_state(DAX_SERVICE) != "unknown";
    let mut enabled = ns
        .and_then(|i| xml_attr_value(&x[i..], "internal_speaker"))
        .map(|v| v == "true")
        .unwrap_or(false);
    let mut profile = xml_attr_value(&x, "SelectedMainProfile").unwrap_or_default();
    let mut profiles = if avail { parse_profiles(&x) } else { Vec::new() };
    // Runtime.xml ProfileList is only the persisted subset (this machine:
    // music/movie/personalize/game). Dolby Access exposes all 6 modes
    // (dynamic/game/movie/music/voice/personalize) through the DAX RPC client,
    // so when that client answers, its ActiveProfile is authoritative and all
    // 6 canonical modes are offered.
    if avail {
        if let Some(rpc_enable) = dax_rpc::dolby_enable() {
            enabled = rpc_enable;
        }
        if let Some(rpc_profile) = dax_rpc::active_profile() {
            profile = rpc_profile.to_string();
            profiles = ["dynamic", "game", "movie", "music", "voice", "personalize"]
                .iter()
                .map(|p| (*p).to_string())
                .collect();
        }
    }
    let (subprofile, subprofiles, surround_virtualizer, volume_leveler) = if avail {
        parse_personalize_state(&x)
    } else {
        (String::new(), Vec::new(), None, None)
    };
    let st = DolbyState {
        avail,
        enabled,
        profile,
        profiles,
        subprofile,
        subprofiles,
        surround_virtualizer,
        volume_leveler,
    };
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

/// Toggle DAX processing via the DAX RPC client (the same path Dolby Access
/// uses), avoiding a `DolbyDAXAPI` service restart that would invalidate an
/// open Dolby Access RPC handle (0x80070006 E_HANDLE crash). Only falls back
/// to editing Runtime.xml when the Dolby Access package is absent; never
/// restarts the service behind an installed Dolby Access on an RPC error.
pub fn dolby_set(on: bool) -> Result<(), String> {
    match dax_rpc::set_dolby_enable(on) {
        Ok(()) => {
            *DAX_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
            Ok(())
        }
        Err(dax_rpc::EnableError::Rpc(e)) => Err(e),
        Err(dax_rpc::EnableError::ClientAbsent) => dax_edit(|xml| {
            let ns = xml.find("<ns>").ok_or("Dolby 配置缺少 ns 节点")?;
            replace_attr(xml, ns, "internal_speaker", if on { "true" } else { "false" })
        }),
    }
}

/// Select a main profile. Prefer the DAX RPC client (the only route that
/// can select Voice, which is absent from Runtime.xml ProfileList on this
/// machine); fall back to the stopped-service Runtime.xml edit for profiles
/// that exist there. Never fabricate a Voice ProfileItem in Runtime.xml.
pub fn dolby_set_profile(p: &str) -> Result<(), String> {
    let is_canonical = matches!(
        p,
        "dynamic" | "movie" | "music" | "game" | "voice" | "personalize"
    );
    if !is_canonical && !dolby_profiles().iter().any(|n| n == p) {
        return Err(format!("本机 Dolby 无「{p}」档位"));
    }
    match dax_rpc::set_active_profile(p) {
        Ok(()) => {
            *DAX_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return Ok(());
        }
        Err(e) if p == "voice" || p == "dynamic" => return Err(e),
        Err(_) => {}
    }
    dax_edit(|xml| replace_attr(xml, 0, "SelectedMainProfile", p))
}

/// RPC-only profile write with read-back verification. Works for standard
/// users when the DAX service allows it; returns the real HRESULT/error
/// otherwise. Never falls back to Runtime.xml edits and never reports
/// success without a matching read-back.
pub fn dolby_set_profile_rpc(p: &str) -> Result<(), String> {
    let is_canonical = matches!(
        p,
        "dynamic" | "movie" | "music" | "game" | "voice" | "personalize"
    );
    if !is_canonical && !dolby_profiles().iter().any(|n| n == p) {
        return Err(format!("本机 Dolby 无「{p}」档位"));
    }
    let r = dax_rpc::set_active_profile(p);
    if r.is_ok() {
        *DAX_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
    r
}

fn replace_personalize_subprofile(xml: &str, sub: &str) -> Result<String, String> {
    let (ps, pe) = find_personalize_span(xml).ok_or("Dolby 配置缺少 personalize 节点")?;
    let pblock = &xml[ps..pe];
    if find_subprofile_span(pblock, sub).is_none() {
        return Err(format!("Dolby 配置中不存在「{sub}」定制预设，请先在 Dolby Access 中创建"));
    }
    let open = "<SelectedSubProfile>";
    let close = "</SelectedSubProfile>";
    let rel_s = pblock.find(open).ok_or("Dolby 配置缺少 SelectedSubProfile 节点")? + open.len();
    let rel_e = rel_s + pblock[rel_s..].find(close).ok_or("Dolby 配置格式异常")?;
    Ok(format!("{}{}{}", &xml[..ps + rel_s], sub, &xml[ps + rel_e..]))
}

fn replace_subprofile_setting(xml: &str, setting_name: &str, on: bool) -> Result<String, String> {
    let (ps, pe) = find_personalize_span(xml).ok_or("Dolby 配置缺少 personalize 节点")?;
    let pblock = &xml[ps..pe];
    let sub = xml_tag_text(pblock, "SelectedSubProfile")
        .filter(|s| !s.is_empty())
        .ok_or("未找到当前生效的定制预设")?;
    let (ss, se) = find_subprofile_span(pblock, &sub)
        .ok_or_else(|| format!("Dolby 配置缺少定制预设「{sub}」"))?;
    let sblock = &pblock[ss..se];
    let marker = format!("<Setting Name=\"{setting_name}\"");
    let mrel = sblock
        .find(&marker)
        .ok_or_else(|| format!("当前定制预设缺少 {setting_name} 项"))?;
    let head_end = mrel + sblock[mrel..].find('>').ok_or("Dolby 配置格式异常")?;
    let head = &sblock[mrel..head_end];
    let vrel = head.find("Value=\"").ok_or("Setting 缺少 Value 属性")? + 7;
    let vstart = ps + ss + mrel + vrel;
    let vend = vstart + xml[vstart..ps + ss + head_end].find('"').ok_or("Dolby 配置格式异常")?;
    Ok(format!("{}{}{}", &xml[..vstart], if on { "1" } else { "0" }, &xml[vend..]))
}

/// Switch the active custom subprofile (`user1` / `user2` / `user3`) inside
/// `Runtime.xml` (only for subprofiles that already exist in the file) and
/// verify read-back after the DAX service restarts.
#[allow(dead_code)]
pub fn dolby_set_subprofile(sub: &str) -> Result<(), String> {
    let cur = dolby_state();
    if !cur.subprofiles.iter().any(|s| s == sub) {
        return Err(format!("本机尚未创建「{sub}」预设，请先在 Dolby Access 中保存"));
    }
    dax_edit(|xml| replace_personalize_subprofile(xml, sub))?;
    let after = dolby_state();
    if after.subprofile == sub {
        Ok(())
    } else {
        Err(format!("定制预设切换回读不一致（当前：{}）", after.subprofile))
    }
}

/// Toggle `output-mode-partial-surround-virtualizer-enable` or
/// `volume-leveler-enable` on the active custom subprofile and verify read-back.
#[allow(dead_code)]
pub fn dolby_set_custom_setting(setting_name: &str, on: bool) -> Result<(), String> {
    if setting_name != "output-mode-partial-surround-virtualizer-enable"
        && setting_name != "volume-leveler-enable"
    {
        return Err(format!("不支持修改 Dolby 设置项：{setting_name}"));
    }
    dax_edit(|xml| replace_subprofile_setting(xml, setting_name, on))?;
    let after = dolby_state();
    let readback = match setting_name {
        "output-mode-partial-surround-virtualizer-enable" => after.surround_virtualizer,
        "volume-leveler-enable" => after.volume_leveler,
        _ => None,
    };
    if readback == Some(on) {
        Ok(())
    } else {
        Err("Dolby 定制项写入后回读不一致".into())
    }
}

/// Read-only DAX RPC probe for diagnostics (`barq dolby probe`).
pub fn dolby_rpc_probe() -> String {
    dax_rpc::probe()
}

pub fn open_dolby_access() {
    use std::os::windows::process::CommandExt;
    let _ = Command::new("explorer.exe")
        .arg("shell:AppsFolder\\DolbyLaboratories.DolbyAccess_rz1tebttyb220!App")
        .creation_flags(0x0800_0000).spawn();
}
// ---- DAX RPC client (Dolby Access DAX.CDolbyDAX) ----
//
// Why this exists: Runtime.xml ProfileList on this ThinkBook contains only
// music/movie/personalize/game, yet Dolby Access and Lenovo PC Manager both
// offer 语音 (Voice). Voice is selected through the DAX service's RPC
// interface, not by inventing a ProfileItem in Runtime.xml.
//
// Route (verified against the installed package's DAX.winmd, Dolby Access
// 3.27.14810.0): DAX.CDolbyDAX in DAXRPCClient.dll exposes
// IDolbyDAX {4378E64E-3782-3C8C-A061-84D43CB11332} with
// get_ActiveProfile/put_ActiveProfile as methods 8/9 after IInspectable.
// ActiveProfile mapping: movie=0 music=1 game=2 voice=3 personalize=4
// dynamic=5.
//
// Windows will not map executable images out of WindowsApps into a process
// without package identity, so the client DLL (plus the AppContainer CRT
// *_app.dll files from Microsoft.VCLibs.140.00) is copied at runtime from
// the already-installed, licensed packages into %LOCALAPPDATA%\Barq\
// dax-cache and byte-compared before loading. Nothing Dolby/Microsoft is
// redistributed with Barq; if Dolby Access is absent this simply fails and
// the Runtime.xml path remains.
mod dax_rpc {
    use std::ffi::c_void;
    use std::path::{Path, PathBuf};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    type HResult = i32;
    type HString = *mut c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Guid {
        data1: u32,
        data2: u16,
        data3: u16,
        data4: [u8; 8],
    }

    const IID_IDOLBY_DAX: Guid = Guid {
        data1: 0x4378_e64e,
        data2: 0x3782,
        data3: 0x3c8c,
        data4: [0xa0, 0x61, 0x84, 0xd4, 0x3c, 0xb1, 0x13, 0x32],
    };

    #[repr(C)]
    struct IUnknownVtbl {
        query_interface: unsafe extern "system" fn(*mut c_void, *const Guid, *mut *mut c_void) -> HResult,
        add_ref: unsafe extern "system" fn(*mut c_void) -> u32,
        release: unsafe extern "system" fn(*mut c_void) -> u32,
    }

    #[repr(C)]
    struct IInspectableVtbl {
        base: IUnknownVtbl,
        get_iids: usize,
        get_runtime_class_name: usize,
        get_trust_level: usize,
    }

    #[repr(C)]
    struct IActivationFactoryVtbl {
        base: IInspectableVtbl,
        activate_instance: unsafe extern "system" fn(*mut c_void, *mut *mut c_void) -> HResult,
    }

    // Only the prefix up to put_ActiveProfile is declared; method order is
    // exactly the DAX.winmd IDolbyDAX order and must not change.
    #[repr(C)]
    struct IDolbyDaxVtbl {
        base: IInspectableVtbl,
        open_rpc_endpoint: unsafe extern "system" fn(*mut c_void, *mut i64) -> HResult,
        close_rpc_endpoint: unsafe extern "system" fn(*mut c_void) -> HResult,
        get_version_number: usize,
        is_dax_endpoint: usize,
        initialize: unsafe extern "system" fn(*mut c_void, HString, *mut u8) -> HResult,
        initialize_ex: usize,
        get_dolby_enable: unsafe extern "system" fn(*mut c_void, *mut u8) -> HResult,
        put_dolby_enable: unsafe extern "system" fn(*mut c_void, u8) -> HResult,
        get_active_profile: unsafe extern "system" fn(*mut c_void, *mut i32) -> HResult,
        put_active_profile: unsafe extern "system" fn(*mut c_void, i32) -> HResult,
    }

    #[link(name = "kernel32")]
    extern "system" {
        fn LoadLibraryExW(path: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
        fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
        fn FreeLibrary(module: *mut c_void) -> i32;
        fn GetLastError() -> u32;
    }

    // WinRT string APIs live in combase.dll; the import library shipped with
    // the Windows SDK is runtimeobject.lib (there is no standalone combase.lib
    // in the um lib directory — linking "combase" fails with LNK1181).
    #[link(name = "runtimeobject")]
    extern "system" {
        fn WindowsCreateString(src: *const u16, len: u32, out: *mut HString) -> HResult;
        fn WindowsDeleteString(s: HString) -> HResult;
        fn WindowsGetStringRawBuffer(s: HString, len: *mut u32) -> *const u16;
    }

    #[link(name = "advapi32")]
    extern "system" {
        fn GetUserNameW(buf: *mut u16, size: *mut u32) -> i32;
    }

    const LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR: u32 = 0x0000_0100;
    const LOAD_LIBRARY_SEARCH_SYSTEM32: u32 = 0x0000_0800;

    struct Session {
        module: *mut c_void,
        factory: *mut c_void,
        dax: *mut c_void,
        rpc_open: bool,
    }
    // The session is only ever touched under SESSION's mutex.
    unsafe impl Send for Session {}

    impl Drop for Session {
        fn drop(&mut self) {
            unsafe {
                if !self.dax.is_null() {
                    if self.rpc_open {
                        let vtbl = &*(*(self.dax as *const *const IDolbyDaxVtbl));
                        let _ = (vtbl.close_rpc_endpoint)(self.dax);
                    }
                    release(self.dax);
                }
                if !self.factory.is_null() {
                    release(self.factory);
                }
                if !self.module.is_null() {
                    FreeLibrary(self.module);
                }
            }
        }
    }

    static SESSION: Mutex<Option<Session>> = Mutex::new(None);
    static LAST_TRY: Mutex<Option<Instant>> = Mutex::new(None);
    static PROFILE_CACHE: Mutex<Option<(Instant, Option<&'static str>)>> = Mutex::new(None);
    static ENABLE_CACHE: Mutex<Option<(Instant, Option<bool>)>> = Mutex::new(None);

    pub enum EnableError {
        ClientAbsent,
        Rpc(String),
    }

    unsafe fn release(obj: *mut c_void) {
        let vtbl = &*(*(obj as *const *const IUnknownVtbl));
        (vtbl.release)(obj);
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    struct OwnedHString(HString);
    impl OwnedHString {
        fn new(s: &str) -> Option<Self> {
            let w: Vec<u16> = s.encode_utf16().collect();
            let mut h: HString = std::ptr::null_mut();
            let hr = unsafe { WindowsCreateString(w.as_ptr(), w.len() as u32, &mut h) };
            if hr < 0 { None } else { Some(Self(h)) }
        }
    }
    impl Drop for OwnedHString {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe { WindowsDeleteString(self.0) };
            }
        }
    }

    fn profile_name(index: i32) -> Option<&'static str> {
        match index {
            0 => Some("movie"),
            1 => Some("music"),
            2 => Some("game"),
            3 => Some("voice"),
            4 => Some("personalize"),
            5 => Some("dynamic"),
            _ => None,
        }
    }

    fn profile_index(name: &str) -> Option<i32> {
        match name {
            "movie" => Some(0),
            "music" => Some(1),
            "game" => Some(2),
            "voice" => Some(3),
            "personalize" | "custom" => Some(4),
            "dynamic" => Some(5),
            _ => None,
        }
    }

    fn cache_dir() -> Option<PathBuf> {
        let local = std::env::var_os("LOCALAPPDATA")?;
        Some(PathBuf::from(local).join("Barq").join("dax-cache"))
    }

    /// Last known good package paths, written by whichever process could
    /// resolve them (elevated probe, registry, or the Appx query). Reading
    /// this manifest needs no privileges at all.
    fn read_source_manifest() -> Vec<(String, PathBuf)> {
        let Some(cache) = cache_dir() else { return Vec::new() };
        let Ok(txt) = std::fs::read_to_string(cache.join("sources.txt")) else { return Vec::new() };
        txt.lines()
            .filter_map(|l| {
                let (k, v) = l.split_once('=')?;
                let p = PathBuf::from(v);
                p.is_dir().then(|| (k.to_string(), p))
            })
            .collect()
    }

    fn write_source_manifest(entries: &[(String, PathBuf)]) {
        let Some(cache) = cache_dir() else { return };
        let _ = std::fs::create_dir_all(&cache);
        let txt: String = entries.iter().map(|(k, v)| format!("{k}={}\n", v.display())).collect();
        let tmp = cache.join("sources.tmp");
        if std::fs::write(&tmp, txt).is_ok() {
            let _ = std::fs::rename(&tmp, cache.join("sources.txt"));
        }
    }

    /// Get-AppxPackage works for the current user WITHOUT elevation (it uses
    /// the per-user PackageManager API). WindowsPowerShell is always present
    /// on Windows 10/11; this is a one-shot ~1.5 s query, cached afterwards.
    fn package_path_via_appx_query(prefix: &str) -> Option<PathBuf> {
        use std::os::windows::process::CommandExt;
        use std::process::Command;
        let name = prefix.trim_end_matches('_');
        let script = if name.contains("VCLibs") {
            format!("(Get-AppxPackage -Name '{name}' | Where-Object Architecture -eq 'X64' | Select-Object -First 1).InstallLocation")
        } else {
            format!("(Get-AppxPackage -Name '{name}').InstallLocation")
        };
        let out = Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", &script])
            .creation_flags(0x0800_0000)
            .output()
            .ok()?;
        if !out.status.success() {
            return None;
        }
        let s = String::from_utf8_lossy(&out.stdout).trim().to_string();
        if s.is_empty() { return None; }
        let p = PathBuf::from(s);
        p.is_dir().then_some(p)
    }

    /// Resolve an installed package directory without requiring elevation.
    /// WindowsApps allows reading known exact paths for standard users but
    /// denies directory enumeration, which is why the old read_dir-only
    /// route worked in the elevated CLI probe yet failed in the UI process.
    /// Order: per-user registry → cached manifest → enumeration (elevated)
    /// → per-user Appx query (PowerShell, no elevation, one-shot).
    fn find_package(prefix: &str) -> Option<PathBuf> {
        let marker_ok = |p: &PathBuf| {
            p.join("DAXRPCClient.dll").exists() || p.join("vcruntime140_app.dll").exists()
        };
        // 1) Per-user registry (no elevation).
        if let Some(p) = package_path_from_registry(prefix) {
            if marker_ok(&p) { return Some(p); }
        }
        // 2) Manifest written by a previous successful resolution.
        for (k, p) in read_source_manifest() {
            if k == prefix && marker_ok(&p) {
                return Some(p);
            }
        }
        // 3) Directory enumeration (works elevated; denied for standard users).
        if let Some(p) = enumerate_package(prefix) {
            remember_source(prefix, &p);
            return Some(p);
        }
        // 4) Per-user Appx query via PowerShell (no elevation, one-shot).
        if let Some(p) = package_path_via_appx_query(prefix) {
            if marker_ok(&p) {
                remember_source(prefix, &p);
                return Some(p);
            }
        }
        None
    }

    fn remember_source(prefix: &str, p: &Path) {
        let mut entries: Vec<(String, PathBuf)> = read_source_manifest()
            .into_iter()
            .filter(|(k, _)| k != prefix)
            .collect();
        entries.push((prefix.to_string(), p.to_path_buf()));
        write_source_manifest(&entries);
    }

    fn enumerate_package(prefix: &str) -> Option<PathBuf> {
        let root = Path::new(r"C:\Program Files\WindowsApps");
        let mut best: Option<PathBuf> = None;
        for entry in std::fs::read_dir(root).ok()?.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.starts_with(prefix) && name.contains("_x64__") {
                if best.as_ref().map(|b| name > b.file_name().unwrap_or_default().to_string_lossy().to_string()).unwrap_or(true) {
                    best = Some(entry.path());
                }
            }
        }
        best
    }

    /// Per-user package registry: HKCU\...\ActivatableClasses\Package\<full name>
    /// holds InstallLocation (or PackageRootFolder) for COM-activatable apps.
    /// Framework packages (VCLibs) usually have no key here — those fall
    /// through to the cached manifest / query routes below.
    fn package_path_from_registry(prefix: &str) -> Option<PathBuf> {
        use crate::ffi::{
            RegCloseKey, RegEnumKeyExW, RegOpenKeyExW, RegQueryValueExW, HANDLE, KEY_READ, wide,
        };
        const HKCU: isize = 0x8000_0001u32 as i32 as isize;
        const BASE: &str = r"Software\Classes\ActivatableClasses\Package";
        unsafe {
            let mut root: HANDLE = std::ptr::null_mut();
            if RegOpenKeyExW(HKCU as HANDLE, wide(BASE).as_ptr(), 0, KEY_READ, &mut root) != 0 {
                return None;
            }
            let mut best_name: Option<String> = None;
            let mut idx = 0u32;
            loop {
                let mut name = [0u16; 260];
                let mut len = name.len() as u32;
                let rc = RegEnumKeyExW(
                    root, idx, name.as_mut_ptr(), &mut len,
                    std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut(),
                );
                if rc != 0 { break; }
                idx += 1;
                let s = String::from_utf16_lossy(&name[..len as usize]);
                if s.starts_with(prefix) && s.contains("_x64__") {
                    if best_name.as_ref().map(|b| &s > b).unwrap_or(true) {
                        best_name = Some(s);
                    }
                }
            }
            let best_name = best_name?;
            let sub = format!("{BASE}\\{best_name}");
            let mut key: HANDLE = std::ptr::null_mut();
            if RegOpenKeyExW(HKCU as HANDLE, wide(&sub).as_ptr(), 0, KEY_READ, &mut key) != 0 {
                RegCloseKey(root);
                return None;
            }
            let mut out: Option<PathBuf> = None;
            for value in ["InstallLocation", "PackageRootFolder"] {
                let mut ty: u32 = 0;
                let mut buf = [0u16; 520];
                let mut size = (buf.len() * 2) as u32;
                let r = RegQueryValueExW(
                    key, wide(value).as_ptr(), std::ptr::null_mut(), &mut ty,
                    buf.as_mut_ptr() as *mut u8, &mut size,
                );
                if r == 0 && (ty == 1 || ty == 2) && size >= 2 {
                    let n = (size as usize / 2).min(buf.len());
                    let chars = &buf[..n];
                    let end = chars.iter().position(|&c| c == 0).unwrap_or(n);
                    let s = String::from_utf16_lossy(&chars[..end]);
                    if !s.is_empty() {
                        let p = PathBuf::from(s);
                        if p.is_dir() {
                            out = Some(p);
                            break;
                        }
                    }
                }
            }
            RegCloseKey(key);
            RegCloseKey(root);
            out
        }
    }

    fn copy_verified(src: &Path, dst: &Path) -> Result<(), String> {
        let bytes = std::fs::read(src)
            .map_err(|e| format!("读取 {} 失败: {e}", src.display()))?;
        if let Ok(existing) = std::fs::read(dst) {
            if existing == bytes {
                return Ok(());
            }
        }
        // Remove first so a symlink is replaced, never written through.
        let _ = std::fs::remove_file(dst);
        std::fs::write(dst, &bytes)
            .map_err(|e| format!("写入 DAX 缓存 {} 失败: {e}", dst.display()))?;
        let back = std::fs::read(dst)
            .map_err(|e| format!("校验 DAX 缓存 {} 失败: {e}", dst.display()))?;
        if back != bytes {
            return Err(format!("DAX 缓存 {} 与已安装包不一致", dst.display()));
        }
        Ok(())
    }

    fn prepare_cache() -> Result<PathBuf, String> {
        let dolby = find_package("DolbyLaboratories.DolbyAccess_")
            .ok_or("未找到 Dolby Access 包")?;
        let client = dolby.join("DAXRPCClient.dll");
        if !client.exists() {
            return Err("Dolby Access 包内缺少 DAXRPCClient.dll".into());
        }
        let vclibs = find_package("Microsoft.VCLibs.140.00_")
            .ok_or("未找到 Microsoft.VCLibs.140.00 运行时包")?;
        let local = std::env::var_os("LOCALAPPDATA").ok_or("LOCALAPPDATA 未设置")?;
        let cache = PathBuf::from(local).join("Barq").join("dax-cache");
        std::fs::create_dir_all(&cache)
            .map_err(|e| format!("创建 DAX 缓存目录失败: {e}"))?;
        if std::fs::symlink_metadata(&cache)
            .map(|m| m.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err("DAX 缓存目录是符号链接，拒绝使用".into());
        }
        copy_verified(&client, &cache.join("DAXRPCClient.dll"))?;
        let mut crt = 0usize;
        for entry in std::fs::read_dir(&vclibs)
            .map_err(|e| format!("读取 VCLibs 包失败: {e}"))?
            .flatten()
        {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.to_ascii_lowercase().ends_with("_app.dll") {
                copy_verified(&entry.path(), &cache.join(&name))?;
                crt += 1;
            }
        }
        if crt == 0 {
            return Err("VCLibs 包内缺少 *_app.dll 运行时".into());
        }
        Ok(cache)
    }

    fn open_session() -> Result<Session, String> {
        let cache = prepare_cache()?;
        let dll = cache.join("DAXRPCClient.dll");
        let module = unsafe {
            LoadLibraryExW(
                wide(&dll.to_string_lossy()).as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if module.is_null() {
            return Err(format!("加载 DAXRPCClient.dll 失败 (err={})", unsafe { GetLastError() }));
        }
        let mut session = Session {
            module,
            factory: std::ptr::null_mut(),
            dax: std::ptr::null_mut(),
            rpc_open: false,
        };
        let get_factory = unsafe { GetProcAddress(module, b"DllGetActivationFactory\0".as_ptr()) };
        if get_factory.is_null() {
            return Err("DAXRPCClient.dll 缺少 DllGetActivationFactory".into());
        }
        type DllGetActivationFactory =
            unsafe extern "system" fn(HString, *mut *mut c_void) -> HResult;
        let get_factory: DllGetActivationFactory = unsafe { std::mem::transmute(get_factory) };
        let class = OwnedHString::new("DAX.CDolbyDAX").ok_or("创建类名字符串失败")?;
        let mut factory: *mut c_void = std::ptr::null_mut();
        let hr = unsafe { get_factory(class.0, &mut factory) };
        if hr < 0 || factory.is_null() {
            return Err(format!("DllGetActivationFactory 失败 (hr=0x{:08X})", hr as u32));
        }
        session.factory = factory;
        let mut instance: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            let vtbl = &*(*(factory as *const *const IActivationFactoryVtbl));
            (vtbl.activate_instance)(factory, &mut instance)
        };
        if hr < 0 || instance.is_null() {
            return Err(format!("ActivateInstance 失败 (hr=0x{:08X})", hr as u32));
        }
        let mut dax: *mut c_void = std::ptr::null_mut();
        let hr = unsafe {
            let vtbl = &*(*(instance as *const *const IUnknownVtbl));
            (vtbl.query_interface)(instance, &IID_IDOLBY_DAX, &mut dax)
        };
        unsafe { release(instance) };
        if hr < 0 || dax.is_null() {
            return Err(format!("QueryInterface(IDolbyDAX) 失败 (hr=0x{:08X})", hr as u32));
        }
        session.dax = dax;
        // Initialize/GetVersionNumber may return RPC_X_NULL_REF_POINTER on a
        // pre-initialised instance while property access still works; do not
        // treat Initialize failure as fatal.
        let mut user_buf = [0u16; 256];
        let mut user_len = user_buf.len() as u32;
        let user = if unsafe { GetUserNameW(user_buf.as_mut_ptr(), &mut user_len) } != 0
            && user_len > 1
        {
            String::from_utf16_lossy(&user_buf[..(user_len as usize - 1)])
        } else {
            String::new()
        };
        if let Some(user_h) = OwnedHString::new(&user) {
            let mut initialized: u8 = 0;
            unsafe {
                let vtbl = &*(*(dax as *const *const IDolbyDaxVtbl));
                let _ = (vtbl.initialize)(dax, user_h.0, &mut initialized);
            }
        }
        let mut endpoint: i64 = 0;
        let hr = unsafe {
            let vtbl = &*(*(dax as *const *const IDolbyDaxVtbl));
            (vtbl.open_rpc_endpoint)(dax, &mut endpoint)
        };
        session.rpc_open = hr >= 0;
        Ok(session)
    }

    fn with_session<T>(f: impl FnOnce(&Session) -> Result<T, String>) -> Result<T, String> {
        let mut guard = SESSION.lock().unwrap_or_else(|e| e.into_inner());
        if guard.is_none() {
            // Avoid hammering package scans on every sampler tick when the
            // client is unavailable.
            {
                let mut last = LAST_TRY.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(t) = *last {
                    if t.elapsed() < Duration::from_secs(30) {
                        return Err("DAX RPC 客户端暂不可用".into());
                    }
                }
                *last = Some(Instant::now());
            }
            *guard = Some(open_session()?);
        }
        let session = guard.as_ref().unwrap();
        match f(session) {
            Ok(v) => Ok(v),
            Err(e) => {
                // A stale session (service restart / package update) must not
                // wedge Dolby control for the process lifetime.
                *guard = None;
                Err(e)
            }
        }
    }

    fn read_dolby_enable(session: &Session) -> Result<bool, String> {
        let mut enabled: u8 = 0;
        let hr = unsafe {
            let vtbl = &*(*(session.dax as *const *const IDolbyDaxVtbl));
            (vtbl.get_dolby_enable)(session.dax, &mut enabled)
        };
        if hr < 0 {
            return Err(format!("get_DolbyEnable 失败 (hr=0x{:08X})", hr as u32));
        }
        Ok(enabled != 0)
    }

    pub fn dolby_enable() -> Option<bool> {
        {
            let cache = ENABLE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((at, value)) = *cache {
                if at.elapsed() < Duration::from_secs(2) {
                    return value;
                }
            }
        }
        let value = with_session(read_dolby_enable).ok();
        *ENABLE_CACHE.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((Instant::now(), value));
        value
    }

    pub fn set_dolby_enable(on: bool) -> Result<(), EnableError> {
        let res = with_session(|session| {
            let hr = unsafe {
                let vtbl = &*(*(session.dax as *const *const IDolbyDaxVtbl));
                (vtbl.put_dolby_enable)(session.dax, if on { 1 } else { 0 })
            };
            if hr < 0 {
                return Err(format!(
                    "put_DolbyEnable({on}) 失败 (hr=0x{:08X})",
                    hr as u32
                ));
            }
            // Read back: a silent no-op must not be reported as success.
            for _ in 0..10 {
                if read_dolby_enable(session)? == on {
                    *ENABLE_CACHE.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some((Instant::now(), Some(on)));
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(format!(
                "杜比音效切换为{}后回读不一致",
                if on { "开启" } else { "关闭" }
            ))
        });
        match res {
            Ok(()) => Ok(()),
            Err(e) => {
                if find_package("DolbyLaboratories.DolbyAccess_")
                    .map(|p| !p.join("DAXRPCClient.dll").exists())
                    .unwrap_or(true)
                {
                    Err(EnableError::ClientAbsent)
                } else {
                    Err(EnableError::Rpc(e))
                }
            }
        }
    }

    fn read_profile(session: &Session) -> Result<&'static str, String> {
        let mut index: i32 = -1;
        let hr = unsafe {
            let vtbl = &*(*(session.dax as *const *const IDolbyDaxVtbl));
            (vtbl.get_active_profile)(session.dax, &mut index)
        };
        if hr < 0 {
            return Err(format!("get_ActiveProfile 失败 (hr=0x{:08X})", hr as u32));
        }
        profile_name(index)
            .ok_or_else(|| format!("DAX 返回未知 ActiveProfile 索引 {index}"))
    }

    pub fn active_profile() -> Option<&'static str> {
        {
            let cache = PROFILE_CACHE.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((at, value)) = *cache {
                if at.elapsed() < Duration::from_secs(2) {
                    return value;
                }
            }
        }
        let value = with_session(read_profile).ok();
        *PROFILE_CACHE.lock().unwrap_or_else(|e| e.into_inner()) =
            Some((Instant::now(), value));
        value
    }

    pub fn set_active_profile(name: &str) -> Result<(), String> {
        let index = profile_index(name)
            .ok_or_else(|| format!("未知杜比模式「{name}」"))?;
        with_session(|session| {
            let hr = unsafe {
                let vtbl = &*(*(session.dax as *const *const IDolbyDaxVtbl));
                (vtbl.put_active_profile)(session.dax, index)
            };
            if hr < 0 {
                return Err(format!(
                    "put_ActiveProfile({name}) 失败 (hr=0x{:08X})",
                    hr as u32
                ));
            }
            // Read back: a silent no-op must not be reported as success.
            for _ in 0..10 {
                if read_profile(session)? == name {
                    *PROFILE_CACHE.lock().unwrap_or_else(|e| e.into_inner()) =
                        Some((Instant::now(), profile_name(index)));
                    return Ok(());
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            Err(format!("杜比模式切换到「{name}」后回读不一致"))
        })
    }

    pub fn probe() -> String {
        match with_session(|session| {
            let profile = read_profile(session)?;
            let mut enabled: u8 = 0;
            let hr = unsafe {
                let vtbl = &*(*(session.dax as *const *const IDolbyDaxVtbl));
                (vtbl.get_dolby_enable)(session.dax, &mut enabled)
            };
            Ok(format!(
                "DAX RPC ok: rpc_open={} profile={} dolby_enable={} (hr=0x{:08X})",
                session.rpc_open,
                profile,
                enabled != 0,
                hr as u32
            ))
        }) {
            Ok(s) => s,
            Err(e) => format!("DAX RPC unavailable: {e}"),
        }
    }

    // Kept for future DeviceMode-name diagnostics; HSTRINGs returned by the
    // client must be released with WindowsDeleteString.
    #[allow(dead_code)]
    fn take_hstring(h: HString) -> String {
        if h.is_null() {
            return String::new();
        }
        unsafe {
            let mut len: u32 = 0;
            let buf = WindowsGetStringRawBuffer(h, &mut len);
            let s = if buf.is_null() {
                String::new()
            } else {
                String::from_utf16_lossy(std::slice::from_raw_parts(buf, len as usize))
            };
            WindowsDeleteString(h);
            s
        }
    }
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

/// Read-only SCM check: returns true if `ElevocService` or `ElevocControlService` is currently running.
pub fn elevoc_service_running() -> bool {
    use crate::ffi::{HANDLE, wide};

    #[repr(C)]
    struct ServiceStatus {
        service_type: u32,
        current_state: u32,
        controls_accepted: u32,
        win32_exit_code: u32,
        service_specific_exit_code: u32,
        check_point: u32,
        wait_hint: u32,
    }
    #[link(name = "advapi32")]
    extern "system" {
        fn OpenSCManagerW(machine: *const u16, db: *const u16, access: u32) -> HANDLE;
        fn OpenServiceW(scm: HANDLE, name: *const u16, access: u32) -> HANDLE;
        fn QueryServiceStatus(svc: HANDLE, status: *mut ServiceStatus) -> i32;
        fn CloseServiceHandle(h: HANDLE) -> i32;
    }

    const SC_MANAGER_CONNECT: u32 = 0x0001;
    const SERVICE_QUERY_STATUS: u32 = 0x0004;
    const SERVICE_RUNNING: u32 = 4;

    unsafe {
        let scm = OpenSCManagerW(std::ptr::null(), std::ptr::null(), SC_MANAGER_CONNECT);
        if scm.is_null() {
            return false;
        }
        let mut running = false;
        for name in ["ElevocService", "ElevocControlService"] {
            let svc = OpenServiceW(scm, wide(name).as_ptr(), SERVICE_QUERY_STATUS);
            if !svc.is_null() {
                let mut st: ServiceStatus = std::mem::zeroed();
                if QueryServiceStatus(svc, &mut st) != 0 && st.current_state == SERVICE_RUNNING {
                    running = true;
                }
                CloseServiceHandle(svc);
                if running {
                    break;
                }
            }
        }
        CloseServiceHandle(scm);
        running
    }
}

// ---- Core Audio default microphone mute state (standard Windows MMDevice API) ----
mod mic_audio {
    use std::ffi::c_void;

    #[repr(C)]
    struct Guid {
        d1: u32,
        d2: u16,
        d3: u16,
        d4: [u8; 8],
    }

    const CLSID_MM_DEVICE_ENUMERATOR: Guid = Guid {
        d1: 0xBCDE_0395,
        d2: 0xE52F,
        d3: 0x467C,
        d4: [0x8E, 0x3D, 0xC4, 0x57, 0x92, 0x91, 0x69, 0x2E],
    };
    const IID_IMM_DEVICE_ENUMERATOR: Guid = Guid {
        d1: 0xA956_64D2,
        d2: 0x9614,
        d3: 0x4F35,
        d4: [0xA7, 0x46, 0xDE, 0x8D, 0xB6, 0x36, 0x17, 0xE6],
    };
    const IID_IAUDIO_ENDPOINT_VOLUME: Guid = Guid {
        d1: 0x5CDF_2C82,
        d2: 0x841E,
        d3: 0x4546,
        d4: [0x97, 0x22, 0x0C, 0xF7, 0x40, 0x78, 0x22, 0x9A],
    };

    const CLSCTX_ALL: u32 = 23;
    const E_RENDER: u32 = 0;
    const E_CAPTURE: u32 = 1;
    const E_CONSOLE: u32 = 0;
    const STGM_READ: u32 = 0;
    const VT_LPWSTR: u16 = 31;
    const RPC_E_CHANGED_MODE: i32 = 0x8001_0106u32 as i32;

    #[repr(C)]
    struct PropertyKey {
        fmtid: Guid,
        pid: u32,
    }

    // PKEY_Device_FriendlyName = {A45C254E-DF1C-4EFD-8020-67D146A850E0}, 14
    const PKEY_DEVICE_FRIENDLY_NAME: PropertyKey = PropertyKey {
        fmtid: Guid {
            d1: 0xA45C_254E,
            d2: 0xDF1C,
            d3: 0x4EFD,
            d4: [0x80, 0x20, 0x67, 0xD1, 0x46, 0xA8, 0x50, 0xE0],
        },
        pid: 14,
    };

    #[repr(C)]
    struct PropVariant {
        vt: u16,
        r1: u16,
        r2: u16,
        r3: u16,
        ptr: *mut u16,
        pad: usize,
    }

    #[link(name = "ole32")]
    extern "system" {
        fn CoInitializeEx(reserved: *mut c_void, coinit: u32) -> i32;
        fn CoUninitialize();
        fn CoCreateInstance(
            rclsid: *const Guid,
            outer: *mut c_void,
            clsctx: u32,
            riid: *const Guid,
            ppv: *mut *mut c_void,
        ) -> i32;
        fn PropVariantClear(pvar: *mut PropVariant) -> i32;
    }

    unsafe fn release(obj: *mut c_void) {
        if obj.is_null() {
            return;
        }
        let vtbl = *(obj as *const *const usize);
        let f: extern "system" fn(*mut c_void) -> u32 = std::mem::transmute(*vtbl.add(2));
        f(obj);
    }

    unsafe fn read_friendly_name(device: *mut c_void) -> Option<String> {
        let dev_vtbl = *(device as *const *const usize);
        let open_ps: extern "system" fn(*mut c_void, u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(*dev_vtbl.add(4));
        let mut store: *mut c_void = std::ptr::null_mut();
        if open_ps(device, STGM_READ, &mut store) < 0 || store.is_null() {
            return None;
        }
        let ps_vtbl = *(store as *const *const usize);
        let get_val: extern "system" fn(*mut c_void, *const PropertyKey, *mut PropVariant) -> i32 =
            std::mem::transmute(*ps_vtbl.add(5));
        let mut pv: PropVariant = std::mem::zeroed();
        let hr = get_val(store, &PKEY_DEVICE_FRIENDLY_NAME, &mut pv);
        release(store);
        let name = if hr >= 0 && pv.vt == VT_LPWSTR && !pv.ptr.is_null() {
            let mut len = 0usize;
            while *pv.ptr.add(len) != 0 && len < 256 {
                len += 1;
            }
            let slice = std::slice::from_raw_parts(pv.ptr, len);
            let s = String::from_utf16_lossy(slice).trim().to_string();
            if s.is_empty() { None } else { Some(s) }
        } else {
            None
        };
        let _ = PropVariantClear(&mut pv);
        name
    }

    unsafe fn with_endpoint<T, F>(flow: u32, f: F) -> Result<T, String>
    where
        F: FnOnce(*mut c_void, Option<String>) -> Result<T, String>,
    {
        let hr_init = CoInitializeEx(std::ptr::null_mut(), 0);
        let need_uninit = hr_init == 0 || hr_init == 1;
        if !need_uninit && hr_init != RPC_E_CHANGED_MODE {
            return Err("初始化 Windows 音频组件失败".into());
        }

        let mut enumerator: *mut c_void = std::ptr::null_mut();
        let hr = CoCreateInstance(
            &CLSID_MM_DEVICE_ENUMERATOR,
            std::ptr::null_mut(),
            CLSCTX_ALL,
            &IID_IMM_DEVICE_ENUMERATOR,
            &mut enumerator,
        );
        if hr < 0 || enumerator.is_null() {
            if need_uninit {
                CoUninitialize();
            }
            return Err("音频设备枚举器初始化失败".into());
        }

        let mut device: *mut c_void = std::ptr::null_mut();
        let enum_vtbl = *(enumerator as *const *const usize);
        let get_default: extern "system" fn(*mut c_void, u32, u32, *mut *mut c_void) -> i32 =
            std::mem::transmute(*enum_vtbl.add(4));
        let hr = get_default(enumerator, flow, E_CONSOLE, &mut device);
        release(enumerator);
        if hr < 0 || device.is_null() {
            if need_uninit {
                CoUninitialize();
            }
            return Err(if flow == E_RENDER {
                "未检测到默认音频输出设备".into()
            } else {
                "未检测到默认音频输入设备".into()
            });
        }

        let friendly = read_friendly_name(device);

        let mut ep_vol: *mut c_void = std::ptr::null_mut();
        let dev_vtbl = *(device as *const *const usize);
        let activate: extern "system" fn(
            *mut c_void,
            *const Guid,
            u32,
            *mut c_void,
            *mut *mut c_void,
        ) -> i32 = std::mem::transmute(*dev_vtbl.add(3));
        let hr = activate(
            device,
            &IID_IAUDIO_ENDPOINT_VOLUME,
            CLSCTX_ALL,
            std::ptr::null_mut(),
            &mut ep_vol,
        );
        release(device);
        if hr < 0 || ep_vol.is_null() {
            if need_uninit {
                CoUninitialize();
            }
            return Err("无法访问设备音量控制接口".into());
        }

        let res = f(ep_vol, friendly);
        release(ep_vol);
        if need_uninit {
            CoUninitialize();
        }
        res
    }

    pub fn get_endpoint_state(flow: u32) -> Option<super::AudioEndpointState> {
        unsafe {
            with_endpoint(flow, |ep, friendly| {
                let vtbl = *(ep as *const *const usize);
                let get_vol: extern "system" fn(*mut c_void, *mut f32) -> i32 =
                    std::mem::transmute(*vtbl.add(9));
                let get_m: extern "system" fn(*mut c_void, *mut i32) -> i32 =
                    std::mem::transmute(*vtbl.add(15));
                let mut scalar = 0.0f32;
                let mut m = 0i32;
                if get_vol(ep, &mut scalar) < 0 {
                    return Err("读取音量失败".into());
                }
                if get_m(ep, &mut m) < 0 {
                    return Err("读取静音状态失败".into());
                }
                let pct = (scalar.clamp(0.0, 1.0) * 100.0).round() as u8;
                Ok(super::AudioEndpointState {
                    name: friendly.unwrap_or_else(|| {
                        if flow == E_RENDER { "默认扬声器".into() } else { "默认麦克风".into() }
                    }),
                    volume_pct: pct,
                    muted: m != 0,
                })
            })
            .ok()
        }
    }

    pub fn set_endpoint_volume(flow: u32, pct: u8) -> Result<(), String> {
        let clamped = super::clamp_volume_pct(pct);
        let scalar = (clamped as f32) / 100.0;
        unsafe {
            with_endpoint(flow, |ep, _| {
                let vtbl = *(ep as *const *const usize);
                let set_vol: extern "system" fn(*mut c_void, f32, *const Guid) -> i32 =
                    std::mem::transmute(*vtbl.add(7));
                if set_vol(ep, scalar, std::ptr::null()) < 0 {
                    return Err("写入系统音量失败".into());
                }
                Ok(())
            })
        }
    }

    pub fn set_endpoint_mute(flow: u32, mute: bool) -> Result<(), String> {
        let prev = get_endpoint_state(flow).map(|s| s.muted);
        unsafe {
            with_endpoint(flow, |ep, _| {
                let vtbl = *(ep as *const *const usize);
                let set_m: extern "system" fn(*mut c_void, i32, *const Guid) -> i32 =
                    std::mem::transmute(*vtbl.add(14));
                let get_m: extern "system" fn(*mut c_void, *mut i32) -> i32 =
                    std::mem::transmute(*vtbl.add(15));
                if set_m(ep, if mute { 1 } else { 0 }, std::ptr::null()) < 0 {
                    return Err("设置系统静音状态失败".into());
                }
                let mut cur = 0i32;
                let hr2 = get_m(ep, &mut cur);
                if hr2 < 0 || (cur != 0) != mute {
                    if let Some(p) = prev {
                        let _ = set_m(ep, if p { 1 } else { 0 }, std::ptr::null());
                    }
                    return Err("静音写入后回读不一致（已尝试恢复原状态）".into());
                }
                Ok(())
            })
        }
    }

    pub fn get_mute() -> Option<bool> {
        get_endpoint_state(E_CAPTURE).map(|s| s.muted)
    }

    pub fn set_mute(mute: bool) -> Result<(), String> {
        set_endpoint_mute(E_CAPTURE, mute)
    }

    pub fn output_state() -> Option<super::AudioEndpointState> {
        get_endpoint_state(E_RENDER)
    }

    pub fn input_state() -> Option<super::AudioEndpointState> {
        get_endpoint_state(E_CAPTURE)
    }

    pub fn set_output_volume(pct: u8) -> Result<(), String> {
        set_endpoint_volume(E_RENDER, pct)
    }

    pub fn set_input_volume(pct: u8) -> Result<(), String> {
        set_endpoint_volume(E_CAPTURE, pct)
    }

    pub fn set_output_mute(mute: bool) -> Result<(), String> {
        set_endpoint_mute(E_RENDER, mute)
    }
}

/// Live Core Audio default endpoint state (friendly name + 0..=100 volume + mute).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AudioEndpointState {
    pub name: String,
    pub volume_pct: u8,
    pub muted: bool,
}

#[inline]
pub fn clamp_volume_pct(pct: u8) -> u8 {
    pct.min(100)
}

/// Read default render (output) endpoint friendly name, volume (0..=100), and mute state.
pub fn default_output_state() -> Option<AudioEndpointState> {
    mic_audio::output_state()
}

/// Read default capture (input) endpoint friendly name, volume (0..=100), and mute state.
pub fn default_input_state() -> Option<AudioEndpointState> {
    mic_audio::input_state()
}

/// Set default output volume (0..=100).
pub fn set_default_output_volume(pct: u8) -> Result<(), String> {
    mic_audio::set_output_volume(pct)
}

/// Set default input (microphone) volume (0..=100).
pub fn set_default_input_volume(pct: u8) -> Result<(), String> {
    mic_audio::set_input_volume(pct)
}

/// Set default output mute state with readback verification and rollback.
pub fn set_default_output_muted(mute: bool) -> Result<(), String> {
    mic_audio::set_output_mute(mute)
}

/// Read default capture endpoint mute state (`Some(true)` = muted, `None` = no mic).
pub fn mic_muted() -> Option<bool> {
    mic_audio::get_mute()
}

/// Set default capture endpoint mute state with read-back verification and rollback.
pub fn set_mic_muted(mute: bool) -> Result<(), String> {
    mic_audio::set_mute(mute)
}

#[cfg(test)]
mod audio_volume_tests {
    use super::clamp_volume_pct;

    #[test]
    fn volume_pct_clamps_to_0_100() {
        assert_eq!(clamp_volume_pct(0), 0);
        assert_eq!(clamp_volume_pct(65), 65);
        assert_eq!(clamp_volume_pct(100), 100);
        assert_eq!(clamp_volume_pct(250), 100);
    }
}

#[cfg(test)]
mod dolby_xml_tests {
    use super::{
        parse_personalize_state, replace_personalize_subprofile, replace_subprofile_setting,
    };

    const SAMPLE_XML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<DAXRuntime>
  <ProfileList>
    <ProfileItem Name="movie">
      <SelectedSubProfile>default</SelectedSubProfile>
    </ProfileItem>
    <ProfileItem Name="personalize">
      <SelectedSubProfile>user2</SelectedSubProfile>
      <SubProfileList>
        <SubProfileItem Name="user1">
          <TuneList>
            <Setting Name="volume-leveler-enable" Value="1"/>
            <Setting Name="output-mode-partial-surround-virtualizer-enable" Value="0"/>
          </TuneList>
        </SubProfileItem>
        <SubProfileItem Name="user2">
          <TuneList>
            <Setting Name="volume-leveler-enable" Value="0"/>
            <Setting Name="output-mode-partial-surround-virtualizer-enable" Value="1"/>
          </TuneList>
        </SubProfileItem>
      </SubProfileList>
    </ProfileItem>
  </ProfileList>
</DAXRuntime>"#;

    #[test]
    fn parses_personalize_subprofiles_and_flags() {
        let (sel, subs, surround, leveler) = parse_personalize_state(SAMPLE_XML);
        assert_eq!(sel, "user2");
        assert_eq!(subs, vec!["user1".to_string(), "user2".to_string()]);
        assert_eq!(surround, Some(true));
        assert_eq!(leveler, Some(false));
    }

    #[test]
    fn switches_existing_subprofile_and_rejects_missing_one() {
        let switched = replace_personalize_subprofile(SAMPLE_XML, "user1").unwrap();
        let (sel, _, surround, leveler) = parse_personalize_state(&switched);
        assert_eq!(sel, "user1");
        assert_eq!(surround, Some(false));
        assert_eq!(leveler, Some(true));
        assert!(replace_personalize_subprofile(SAMPLE_XML, "user3").is_err());
    }

    #[test]
    fn updates_only_active_subprofile_setting() {
        let updated = replace_subprofile_setting(
            SAMPLE_XML,
            "volume-leveler-enable",
            true,
        )
        .unwrap();
        let (sel, _, surround, leveler) = parse_personalize_state(&updated);
        assert_eq!(sel, "user2");
        assert_eq!(surround, Some(true));
        assert_eq!(leveler, Some(true));
    }
}