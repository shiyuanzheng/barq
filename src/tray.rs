#![allow(non_snake_case)]
//! Win32 tray icon on its own thread: Shell_NotifyIconW + right-click menu +
//! single-instance wake. B-class migration: egui Context replaced by HWND
//! static + mpsc UiCmd sender. UI rendering lives in barq/ (GPUI).
use crate::ffi::wide;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, Once, OnceLock};

/// Navigation requested by tray menu / card clicks. 0 = overview.
pub static PAGE: AtomicUsize = AtomicUsize::new(0);
pub mod pages {
    pub const OVERVIEW: usize = 0;
    pub const PERF: usize = 1;
    pub const NETWORK: usize = 2;
    pub const POWER: usize = 3;
    pub const AV: usize = 4;
    pub const HARDWARE: usize = 5;
    pub const CLEAN: usize = 6;
    pub const SETTINGS: usize = 7;
    pub const DEVICES: usize = 8;
}

/// A mode-change request from any surface (tray / hotkey / palette / cards).
/// Values: 1=saving 2=intelligent 3=performance; 0 = none.
pub static MODE_REQ: AtomicUsize = AtomicUsize::new(0);
/// Source tag for MODE_REQ: 0=ui 1=tray 2=hotkey.
pub static MODE_REQ_SRC: AtomicUsize = AtomicUsize::new(0);

/// Commands sent from tray/sampler threads to the GPUI foreground poller.
#[derive(Clone, Copy, Debug)]
pub enum UiCmd {
    /// Repaint wake (sampler tick, action completion, etc.)
    Notify,
}

static UI_TX: OnceLock<Mutex<Option<std::sync::mpsc::Sender<UiCmd>>>> = OnceLock::new();
/// Main window HWND (isize), 0 while hidden/destroyed. Used for hide/show/wake.
pub static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);

pub fn set_main_hwnd(hwnd: isize) {
    MAIN_HWND.store(hwnd, Ordering::Relaxed);
}

/// Register the UI command sender (called once from GPUI app init).
pub fn set_ui_tx(tx: std::sync::mpsc::Sender<UiCmd>) {
    let _ = UI_TX.set(Mutex::new(Some(tx)));
}

/// Send a command to the GPUI foreground poller (any thread).
pub fn send_cmd(cmd: UiCmd) {
    if let Some(lock) = UI_TX.get() {
        if let Some(tx) = lock.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            let _ = tx.send(cmd);
        }
    }
}

/// Spawn a child UI process (`barq.exe ui ...`) passing our daemon PID.
pub fn spawn_ui(args: &[&str], daemon_pid: u32) {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut cmd = std::process::Command::new(exe);
    cmd.arg("ui").args(args).env("BARQ_DAEMON_PID", daemon_pid.to_string());
    let _ = cmd.spawn();
}

/// Signal the UI process to exit cleanly (named auto-reset event).
pub fn signal_ui_quit() {
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> crate::ffi::HANDLE;
        fn SetEvent(h: crate::ffi::HANDLE) -> i32;
    }
    const EVENT_MODIFY_STATE: u32 = 0x0002;
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, wide("Local\\BarqQuitUi").as_ptr());
        if !h.is_null() {
            SetEvent(h);
            crate::ffi::CloseHandle(h);
        }
    }
}

/// Signal the standalone tray flyout to toggle/close if already open.
pub fn signal_flyout_toggle() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> crate::ffi::HANDLE;
        fn SetEvent(h: crate::ffi::HANDLE) -> i32;
    }
    const EVENT_MODIFY_STATE: u32 = 0x0002;
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, wide("Local\\BarqFlyoutClose").as_ptr());
        if !h.is_null() {
            SetEvent(h);
            crate::ffi::CloseHandle(h);
            return true;
        }
    }
    false
}

/// Show/focus existing Barq main window, or return false if none exists.
pub fn focus_existing_main_window() -> bool {
    unsafe {
        let h = FindWindowW(wide("Zed::Window").as_ptr(), wide("Barq").as_ptr());
        if h.is_null() {
            return false;
        }
        if IsIconic(h) != 0 {
            ShowWindow(h, 9); // SW_RESTORE
        }
        ShowWindow(h, SW_SHOW);
        SetForegroundWindow(h);
        true
    }
}

