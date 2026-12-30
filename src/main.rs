// GUI subsystem: no console window flashes at logon autostart; CLI output
// still works when launched from an existing console.
#![windows_subsystem = "windows"]

mod ffi;
mod energy;
mod its;
mod flip;
mod net;
mod clean;
mod tray;
mod settings;
mod saver;
mod media;
mod monitor;
mod events;
mod selfstat;
mod procs;
mod history;
mod hwinfo;
mod barq;

use ffi::*;

/// Admin status of this process (shared by CLI and GUI; fixed for the
/// process lifetime).
pub(crate) fn is_admin() -> bool { unsafe { IsUserAnAdmin() != 0 } }

/// Relaunch the current exe elevated with the given args. Returns Err on
/// failure (UAC declined, exe path unavailable) instead of exiting silently:
/// the CLI prints and exits 1, the GUI shows a toast and keeps running.
pub(crate) fn elevate(args: &[String]) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| format!("无法获取程序路径: {e}"))?;
    // Quote each argument so values containing spaces survive ShellExecute's
    // single parameter string; escape embedded quotes for CommandLineToArgvW.
    let params = args
        .iter()
        .map(|a| format!("\"{}\"", a.replace('"', "\\\"")))
        .collect::<Vec<_>>()
        .join(" ");
    let rc = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            wide("runas").as_ptr(),
            wide(&exe.to_string_lossy()).as_ptr(),
            wide(&params).as_ptr(),
            std::ptr::null(),
            1,
        )
    } as isize;
    if rc <= 32 {
        // <=32 is a ShellExecute error code (5 = access denied / UAC declined)
        return Err(format!("提权启动失败 (ShellExecute={rc})，可能已取消 UAC 授权"));
    }
    Ok(())
}

