//! Option 2: native Win32/GDI tray flyout living INSIDE the headless daemon.
//! Zero GPUI, zero child process: click tray → first visible frame target ≤150 ms
//! while hidden daemon stays ~3–10 MB Private. The main window keeps Option 3
//! (async cached first frame, on-demand GPUI process).
//!
//! All colors mirror src/barq/theme.rs (dark baseline, fixed hex — this file
//! paints with raw Win32 COLORREF and cannot depend on gpui_kit).
#![allow(non_snake_case)]
use crate::ffi::{wide, HANDLE};
use crate::{energy, events, ffi, saver, settings};
use std::ffi::c_void;
use std::sync::atomic::{AtomicIsize, AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

type HWND = HANDLE;
type HDC = HANDLE;
type HFONT = HANDLE;
type HBRUSH = HANDLE;
type HPEN = HANDLE;
type HGDIOBJ = HANDLE;
type WPARAM = usize;
type LPARAM = isize;
type LRESULT = isize;

const WM_DESTROY: u32 = 0x0002;
const WM_PAINT: u32 = 0x000F;
const WM_ERASEBKGND: u32 = 0x0014;
const WM_ACTIVATE: u32 = 0x0006;
const WM_LBUTTONUP: u32 = 0x0202;
const WM_MOUSEMOVE: u32 = 0x0200;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_TIMER: u32 = 0x0113;
const WM_KEYDOWN: u32 = 0x0100;
const WM_APP: u32 = 0x8000;
const FLY_SHOW: u32 = WM_APP + 11;
const FLY_REFRESH: u32 = WM_APP + 12;
const VK_ESCAPE: usize = 0x1B;
const WS_POPUP: u32 = 0x8000_0000;
const WS_EX_TOOLWINDOW: u32 = 0x0000_0080;
const WS_EX_TOPMOST: u32 = 0x0000_0008;
const SW_SHOW: i32 = 5;
const SW_HIDE: i32 = 0;
const SWP_NOACTIVATE: u32 = 0x0010;
const HWND_TOPMOST: isize = -1;
const TME_LEAVE: u32 = 2;
const PS_SOLID: i32 = 0;
const TRANSPARENT: i32 = 1;
const FW_NORMAL: i32 = 400;
const FW_MEDIUM: i32 = 500;
const DEFAULT_CHARSET: u32 = 1;
const CLEARTYPE_QUALITY: u32 = 5;
const DT_LEFT: u32 = 0x0;
const DT_RIGHT: u32 = 0x2;
const DT_VCENTER: u32 = 0x4;
const DT_CENTER: u32 = 0x1;
const DT_SINGLELINE: u32 = 0x20;
const DT_END_ELLIPSIS: u32 = 0x8000;
const TIMER_TICK: usize = 1;
const TIMER_PENDING: usize = 2;

// ---- palette: mirrors theme.rs tok::* (COLORREF = 0x00BBGGRR) ----
// Dark values are the A Arke Paper graphite ramp; light values are the
// pressed grey-blue ramp. Hairlines are pre-blended onto panel because GDI
// has no alpha. Keep in sync with theme.rs when tokens change.
const fn cref(r: u32, g: u32, b: u32) -> u32 {
    r | (g << 8) | (b << 16)
}
fn dark() -> bool {
    crate::barq::theme::is_dark()
}
fn c_bg() -> u32 { if dark() { cref(0x1a, 0x1e, 0x24) } else { cref(0xed, 0xf1, 0xf7) } }
fn c_panel() -> u32 { if dark() { cref(0x24, 0x29, 0x33) } else { cref(0xff, 0xff, 0xff) } }
fn c_inset() -> u32 { if dark() { cref(0x1f, 0x24, 0x2d) } else { cref(0xe8, 0xed, 0xf4) } }
fn c_panel2() -> u32 { if dark() { cref(0x2b, 0x31, 0x3d) } else { cref(0xf8, 0xfa, 0xfc) } }
fn c_text() -> u32 { if dark() { cref(0xed, 0xf0, 0xf5) } else { cref(0x18, 0x20, 0x2b) } }
fn c_muted() -> u32 { if dark() { cref(0xa2, 0xac, 0xb9) } else { cref(0x52, 0x5e, 0x6f) } }
fn c_faint() -> u32 { if dark() { cref(0x7c, 0x87, 0x96) } else { cref(0x71, 0x7d, 0x8e) } }
fn c_line() -> u32 { if dark() { blend(cref(0xff, 0xff, 0xff), c_panel(), 20) } else { blend(cref(0x0f, 0x17, 0x2a), c_panel(), 20) } }
fn c_line2() -> u32 { if dark() { blend(cref(0xff, 0xff, 0xff), c_panel(), 36) } else { blend(cref(0x0f, 0x17, 0x2a), c_panel(), 38) } }
fn c_amber() -> u32 { if dark() { cref(0xd9, 0x9b, 0x3d) } else { cref(0x96, 0x60, 0x0b) } }
fn c_metric_cpu() -> u32 { if dark() { cref(0x5b, 0xa8, 0xf5) } else { cref(0x21, 0x72, 0xc7) } }
fn c_metric_mem() -> u32 { if dark() { cref(0xa6, 0x85, 0xf0) } else { cref(0x7b, 0x4c, 0xc7) } }
fn c_disabled() -> u32 { if dark() { cref(0x52, 0x5c, 0x6b) } else { cref(0x9a, 0xa4, 0xb2) } }
fn c_switch_off() -> u32 { if dark() { cref(0x34, 0x3a, 0x44) } else { cref(0x9a, 0xa5, 0xb3) } }
fn c_switch_on_track() -> u32 { if dark() { cref(0xd7, 0xe6, 0xee) } else { cref(0x34, 0x49, 0x5e) } }
fn c_switch_on_thumb() -> u32 { if dark() { cref(0x26, 0x31, 0x3d) } else { cref(0xf5, 0xf8, 0xfc) } }

fn accent_rgb() -> u32 {
    let idx = settings::get_u64("accent", 0) as usize;
    let hex = crate::barq::theme::accent_hex_for(idx.min(5), dark());
    let r = (hex >> 16) & 0xff;
    let g = (hex >> 8) & 0xff;
    let b = hex & 0xff;
    cref(r, g, b)
}
/// Deep accent fill kept for primary-button parity with theme.rs; the native
/// flyout switch uses the Argus pale-track principle instead.
#[allow(dead_code)]
fn accent_fill_rgb() -> u32 {
    if !dark() {
        return accent_rgb();
    }
    match settings::get_u64("accent", 0) {
        1 => cref(0x3d, 0x5a, 0x80),
        2 => cref(0x5f, 0x51, 0x77),
        3 => cref(0x8a, 0x6a, 0x3c),
        4 => blend(accent_rgb(), cref(0x00, 0x00, 0x00), 158),
        5 => cref(0x52, 0x61, 0x4b),
        _ => cref(0x2f, 0x60, 0x76),
    }
}
fn blend(a: u32, b: u32, t: u32) -> u32 {
    // t in 0..=256 weight of a
    let mix = |sh: u32| {
        let ca = (a >> sh) & 0xff;
        let cb = (b >> sh) & 0xff;
        (ca * t + cb * (256 - t)) / 256
    };
    mix(0) | (mix(8) << 8) | (mix(16) << 16)
}
fn wash_selected() -> u32 {
    blend(accent_rgb(), c_panel(), 36) // accent @ ~14% over the flyout panel
}

#[repr(C)]
#[derive(Clone, Copy)]
struct RECT { left: i32, top: i32, right: i32, bottom: i32 }
#[repr(C)]
#[derive(Clone, Copy)]
struct POINT { x: i32, y: i32 }
#[repr(C)]
#[allow(dead_code)]
struct MSG { hwnd: HWND, message: u32, wParam: WPARAM, lParam: LPARAM, time: u32, pt: POINT }
#[repr(C)]
struct PAINTSTRUCT { hdc: HDC, fErase: i32, rcPaint: RECT, fRestore: i32, fIncUpdate: i32, rgbReserved: [u8; 32] }
#[repr(C)]
struct WNDCLASSW {
    style: u32,
    lpfnWndProc: extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
    cbClsExtra: i32, cbWndExtra: i32,
    hInstance: HANDLE, hIcon: HANDLE, hCursor: HANDLE, hbrBackground: HANDLE,
    lpszMenuName: *const u16, lpszClassName: *const u16,
}
#[repr(C)]
struct TRACKMOUSEEVENT { cbSize: u32, dwFlags: u32, hwndTrack: HWND, dwHoverTime: u32 }
#[repr(C)]
struct MONITORINFO { cbSize: u32, rcMonitor: RECT, rcWork: RECT, dwFlags: u32 }

#[link(name = "user32")]
extern "system" {
    fn RegisterClassW(wc: *const WNDCLASSW) -> u16;
    fn CreateWindowExW(ex: u32, class: *const u16, name: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32, parent: HWND, menu: HANDLE, inst: HANDLE, param: *mut c_void) -> HWND;
    fn DefWindowProcW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    fn PostMessageW(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> i32;
    fn ShowWindow(hwnd: HWND, cmd: i32) -> i32;
    fn SetForegroundWindow(hwnd: HWND) -> i32;
    fn SetWindowPos(hwnd: HWND, after: HWND, x: i32, y: i32, w: i32, h: i32, flags: u32) -> i32;
    fn SetTimer(hwnd: HWND, id: usize, ms: u32, proc: *mut c_void) -> usize;
    fn KillTimer(hwnd: HWND, id: usize) -> i32;
    fn BeginPaint(hwnd: HWND, ps: *mut PAINTSTRUCT) -> HDC;
    fn EndPaint(hwnd: HWND, ps: *const PAINTSTRUCT) -> i32;
    fn GetClientRect(hwnd: HWND, rc: *mut RECT) -> i32;
    fn InvalidateRect(hwnd: HWND, rc: *const RECT, erase: i32) -> i32;
    fn GetDC(hwnd: HWND) -> HDC;
    fn ReleaseDC(hwnd: HWND, hdc: HDC) -> i32;
    fn SetWindowRgn(hwnd: HWND, rgn: HANDLE, redraw: i32) -> i32;
    fn TrackMouseEvent(ev: *mut TRACKMOUSEEVENT) -> i32;
    fn MonitorFromPoint(pt: POINT, flags: u32) -> HANDLE;
    fn GetMonitorInfoW(mon: HANDLE, mi: *mut MONITORINFO) -> i32;
    fn GetCursorPos(pt: *mut POINT) -> i32;
    fn LoadCursorW(inst: HANDLE, name: usize) -> HANDLE;
    fn FindWindowW(class: *const u16, name: *const u16) -> HWND;
    fn GetDpiForSystem() -> u32;
    fn IsWindowVisible(hwnd: HWND) -> i32;
    fn DrawIconEx(hdc: HDC, x: i32, y: i32, icon: HANDLE, w: i32, h: i32, frame: u32, brush: HANDLE, flags: u32) -> i32;
}
#[link(name = "gdi32")]
extern "system" {
    fn CreateSolidBrush(color: u32) -> HBRUSH;
    fn CreatePen(style: i32, width: i32, color: u32) -> HPEN;
    fn DeleteObject(obj: HGDIOBJ) -> i32;
    fn SelectObject(hdc: HDC, obj: HGDIOBJ) -> HGDIOBJ;
    fn FillRect(hdc: HDC, rc: *const RECT, brush: HBRUSH) -> i32;
    fn RoundRect(hdc: HDC, l: i32, t: i32, r: i32, b: i32, ew: i32, eh: i32) -> i32;
    fn Ellipse(hdc: HDC, l: i32, t: i32, r: i32, b: i32) -> i32;
    fn SetTextColor(hdc: HDC, color: u32) -> u32;
    fn SetBkMode(hdc: HDC, mode: i32) -> i32;
    fn CreateFontW(h: i32, w: i32, esc: i32, ori: i32, weight: i32, italic: u32, underline: u32, strike: u32, charset: u32, out_prec: u32, clip_prec: u32, quality: u32, pitch: u32, face: *const u16) -> HFONT;
    fn DrawTextW(hdc: HDC, text: *const u16, count: i32, rc: *mut RECT, format: u32) -> i32;
    fn CreateRoundRectRgn(l: i32, t: i32, r: i32, b: i32, ew: i32, eh: i32) -> HANDLE;
    fn MoveToEx(hdc: HDC, x: i32, y: i32, prev: *mut POINT) -> i32;
    fn LineTo(hdc: HDC, x: i32, y: i32) -> i32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetModuleHandleW(name: *const u16) -> HANDLE;
}

// ---- shared state (flyout thread only except atomics) ----
pub static FLY_HWND: AtomicIsize = AtomicIsize::new(0);
static LAST_TOGGLE_MS: AtomicU64 = AtomicU64::new(0);
static LAST_HIDE_MS: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, PartialEq)]
enum Hit { None, Mode(usize), Saver, Flip, ThemeToggle, Main, Settings }