/// Return daemon PID (env BARQ_DAEMON_PID when running in UI child process).
pub fn daemon_pid() -> u32 {
    std::env::var("BARQ_DAEMON_PID")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or_else(std::process::id)
}

/// True when a separate sibling daemon process is running and owns background
/// monitors (network monitor, AC/power policies, history ticks).
pub fn has_live_daemon() -> bool {
    let pid = daemon_pid();
    if pid == std::process::id() {
        return false;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenProcess(access: u32, inherit: i32, pid: u32) -> crate::ffi::HANDLE;
        fn WaitForSingleObject(h: crate::ffi::HANDLE, ms: u32) -> u32;
    }
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const WAIT_TIMEOUT: u32 = 258;
    unsafe {
        let h = OpenProcess(SYNCHRONIZE, 0, pid);
        if h.is_null() {
            return false;
        }
        let alive = WaitForSingleObject(h, 0) == WAIT_TIMEOUT;
        crate::ffi::CloseHandle(h);
        alive
    }
}

pub fn nav_req_path() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".into());
    std::path::Path::new(&base).join("Barq").join("nav.req")
}

/// Ask an already-open sibling UI process to navigate to `page`.
pub fn request_nav(page: usize) {
    let p = nav_req_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let _ = std::fs::write(&p, page.to_string());
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> crate::ffi::HANDLE;
        fn SetEvent(h: crate::ffi::HANDLE) -> i32;
    }
    const EVENT_MODIFY_STATE: u32 = 0x0002;
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, wide("Local\\BarqNavPage").as_ptr());
        if !h.is_null() {
            SetEvent(h);
            crate::ffi::CloseHandle(h);
        }
    }
}

/// Wake the UI thread to repaint (sampler / action completion).
pub fn wake_ui() {
    send_cmd(UiCmd::Notify);
}

type HWND = crate::ffi::HANDLE;
type HICON = crate::ffi::HANDLE;
type HINSTANCE = crate::ffi::HANDLE;
type HMENU = crate::ffi::HANDLE;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;

const WM_NULL: u32 = 0x0000;
const WM_CLOSE: u32 = 0x0010;
const WM_DESTROY: u32 = 0x0002;
const WM_TIMECHANGE: u32 = 0x001E;
const WM_TIMER: u32 = 0x0113;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_POWERBROADCAST: u32 = 0x0218;
const WM_HOTKEY: u32 = 0x0312;
const PBT_APMRESUMESUSPEND: usize = 0x0007;
const PBT_APMPOWERSTATUSCHANGE: usize = 0x000A;
const PBT_APMRESUMEAUTOMATIC: usize = 0x0012;
const TIMER_OSD_WATCH: usize = 101;
const TIMER_LIGHT_SWITCH: usize = 102;
const HOTKEY_LIGHT_SWITCH_ID: i32 = 0x4251;
const VK_CAPITAL: i32 = 0x14;
const WM_APP: u32 = 0x8000;
const TRAY_MSG: u32 = WM_APP + 1;
const WAKE_MSG: u32 = WM_APP + 3;
const LIGHT_SWITCH_SYNC_MSG: u32 = WM_APP + 5;

/// Notify the running headless tray daemon to re-register the Light Switch
/// global hotkey and re-evaluate the auto-switch schedule immediately.
pub fn sync_light_switch_daemon() {
    unsafe {
        let h = FindWindowW(wide("BarqTray").as_ptr(), std::ptr::null());
        if !h.is_null() {
            PostMessageW(h, LIGHT_SWITCH_SYNC_MSG, 0, 0);
        }
    }
}

