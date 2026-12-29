#![allow(non_snake_case)]
//! Win32 tray icon on its own thread: Shell_NotifyIconW + right-click menu +
//! single-instance wake. B-class migration: egui Context replaced by HWND
//! static + mpsc UiCmd sender. UI rendering lives in barq/ (GPUI).
use crate::ffi::wide;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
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
    pub const COUNT: usize = 8;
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
    /// Toggle the tray flyout window.
    ToggleFlyout,
}

static UI_TX: OnceLock<Mutex<Option<std::sync::mpsc::Sender<UiCmd>>>> = OnceLock::new();
/// Main window HWND (isize), set by GPUI on first render. Used for hide/show/wake.
pub static MAIN_HWND: OnceLock<isize> = OnceLock::new();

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
const GWLP_USERDATA: i32 = -21;
const SW_HIDE: i32 = 0;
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
    fn PostMessageW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> i32;
    fn GetWindowLongPtrW(hwnd: HWND, idx: i32) -> isize;
    fn SetWindowLongPtrW(hwnd: HWND, idx: i32, value: isize) -> isize;
    fn ShowWindow(hwnd: HWND, cmd: i32) -> i32;
    fn IsWindowVisible(hwnd: HWND) -> i32;
    fn IsIconic(hwnd: HWND) -> i32;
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

/// Spawn the tray thread. No egui context needed; UI wake via mpsc + HWND FFI.
pub fn spawn() {
    std::thread::spawn(|| unsafe { tray_thread() });
}

/// Single-instance check via a named mutex (shared name with egui version).
pub fn instance_running() -> bool {
    static INIT: Once = Once::new();
    static OTHER: AtomicBool = AtomicBool::new(false);
    INIT.call_once(|| unsafe {
        let h = CreateMutexW(std::ptr::null_mut(), 1, wide("Local\\ThinkBookLiteSingleInstance").as_ptr());
        OTHER.store(!h.is_null() && crate::ffi::last_err() == ERROR_ALREADY_EXISTS, Ordering::Relaxed);
    });
    if OTHER.load(Ordering::Relaxed) {
        eprintln!("barq: another instance holds the mutex; waking it and exiting");
        unsafe {
            let h = FindWindowW(wide("TBLiteTray").as_ptr(), std::ptr::null());
            if !h.is_null() {
                PostMessageW(h, WAKE_MSG, 0, 0);
            }
        }
        return true;
    }
    false
}

/// Hide the main window to tray (FFI, called from close handler / elevate).
pub fn hide_main_window() {
    if let Some(&hwnd) = MAIN_HWND.get() {
        unsafe { ShowWindow(hwnd as HWND, SW_HIDE); }
    }
}

/// Show + foreground the main window (tray wake / single-instance wake).
pub fn show_main_window() {
    if let Some(&hwnd) = MAIN_HWND.get() {
        unsafe {
            let h = hwnd as HWND;
            if IsIconic(h) != 0 {
                ShowWindow(h, 9); // SW_RESTORE
            }
            ShowWindow(h, SW_SHOW);
            SetForegroundWindow(h);
        }
    }
}

fn show_main() {
    show_main_window();
    wake_ui();
}

fn go_page(p: usize) {
    PAGE.store(p, Ordering::Relaxed);
    show_main();
}

unsafe fn menu(hwnd: HWND) {
    let m = CreatePopupMenu();
    let items: [(&str, usize); 6] = [
        ("显示主界面", 901),
        ("节能模式", 911),
        ("均衡模式", 912),
        ("野兽模式", 913),
        ("电源与电池", 914),
        ("退出", 900),
    ];
    for (label, id) in items {
        AppendMenuW(m, 0, id, wide(label).as_ptr());
    }
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    let cmd = TrackPopupMenu(m, 0x100 | 2, pt.x, pt.y, 0, hwnd, std::ptr::null());
    PostMessageW(hwnd, WM_NULL, 0, 0);
    DestroyMenu(m);
    match cmd {
        900 => { PostMessageW(hwnd, WM_CLOSE, 0, 0); }
        901 => show_main(),
        911..=913 => {
            MODE_REQ_SRC.store(1, Ordering::Relaxed);
            MODE_REQ.store((cmd - 910) as usize, Ordering::Relaxed);
            wake_ui();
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
                    send_cmd(UiCmd::ToggleFlyout);
                } else if ev == WM_RBUTTONUP {
                    menu(hwnd);
                }
                0
            }
            WAKE_MSG => { show_main(); 0 }
            WM_CLOSE => { DestroyWindow(hwnd); 0 }
            WM_DESTROY => {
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
    if RegisterClassW(&wc) == 0 {
        eprintln!("barq: RegisterClassW(TBLiteTray) failed err={}", crate::ffi::last_err());
        return;
    }
    let hwnd = CreateWindowExW(
        0, class.as_ptr(), wide("TBLiteTrayHost").as_ptr(), 0,
        0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null_mut(),
    );
    if hwnd.is_null() {
        eprintln!("barq: CreateWindowExW(TBLiteTrayHost) failed err={}", crate::ffi::last_err());
        return;
    }

    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = TRAY_MSG;
    nid.hIcon = LoadIconW(std::ptr::null_mut(), IDI_APPLICATION);
    let tip = wide("Barq for ThinkBook 14+");
    for (i, c) in tip.iter().enumerate().take(127) {
        nid.szTip[i] = *c;
    }
    let nid_ptr = Box::into_raw(Box::new(nid));
    SetWindowLongPtrW(hwnd, GWLP_USERDATA, nid_ptr as isize);
    if Shell_NotifyIconW(NIM_ADD, nid_ptr) == 0 {
        std::thread::sleep(std::time::Duration::from_millis(500));
        if Shell_NotifyIconW(NIM_ADD, nid_ptr) == 0 {
            eprintln!("barq: Shell_NotifyIconW(NIM_ADD) failed twice; tray icon unavailable");
        }
    }

    let mut m: MSG = std::mem::zeroed();
    while GetMessageW(&mut m, std::ptr::null_mut(), 0, 0) > 0 {
        TranslateMessage(&m);
        DispatchMessageW(&m);
    }
    std::process::exit(0);
}
