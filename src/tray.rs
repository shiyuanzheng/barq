#![allow(non_snake_case, static_mut_refs)]
//! Win32 tray icon on its own thread: Shell_NotifyIconW + right-click menu +
//! single-instance wake. UI rendering lives in ui.rs (egui/eframe).
use crate::ffi::wide;
use eframe::egui::{self, Context};
use std::ffi::c_void;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

/// Navigation requested by tray menu / card clicks. 0 = overview.
pub static PAGE: AtomicUsize = AtomicUsize::new(0);
pub mod pages {
    pub const OVERVIEW: usize = 0;
    pub const PERF: usize = 1;
    pub const SAVER: usize = 2;
    pub const NETREPAIR: usize = 3;
    pub const NETDIAG: usize = 4;
    pub const CHARGE: usize = 5;
    pub const FLIP: usize = 6;
    pub const DOLBY: usize = 7;
    pub const VSR: usize = 8;
    pub const DENOISE: usize = 9;
    pub const CLEAN: usize = 10;
}

type HWND = crate::ffi::HANDLE;
type HICON = crate::ffi::HANDLE;
type HINSTANCE = crate::ffi::HANDLE;
type HMENU = crate::ffi::HANDLE;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;

const WM_DESTROY: u32 = 0x0002;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_RBUTTONUP: u32 = 0x0205;
const WM_APP: u32 = 0x8000;
const TRAY_MSG: u32 = WM_APP + 1;
const WAKE_MSG: u32 = WM_APP + 3;
const NIM_ADD: u32 = 0;
const NIM_DELETE: u32 = 2;
const NIF_MESSAGE: u32 = 1;
const NIF_ICON: u32 = 2;
const NIF_TIP: u32 = 4;
const IDI_APPLICATION: usize = 32512;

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
struct POINT {
    x: i32,
    y: i32,
}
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
    fn PostMessageW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> i32;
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

static APP_CTX: Mutex<Option<Context>> = Mutex::new(None);
static mut NID: Option<NOTIFYICONDATAW> = None;

/// Spawn the tray thread once the egui context exists.
pub fn spawn(ctx: Context) {
    *APP_CTX.lock().unwrap() = Some(ctx);
    std::thread::spawn(|| unsafe { tray_thread() });
}

/// Single-instance check via a named mutex: the OS releases it automatically
/// when the owning process dies, so zombie processes, stale windows and
/// window-enumeration races cannot block a fresh instance (#100 regression).
/// Returns true when another live instance holds the mutex; the wake via
/// FindWindowW is best-effort and never decides this check.
pub fn instance_running() -> bool {
    static mut MUTEX: crate::ffi::HANDLE = std::ptr::null_mut();
    unsafe {
        if MUTEX.is_null() {
            MUTEX = CreateMutexW(
                std::ptr::null_mut(),
                1,
                wide("Local\\ThinkBookLiteSingleInstance").as_ptr(),
            );
        }
        if crate::ffi::GetLastError() == ERROR_ALREADY_EXISTS {
            eprintln!("thinkbook-lite: another instance holds the mutex; waking it and exiting");
            let h = FindWindowW(wide("TBLiteTray").as_ptr(), std::ptr::null());
            if !h.is_null() {
                PostMessageW(h, WAKE_MSG, 0, 0);
            }
            true
        } else {
            false
        }
    }
}

fn ctx() -> Option<Context> {
    APP_CTX.lock().unwrap().clone()
}

fn show_main() {
    if let Some(ctx) = ctx() {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
    }
}

fn go_page(p: usize) {
    PAGE.store(p, Ordering::Relaxed);
    show_main();
}

unsafe fn menu(hwnd: HWND) {
    let m = CreatePopupMenu();
    let items: [(&str, usize); 5] = [
        ("显示主界面", 901),
        ("性能切换", 910),
        ("充电设置", 914),
        ("断网恢复", 912),
        ("退出", 900),
    ];
    for (label, id) in items {
        AppendMenuW(m, 0, id, wide(label).as_ptr());
    }
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(m, 0x100 | 2, pt.x, pt.y, 0, hwnd, std::ptr::null());
    DestroyMenu(m);
    match cmd {
        900 => {
            DestroyWindow(hwnd);
        }
        901 => show_main(),
        910 => go_page(pages::PERF),
        914 => go_page(pages::CHARGE),
        912 => go_page(pages::NETREPAIR),
        _ => {}
    }
}

extern "system" fn tray_wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            TRAY_MSG => {
                let ev = (l as u32) & 0xFFFF;
                if ev == WM_LBUTTONUP {
                    show_main();
                } else if ev == WM_RBUTTONUP {
                    menu(hwnd);
                }
                0
            }
            WAKE_MSG => {
                show_main();
                0
            }
            WM_DESTROY => {
                if let Some(nid) = NID.as_mut() {
                    Shell_NotifyIconW(NIM_DELETE, nid);
                }
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

unsafe fn tray_thread() {
    let inst = GetModuleHandleW(std::ptr::null());
    let class = wide("TBLiteTray");
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: tray_wndproc,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: inst,
        hIcon: std::ptr::null_mut(),
        hCursor: std::ptr::null_mut(),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class.as_ptr(),
    };
    RegisterClassW(&wc);
    let hwnd = CreateWindowExW(
        0,
        class.as_ptr(),
        wide("TBLiteTrayHost").as_ptr(),
        0,
        0,
        0,
        0,
        0,
        std::ptr::null_mut(),
        std::ptr::null_mut(),
        inst,
        std::ptr::null_mut(),
    );

    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = TRAY_MSG;
    nid.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
    let tip = wide("ThinkBook Lite");
    for (i, c) in tip.iter().enumerate().take(127) {
        nid.szTip[i] = *c;
    }
    if Shell_NotifyIconW(NIM_ADD, &mut nid) == 0 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if Shell_NotifyIconW(NIM_ADD, &mut nid) == 0 {
            eprintln!("thinkbook-lite: Shell_NotifyIconW(NIM_ADD) failed twice; tray icon unavailable");
        }
    }
    NID = Some(nid);

    let mut m: MSG = std::mem::zeroed();
    while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    // Exit requested from tray menu: tear down the whole process.
    std::process::exit(0);
}