unsafe fn register_light_switch_hotkey(hwnd: HWND) {
    #[link(name = "user32")]
    extern "system" {
        fn RegisterHotKey(hwnd: HWND, id: i32, mods: u32, vk: u32) -> i32;
        fn UnregisterHotKey(hwnd: HWND, id: i32) -> i32;
    }
    let _ = UnregisterHotKey(hwnd, HOTKEY_LIGHT_SWITCH_ID);
    let preset = crate::light_switch::hotkey_preset();
    let Some((mods, vk)) = preset.win32_spec() else {
        crate::light_switch::set_hotkey_status(None);
        return;
    };
    if RegisterHotKey(hwnd, HOTKEY_LIGHT_SWITCH_ID, mods, vk) != 0 {
        crate::light_switch::set_hotkey_status(None);
        crate::events::log(
            crate::events::Level::Info,
            "light_switch",
            format!("全局热键已注册：{}", preset.label()),
        );
    } else {
        let err = crate::ffi::last_err();
        let msg = if err == 1409 {
            format!("{} 已被其他程序占用（可能是 PowerToys），请更换组合", preset.label())
        } else {
            format!("{} 注册失败 (Win32 err={err})", preset.label())
        };
        crate::light_switch::set_hotkey_status(Some(&msg));
        crate::events::log(crate::events::Level::Warn, "light_switch", msg);
    }
}

static LAST_ON_BATTERY: AtomicIsize = AtomicIsize::new(-1);

/// Signal any live UI process to refresh power/charging state immediately.
pub fn signal_power_changed() {
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenEventW(access: u32, inherit: i32, name: *const u16) -> crate::ffi::HANDLE;
        fn SetEvent(h: crate::ffi::HANDLE) -> i32;
    }
    const EVENT_MODIFY_STATE: u32 = 0x0002;
    unsafe {
        let h = OpenEventW(EVENT_MODIFY_STATE, 0, wide("Local\\BarqPowerChanged").as_ptr());
        if !h.is_null() {
            SetEvent(h);
            crate::ffi::CloseHandle(h);
        }
    }
}
const NIM_ADD: u32 = 0;
const NIM_DELETE: u32 = 2;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const IDI_APPLICATION: usize = 32512;
const GWLP_USERDATA: i32 = -21;
const SW_SHOW: i32 = 5;

static TASKBAR_MSG: AtomicU32 = AtomicU32::new(0);

#[repr(C)]
struct WNDCLASSW {
    style: u32,
    lpfnWndProc: extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
    cbClsExtra: i32,
    cbWndExtra: i32,
    hInstance: HINSTANCE,
    hIcon: HICON,
    hCursor: crate::ffi::HANDLE,
    hbrBackground: crate::ffi::HANDLE,
    lpszMenuName: *const u16,
    lpszClassName: *const u16,
}
#[repr(C)]
struct NOTIFYICONDATAW {
    cbSize: u32,
    hWnd: HWND,
    uID: u32,
    uFlags: u32,
    uCallbackMessage: u32,
    hIcon: HICON,
    szTip: [u16; 128],
    dwState: u32,
    dwStateMask: u32,
    szInfo: [u16; 256],
    uVersion: u32,
    szInfoTitle: [u16; 64],
    dwInfoFlags: u32,
    guidItem: [u8; 16],
    hBalloonIcon: HICON,
}
#[repr(C)]
struct POINT { x: i32, y: i32 }
#[repr(C)]
struct MSG {
    hwnd: HWND,
    message: u32,
    wParam: WPARAM,
    lParam: LPARAM,
    time: u32,
    pt: POINT,
}

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(wc: *const WNDCLASSW) -> u16;
    fn RegisterWindowMessageW(name: *const u16) -> u32;
    fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: HWND, menu: HMENU, inst: HINSTANCE, param: *mut c_void) -> HWND;
    fn DefWindowProcW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    fn GetMessageW(msg: *mut MSG, hwnd: HWND, min: u32, max: u32) -> i32;
    fn TranslateMessage(msg: *const MSG) -> i32;
    fn DispatchMessageW(msg: *const MSG) -> LRESULT;
    fn PostQuitMessage(code: i32);
    fn DestroyWindow(hwnd: HWND) -> i32;
    fn SetForegroundWindow(hwnd: HWND) -> i32;
    fn FindWindowW(class: *const u16, name: *const u16) -> HWND;
    fn GetCursorPos(pt: *mut POINT) -> i32;
    fn CreatePopupMenu() -> HMENU;
    fn AppendMenuW(menu: HMENU, flags: u32, id: usize, text: *const u16) -> i32;
    fn TrackPopupMenu(menu: HMENU, flags: u32, x: i32, y: i32, res: i32, hwnd: HWND, rect: *const c_void) -> i32;
    fn DestroyMenu(menu: HMENU) -> i32;
    fn LoadIconW(inst: HINSTANCE, id: usize) -> HICON;
    fn LoadImageW(inst: HINSTANCE, name: *const u16, img_type: u32, cx: i32, cy: i32, load: u32) -> HICON;
    fn PostMessageW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> i32;
    fn GetWindowLongPtrW(hwnd: HWND, idx: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: HWND, idx: i32, value: isize) -> isize;
    fn ShowWindow(hwnd: HWND, cmd: i32) -> i32;
    fn IsIconic(hwnd: HWND) -> i32;
    fn ChangeWindowMessageFilterEx(hwnd: HWND, msg: u32, action: u32, info: *mut c_void) -> i32;
    fn SetTimer(hwnd: HWND, id: usize, elapse: u32, func: *mut c_void) -> usize;
    fn KillTimer(hwnd: HWND, id: usize) -> i32;
    fn GetKeyState(vk: i32) -> i16;
}
#[link(name = "shell32")]
extern "system" {
    fn Shell_NotifyIconW(msg: u32, data: *mut NOTIFYICONDATAW) -> i32;
}
const ERROR_ALREADY_EXISTS: u32 = 183;