struct UiState {
    perf: String,
    pending_perf: Option<(String, u64)>, // (target, tick64 started)
    saver_on: bool,
    saver_pending: Option<(bool, u64)>,
    flip: Option<bool>,
    flip_pending: Option<(bool, u64)>,
    charge: String,
    cpu_txt: String,
    mem_txt: String,
    batt_pct: Option<u8>,
    on_battery: bool,
    net_on: bool,
    hover: Hit,
    error: Option<(String, u64)>,
}

static STATE: OnceLock<Mutex<UiState>> = OnceLock::new();

fn with_state<R>(f: impl FnOnce(&mut UiState) -> R) -> R {
    let m = STATE.get_or_init(|| {
        Mutex::new(UiState {
            perf: "unknown".into(),
            pending_perf: None,
            saver_on: false,
            saver_pending: None,
            flip: None,
            flip_pending: None,
            charge: "?".into(),
            cpu_txt: "—".into(),
            mem_txt: "—".into(),
            batt_pct: None,
            on_battery: false,
            net_on: true,
            hover: Hit::None,
            error: None,
        })
    });
    let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
    f(&mut g)
}

const PENDING_TIMEOUT_MS: u64 = 30_000;

fn tick_now() -> u64 {
    unsafe { ffi::GetTickCount64() }
}