/// CLI gate: auto-elevate and exit. The GUI tray deliberately stays manual
/// (ui.rs shows a toast + elevation button instead of auto-restarting).
pub(crate) fn need_admin(args: &[String]) {
    if !is_admin() {
        eprintln!("[需要管理员权限，正在提权…]");
        match elevate(args) {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
}

/// Elevate race gate: only waits when explicitly relaunched from elevate()
/// (`--from-elevate`); normal duplicate launches exit immediately with 0ms wait.
pub(crate) fn wait_single_instance(from_elevate: bool) {
    if !from_elevate {
        return;
    }
    const ERROR_ALREADY_EXISTS: u32 = 183;
    #[link(name = "kernel32")]
    extern "system" {
        fn CreateMutexW(sa: *mut std::ffi::c_void, initial_owner: i32, name: *const u16) -> HANDLE;
    }
    for _ in 0..5 {
        let h = unsafe {
            CreateMutexW(
                std::ptr::null_mut(),
                1,
                wide("Local\\BarqSingleInstance").as_ptr(),
            )
        };
        if h.is_null() {
            return; // cannot probe; leave the decision to tray.rs
        }
        if ffi::last_err() != ERROR_ALREADY_EXISTS {
            unsafe { ffi::CloseHandle(h) }; // we owned it briefly: previous instance is gone
            return;
        }
        unsafe { ffi::CloseHandle(h) };
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
}

/// GUI elevate hand-off: destroy the tray icon window of the dying instance
/// before exit so the new elevated process never wakes a window that is about
/// to vanish (N2). Runs its WM_DESTROY handler on the tray thread (icon
/// removed, message loop quits); best-effort, no-op if the window is gone.
pub(crate) fn shutdown_tray_window() {
    const WM_CLOSE: u32 = 0x0010;
    #[link(name = "user32")]
    extern "system" {
        fn FindWindowW(class: *const u16, name: *const u16) -> HANDLE;
        fn PostMessageW(hwnd: HANDLE, msg: u32, w: usize, l: isize) -> i32;
    }
    unsafe {
        let h = FindWindowW(wide("BarqTray").as_ptr(), std::ptr::null());
        if !h.is_null() {
            PostMessageW(h, WM_CLOSE, 0, 0);
        }
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cmd = args.first().map(|s| s.as_str()).unwrap_or("launch");
    let rest = args.get(1..).unwrap_or(&[]);

    match cmd {
        "status" => cmd_status(),
        "launch" => {
            let from_elevate = rest.iter().any(|a| a == "--from-elevate");
            wait_single_instance(from_elevate);
            if tray::wake_existing_daemon() {
                return;
            }
            // Spawn headless daemon as the sole mutex owner, and let it open
            // the UI window so duplicate launches never race or kill the daemon.
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe).args(["tray", "--open-ui"]).spawn();
            }
        }
        "tray" => {
            let from_elevate = rest.iter().any(|a| a == "--from-elevate");
            let open_ui = rest.iter().any(|a| a == "--open-ui");
            wait_single_instance(from_elevate);
            tray::run_daemon(open_ui);
        }
        "ui" => {
            let mut entry = barq::UiEntry::Main(0);
            let mut i = 0;
            while i < rest.len() {
                match rest[i].as_str() {
                    "--page" => {
                        if let Some(p) = rest.get(i + 1).and_then(|s| s.parse::<usize>().ok()) {
                            entry = barq::UiEntry::Main(p.min(tray::pages::SETTINGS));
                            i += 1;
                        }
                    }
                    "--flyout" => entry = barq::UiEntry::Flyout,
                    "--osd" => {
                        let t = rest.get(i + 1).cloned().unwrap_or_default();
                        let s = rest.get(i + 2).cloned().unwrap_or_default();
                        let g = rest.get(i + 3).cloned().unwrap_or_default();
                        entry = barq::UiEntry::Osd(t, s, g);
                        i += 3;
                    }
                    _ => {}
                }
                i += 1;
            }
            barq::run_ui(entry);
        }
        "perf" => { need_admin(&args); cmd_perf(rest.first().map(|s| s.as_str()).unwrap_or("")); }
        "battery" => { need_admin(&args); cmd_battery(rest.first().map(|s| s.as_str()).unwrap_or("")); }
        "usb" => { need_admin(&args); cmd_usb(rest.first().map(|s| s.as_str()).unwrap_or("")); }
        "flip" => { need_admin(&args); cmd_flip(rest.first().map(|s| s.as_str()).unwrap_or("")); }
        "speed" => cmd_speed(rest.first().map(|s| s.as_str())),
        "netrepair" => { need_admin(&args); cmd_netrepair(); }
        "netdiag" => cmd_netdiag(),
        "clean" => { need_admin(&args); cmd_clean(rest.first().and_then(|s| s.parse().ok()).unwrap_or(1)); }
        "dolby" => { need_admin(&args); cmd_dolby(rest.first().map(|s| s.as_str()).unwrap_or("")); }
        "saver" => { need_admin(&args); cmd_saver(rest.first().map(|s| s.as_str()).unwrap_or("")); }
        "help" | "--help" | "-h" => usage(),
        _ => { eprintln!("未知命令: {cmd}"); usage(); std::process::exit(1); }
    }
}

fn usage() {
    println!("barq — 轻量 ThinkBook 控制工具（不依赖联想电脑管家）");
    println!("用法: barq <命令> [参数]");
    println!("  status                 查看性能/电池/USB/开盖开机状态");
    println!("  tray                   启动图形界面(默认)");
    println!("  perf <intelligent|saving|performance|geek>  切换性能模式");
    println!("  battery <conservation|normal|rapid>        充电模式");
    println!("  usb <off|sleep|always>                     USB 常供电");
    println!("  flip <on|off>                              开盖开机");
    println!("  saver <on|off|balanced|extreme>            智能续航");
    println!("  dolby <on|off>                             杜比音效开关");
    println!("  speed [url]                                网络测速 (Mbps)");
    println!("  netdiag                                    网络诊断(6项)");
    println!("  netrepair                                  网络修复");
    println!("  clean [days]                               清理临时文件(默认>1天)");
}

fn cmd_status() {
    println!("性能模式 : {}", its::read_mode());
    match energy::Energy::open() {
        Ok(e) => {
            println!("充电模式 : {}", e.charge_mode().unwrap_or("读取失败"));
            println!("USB供电  : {}", e.usb_mode().unwrap_or("读取失败"));
        }
        Err(e) => println!("EnergyDrv: {e}"),
    }
    match flip::read() {
        Ok(v) => println!("开盖开机 : {}", if v { "on" } else { "off" }),
        Err(e) if e.contains("1300") => println!("开盖开机 : (需管理员权限查看/修改)"),
        Err(e) => println!("开盖开机 : 读取失败 {e}"),
    }
    println!("电源计划 : {}", saver::current_plan());
    if let Some(p) = saver::battery_percent() { println!("电池电量 : {p}%{}", if saver::on_battery() { "（使用电池）" } else { "（接通电源）" }); }
    println!("杜比音效 : {}", if media::dolby_available() { if media::dolby_enabled() { "on" } else { "off" } } else { "本机不支持" });
}

fn cmd_perf(mode: &str) {
    let e = energy::Energy::open().ok();
    match its::set_mode(mode, e.as_ref()) {
        Ok(()) => println!("性能模式已设为 {mode}，当前: {}", its::read_mode()),
        Err(e) => { eprintln!("失败: {e}"); std::process::exit(1); }
    }
}

fn cmd_battery(mode: &str) {
    match energy::Energy::open().and_then(|e| e.set_charge_mode(mode)) {
        Ok(()) => println!("充电模式已设为 {mode}"),
        Err(e) => { eprintln!("失败: {e}"); std::process::exit(1); }
    }
}

fn cmd_usb(mode: &str) {
    match energy::Energy::open().and_then(|e| e.set_usb_mode(mode)) {
        Ok(()) => println!("USB 供电已设为 {mode}"),
        Err(e) => { eprintln!("失败: {e}"); std::process::exit(1); }
    }
}

fn cmd_flip(v: &str) {
    let en = match v { "on" => true, "off" => false, _ => { eprintln!("用法: flip <on|off>"); std::process::exit(1); } };
    match flip::set(en) {
        Ok(cur) => println!("开盖开机已设为 {}，当前: {}", v, if cur { "on" } else { "off" }),
        Err(e) => { eprintln!("失败: {e}"); std::process::exit(1); }
    }
}

fn cmd_speed(url: Option<&str>) {
    let url = url.unwrap_or("https://speed.cloudflare.com/__down?bytes=10000000");
    println!("测速中 (10MB)…");
    match net::speedtest(url) {
        Ok(mbps) => println!("下载速度: {mbps:.1} Mbps"),
        Err(e) => { eprintln!("失败: {e}"); std::process::exit(1); }
    }
}

fn cmd_netrepair() {
    for (name, ok) in net::repair() {
        println!("{name}: {}", if ok { "OK" } else { "失败" });
    }
    println!("提示: Winsock/TCP-IP 重置后建议重启。");
}

fn cmd_netdiag() {
    for (name, detail, ok) in net::diag() {
        println!("{} {name}: {detail}", if ok { "[OK]" } else { "[!!]" });
    }
}

fn cmd_dolby(v: &str) {
    let on = match v { "on" => true, "off" => false, _ => { eprintln!("用法: dolby <on|off>"); std::process::exit(1); } };
    match media::dolby_set(on) {
        Ok(()) => println!("杜比音效已{}（Dolby 服务已重载配置）", if on { "开启" } else { "关闭" }),
        Err(e) => { eprintln!("失败: {e}"); std::process::exit(1); }
    }
}

fn cmd_saver(v: &str) {
    match v {
        "off" => {
            // Persist only after restore succeeded (#9 residue).
            match saver::restore() {
                Ok(()) => { settings::set_bool("saver_on", false); println!("智能续航已关闭"); }
                Err(e) => { eprintln!("失败: {e}"); std::process::exit(1); }
            }
        }
        "on" | "balanced" | "extreme" => {
            let mode = if v == "extreme" { "extreme" } else { "balanced" };
            match saver::apply(mode) {
                Ok(()) => { settings::set_bool("saver_on", true); settings::set("saver_mode", mode); println!("智能续航已开启（{}），当前计划: {}", if mode == "extreme" { "极致续航" } else { "智能均衡" }, saver::current_plan()); }
                Err(e) => { eprintln!("失败: {e}"); std::process::exit(1); }
            }
        }
        _ => { eprintln!("用法: saver <on|off|balanced|extreme>"); std::process::exit(1); }
    }
}

fn cmd_clean(days: u64) {
    let (freed, count) = clean::run(days);
    println!("清理完成: 删除 {count} 项, 释放 {:.1} MB", freed as f64 / 1_048_576.0);
}