#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    fn CreateMutexW(sa: *mut c_void, initial_owner: i32, name: *const u16) -> crate::ffi::HANDLE;
}

/// Spawn the tray thread (used inside single-process fallback, if ever needed).
#[allow(dead_code)]
pub fn spawn() {
    std::thread::spawn(|| unsafe { tray_thread() });
}

/// Run the headless daemon directly on the current thread (no GPUI, no D3D11,
/// ~6-12 MB Private Bytes). Opens the UI child process only on demand.
pub fn run_daemon(open_ui_on_start: bool, uac_declined: bool) {
    // Per-monitor DPI awareness for crisp native-flyout GDI text at 175%.
    // Safe for the tray: GetCursorPos/TrackPopupMenu stay consistent in
    // physical pixels once the whole process is aware.
    unsafe {
        #[link(name = "user32")]
        extern "system" {
            fn SetProcessDpiAwarenessContext(v: isize) -> i32;
        }
        SetProcessDpiAwarenessContext(-4); // DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2
    }
    crate::events::load();
    crate::history::load();
    crate::net::set_repair_count(crate::settings::get_u64("net_repair_count", 0));
    crate::net::start_monitor(crate::settings::get_bool("net_monitor", true));
    if instance_running() {
        return;
    }
    crate::events::log(
        crate::events::Level::Ok,
        "daemon",
        format!("started · pid {} (headless)", std::process::id()),
    );
    crate::daemon_ipc::start_server();
    spawn_daemon_loop();
    if open_ui_on_start {
        let args: &[&str] = if uac_declined { &["--uac-declined"] } else { &[] };
        spawn_ui(args, std::process::id());
    }
    unsafe { tray_thread(); }
}