fn pending_expired(started: u64) -> bool {
    tick_now().saturating_sub(started) >= PENDING_TIMEOUT_MS
}

/// Refresh fast cached values (called on show + timer). Cheap registry/file
/// reads only; the driver charge-mode + UEFI reads run on a worker thread.
fn refresh_fast() {
    // Keep system accent (idx 4) and accent index fresh for painting.
    crate::barq::theme::resolve_theme_from_settings();
    let snap = crate::barq::state::load_cached_snapshot();
    let cpu = if snap.mon.cards.cpu_big == "…" || snap.mon.cards.cpu_big.is_empty() {
        "—".to_string()
    } else {
        format!("{}%", snap.mon.cards.cpu_big)
    };
    let mem = if snap.mon.cards.mem_big == "…" || snap.mon.cards.mem_big.is_empty() {
        "—".to_string()
    } else {
        format!("{}G", snap.mon.cards.mem_big)
    };
    with_state(|st| {
        // Reconcile optimistic perf with the real registry value once settled.
        let real = crate::its::read_mode().to_string();
        if let Some((target, started)) = &st.pending_perf {
            if real == *target || pending_expired(*started) {
                st.pending_perf = None;
            }
        }
        if st.pending_perf.is_none() {
            st.perf = real;
        }
        if let Some((target, started)) = st.saver_pending {
            let real = settings::get_bool("saver_on", false);
            if real == target || pending_expired(started) {
                st.saver_pending = None;
                st.saver_on = real;
            }
        } else {
            st.saver_on = settings::get_bool("saver_on", snap.saver_on);
        }
        if let Some((target, started)) = st.flip_pending {
            // No UEFI re-read here (firmware variable reads can cost 100ms+);
            // the action thread sets st.flip on success and clears pending,
            // refresh_driver_async reconciles, timeout is the fallback.
            if st.flip == Some(target) || pending_expired(started) {
                st.flip_pending = None;
            }
        }
        st.cpu_txt = cpu;
        st.mem_txt = mem;
        st.batt_pct = saver::battery_percent();
        st.on_battery = saver::on_battery();
        st.net_on = settings::get_bool("net_monitor", true);
        if let Some((_, at)) = &st.error {
            if tick_now().saturating_sub(*at) > 6000 {
                st.error = None;
            }
        }
    });
}

fn refresh_driver_async(hwnd: HWND) {
    let hwnd = hwnd as isize;
    std::thread::spawn(move || {
        let charge = energy::Energy::open()
            .and_then(|e| e.charge_mode().map(|s| s.to_string()))
            .unwrap_or_else(|_| "?".into());
        let flip = crate::flip::read().ok();
        with_state(|st| {
            st.charge = charge;
            // While a flip write is pending, only accept the target value;
            // a stale pre-write read must not wipe the optimistic state.
            match st.flip_pending {
                Some((target, _)) if flip == Some(target) => {
                    st.flip = flip;
                    st.flip_pending = None;
                }
                Some(_) => {}
                None => st.flip = flip,
            }
        });
        unsafe { PostMessageW(hwnd as HWND, FLY_REFRESH, 0, 0) };
    });
}

/// Persist + wake sibling UI so its snapshot cache stays in sync (mirrors actions.rs).
fn sync_cache_after_write() {
    let mut s = crate::barq::state::load_cached_snapshot();
    s.perf = match crate::its::read_mode() {
        "saving" => "saving",
        "intelligent" => "intelligent",
        "performance" => "performance",
        "geek" => "geek",
        _ => "unknown",
    };
    s.saver_on = settings::get_bool("saver_on", s.saver_on);
    if let Ok(e) = energy::Energy::open() {
        if let Ok(c) = e.charge_mode() {
            s.charge = c.to_string();
        }
    }
    s.updated_at = crate::barq::state::now_epoch_secs();
    crate::barq::state::save_cached_snapshot(&s);
    crate::barq::state::SNAP_REV.fetch_add(1, Ordering::Relaxed);
    crate::tray::wake_ui();
}

