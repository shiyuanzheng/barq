//! Audio & display features backed by system components (Dolby APO / Intel driver).
use std::process::Command;


fn svc_ctl(name: &str, start: bool) -> bool {
    use std::os::windows::process::CommandExt;
    let action = if start { "start" } else { "stop" };
    let out = Command::new("sc").args([action, name]).creation_flags(0x0800_0000).output();
    match out {
        // sc returns 1056 (already running) / 1062 (not started) — treat as success
        Ok(o) => o.status.success() || {
            let s = String::from_utf8_lossy(&o.stdout);
            s.contains("1056") || s.contains("1062") || s.contains("RUNNING") && start
        },
        Err(_) => false,
    }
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

fn dax_read() -> Option<String> {
    std::fs::read_to_string(DAX_RUNTIME).ok()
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

pub fn dolby_available() -> bool {
    let parseable = dax_read()
        .map(|x| x.contains("<ns>") && x.contains("SelectedMainProfile"))
        .unwrap_or(false);
    parseable && svc_state(DAX_SERVICE) != "unknown"
}

/// True when DAX processing is enabled for the internal speakers
/// (Runtime.xml ns/internal_speaker — the switch the service actually honors).
pub fn dolby_enabled() -> bool {
    dax_read()
        .and_then(|x| {
            let ns = x.find("<ns>")?;
            xml_attr_value(&x[ns..], "internal_speaker")
        })
        .map(|v| v == "true")
        .unwrap_or(false)
}

/// Currently selected main profile as stored by the DAX service
/// (e.g. "movie" / "music" / "game" / "personalize").
pub fn dolby_profile() -> String {
    dax_read()
        .and_then(|x| xml_attr_value(&x, "SelectedMainProfile"))
        .unwrap_or_default()
}

/// Profile names actually present in the service's ProfileList.
pub fn dolby_profiles() -> Vec<String> {
    let Some(x) = dax_read() else { return Vec::new() };
    let mut out = Vec::new();
    let mut rest = x.as_str();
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
    use std::os::windows::process::CommandExt;
    let base = r"HKLM\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    for i in 0..8 {
        let sub = format!("{base}\\{i:04}");
        let out = Command::new("reg").args(["query", &sub, "/v", "DriverDesc"]).creation_flags(0x0800_0000).output();
        if let Ok(o) = out {
            let s = String::from_utf8_lossy(&o.stdout);
            if s.contains("Intel") && s.contains("Graphics") { return Some(sub); }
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
fn restart_audio() {
    svc_ctl("Audiosrv", false);
    std::thread::sleep(std::time::Duration::from_millis(800));
    svc_ctl("Audiosrv", true);
}

// ---- Speaker voice isolation (approximation via Windows audio enhancements off) ----

pub fn denoise_enabled() -> bool { crate::settings::get_bool("spk_denoise", false) }

/// Disables all audio enhancements on render endpoints (approximates voice-only playback).
/// Real per-app AI voice isolation needs the OEM APO; we do the system-level part.
pub fn denoise_set(on: bool) -> Result<(), String> {
    crate::settings::set_bool("spk_denoise", on);
    let base = r"HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render";
    // FX properties: {1da5d803-d492-4edd-8c23-e0c0ffee7f0e},5 = DisableEnhancements
    let ps = format!(
        "$ErrorActionPreference='SilentlyContinue'; \
         Get-ChildItem 'Registry::{base}' | ForEach-Object {{ \
           $fx = Join-Path $_.PSPath 'FxProperties'; \
           if (Test-Path $fx) {{ New-ItemProperty -Path $fx -Name '{{1da5d803-d492-4edd-8c23-e0c0ffee7f0e}},5' -PropertyType DWord -Value {} -Force | Out-Null }} \
         }}",
        if on { 1 } else { 0 }
    );
    use std::os::windows::process::CommandExt;
    let ok = Command::new("powershell").args(["-NoProfile", "-Command", &ps])
        .creation_flags(0x0800_0000).output()
        .map(|o| o.status.success()).unwrap_or(false);
    if !ok { return Err("写入音频增强设置失败（需管理员权限）".into()); }
    restart_audio();
    Ok(())
}