fn spawn_daemon_loop() {
    std::thread::spawn(|| {
        let mut prev_mode = crate::its::read_mode();
        let mut prev_ac = crate::saver::on_battery();
        let mut pre_unplug: Option<&'static str> = None;
        let mut batt_alerted = false;
        loop {
            std::thread::sleep(std::time::Duration::from_secs(5));
            let mode = crate::its::read_mode();
            let on_battery = crate::saver::on_battery();
            let batt = crate::saver::battery_percent();
            if mode != prev_mode {
                let already_logged = crate::events::recently_logged_mode(mode, 10);
                if !already_logged {
                    crate::events::log(
                        crate::events::Level::Acc,
                        "Fn+Q",
                        format!("mode: {prev_mode} → {mode} (external)"),
                    );
                    if crate::settings::get_bool("osd", true) {
                        let (name, glyph) = match mode {
                            "saving" => ("节能模式", "节"),
                            "intelligent" => ("均衡模式", "衡"),
                            "performance" => ("野兽模式", "兽"),
                            "geek" => ("极速模式", "极"),
                            _ => ("", ""),
                        };
                        if !name.is_empty() {
                            let acs = if !on_battery { "AC 接入" } else { "电池供电" };
                            spawn_ui(&["--osd", name, &format!("功耗上限 — · {acs}"), glyph], std::process::id());
                        }
                    }
                }
                prev_mode = mode;
            }
            if on_battery != prev_ac {
                crate::events::log(
                    crate::events::Level::Info,
                    "daemon",
                    if on_battery {
                        "ac: unplugged".to_string()
                    } else {
                        format!(
                            "ac: plugged · battery {}%",
                            batt.map(|p| p.to_string()).unwrap_or_else(|| "—".into())
                        )
                    },
                );
                if crate::settings::get_bool("unplug_saving", false) {
                    if on_battery && mode != "saving" {
                        pre_unplug = Some(mode);
                        let e = crate::energy::Energy::open().ok();
                        match crate::its::set_mode("saving", e.as_ref()) {
                            Ok(()) => crate::events::log(crate::events::Level::Acc, "policy", format!("unplug: {mode} → saving")),
                            Err(err) => crate::events::log(crate::events::Level::Err, "policy", format!("unplug switch failed: {err}")),
                        }
                    } else if !on_battery {
                        if let Some(prev) = pre_unplug.take() {
                            if prev != "saving" {
                                let e = crate::energy::Energy::open().ok();
                                match crate::its::set_mode(prev, e.as_ref()) {
                                    Ok(()) => crate::events::log(crate::events::Level::Acc, "policy", format!("plug-back: saving → {prev}")),
                                    Err(err) => crate::events::log(crate::events::Level::Err, "policy", format!("plug-back restore failed: {err}")),
                                }
                            }
                        }
                    }
                }
                prev_ac = on_battery;
            }
            if crate::settings::get_bool("alerts", true) {
                let batt_th = crate::settings::get_u64("batt_threshold", 20) as u8;
                if on_battery && batt.map(|b| b <= batt_th).unwrap_or(false) {
                    if !batt_alerted {
                        batt_alerted = true;
                        let p = batt.unwrap_or(0);
                        crate::events::log(crate::events::Level::Warn, "daemon", format!("battery: {p}% (threshold {batt_th}%)"));
                        spawn_ui(&["--osd", "电量不足", &format!("剩余 {p}%"), "电"], std::process::id());
                    }
                } else if !on_battery || batt.map(|b| b > batt_th + 5).unwrap_or(false) {
                    batt_alerted = false;
                }
            }
            crate::saver::full_once_tick();
            crate::history::tick(batt);
        }
    });
}

/// Load the embedded Barq application icon (resource ID 1) at the given pixel
/// size, falling back to LoadIconW / IDI_APPLICATION if unavailable.
pub unsafe fn load_app_icon(size: i32) -> HICON {
    crate::barq::log(&format!("load_app_icon({size}) enter"));
    const IMAGE_ICON: u32 = 1;
    const LR_DEFAULTCOLOR: u32 = 0;
    let inst = GetModuleHandleW(std::ptr::null());
    let h = LoadImageW(inst, 1usize as *const u16, IMAGE_ICON, size, size, LR_DEFAULTCOLOR);
    crate::barq::log(&format!("load_app_icon({size}) LoadImageW done"));
    if !h.is_null() {
        return h;
    }
    let h = LoadIconW(inst, 1);
    if !h.is_null() {
        return h;
    }
    LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
}

/// Non-owning single-instance probe for `launch`: if the daemon mutex already
/// exists, wake its tray window and return true without creating/holding the mutex.
pub fn wake_existing_daemon() -> bool {
    #[link(name = "kernel32")]
    extern "system" {
        fn OpenMutexW(access: u32, inherit: i32, name: *const u16) -> crate::ffi::HANDLE;
    }
    const SYNCHRONIZE: u32 = 0x0010_0000;
    const ERROR_ACCESS_DENIED: u32 = 5;
    let h = unsafe { OpenMutexW(SYNCHRONIZE, 0, wide("Local\\BarqSingleInstance").as_ptr()) };
    if h.is_null() {
        if crate::ffi::last_err() == ERROR_ACCESS_DENIED {
            unsafe {
                let tw = FindWindowW(wide("BarqTray").as_ptr(), std::ptr::null());
                if !tw.is_null() {
                    PostMessageW(tw, WAKE_MSG, 0, 0);
                    return true;
                }
            }
        }
        return false;
    }
    unsafe {
        crate::ffi::CloseHandle(h);
        let tw = FindWindowW(wide("BarqTray").as_ptr(), std::ptr::null());
        if !tw.is_null() {
            PostMessageW(tw, WAKE_MSG, 0, 0);
        }
    }
    true
}