// ---- optimistic actions (Arke: waiting is a bug; same state machine as actions.rs) ----
fn act_mode(hwnd: HWND, idx: usize) {
    let hwnd = hwnd as isize;
    let mode: &'static str = ["saving", "intelligent", "performance"][idx];
    let busy = with_state(|st| {
        st.pending_perf.as_ref().map(|(_, t)| !pending_expired(*t)).unwrap_or(false)
            || st.perf == mode
    });
    if busy {
        return;
    }
    if !crate::is_admin() {
        with_state(|st| st.error = Some(("需要管理员权限，请在主窗口设置中提权".into(), tick_now())));
        unsafe { InvalidateRect(hwnd as HWND, std::ptr::null(), 0) };
        return;
    }
    with_state(|st| {
        st.pending_perf = Some((mode.into(), tick_now()));
        st.error = None;
    });
    unsafe {
        InvalidateRect(hwnd as HWND, std::ptr::null(), 0);
        SetTimer(hwnd as HWND, TIMER_PENDING, 250, std::ptr::null_mut());
    }
    std::thread::spawn(move || {
        let prev = crate::its::read_mode();
        let e = energy::Energy::open().ok();
        match crate::its::set_mode(mode, e.as_ref()) {
            Ok(()) => {
                events::log(events::Level::Acc, "tray", format!("mode: {prev} → {mode}"));
                sync_cache_after_write();
            }
            Err(err) => {
                events::log(events::Level::Err, "tray", format!("mode switch failed: {err}"));
                with_state(|st| {
                    st.pending_perf = None;
                    st.error = Some((format!("切换失败：{err}（已恢复原模式）"), tick_now()));
                });
            }
        }
        unsafe { PostMessageW(hwnd as HWND, FLY_REFRESH, 0, 0) };
    });
}

fn act_saver(hwnd: HWND) {
    let hwnd = hwnd as isize;
    let (busy, target) = with_state(|st| {
        let busy = st.saver_pending.map(|(_, t)| !pending_expired(t)).unwrap_or(false);
        (busy, !st.saver_on)
    });
    if busy {
        return;
    }
    with_state(|st| {
        st.saver_pending = Some((target, tick_now()));
        st.error = None;
    });
    unsafe {
        InvalidateRect(hwnd as HWND, std::ptr::null(), 0);
        SetTimer(hwnd as HWND, TIMER_PENDING, 250, std::ptr::null_mut());
    }
    std::thread::spawn(move || {
        let mode = settings::get("saver_mode").unwrap_or_else(|| "balanced".into());
        let r = if target {
            saver::apply(&mode).map(|()| {
                settings::set_bool("saver_on", true);
            })
        } else {
            saver::restore().map(|()| settings::set_bool("saver_on", false))
        };
        match r {
            Ok(()) => {
                events::log(events::Level::Ok, "tray", if target { format!("saver = on ({mode})") } else { "saver = off".into() });
                sync_cache_after_write();
            }
            Err(err) => {
                events::log(events::Level::Err, "tray", format!("saver failed: {err}"));
                with_state(|st| {
                    st.saver_pending = None;
                    st.error = Some((format!("智能续航切换失败：{err}（已回滚）"), tick_now()));
                });
            }
        }
        unsafe { PostMessageW(hwnd as HWND, FLY_REFRESH, 0, 0) };
    });
}

fn act_flip(hwnd: HWND) {
    let hwnd = hwnd as isize;
    let (busy, cur, target) = with_state(|st| {
        let busy = st.flip_pending.map(|(_, t)| !pending_expired(t)).unwrap_or(false);
        (busy, st.flip, !st.flip.unwrap_or(false))
    });
    if busy || cur.is_none() {
        return;
    }
    if !crate::is_admin() {
        with_state(|st| st.error = Some(("需要管理员权限，请在主窗口设置中提权".into(), tick_now())));
        unsafe { InvalidateRect(hwnd as HWND, std::ptr::null(), 0) };
        return;
    }
    with_state(|st| {
        st.flip_pending = Some((target, tick_now()));
        st.error = None;
    });
    unsafe {
        InvalidateRect(hwnd as HWND, std::ptr::null(), 0);
        SetTimer(hwnd as HWND, TIMER_PENDING, 250, std::ptr::null_mut());
    }
    std::thread::spawn(move || {
        match crate::flip::set(target) {
            Ok(cur) => {
                events::log(events::Level::Ok, "tray", format!("flip-to-boot = {}", if cur { "on" } else { "off" }));
                with_state(|st| {
                    st.flip = Some(cur);
                    st.flip_pending = None;
                });
                sync_cache_after_write();
            }
            Err(err) => {
                events::log(events::Level::Err, "tray", format!("flip-to-boot failed: {err}"));
                with_state(|st| {
                    st.flip_pending = None;
                    st.error = Some((format!("开盖开机设置失败：{err}（已回滚）"), tick_now()));
                });
            }
        }
        unsafe { PostMessageW(hwnd as HWND, FLY_REFRESH, 0, 0) };
    });
}

fn act_theme_toggle(hwnd: HWND) {
    let hwnd = hwnd as isize;
    std::thread::spawn(move || {
        if let Err(err) = crate::light_switch::toggle_manual("tray") {
            with_state(|st| st.error = Some((format!("浅深色切换失败：{err}"), tick_now())));
        } else {
            with_state(|st| st.error = None);
        }
        crate::barq::theme::resolve_theme_from_settings();
        unsafe { PostMessageW(hwnd as HWND, FLY_REFRESH, 0, 0) };
    });
}

// ---- layout (logical px, DPI scaled at paint time) ----
const LW: i32 = 356; // logical width incl. 8px margin each side
const LH: i32 = 444; // logical height
const PAD: i32 = 8;

#[derive(Clone, Copy)]
struct Layout {
    rects: [(i32, i32, i32, i32); 3],
    saver: (i32, i32, i32, i32),
    flip: (i32, i32, i32, i32),
    theme_toggle: (i32, i32, i32, i32),
    main: (i32, i32, i32, i32),
    settings: (i32, i32, i32, i32),
}

fn layout(s: f32) -> Layout {
    let p = |v: i32| ((v as f32) * s).round() as i32;
    let x0 = p(PAD);
    let inner_w = p(LW - 2 * PAD);
    let gap = p(8);
    let pill_w = (inner_w - p(32) - 2 * gap) / 3;
    let mut rects = [(0, 0, 0, 0); 3];
    let mode_y = p(PAD + 16 + 20 + 12); // header 20 + gaps
    for (i, r) in rects.iter_mut().enumerate() {
        let x = x0 + p(16) + i as i32 * (pill_w + gap);
        *r = (x, mode_y, x + pill_w, mode_y + p(36));
    }
    let row_y = p(PAD + 16 + 20 + 12 + 36 + 12 + 44 + 12); // after tiles
    let row_h = p(36);
    let saver = (x0 + p(16), row_y, x0 + inner_w - p(16), row_y + row_h);
    let flip = (saver.0, saver.3, saver.2, saver.3 + row_h);
    let theme_toggle = (saver.0, flip.3, saver.2, flip.3 + row_h);
    let foot_y = p(LH - PAD - 16 - 32);
    let main = (x0 + p(16), foot_y, x0 + inner_w - p(16) - p(40), foot_y + p(32));
    let settings = (main.2 + gap, foot_y, x0 + inner_w - p(16), foot_y + p(32));
    Layout { rects, saver, flip, theme_toggle, main, settings }
}

fn in_rect(r: &(i32, i32, i32, i32), x: i32, y: i32) -> bool {
    x >= r.0 && x < r.2 && y >= r.1 && y < r.3
}

fn hit_test(l: &Layout, x: i32, y: i32) -> Hit {
    for (i, r) in l.rects.iter().enumerate() {
        if in_rect(r, x, y) {
            return Hit::Mode(i);
        }
    }
    if in_rect(&l.saver, x, y) { return Hit::Saver; }
    if in_rect(&l.flip, x, y) { return Hit::Flip; }
    if in_rect(&l.theme_toggle, x, y) { return Hit::ThemeToggle; }
    if in_rect(&l.main, x, y) { return Hit::Main; }
    if in_rect(&l.settings, x, y) { return Hit::Settings; }
    Hit::None
}

// ---- painting ----
struct Paint {
    hdc: HDC,
    s: f32,
    ui: HFONT,
    ui_b: HFONT,
    mono: HFONT,
    old_font: HGDIOBJ,
}

impl Paint {
    fn new(hdc: HDC, s: f32) -> Self {
        // PMv2-aware: 1 DC unit = 1 physical px; logical sizes scale by `s`.
        let fh = |px_size: f32, weight: i32, face: &str| unsafe {
            let h = -(px_size * s).round() as i32;
            CreateFontW(h, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, 0, 0, CLEARTYPE_QUALITY, 0, wide(face).as_ptr())
        };
        let ui = fh(13.0, FW_NORMAL, "Segoe UI Variable Text");
        let ui_b = fh(14.0, FW_MEDIUM, "Segoe UI Variable Text");
        let mono = fh(12.0, FW_NORMAL, "Cascadia Mono");
        let old_font = unsafe { SelectObject(hdc, ui) };
        unsafe { SetBkMode(hdc, TRANSPARENT) };
        Self { hdc, s, ui, ui_b, mono, old_font }
    }
    fn p(&self, v: i32) -> i32 {
        ((v as f32) * self.s).round() as i32
    }
    fn font(&self, f: HFONT) {
        unsafe { SelectObject(self.hdc, f) };
    }
    fn fill(&self, r: &(i32, i32, i32, i32), color: u32) {
        unsafe {
            let b = CreateSolidBrush(color);
            let rc = RECT { left: r.0, top: r.1, right: r.2, bottom: r.3 };
            FillRect(self.hdc, &rc, b);
            DeleteObject(b);
        }
    }
    fn card(&self, r: &(i32, i32, i32, i32), fill: u32, border: u32, radius: i32) {
        unsafe {
            let b = CreateSolidBrush(fill);
            let pen = CreatePen(PS_SOLID, 1, border);
            let ob = SelectObject(self.hdc, b);
            let op = SelectObject(self.hdc, pen);
            RoundRect(self.hdc, r.0, r.1, r.2, r.3, radius, radius);
            SelectObject(self.hdc, ob);
            SelectObject(self.hdc, op);
            DeleteObject(b);
            DeleteObject(pen);
        }
    }
    fn text(&self, r: &(i32, i32, i32, i32), s: &str, color: u32, fmt: u32) {
        let w = wide(s);
        let mut rc = RECT { left: r.0, top: r.1, right: r.2, bottom: r.3 };
        unsafe {
            SetTextColor(self.hdc, color);
            DrawTextW(self.hdc, w.as_ptr(), (w.len() - 1) as i32, &mut rc, fmt | DT_SINGLELINE | DT_END_ELLIPSIS);
        }
    }
    fn dot(&self, cx: i32, cy: i32, d: i32, color: u32) {
        unsafe {
            let b = CreateSolidBrush(color);
            let pen = CreatePen(PS_SOLID, 1, color);
            let ob = SelectObject(self.hdc, b);
            let op = SelectObject(self.hdc, pen);
            Ellipse(self.hdc, cx - d / 2, cy - d / 2, cx + d / 2 + d % 2, cy + d / 2 + d % 2);
            SelectObject(self.hdc, ob);
            SelectObject(self.hdc, op);
            DeleteObject(b);
            DeleteObject(pen);
        }
    }
    fn hline(&self, x0: i32, x1: i32, y: i32, color: u32) {
        unsafe {
            let pen = CreatePen(PS_SOLID, 1, color);
            let op = SelectObject(self.hdc, pen);
            MoveToEx(self.hdc, x0, y, std::ptr::null_mut());
            LineTo(self.hdc, x1, y);
            SelectObject(self.hdc, op);
            DeleteObject(pen);
        }
    }
    fn switch(&self, right: i32, cy: i32, on: bool, pending: bool, enabled: bool) {
        let w = self.p(36);
        let h = self.p(20);
        let r = (right - w, cy - h / 2, right, cy + h / 2);
        // Argus principle (same as widgets::barq_switch): pale track + dark
        // thumb when on; outlined inset track + muted thumb when off.
        let fill = if !enabled {
            c_inset()
        } else if on {
            if pending { blend(c_switch_on_track(), c_panel(), 150) } else { c_switch_on_track() }
        } else {
            c_switch_off()
        };
        self.card(&r, fill, c_line2(), h);
        let d = h - self.p(4);
        let knob_x = if on { r.2 - d - self.p(2) } else { r.0 + self.p(2) };
        let knob_col = if !enabled {
            c_disabled()
        } else if on {
            c_switch_on_thumb()
        } else {
            c_muted()
        };
        self.dot(knob_x + d / 2, cy, d, knob_col);
        if pending {
            self.dot(r.0 - self.p(10), cy, self.p(6), c_amber());
        }
    }
}

impl Drop for Paint {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.hdc, self.old_font);
            DeleteObject(self.ui);
            DeleteObject(self.ui_b);
            DeleteObject(self.mono);
        }
    }
}