/// Single-instance check via a named mutex (owned by the headless daemon).
pub fn instance_running() -> bool {
    static INIT: Once = Once::new();
    static OTHER: AtomicBool = AtomicBool::new(false);
    INIT.call_once(|| unsafe {
        let h = CreateMutexW(std::ptr::null_mut(), 1, wide("Local\\BarqSingleInstance").as_ptr());
        OTHER.store(!h.is_null() && crate::ffi::last_err() == ERROR_ALREADY_EXISTS, Ordering::Relaxed);
    });
    if OTHER.load(Ordering::Relaxed) {
        eprintln!("barq: another instance holds the mutex; waking it and exiting");
        unsafe {
            let h = FindWindowW(wide("BarqTray").as_ptr(), std::ptr::null());
            if !h.is_null() {
                PostMessageW(h, WAKE_MSG, 0, 0);
            }
        }
        return true;
    }
    false
}

fn show_main() {
    if !focus_existing_main_window() {
        spawn_ui(&[], std::process::id());
    }
}

fn go_page(p: usize) {
    if focus_existing_main_window() {
        request_nav(p);
        return;
    }
    let ps = p.to_string();
    spawn_ui(&["--page", &ps], std::process::id());
}

unsafe fn menu(hwnd: HWND) {
    let m = CreatePopupMenu();
    let cur = crate::its::read_mode();
    const MF_CHECKED: u32 = 0x0008;
    let mode_flag = |key: &str| -> u32 {
        if cur == key || (key == "performance" && cur == "geek") { MF_CHECKED } else { 0 }
    };
    let items: [(&str, usize, u32); 6] = [
        ("显示主界面", 901, 0),
        ("节能模式", 911, mode_flag("saving")),
        ("均衡模式", 912, mode_flag("intelligent")),
        ("野兽模式", 913, mode_flag("performance")),
        ("电源与电池", 914, 0),
        ("退出", 900, 0),
    ];
    for (label, id, flags) in items {
        AppendMenuW(m, flags, id, wide(label).as_ptr());
    }
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(m, 0x100 | 2, pt.x, pt.y, 0, hwnd, std::ptr::null());
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(m);
    match cmd {
        900 => {
            signal_ui_quit();
            std::thread::sleep(std::time::Duration::from_millis(80));
            PostMessageW(hwnd, WM_CLOSE, 0, 0);
        }
        901 => show_main(),
        911..=913 => {
            let mode = ["saving", "intelligent", "performance"][(cmd - 911) as usize];
            if !crate::is_admin() {
                spawn_ui(&["--osd", "需要管理员权限", "请先在设置中提权", "权"], std::process::id());
                return;
            }
            std::thread::spawn(move || {
                let prev = crate::its::read_mode();
                let e = crate::energy::Energy::open().ok();
                match crate::its::set_mode(mode, e.as_ref()) {
                    Ok(()) => {
                        crate::events::log(crate::events::Level::Acc, "tray", format!("mode: {prev} → {mode}"));
                    }
                    Err(err) => {
                        crate::events::log(crate::events::Level::Err, "tray", format!("mode switch failed: {err}"));
                    }
                }
            });
        }
        914 => go_page(pages::POWER),
        _ => {}
    }
}

unsafe fn nid_ptr(hwnd: HWND) -> *mut NOTIFYICONDATAW {
    GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut NOTIFYICONDATAW
}