fn paint(hwnd: HWND, hdc: HDC) {
    let t0 = std::time::Instant::now();
    crate::barq::theme::resolve_theme_from_settings();
    let mut cr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    unsafe { GetClientRect(hwnd, &mut cr) };
    let s = cr.right as f32 / LW as f32;
    let l = layout(s);
    let pt = Paint::new(hdc, s);
    let p = |v: i32| pt.p(v);
    let x0 = p(PAD);
    let inner = (x0, x0, cr.right - x0, cr.bottom - x0);

    // Outer: window bg + rounded panel
    pt.fill(&(0, 0, cr.right, cr.bottom), c_bg());
    pt.card(&inner, c_panel(), c_line2(), p(24));

    let acc = accent_rgb();
    let (perf_eff, perf_pending, saver_on, saver_pending, flip, flip_pending, charge, cpu, mem, batt, on_batt, net_on, hover, error) =
        with_state(|st| {
            let eff = st.pending_perf.as_ref().map(|(t, _)| t.clone()).unwrap_or_else(|| st.perf.clone());
            (
                eff,
                st.pending_perf.is_some(),
                st.saver_pending.map(|(t, _)| t).unwrap_or(st.saver_on),
                st.saver_pending.is_some(),
                st.flip,
                st.flip_pending.is_some(),
                st.charge.clone(),
                st.cpu_txt.clone(),
                st.mem_txt.clone(),
                st.batt_pct,
                st.on_battery,
                st.net_on,
                st.hover,
                st.error.as_ref().map(|(m, _)| m.clone()),
            )
        });

    // Header: feather-lightning app icon (same asset as tray/GPUI) + Barq + status
    let hy = x0 + p(16);
    unsafe {
        let icon = crate::tray::load_app_icon(32);
        if !icon.is_null() {
            DrawIconEx(hdc, x0 + p(16), hy, icon, p(20), p(20), 0, std::ptr::null_mut(), 0x0003 /* DI_NORMAL */);
        }
    }
    pt.font(pt.ui_b);
    pt.text(&(x0 + p(44), hy, x0 + p(140), hy + p(20)), "Barq", c_text(), DT_LEFT | DT_VCENTER);
    pt.font(pt.mono);
    let batt_txt = batt.map(|b| format!("{b}%")).unwrap_or_else(|| "—".into());
    let ac_txt = if on_batt { "电池" } else { "AC" };
    let status = format!("{ac_txt} · {batt_txt}");
    let sr = (inner.2 - p(16) - p(150), hy, inner.2 - p(16), hy + p(20));
    pt.text(&sr, &status, if on_batt { c_amber() } else { c_muted() }, DT_RIGHT | DT_VCENTER);
    pt.dot(sr.0 - p(6), hy + p(10), p(6), if on_batt { c_amber() } else { c_muted() });

    // Mode pills: wash_selected + 3px left accent bar signature
    let names = ["节能", "均衡", "野兽"];
    let active = match perf_eff.as_str() {
        "saving" => 0usize,
        "intelligent" => 1,
        "performance" | "geek" => 2,
        _ => 99,
    };
    pt.font(pt.ui);
    for (i, r) in l.rects.iter().enumerate() {
        let sel = i == active;
        let hov = hover == Hit::Mode(i);
        let fill = if sel { wash_selected() } else if hov { c_panel2() } else { c_inset() };
        pt.card(r, fill, if sel || hov { c_line2() } else { c_line() }, p(16));
        if sel {
            let bar = (r.0 + 1, r.1 + p(8), r.0 + 1 + p(3), r.3 - p(8));
            pt.fill(&bar, if perf_pending { c_amber() } else { acc });
        }
        pt.text(r, names[i], if sel { c_text() } else { c_muted() }, DT_CENTER | DT_VCENTER);
    }

    // Telemetry mini tiles with identity dots
    let ty = l.rects[0].3 + p(12);
    let th = p(44);
    let gap = p(8);
    let tw = (inner.2 - inner.0 - p(32) - gap) / 2;
    let t1 = (x0 + p(16), ty, x0 + p(16) + tw, ty + th);
    let t2 = (t1.2 + gap, ty, t1.2 + gap + tw, ty + th);
    for (r, label, dot, val) in [(t1, "CPU", c_metric_cpu(), cpu.as_str()), (t2, "MEM", c_metric_mem(), mem.as_str())] {
        pt.card(&r, c_inset(), c_line(), p(16));
        pt.dot(r.0 + p(16), (r.1 + r.3) / 2, p(6), dot);
        pt.font(pt.mono);
        pt.text(&(r.0 + p(26), r.1, r.0 + p(70), r.3), label, c_faint(), DT_LEFT | DT_VCENTER);
        pt.text(&(r.0 + p(60), r.1, r.2 - p(14), r.3), val, c_text(), DT_RIGHT | DT_VCENTER);
    }

    // Quick toggle rows
    pt.font(pt.ui);
    for (r, label, hit, on, pend, en) in [
        (l.saver, "智能续航", Hit::Saver, saver_on, saver_pending, true),
        (l.flip, "开盖开机", Hit::Flip, flip.unwrap_or(false), flip_pending, flip.is_some()),
    ] {
        if hover == hit && en {
            pt.fill(&(r.0, r.1, r.2, r.3), blend(c_text(), c_panel(), 13));
        }
        pt.hline(r.0, r.2, r.1, c_line());
        pt.text(&(r.0, r.1, r.2 - p(70), r.3), label, if en { c_text() } else { c_disabled() }, DT_LEFT | DT_VCENTER);
        if !en && hit == Hit::Flip {
            pt.font(pt.mono);
            pt.text(&(r.0, r.1, r.2, r.3), "需提权", c_faint(), DT_RIGHT | DT_VCENTER);
            pt.font(pt.ui);
        } else {
            pt.switch(r.2, (r.1 + r.3) / 2, on, pend, en && !pend);
        }
    }

    // System Light/Dark quick toggle row (Sun/Moon geometric icon)
    {
        let r = l.theme_toggle;
        let sys_dark = crate::light_switch::is_scope_dark(crate::light_switch::target_scope());
        let hov = hover == Hit::ThemeToggle;
        let row_bg = if hov { blend(c_text(), c_panel(), 13) } else { c_panel() };
        if hov {
            pt.fill(&(r.0, r.1, r.2, r.3), row_bg);
        }
        pt.hline(r.0, r.2, r.1, c_line());
        let icx = r.0 + p(7);
        let icy = (r.1 + r.3) / 2;
        if sys_dark {
            // Crescent moon icon
            pt.dot(icx, icy, p(11), acc);
            pt.dot(icx + p(3), icy - p(2), p(9), row_bg);
        } else {
            // Sun icon
            pt.dot(icx, icy, p(7), c_amber());
            let ro = p(6);
            let ri = p(4);
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                unsafe {
                    let pen = CreatePen(PS_SOLID, 1, c_amber());
                    let op = SelectObject(hdc, pen);
                    MoveToEx(hdc, icx + dx * ri, icy + dy * ri, std::ptr::null_mut());
                    LineTo(hdc, icx + dx * ro, icy + dy * ro);
                    SelectObject(hdc, op);
                    DeleteObject(pen);
                }
            }
        }
        pt.text(&(r.0 + p(20), r.1, r.2 - p(96), r.3), "系统浅深色", c_text(), DT_LEFT | DT_VCENTER);
        let badge = (r.2 - p(82), icy - p(11), r.2, icy + p(11));
        pt.card(&badge, if hov { c_panel2() } else { c_inset() }, c_line2(), p(10));
        pt.font(pt.mono);
        pt.text(&badge, if sys_dark { "深色 · 切换" } else { "浅色 · 切换" }, if sys_dark { acc } else { c_amber() }, DT_CENTER | DT_VCENTER);
        pt.font(pt.ui);
    }

    // Info rows
    let iy = l.theme_toggle.3;
    let ih = p(32);
    let limit = match charge.as_str() {
        "conservation" => "75–80%",
        "normal" | "rapid" => "100%",
        _ => "—",
    };
    let rows = [
        ("电池养护", format!("{limit} · {ac_txt}"), if on_batt { c_amber() } else { c_muted() }),
        ("断网恢复", if net_on { "运行中".into() } else { "已关闭".into() }, if net_on { c_muted() } else { c_faint() }),
    ];
    for (i, (label, val, col)) in rows.iter().enumerate() {
        let y = iy + i as i32 * ih;
        pt.hline(x0 + p(16), inner.2 - p(16), y, c_line());
        pt.text(&(x0 + p(16), y, inner.2 - p(16), y + ih), label, c_muted(), DT_LEFT | DT_VCENTER);
        pt.font(pt.mono);
        pt.text(&(x0 + p(16), y, inner.2 - p(16), y + ih), val, *col, DT_RIGHT | DT_VCENTER);
        pt.font(pt.ui);
    }

    // Error line (rollback explanation; lives in the spacer area)
    if let Some(err) = &error {
        let ey = iy + 2 * ih + p(2);
        pt.font(pt.mono);
        pt.text(&(x0 + p(16), ey, inner.2 - p(16), ey + p(18)), err, c_amber(), DT_LEFT | DT_VCENTER);
        pt.font(pt.ui);
    }

    // Footer buttons
    for (r, label, hit) in [(l.main, "打开主窗口", Hit::Main), (l.settings, "设置", Hit::Settings)] {
        let hov = hover == hit;
        pt.card(&r, if hov { c_panel2() } else { c_inset() }, c_line2(), p(16));
        pt.text(&r, label, c_text(), DT_CENTER | DT_VCENTER);
    }

    crate::barq::perf_log(&format!("native flyout paint {} us", t0.elapsed().as_micros()));
}

// ---- show / hide ----
fn scale() -> f32 {
    let dpi = unsafe { GetDpiForSystem() };
    if dpi == 0 { 1.75 } else { dpi as f32 / 96.0 }
}

unsafe fn position_near_cursor(hwnd: HWND) {
    let s = scale();
    let w = (LW as f32 * s).round() as i32;
    let h = (LH as f32 * s).round() as i32;
    let mut pt = POINT { x: 0, y: 0 };
    GetCursorPos(&mut pt);
    let mon = MonitorFromPoint(POINT { x: pt.x, y: pt.y }, 2 /* MONITOR_DEFAULTTONEAREST */);
    let mut mi: MONITORINFO = std::mem::zeroed();
    mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
    let work = if GetMonitorInfoW(mon, &mut mi) != 0 { mi.rcWork } else { RECT { left: 0, top: 0, right: 1920, bottom: 1080 } };
    let margin = (12.0 * s) as i32;
    let mut x = pt.x - w + (48.0 * s) as i32; // anchor right edge near tray icon
    let mut y = work.bottom - h - margin;
    x = x.clamp(work.left + margin, work.right - w - margin);
    y = y.clamp(work.top + margin, work.bottom - h - margin);
    SetWindowPos(hwnd, HWND_TOPMOST as HWND, x, y, w, h, SWP_NOACTIVATE);
    let rgn = CreateRoundRectRgn(0, 0, w + 1, h + 1, (24.0 * s) as i32, (24.0 * s) as i32);
    SetWindowRgn(hwnd, rgn, 1);
}

unsafe fn show(hwnd: HWND) {
    let t0 = std::time::Instant::now();
    refresh_fast();
    position_near_cursor(hwnd);
    ShowWindow(hwnd, SW_SHOW);
    SetForegroundWindow(hwnd);
    refresh_driver_async(hwnd);
    SetTimer(hwnd, TIMER_TICK, 1000, std::ptr::null_mut());
    // Force immediate first paint so latency includes a real visible frame.
    let hdc = GetDC(hwnd);
    if !hdc.is_null() {
        paint(hwnd, hdc);
        ReleaseDC(hwnd, hdc);
    }
    crate::barq::log(&format!("native flyout first frame in {} ms", t0.elapsed().as_millis()));
}

unsafe fn hide(hwnd: HWND) {
    KillTimer(hwnd, TIMER_TICK);
    KillTimer(hwnd, TIMER_PENDING);
    ShowWindow(hwnd, SW_HIDE);
    LAST_HIDE_MS.store(tick_now(), Ordering::Relaxed);
    with_state(|st| st.hover = Hit::None);
    // Release the GDI working set accumulated while visible so the hidden
    // daemon returns to its ~3 MB Private baseline (Arke: quiet when idle).
    #[link(name = "kernel32")]
    extern "system" {
        fn SetProcessWorkingSetSizeEx(h: HANDLE, min: usize, max: usize, flags: u32) -> i32;
        fn GetCurrentProcess() -> HANDLE;
    }
    SetProcessWorkingSetSizeEx(GetCurrentProcess(), usize::MAX, usize::MAX, 0);
}

unsafe fn is_visible(hwnd: HWND) -> bool {
    IsWindowVisible(hwnd) != 0
}