extern "system" fn tray_wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            TRAY_MSG => {
                let ev = (l as u32) & 0xFFFF;
                if ev == WM_LBUTTONUP {
                    static LAST_SPAWN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                    let now = crate::ffi::GetTickCount64();
                    // Option 2: native in-daemon flyout first (≤150 ms target).
                    if crate::flyout_native::toggle_request() {
                        return 0;
                    }
                    if !signal_flyout_toggle() && crate::settings::get_bool("flyout", true) {
                        let prev = LAST_SPAWN.load(Ordering::Relaxed);
                        if now.saturating_sub(prev) >= 800 {
                            LAST_SPAWN.store(now, Ordering::Relaxed);
                            spawn_ui(&["--flyout"], std::process::id());
                        }
                    }
                } else if ev == WM_RBUTTONUP {
                    menu(hwnd);
                }
                0
            }
            WM_POWERBROADCAST if w == PBT_APMPOWERSTATUSCHANGE => {
                let on_batt = crate::saver::on_battery();
                let cur = if on_batt { 1isize } else { 0isize };
                let prev = LAST_ON_BATTERY.swap(cur, Ordering::Relaxed);
                signal_power_changed();
                if prev != -1 && prev != cur {
                    let batt = crate::saver::battery_percent();
                    crate::events::log(
                        crate::events::Level::Info,
                        "daemon",
                        if on_batt {
                            "ac: unplugged (event)".to_string()
                        } else {
                            format!(
                                "ac: plugged (event) · battery {}%",
                                batt.map(|p| p.to_string()).unwrap_or_else(|| "—".into())
                            )
                        },
                    );
                    if crate::settings::get_bool("osd", true) {
                        let (t, sub, g) = if on_batt {
                            ("已切换电池供电", format!("剩余 {}%", batt.map(|p| p.to_string()).unwrap_or_else(|| "—".into())), "电")
                        } else {
                            ("电源已接入", format!("当前电量 {}%", batt.map(|p| p.to_string()).unwrap_or_else(|| "—".into())), "充")
                        };
                        spawn_ui(&["--osd", t, &sub, g], std::process::id());
                    }
                }
                1
            }
            WM_POWERBROADCAST if w == PBT_APMRESUMEAUTOMATIC || w == PBT_APMRESUMESUSPEND => {
                std::thread::spawn(|| {
                    std::thread::sleep(std::time::Duration::from_millis(1500));
                    crate::light_switch::tick_daemon("wake");
                });
                1
            }
            WM_TIMECHANGE => {
                std::thread::spawn(|| crate::light_switch::tick_daemon("schedule"));
                0
            }
            WM_HOTKEY if w as i32 == HOTKEY_LIGHT_SWITCH_ID => {
                std::thread::spawn(|| {
                    let _ = crate::light_switch::toggle_manual("hotkey");
                });
                0
            }
            LIGHT_SWITCH_SYNC_MSG => {
                register_light_switch_hotkey(hwnd);
                std::thread::spawn(|| crate::light_switch::tick_daemon("schedule"));
                0
            }
            WM_TIMER if w == TIMER_LIGHT_SWITCH => {
                std::thread::spawn(|| crate::light_switch::tick_daemon("schedule"));
                0
            }
            WM_TIMER if w == TIMER_OSD_WATCH => {
                static PREV_CAPS: AtomicIsize = AtomicIsize::new(-1);
                static PREV_MIC: AtomicIsize = AtomicIsize::new(-1);
                static TICK_N: AtomicU32 = AtomicU32::new(0);
                let caps_on = (GetKeyState(VK_CAPITAL) & 1) != 0;
                let caps_v = if caps_on { 1isize } else { 0isize };
                let prev_c = PREV_CAPS.swap(caps_v, Ordering::Relaxed);
                if prev_c != -1 && prev_c != caps_v && crate::settings::get_bool("osd", true) {
                    if caps_on {
                        spawn_ui(&["--osd", "Caps Lock 开启", "大写锁定已启用", "A"], std::process::id());
                    } else {
                        spawn_ui(&["--osd", "Caps Lock 关闭", "已恢复小写输入", "a"], std::process::id());
                    }
                }
                let tn = TICK_N.fetch_add(1, Ordering::Relaxed);
                if tn % 2 == 0 {
                    if let Some(muted) = crate::media::mic_muted() {
                        let mv = if muted { 1isize } else { 0isize };
                        let prev_m = PREV_MIC.swap(mv, Ordering::Relaxed);
                        if prev_m != -1 && prev_m != mv && crate::settings::get_bool("osd", true) {
                            if muted {
                                spawn_ui(&["--osd", "麦克风已静音", "默认输入设备已关闭", "麦"], std::process::id());
                            } else {
                                spawn_ui(&["--osd", "麦克风已开启", "默认输入设备已恢复", "麦"], std::process::id());
                            }
                        }
                    }
                }
                0
            }
            WAKE_MSG => { show_main(); 0 }
            WM_CLOSE => { DestroyWindow(hwnd); 0 }
            WM_DESTROY => {
                KillTimer(hwnd, TIMER_OSD_WATCH);
                KillTimer(hwnd, TIMER_LIGHT_SWITCH);
                #[link(name = "user32")]
                extern "system" { fn UnregisterHotKey(hwnd: HWND, id: i32) -> i32; }
                let _ = UnregisterHotKey(hwnd, HOTKEY_LIGHT_SWITCH_ID);
                let p = nid_ptr(hwnd);
                if !p.is_null() {
                    Shell_NotifyIconW(NIM_DELETE, p);
                    SetWindowLongPtrW(hwnd, GWLP_USERDATA, 0);
                    drop(Box::from_raw(p));
                }
                PostQuitMessage(0);
                0
            }
            _ if msg != 0 && msg == TASKBAR_MSG.load(Ordering::Relaxed) => {
                let p = nid_ptr(hwnd);
                if !p.is_null() {
                    Shell_NotifyIconW(NIM_ADD, p);
                }
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

unsafe fn tray_thread() {
    let inst = GetModuleHandleW(std::ptr::null());
    TASKBAR_MSG.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);
    let class = wide("BarqTray");
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: tray_wndproc,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: inst,
        hIcon: load_app_icon(32),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class.as_ptr(),
    };
    if RegisterClassW(&wc) == 0 {
        eprintln!("barq: RegisterClassW(BarqTray) failed err={}", crate::ffi::last_err());
        return;
    }
    let hwnd = CreateWindowExW(
        0, class.as_ptr(), wide("BarqTrayHost").as_ptr(), 0,
        0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null_mut(),
    );
    if hwnd.is_null() {
        eprintln!("barq: CreateWindowExW(BarqTrayHost) failed err={}", crate::ffi::last_err());
        return;
    }
    const MSGFLT_ALLOW: u32 = 1;
    let _ = ChangeWindowMessageFilterEx(hwnd, WAKE_MSG, MSGFLT_ALLOW, std::ptr::null_mut());
    let _ = ChangeWindowMessageFilterEx(hwnd, LIGHT_SWITCH_SYNC_MSG, MSGFLT_ALLOW, std::ptr::null_mut());

    // Option 2: hidden native flyout on this same thread/message loop.
    crate::flyout_native::create_on_tray_thread();

    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = TRAY_MSG;
    nid.hIcon = load_app_icon(16);
    let tip = wide("Barq for ThinkBook 14+");
    for (i, c) in tip.iter().enumerate().take(127) {
        nid.szTip[i] = *c;
    }
    let nid_ptr = Box::into_raw(Box::new(nid));
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, nid_ptr as isize);
    if Shell_NotifyIconW(NIM_ADD, nid_ptr) == 0 {
        crate::barq::log("NIM_ADD first attempt failed; retrying in 500ms");
        std::thread::sleep(std::time::Duration::from_millis(500));
        if Shell_NotifyIconW(NIM_ADD, nid_ptr) == 0 {
            crate::barq::log("NIM_ADD failed twice; tray icon unavailable");
            eprintln!("barq: Shell_NotifyIconW(NIM_ADD) failed twice; tray icon unavailable");
        }
    }
    LAST_ON_BATTERY.store(if crate::saver::on_battery() { 1 } else { 0 }, Ordering::Relaxed);
    SetTimer(hwnd, TIMER_OSD_WATCH, 150, std::ptr::null_mut());
    SetTimer(hwnd, TIMER_LIGHT_SWITCH, 30_000, std::ptr::null_mut());
    register_light_switch_hotkey(hwnd);
    std::thread::spawn(|| crate::light_switch::tick_daemon("startup"));
    crate::barq::log("tray icon added; entering message loop");

    let mut m: MSG = std::mem::zeroed();
    while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    crate::barq::log(&format!("tray message loop ended (GetMessageW<=0); exiting"));
    std::process::exit(0);
}