extern "system" fn fly_wndproc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = std::mem::zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                paint(hwnd, hdc);
                EndPaint(hwnd, &ps);
                0
            }
            FLY_SHOW => {
                if is_visible(hwnd) { hide(hwnd); } else { show(hwnd); }
                0
            }
            FLY_REFRESH => {
                refresh_fast();
                if is_visible(hwnd) { InvalidateRect(hwnd, std::ptr::null(), 0); }
                let any_pending = with_state(|st| st.pending_perf.is_some() || st.saver_pending.is_some() || st.flip_pending.is_some());
                if !any_pending { KillTimer(hwnd, TIMER_PENDING); }
                0
            }
            WM_TIMER => {
                if w == TIMER_TICK || w == TIMER_PENDING {
                    refresh_fast();
                    if is_visible(hwnd) { InvalidateRect(hwnd, std::ptr::null(), 0); }
                    if w == TIMER_PENDING {
                        let any = with_state(|st| st.pending_perf.is_some() || st.saver_pending.is_some() || st.flip_pending.is_some());
                        if !any { KillTimer(hwnd, TIMER_PENDING); }
                    }
                }
                0
            }
            WM_ACTIVATE => {
                if (w & 0xFFFF) == 0 && is_visible(hwnd) {
                    hide(hwnd); // WA_INACTIVE: dismiss like the GPUI flyout did
                }
                0
            }
            WM_KEYDOWN => {
                if w == VK_ESCAPE { hide(hwnd); }
                0
            }
            WM_MOUSEMOVE => {
                let x = (l as i16) as i32;
                let y = ((l >> 16) as i16) as i32;
                let mut cr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(hwnd, &mut cr);
                let h = hit_test(&layout(cr.right as f32 / LW as f32), x, y);
                let changed = with_state(|st| {
                    if st.hover != h { st.hover = h; true } else { false }
                });
                if changed { InvalidateRect(hwnd, std::ptr::null(), 0); }
                let mut ev = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
                TrackMouseEvent(&mut ev);
                0
            }
            WM_MOUSELEAVE => {
                let changed = with_state(|st| {
                    if st.hover != Hit::None { st.hover = Hit::None; true } else { false }
                });
                if changed { InvalidateRect(hwnd, std::ptr::null(), 0); }
                0
            }
            WM_LBUTTONUP => {
                let x = (l as i16) as i32;
                let y = ((l >> 16) as i16) as i32;
                let mut cr = RECT { left: 0, top: 0, right: 0, bottom: 0 };
                GetClientRect(hwnd, &mut cr);
                match hit_test(&layout(cr.right as f32 / LW as f32), x, y) {
                    Hit::Mode(i) => act_mode(hwnd, i),
                    Hit::Saver => act_saver(hwnd),
                    Hit::Flip => act_flip(hwnd),
                    Hit::ThemeToggle => act_theme_toggle(hwnd),
                    Hit::Main => {
                        hide(hwnd);
                        if !crate::tray::focus_existing_main_window() {
                            crate::tray::spawn_ui(&[], std::process::id());
                        }
                    }
                    Hit::Settings => {
                        hide(hwnd);
                        let p = crate::tray::pages::SETTINGS.to_string();
                        if crate::tray::focus_existing_main_window() {
                            crate::tray::request_nav(crate::tray::pages::SETTINGS);
                        } else {
                            crate::tray::spawn_ui(&["--page", &p], std::process::id());
                        }
                    }
                    Hit::None => {}
                }
                0
            }
            WM_DESTROY => {
                FLY_HWND.store(0, Ordering::Relaxed);
                0
            }
            _ => DefWindowProcW(hwnd, msg, w, l),
        }
    }
}

/// Create the hidden flyout window. MUST run on the tray thread so it shares
/// the tray message loop (no extra thread, no extra memory).
pub unsafe fn create_on_tray_thread() {
    let inst = GetModuleHandleW(std::ptr::null());
    let class = wide("BarqFlyoutNative");
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: fly_wndproc,
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: inst,
        hIcon: std::ptr::null_mut(),
        hCursor: LoadCursorW(std::ptr::null_mut(), 32512 /* IDC_ARROW */),
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class.as_ptr(),
    };
    if RegisterClassW(&wc) == 0 {
        crate::barq::log("native flyout RegisterClassW failed");
        return;
    }
    crate::barq::log("native flyout class registered");
    let hwnd = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
        class.as_ptr(),
        wide("BarqFlyout").as_ptr(),
        WS_POPUP,
        0, 0, 10, 10,
        std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null_mut(),
    );
    if hwnd.is_null() {
        crate::barq::log("native flyout CreateWindowExW failed");
        return;
    }
    FLY_HWND.store(hwnd as isize, Ordering::Relaxed);
    crate::barq::log("native flyout window created (hidden, Option 2)");
}

/// Toggle from the tray left-click. Debounced; honors the `flyout` setting.
/// Returns true when handled (so tray.rs skips spawning the GPUI flyout).
pub fn toggle_request() -> bool {
    if !settings::get_bool("flyout", true) {
        return false;
    }
    let hwnd = FLY_HWND.load(Ordering::Relaxed);
    if hwnd == 0 {
        return false;
    }
    let now = tick_now();
    // Tray click while open: focus-loss already hid us milliseconds ago —
    // swallow this toggle so the net effect is "close", matching tray UX.
    // (350 ms also covers the open-toggle debounce below.)
    if now.saturating_sub(LAST_HIDE_MS.load(Ordering::Relaxed)) < 350 {
        return true;
    }
    let prev = LAST_TOGGLE_MS.load(Ordering::Relaxed);
    if now.saturating_sub(prev) < 350 {
        return true; // swallow rapid double-clicks
    }
    LAST_TOGGLE_MS.store(now, Ordering::Relaxed);
    unsafe { PostMessageW(hwnd as HWND, FLY_SHOW, 0, 0) };
    true
}

/// Close the native flyout when a sibling process requests it (legacy event).
#[allow(dead_code)]
pub fn close_if_open() {
    let hwnd = FLY_HWND.load(Ordering::Relaxed);
    if hwnd != 0 {
        unsafe {
            if is_visible(hwnd as HWND) {
                hide(hwnd as HWND);
            }
        }
    }
}

#[allow(dead_code)]
pub fn find_hwnd() -> HWND {
    unsafe { FindWindowW(wide("BarqFlyoutNative").as_ptr(), std::ptr::null()) }
}
