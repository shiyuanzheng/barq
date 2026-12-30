//! GPUI UI entry: BarqApp entity, theme/font init, sampler bridge,
//! flyout + OSD window management, tray integration, Barq rename.
//! Phase 1: skeleton + overview real data + decision-gate measurements.
pub mod actions;
pub mod drawer;
pub mod overlays;
pub mod overview;
pub mod pages;
pub mod sampler;
pub mod shell;
pub mod state;
pub mod theme;
pub mod widgets;
pub mod osd_state;

use crate::{events, net, settings, tray};
use gpui_kit::{
    Animation, AnimationExt as _, AnyWindowHandle, App, AssetSource, Bounds, Context, EntityId,
    FontWeight, IntoElement, ParentElement, Pixels, Render, SharedString, SpringAnimation, Styled,
    Subscription, Task, Window, WindowBackgroundAppearance, WindowBounds, WindowKind,
    WindowOptions, div, ease_out_quint, point, prelude::*, px, size,
};
use gpui_kit::assets::icon_assets;
use gpui_kit::component::scroll::ScrollableElement as _;
use osd_state as osd;
use state::*;
use std::borrow::Cow;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use tray::pages::*;

// Icons outside the 101-icon default bundle.
icon_assets!(BarqIcons, [
    Zap, Wifi, Volume2, Trash, Monitor, Gauge, Activity, Fan, Thermometer,
    Laptop, Globe, Shield, HardDrive, Copy, Eye, EyeOff, Search,
    ChevronLeft, ChevronRight, Minus, Square, X, Check, SlidersHorizontal
]);

const BARQ_LOGO_PNG: &[u8] = include_bytes!("../../res/logo-centered-256.png");

struct CombinedAssets;
impl AssetSource for CombinedAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        if path == "barq-logo.png" {
            return Ok(Some(Cow::Borrowed(BARQ_LOGO_PNG)));
        }
        if let Ok(Some(data)) = BarqIcons.load(path) {
            return Ok(Some(data));
        }
        gpui_kit::assets::Assets.load(path)
    }
    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut items = gpui_kit::assets::Assets.list(path)?;
        items.extend(BarqIcons.list(path)?);
        Ok(items)
    }
}

pub enum UiEntry {
    Main(usize),
    Flyout,
    Osd(String, String, String),
}

static START: OnceLock<Instant> = OnceLock::new();
static FIRST_FRAME: OnceLock<Instant> = OnceLock::new();
static SAVED_BOUNDS: Mutex<Option<Bounds<Pixels>>> = Mutex::new(None);
static HIDE_REQ: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn log(msg: &str) {
    let ms = START.get().map(|t| t.elapsed().as_millis()).unwrap_or(0);
    let line = format!("[{ms:>6} ms] {msg}\n");
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("barq-log.txt") {
        let _ = f.write_all(line.as_bytes());
    }
    eprint!("{line}");
}

/// Hide the main window to tray by exiting the UI process while the headless
/// daemon keeps running (drops resident Private Bytes from ~93 MB to ~6-12 MB).
pub fn hide_to_tray(window: &mut Window, _cx: &mut Context<BarqApp>) {
    *SAVED_BOUNDS.lock().unwrap_or_else(|e| e.into_inner()) = Some(window.bounds());
    HIDDEN.store(true, Ordering::Relaxed);
    VISIBLE.store(false, Ordering::Relaxed);
    tray::set_main_hwnd(0);
    HIDE_REQ.store(true, Ordering::Relaxed);
    events::log(events::Level::Info, "ui", "window hidden to tray · daemon continues");
    std::process::exit(0);
}

fn spawn_quit_watcher() {
    std::thread::spawn(|| unsafe {
        #[link(name = "kernel32")]
        extern "system" {
            fn CreateEventW(sa: *mut std::ffi::c_void, manual: i32, init: i32, name: *const u16) -> crate::ffi::HANDLE;
            fn WaitForSingleObject(h: crate::ffi::HANDLE, ms: u32) -> u32;
        }
        let h = CreateEventW(std::ptr::null_mut(), 0, 0, crate::ffi::wide("Local\\BarqQuitUi").as_ptr());
        if !h.is_null() {
            WaitForSingleObject(h, u32::MAX);
            crate::ffi::CloseHandle(h);
            std::process::exit(0);
        }
    });
}

fn spawn_nav_watcher() {
    std::thread::spawn(|| unsafe {
        #[link(name = "kernel32")]
        extern "system" {
            fn CreateEventW(sa: *mut std::ffi::c_void, manual: i32, init: i32, name: *const u16) -> crate::ffi::HANDLE;
            fn WaitForSingleObject(h: crate::ffi::HANDLE, ms: u32) -> u32;
        }
        let h = CreateEventW(std::ptr::null_mut(), 0, 0, crate::ffi::wide("Local\\BarqNavPage").as_ptr());
        if h.is_null() {
            return;
        }
        loop {
            if WaitForSingleObject(h, u32::MAX) != 0 {
                break;
            }
            if let Ok(s) = std::fs::read_to_string(tray::nav_req_path()) {
                if let Ok(p) = s.trim().parse::<usize>() {
                    tray::PAGE.store(p.min(SETTINGS), Ordering::Relaxed);
                    tray::wake_ui();
                }
            }
        }
        crate::ffi::CloseHandle(h);
    });
}

fn open_main_window(
    cx: &mut App,
    snap: Arc<Mutex<Snapshot>>,
    slow: Arc<Mutex<Slow>>,
    start: Instant,
) -> Task<Option<(AnyWindowHandle, EntityId)>> {
    let saved = *SAVED_BOUNDS.lock().unwrap_or_else(|e| e.into_inner());
    let bounds = saved.unwrap_or_else(|| Bounds::centered(None, size(px(1280.), px(780.)), cx));
    HIDDEN.store(false, Ordering::Relaxed);
    VISIBLE.store(true, Ordering::Relaxed);
    notify_visible();
    let mica_bg = if settings::get_bool("mica", false) {
        WindowBackgroundAppearance::MicaBackdrop
    } else {
        WindowBackgroundAppearance::Opaque
    };
    let task = gpui_kit::open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            is_resizable: true,
            window_background: mica_bg,
            window_min_size: Some(size(px(840.), px(600.))),
            ..Default::default()
        },
        cx,
        move |window, cx| cx.new(|cx| BarqApp::new(window, cx, snap, slow, start)),
    );
    cx.spawn(async move |_| match task.await {
        Ok((handle, entity)) => Some((handle, entity.entity_id())),
        Err(e) => {
            log(&format!("open_main_window failed: {e:?}"));
            None
        }
    })
}

pub fn run_ui(entry: UiEntry) {
    let _ = START.set(Instant::now());
    let app_start = *START.get().unwrap();
    log("process main() entered (GPUI UI)");

    std::panic::set_hook(Box::new(|info| {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let line = format!("[epoch={t}] {info}");
        eprintln!("{line}");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("barq-panic.log")) {
            use std::io::Write;
            let _ = writeln!(f, "{line}");
        }
    }));

    events::load();
    crate::history::load();
    crate::hwinfo::start();
    net::set_repair_count(settings::get_u64("net_repair_count", 0));
    if !tray::has_live_daemon() {
        net::start_monitor(settings::get_bool("net_monitor", true));
    }
    spawn_quit_watcher();
    if !matches!(entry, UiEntry::Flyout | UiEntry::Osd(..)) {
        spawn_nav_watcher();
    }

    if let UiEntry::Main(page) = &entry {
        tray::PAGE.store(*page, Ordering::Relaxed);
    }

    let is_standalone_popup = matches!(entry, UiEntry::Flyout | UiEntry::Osd(..));
    if matches!(entry, UiEntry::Flyout) {
        // Create close event immediately (before sampler init) so a second tray
        // click during startup cleanly closes this flyout instead of spawning another.
        std::thread::spawn(|| unsafe {
            #[link(name = "kernel32")]
            extern "system" {
                fn CreateEventW(sa: *mut std::ffi::c_void, manual: i32, init: i32, name: *const u16) -> crate::ffi::HANDLE;
                fn WaitForSingleObject(h: crate::ffi::HANDLE, ms: u32) -> u32;
            }
            let h = CreateEventW(std::ptr::null_mut(), 0, 0, crate::ffi::wide("Local\\BarqFlyoutClose").as_ptr());
            if !h.is_null() {
                WaitForSingleObject(h, u32::MAX);
                crate::ffi::CloseHandle(h);
                std::process::exit(0);
            }
        });
    }

    let (tx, rx) = std::sync::mpsc::channel::<tray::UiCmd>();
    tray::set_ui_tx(tx);
    let rx_arc = Arc::new(Mutex::new(rx));

    let mut drv = None;
    if !matches!(entry, UiEntry::Osd(..)) {
        // Sample once synchronously before the first frame so Overview/Flyout
        // never flash blank `CPU %` / `MEM G` / `内存 0%` on open (P2-7).
        crate::monitor::sample();
    }
    let mut init_snap = collect(true, &mut drv);
    if !matches!(entry, UiEntry::Osd(..)) {
        init_snap.mon = crate::monitor::snapshot();
        init_snap.plan = crate::saver::current_plan();
    }
    let snap = Arc::new(Mutex::new(init_snap));
    let slow = Arc::new(Mutex::new(Slow::with_settings()));
    if !matches!(entry, UiEntry::Osd(..)) {
        sampler::spawn(snap.clone(), slow.clone(), drv);
    }

    gpui_kit::application()
        .with_assets(CombinedAssets)
        .with_quit_mode(gpui_kit::QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            log("application run callback");
            gpui_kit::init(cx);
            theme::apply_theme(cx);

            if let UiEntry::Osd(title, sub, glyph) = entry {
                let st = osd::OsdState {
                    title,
                    sub,
                    glyph,
                    until: Instant::now() + Duration::from_millis(1500),
                };
                let task = open_osd_window(cx, st);
                cx.spawn(async move |_| {
                    let _ = task.await;
                    std::thread::sleep(Duration::from_millis(1500));
                    std::process::exit(0);
                })
                .detach();
                return;
            }

            // Sensor auto-enable (env flag).
            if std::env::var("BARQ_AUTO_SENSOR").as_deref() == Ok("1") {
                let slow4 = slow.clone();
                std::thread::spawn(move || {
                    let r = crate::monitor::sensor_start();
                    let mut g = slow4.lock().unwrap_or_else(|e| e.into_inner());
                    match &r {
                        Ok(msg) => {
                            events::log(events::Level::Ok, "daemon", "sensor enabled (PawnIO IntelMSR)");
                            toast(&mut g, msg.clone(), false);
                        }
                        Err(e) => {
                            events::log(events::Level::Err, "daemon", format!("sensor enable failed: {e}"));
                            toast(&mut g, format!("启用失败：{e}"), true);
                        }
                    }
                    drop(g);
                    tray::wake_ui();
                });
            }

            let init_main_task = if is_standalone_popup {
                None
            } else {
                Some(open_main_window(cx, snap.clone(), slow.clone(), app_start))
            };
            let init_flyout_task = if is_standalone_popup {
                Some(open_flyout_window(cx, snap.clone(), slow.clone()))
            } else {
                None
            };
            log("ui window open requested");
            cx.activate(true);

            // App-level headless poller: owns window handles outside any entity
            // borrow so open_window / remove_window can never trigger reentrant
            // RefCell already borrowed panics (historical mod.rs:282 fix).
            let snap_loop = snap.clone();
            let slow_loop = slow.clone();
            cx.spawn(async move |cx| {
                let mut main_handle: Option<(AnyWindowHandle, EntityId)> = match init_main_task {
                    Some(t) => t.await,
                    None => None,
                };
                let mut flyout_handle: Option<(AnyWindowHandle, EntityId)> = match init_flyout_task {
                    Some(t) => t.await,
                    None => None,
                };
                let mut osd_handle: Option<AnyWindowHandle> = None;
                let mut osd_until: Option<Instant> = None;
                loop {
                    let rx_bg = rx_arc.clone();
                    let cmds: Vec<tray::UiCmd> = cx
                        .background_executor()
                        .spawn(async move {
                            let g = rx_bg.lock().unwrap_or_else(|e| e.into_inner());
                            let mut out = Vec::new();
                            if let Ok(first) = g.recv_timeout(Duration::from_millis(500)) {
                                out.push(first);
                                while let Ok(more) = g.try_recv() {
                                    out.push(more);
                                }
                            }
                            out
                        })
                        .await;
                    let mut got_notify = !cmds.is_empty();
                    if HIDE_REQ.swap(false, Ordering::Relaxed) {
                        main_handle = None;
                    }
                    // Drain tray mode requests (outside any entity borrow).
                    let req = tray::MODE_REQ.swap(0, Ordering::Relaxed);
                    if req > 0 {
                        let src = match tray::MODE_REQ_SRC.load(Ordering::Relaxed) {
                            1 => "tray", 2 => "hotkey", _ => "ui",
                        };
                        let mode = ["saving", "intelligent", "performance"][req - 1];
                        actions::switch_mode(mode, src, &snap_loop, &slow_loop);
                        got_notify = true;
                    }
                    // Drain sensor events into toasts.
                    if let Some(ev) = crate::monitor::take_sensor_event() {
                        toast(&mut slow_loop.lock().unwrap_or_else(|e| e.into_inner()), ev, true);
                        got_notify = true;
                    }

                    // OSD lifecycle.
                    let pending = osd::pending();
                    if !pending {
                        if let Some(h) = osd_handle.take() {
                            cx.update(|cx| {
                                let _ = h.update(cx, |_, window, _| window.remove_window());
                            });
                            osd::clear();
                            osd_until = None;
                        }
                    } else if let Some(st) = osd::take_pending() {
                        if osd_until != Some(st.until) || osd_handle.is_none() {
                            let old = osd_handle.take();
                            osd_until = Some(st.until);
                            let task = cx.update(|cx| {
                                if let Some(old_h) = old {
                                    let _ = old_h.update(cx, |_, window, _| window.remove_window());
                                }
                                open_osd_window(cx, st)
                            });
                            osd_handle = task.await;
                        }
                    }

                    if got_notify {
                        cx.update(|cx| {
                            if let Some((h, eid)) = main_handle {
                                if h.update(cx, |_, _, cx| cx.notify(eid)).is_err() {
                                    main_handle = None;
                                }
                            }
                            if let Some((h, eid)) = flyout_handle {
                                if h.update(cx, |_, _, cx| cx.notify(eid)).is_err() {
                                    flyout_handle = None;
                                }
                            }
                        });
                    }
                }
            })
            .detach();
        });
    log("application run() returned (exit)");
}

fn open_flyout_window(
    cx: &mut App,
    snap: Arc<Mutex<Snapshot>>,
    slow: Arc<Mutex<Slow>>,
) -> Task<Option<(AnyWindowHandle, EntityId)>> {
    // P1-3: tall enough at 175% DPI so footer buttons never clip.
    let (w, h) = (340.0_f32, 412.0_f32);
    let bounds = if let Some(d) = cx.primary_display() {
        let vb = d.visible_bounds();
        let x = vb.origin.x.as_f32() + vb.size.width.as_f32() - w - 12.0;
        let y = vb.origin.y.as_f32() + vb.size.height.as_f32() - h - 12.0;
        Bounds::from_corners(point(px(x), px(y)), point(px(x + w), px(y + h)))
    } else {
        Bounds::from_corners(point(px(1160.), px(388.)), point(px(1500.), px(800.)))
    };
    let task = gpui_kit::open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: true,
            is_resizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            window_min_size: Some(size(px(w), px(h))),
            ..Default::default()
        },
        cx,
        move |window, cx| cx.new(|cx| Flyout::new(window, cx, snap, slow)),
    );
    cx.spawn(async move |_| match task.await {
        Ok((handle, entity)) => {
            log("flyout opened");
            Some((handle, entity.entity_id()))
        }
        Err(e) => {
            log(&format!("flyout open failed: {e:?}"));
            None
        }
    })
}

fn open_osd_window(cx: &mut App, st: osd::OsdState) -> Task<Option<AnyWindowHandle>> {
    let display = cx.primary_display();
    let (w, h) = (320.0_f32, 64.0_f32);
    let pos = if let Some(d) = display {
        let vb = d.visible_bounds();
        let cx_center: f32 = vb.origin.x.as_f32() + vb.size.width.as_f32() / 2.0;
        let bottom: f32 = vb.origin.y.as_f32() + vb.size.height.as_f32();
        point(px(cx_center - w / 2.0), px(bottom - h - 88.0))
    } else {
        point(px(600.), px(600.))
    };
    let bounds = Bounds::from_corners(pos, point(px(pos.x.as_f32() + w), px(pos.y.as_f32() + h)));
    let title = st.title.clone();
    let sub = st.sub.clone();
    let glyph = st.glyph.clone();
    let task = gpui_kit::open_window(
        WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: false,
            is_resizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            inactive_frame_interval: None,
            ..Default::default()
        },
        cx,
        move |window, cx| {
            apply_osd_exstyle(window);
            cx.new(|_| OsdView { title, sub, glyph, _sub: None })
        },
    );
    let log_title = st.title;
    let log_sub = st.sub;
    cx.spawn(async move |_| match task.await {
        Ok((handle, _)) => {
            log(&format!("OSD open: {log_title} / {log_sub}"));
            Some(handle)
        }
        Err(e) => {
            log(&format!("OSD open failed: {e:?}"));
            None
        }
    })
}

pub struct BarqApp {
    snap: Arc<Mutex<Snapshot>>,
    slow: Arc<Mutex<Slow>>,
    start: Instant,
    focus_handle: gpui_kit::FocusHandle,
    scroll_handle: gpui_kit::ScrollHandle,
    last_page: usize,
    _subs: Vec<Subscription>,
}

impl BarqApp {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        snap: Arc<Mutex<Snapshot>>,
        slow: Arc<Mutex<Slow>>,
        start: Instant,
    ) -> Self {
        log("BarqApp::new (window constructed)");
        // Store HWND for tray hide/show/wake, and apply Barq window title + icon.
        if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) {
            let raw = handle.as_raw();
            if let raw_window_handle::RawWindowHandle::Win32(h) = raw {
                let raw_hwnd = h.hwnd.get();
                tray::set_main_hwnd(raw_hwnd);
                log(&format!("main HWND stored: {raw_hwnd}"));
                unsafe {
                    const WM_SETICON: u32 = 0x0080;
                    const ICON_SMALL: usize = 0;
                    const ICON_BIG: usize = 1;
                    #[link(name = "user32")]
                    extern "system" {
                        fn SetWindowTextW(hwnd: *mut std::ffi::c_void, text: *const u16) -> i32;
                        fn SendMessageW(hwnd: *mut std::ffi::c_void, msg: u32, w: usize, l: isize) -> isize;
                    }
                    let hwnd_ptr = raw_hwnd as *mut std::ffi::c_void;
                    SetWindowTextW(hwnd_ptr, crate::ffi::wide("Barq").as_ptr());
                    let big = tray::load_app_icon(32);
                    let small = tray::load_app_icon(16);
                    if !big.is_null() {
                        SendMessageW(hwnd_ptr, WM_SETICON, ICON_BIG, big as isize);
                    }
                    if !small.is_null() {
                        SendMessageW(hwnd_ptr, WM_SETICON, ICON_SMALL, small as isize);
                    }
                }
            }
        }

        // Close = exit UI process while headless daemon keeps running (P1-4).
        window.on_window_should_close(cx, move |window, _| {
            if settings::get("close_action").as_deref() == Some("exit") {
                events::log(events::Level::Warn, "ui", "window close = exit (setting)");
                crate::shutdown_tray_window();
                std::thread::sleep(std::time::Duration::from_millis(60));
                std::process::exit(0);
            }
            *SAVED_BOUNDS.lock().unwrap_or_else(|e| e.into_inner()) = Some(window.bounds());
            HIDDEN.store(true, Ordering::Relaxed);
            VISIBLE.store(false, Ordering::Relaxed);
            tray::set_main_hwnd(0);
            HIDE_REQ.store(true, Ordering::Relaxed);
            events::log(events::Level::Info, "ui", "window hidden to tray · daemon continues");
            true
        });

        // Visibility tracking for sampler.
        let sub_vis = cx.observe_window_visibility(window, |_, visibility, _, _| {
            let visible = visibility.is_visible();
            VISIBLE.store(visible, Ordering::Relaxed);
            if visible {
                HIDDEN.store(false, Ordering::Relaxed);
                notify_visible();
            }
        });

        // Activation: restore from hidden when window regains focus.
        let sub_act = cx.observe_window_activation(window, |_, window, cx| {
            if window.is_window_active() && HIDDEN.load(Ordering::Relaxed) {
                HIDDEN.store(false, Ordering::Relaxed);
                VISIBLE.store(true, Ordering::Relaxed);
                notify_visible();
                cx.notify();
            }
        });

        // Follow system appearance changes when theme == "system" (P1-5).
        let sub_app = window.observe_window_appearance(|_, cx| {
            if settings::get("theme").as_deref() == Some("system") {
                theme::apply_theme(cx);
            }
        });

        let focus_handle = cx.focus_handle();
        let scroll_handle = gpui_kit::ScrollHandle::new();
        let last_page = tray::PAGE.load(Ordering::Relaxed);
        window.focus(&focus_handle, cx);

        Self {
            snap,
            slow,
            start,
            focus_handle,
            scroll_handle,
            last_page,
            _subs: vec![sub_vis, sub_act, sub_app],
        }
    }
}

/// Apply WS_EX_TRANSPARENT | WS_EX_NOACTIVATE to the OSD window (click-through,
/// no focus steal). Decision-gate verification item.
fn apply_osd_exstyle(window: &mut Window) {
    if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) {
        let raw = handle.as_raw();
        if let raw_window_handle::RawWindowHandle::Win32(h) = raw {
            let hwnd = h.hwnd.get() as *mut std::ffi::c_void;
            const GWL_EXSTYLE: i32 = -20;
            const WS_EX_TRANSPARENT: isize = 0x20;
            const WS_EX_NOACTIVATE: isize = 0x0800_0000;
            const WS_EX_TOOLWINDOW: isize = 0x80;
            #[link(name = "user32")]
            extern "system" {
                fn GetWindowLongPtrW(hwnd: *mut std::ffi::c_void, idx: i32) -> isize;
                fn SetWindowLongPtrW(hwnd: *mut std::ffi::c_void, idx: i32, val: isize) -> isize;
            }
            unsafe {
                let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
                let new_ex = ex | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW;
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, new_ex);
                log(&format!("OSD exstyle: {ex:#x} -> {new_ex:#x} (transparent+noactivate)"));
            }
        }
    }
}

impl Render for BarqApp {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if FIRST_FRAME.get().is_none() {
            let _ = FIRST_FRAME.set(Instant::now());
            let ms = START.get().map(|t| t.elapsed().as_millis()).unwrap_or(0);
            log(&format!("first render of main window (cold start {ms} ms)"));
        }
        let page = tray::PAGE.load(Ordering::Relaxed);
        // P2-2: Reset scroll position whenever active page changes.
        if page != self.last_page {
            self.scroll_handle.set_offset(point(px(0.), px(0.)));
            self.last_page = page;
        }
        let snap = self.snap.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let slow = self.slow.clone();
        let snap_arc = self.snap.clone();

        let drawer_el = drawer::draw(&snap, &slow, cx);
        let palette_el = overlays::palette(&snap_arc, &slow, cx);
        let modal_el = overlays::sensor_modal(&slow, cx);
        let toasts_el = overlays::toasts(&slow, cx);
        let vp_w = window.viewport_size().width.as_f32();
        let wide = vp_w >= 1120.0;
        let rail_open = slow.lock().unwrap_or_else(|e| e.into_inner()).right_rail_open;
        let content_width = vp_w - 196.0 - if wide && rail_open { 284.0 } else { 0.0 } - 40.0;

        div()
            .id("barq-root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::tok::bg())
            .text_color(theme::tok::text())
            .font(theme::ui_font())
            .text_size(px(14.))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, ev: &gpui_kit::KeyDownEvent, _, cx| {
                let ks = &ev.keystroke;
                let key = ks.key.as_str();
                if ks.modifiers.control && key == "k" {
                    let mut g = this.slow.lock().unwrap_or_else(|e| e.into_inner());
                    g.palette_open = !g.palette_open;
                    g.palette_query.clear();
                    g.palette_idx = 0;
                    g.palette_focus = true;
                    cx.notify();
                    return;
                }
                if ks.modifiers.control && key == "," {
                    tray::PAGE.store(SETTINGS, Ordering::Relaxed);
                    cx.notify();
                    return;
                }
                let (palette_open, modal_open, drawer_open) = {
                    let g = this.slow.lock().unwrap_or_else(|e| e.into_inner());
                    (g.palette_open, g.sensor_modal, g.drawer.is_some())
                };
                if palette_open {
                    if key == "escape" {
                        this.slow.lock().unwrap_or_else(|e| e.into_inner()).palette_open = false;
                        cx.notify();
                    } else if key == "up" {
                        let mut g = this.slow.lock().unwrap_or_else(|e| e.into_inner());
                        g.palette_idx = g.palette_idx.saturating_sub(1);
                        cx.notify();
                    } else if key == "down" {
                        let mut g = this.slow.lock().unwrap_or_else(|e| e.into_inner());
                        g.palette_idx = g.palette_idx.saturating_add(1);
                        cx.notify();
                    } else if key == "backspace" {
                        let mut g = this.slow.lock().unwrap_or_else(|e| e.into_inner());
                        g.palette_query.pop();
                        g.palette_idx = 0;
                        cx.notify();
                    } else if key == "enter" {
                        overlays::palette_run_selected(&this.snap, &this.slow);
                        cx.notify();
                    } else if !ks.modifiers.control && !ks.modifiers.alt {
                        if let Some(ch) = ks.key_char.as_deref() {
                            let mut g = this.slow.lock().unwrap_or_else(|e| e.into_inner());
                            g.palette_query.push_str(ch);
                            g.palette_idx = 0;
                            cx.notify();
                        }
                    }
                    return;
                }
                if key == "escape" {
                    let mut g = this.slow.lock().unwrap_or_else(|e| e.into_inner());
                    if g.sensor_modal {
                        g.sensor_modal = false;
                        cx.notify();
                    } else if g.drawer.is_some() {
                        g.drawer = None;
                        cx.notify();
                    }
                    return;
                }
                let page = tray::PAGE.load(Ordering::Relaxed);
                if !modal_open
                    && !drawer_open
                    && (page == OVERVIEW || page == PERF)
                    && !ks.modifiers.control
                    && !ks.modifiers.alt
                    && !ks.modifiers.shift
                {
                    let mode = match key {
                        "1" => Some("saving"),
                        "2" => Some("intelligent"),
                        "3" => Some("performance"),
                        _ => None,
                    };
                    if let Some(m) = mode {
                        actions::switch_mode(m, "ui", &this.snap, &this.slow);
                        cx.notify();
                    }
                }
            }))
            .child(shell::titlebar(self.start, &slow, rail_open, wide, cx))
            .child(shell::status_bar(&snap, self.start))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .overflow_hidden()
                    .child(shell::nav_rail(page, &snap, cx))
                    .child(
                        div()
                            .id(SharedString::from(format!("main-scroll-{page}")))
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .px(px(20.))
                            .py(px(16.))
                            .track_scroll(&self.scroll_handle)
                            .overflow_y_scrollbar()
                            .child(
                                div()
                                    .w_full()
                                    .map(|this| match page {
                                        OVERVIEW => this.child(overview::page(&snap, &snap_arc, &slow, content_width, cx)),
                                        PERF => this.child(pages::perf::page(&snap, &snap_arc, &slow, cx)),
                                        NETWORK => this.child(pages::network::page(&snap, &snap_arc, &slow, cx)),
                                        POWER => this.child(pages::power::page(&snap, &snap_arc, &slow, cx)),
                                        AV => this.child(pages::av::page(&snap, &snap_arc, &slow, cx)),
                                        HARDWARE => this.child(pages::hardware::page(&snap, &slow, cx)),
                                        CLEAN => this.child(pages::cleanup::page(&slow, cx)),
                                        _ => this.child(pages::settings::page(&snap, &slow, cx)),
                                    })
                                    .with_animation(
                                        SharedString::from(format!("page-enter-{page}")),
                                        Animation::new(Duration::from_millis(theme::motion::PAGE_MS))
                                            .with_easing(ease_out_quint()),
                                        |el, d| el.opacity(d).mt(px((1.0 - d) * 8.0)),
                                    ),
                            )
                    )
                    .when(wide, |d| {
                        d.child(
                            div()
                                .h_full()
                                .overflow_hidden()
                                .flex_shrink_0()
                                .when(rail_open, |d| d.child(shell::right_rail(&snap, &slow, cx)))
                                .with_spring(
                                    "right-rail-spring",
                                    SpringAnimation::new(theme::motion::SPRING_SNAPPY)
                                        .to(if rail_open { 284.0_f32 } else { 0.0_f32 })
                                        .with_epsilon(0.5),
                                    |el, w| {
                                        let w = w.max(0.0);
                                        el.w(px(w)).opacity((w / 284.0).clamp(0.0, 1.0))
                                    },
                                ),
                        )
                    })
            )
            .when_some(drawer_el, |d, el| d.child(el))
            .when_some(palette_el, |d, el| d.child(el))
            .when_some(modal_el, |d, el| d.child(el))
            .when_some(toasts_el, |d, el| d.child(el))
    }
}

// ---- flyout (tray-flyout) ----
struct Flyout {
    snap: Arc<Mutex<Snapshot>>,
    slow: Arc<Mutex<Slow>>,
    _sub: Subscription,
}

impl Flyout {
    fn new(window: &mut Window, cx: &mut Context<Self>, snap: Arc<Mutex<Snapshot>>, slow: Arc<Mutex<Slow>>) -> Self {
        let sub = cx.observe_window_activation(window, |_, window, cx| {
            if !window.is_window_active() {
                log("flyout lost focus -> remove_window (hide)");
                window.defer(cx, |window, _| window.remove_window());
            }
        });
        Self { snap, slow, _sub: sub }
    }
}

impl Render for Flyout {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::component::{Icon, switch::Switch};
        use gpui_kit::assets::IconName;
        let snap = self.snap.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mode = overview::mode_idx_pub(snap.perf);
        let mem_pct = snap.mon.mem.last().copied().unwrap_or(f32::NAN);
        let mem_th = settings::get_u64("mem_threshold", 92) as f32;
        let mem_warn = mem_pct.is_finite() && mem_pct >= mem_th;
        let batt = snap.battery.map(|p| format!("{p}%")).unwrap_or_else(|| "—".into());
        let ac = if snap.on_battery { "电池" } else { "AC" };
        let limit_txt = overview::charge_limit_label(&snap.charge)
            .map(|l| format!("{l} · {ac}"))
            .unwrap_or_else(|| ac.to_string());
        let mem_pct_txt = if mem_pct.is_finite() {
            format!("内存 {:.0}%", mem_pct)
        } else {
            "内存 —".to_string()
        };
        let cpu_txt = if snap.mon.cards.cpu_big == "…" {
            "—".to_string()
        } else if snap.mon.sensor_state == 1 && snap.mon.temp_c.is_finite() {
            format!("{}% · {:.0}°C", snap.mon.cards.cpu_big, snap.mon.temp_c)
        } else {
            format!("{}%", snap.mon.cards.cpu_big)
        };
        let mem_big_txt = if snap.mon.cards.mem_big == "…" {
            "—".to_string()
        } else {
            format!("{}G", snap.mon.cards.mem_big)
        };
        let modes = ["节能", "均衡", "野兽"];
        let mode_strs = ["saving", "intelligent", "performance"];
        let busy = is_busy(&self.slow);
        let saver_on = snap.saver_on;
        let flip_state = snap.flip;
        let snap2 = self.snap.clone();
        let slow2 = self.slow.clone();
        let snap_sv = self.snap.clone();
        let slow_sv = self.slow.clone();
        let snap_fl = self.snap.clone();
        let slow_fl = self.slow.clone();
        div()
            .size_full()
            .p(px(8.))
            .child(
                div()
                    .size_full()
                    .flex().flex_col()
                    .gap(px(10.))
                    .bg(theme::tok::panel())
                    .border_1().border_color(theme::tok::border2())
                    .rounded(px(12.))
                    .p(px(14.))
                    .text_color(theme::tok::text())
                    .font(theme::ui_font())
                    // Header (P2-9: unified Barq feather logo)
                    .child(
                        div().flex().items_center().gap(px(8.))
                            .child(gpui_kit::img("barq-logo.png").size(px(20.)).rounded(px(5.)))
                            .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child("Barq"))
                            .child(div().flex_1())
                            .child(
                                div().flex().items_center().gap(px(6.))
                                    .font(theme::mono_font()).text_size(px(11.))
                                    .child(div().size(px(6.)).rounded_full().bg(if snap.on_battery { theme::tok::amber() } else { theme::tok::green() }))
                                    .child(div().text_color(theme::tok::muted()).child(format!("{ac} · {batt} · ")))
                                    .child(
                                        div()
                                            .text_color(if mem_warn { theme::tok::amber() } else { theme::tok::muted() })
                                            .child(mem_pct_txt)
                                    )
                            )
                    )
                    // 3-mode selector
                    .child(
                        div().grid().grid_cols(3).gap(px(8.))
                            .children(modes.iter().enumerate().map(|(i, label)| {
                                let selected = i == mode;
                                let m = mode_strs[i];
                                let snap3 = snap2.clone();
                                let slow3 = slow2.clone();
                                div()
                                    .id(SharedString::from(format!("fly-mode-{i}")))
                                    .flex().justify_center()
                                    .py(px(8.))
                                    .rounded(px(8.))
                                    .border_1().cursor_pointer()
                                    .border_color(if selected { theme::tok::accent() } else { theme::tok::border() })
                                    .bg(if selected { theme::tok::accent_dim() } else { theme::tok::inset() })
                                    .text_size(px(13.))
                                    .text_color(if selected { theme::tok::accent() } else { theme::tok::muted() })
                                    .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
                                    .child(*label)
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        actions::switch_mode(m, "tray", &snap3, &slow3);
                                        cx.notify();
                                    }))
                            }))
                    )
                    // Mini telemetry tiles
                    .child(
                        div().grid().grid_cols(2).gap(px(8.))
                            .child(
                                div().flex().items_center().justify_between()
                                    .px(px(12.)).py(px(8.)).rounded(px(8.))
                                    .bg(theme::tok::inset()).border_1().border_color(theme::tok::border())
                                    .child(div().font(theme::mono_font()).text_size(px(11.)).text_color(theme::tok::faint()).child("CPU"))
                                    .child(div().font(theme::mono_font()).text_size(px(12.)).text_color(theme::tok::text()).child(cpu_txt))
                            )
                            .child(
                                div().flex().items_center().justify_between()
                                    .px(px(12.)).py(px(8.)).rounded(px(8.))
                                    .bg(theme::tok::inset())
                                    .border_1()
                                    .border_color(if mem_warn { theme::tok::amber().alpha(0.5) } else { theme::tok::border() })
                                    .child(div().font(theme::mono_font()).text_size(px(11.)).text_color(theme::tok::faint()).child("MEM"))
                                    .child(div().font(theme::mono_font()).text_size(px(12.)).text_color(if mem_warn { theme::tok::amber() } else { theme::tok::text() }).child(mem_big_txt))
                            )
                    )
                    // Quick toggles & status
                    .child(
                        div().flex().flex_col()
                            .child(
                                div().flex().items_center().justify_between().py(px(6.)).border_t_1().border_color(theme::tok::border())
                                    .child(div().text_size(px(12.)).text_color(theme::tok::muted()).child("智能续航"))
                                    .child(
                                        div().when(busy, |d| d.opacity(0.45)).child(
                                            Switch::new("fly-saver-sw")
                                                .checked(saver_on)
                                                .color(theme::tok::accent_fill())
                                                .on_click(cx.listener(move |_, _, _, cx| {
                                                    if !is_busy(&slow_sv) {
                                                        let cur = snap_sv.lock().unwrap_or_else(|e| e.into_inner()).saver_on;
                                                        actions::set_saver(!cur, None, &snap_sv, &slow_sv);
                                                        cx.notify();
                                                    }
                                                }))
                                        )
                                    )
                            )
                            .child(
                                div().flex().items_center().justify_between().py(px(6.)).border_t_1().border_color(theme::tok::border())
                                    .child(div().text_size(px(12.)).text_color(theme::tok::muted()).child("开盖开机"))
                                    .child(match flip_state {
                                        Some(on) => div().when(busy, |d| d.opacity(0.45)).child(
                                            Switch::new("fly-flip-sw")
                                                .checked(on)
                                                .color(theme::tok::accent_fill())
                                                .on_click(cx.listener(move |_, _, _, cx| {
                                                    if !is_busy(&slow_fl) {
                                                        let cur = snap_fl.lock().unwrap_or_else(|e| e.into_inner()).flip.unwrap_or(false);
                                                        actions::set_flip(!cur, &snap_fl, &slow_fl);
                                                        cx.notify();
                                                    }
                                                }))
                                        ).into_any_element(),
                                        None => div().font(theme::mono_font()).text_size(px(11.)).text_color(theme::tok::faint()).child("需提权").into_any_element(),
                                    })
                            )
                            .child(fly_row_col("电池养护", &limit_txt, if snap.on_battery { theme::tok::amber() } else { theme::tok::green() }))
                            .child(fly_row_col("断网恢复", if snap.net_monitor { "运行中" } else { "已关闭" }, if snap.net_monitor { theme::tok::green() } else { theme::tok::faint() }))
                    )
                    .child(div().flex_1())
                    // Footer actions
                    .child(
                        div().flex().items_center().gap(px(8.))
                            .child(
                                div().id("fly-open-main")
                                    .flex_1()
                                    .flex().items_center().justify_center().gap(px(6.))
                                    .h(px(32.))
                                    .rounded(px(8.))
                                    .bg(theme::tok::inset())
                                    .border_1().border_color(theme::tok::border2())
                                    .text_size(px(12.))
                                    .text_color(theme::tok::text())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::tok::panel2()))
                                    .child(Icon::new(IconName::ExternalLink).size(px(13.)).text_color(theme::tok::muted()))
                                    .child("打开主窗口")
                                    .on_click(cx.listener(|_, _, _, _| {
                                        if !tray::focus_existing_main_window() {
                                            tray::spawn_ui(&[], tray::daemon_pid());
                                        }
                                        std::process::exit(0);
                                    }))
                            )
                            .child(
                                div().id("fly-open-settings")
                                    .size(px(32.))
                                    .flex().items_center().justify_center()
                                    .rounded(px(8.))
                                    .bg(theme::tok::inset())
                                    .border_1().border_color(theme::tok::border2())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(theme::tok::panel2()))
                                    .child(Icon::new(IconName::Settings).size(px(14.)).text_color(theme::tok::muted()))
                                    .on_click(cx.listener(|_, _, _, _| {
                                        let p = SETTINGS.to_string();
                                        if tray::focus_existing_main_window() {
                                            tray::request_nav(SETTINGS);
                                        } else {
                                            tray::spawn_ui(&["--page", &p], tray::daemon_pid());
                                        }
                                        std::process::exit(0);
                                    }))
                            )
                    )
                    .with_animation(
                        "flyout-enter",
                        Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                        |el, d| el.opacity(d).mt(px((1.0 - d) * 10.0)),
                    )
            )
    }
}

fn fly_row_col(label: &str, val: &str, color: gpui_kit::Hsla) -> impl IntoElement {
    div()
        .flex().justify_between()
        .py(px(6.))
        .border_t_1().border_color(theme::tok::border())
        .text_size(px(12.))
        .text_color(theme::tok::muted())
        .child(label.to_string())
        .child(div().font(theme::mono_font()).text_size(px(12.)).text_color(color).child(val.to_string()))
}

// ---- OSD view ----
struct OsdView {
    title: String,
    sub: String,
    glyph: String,
    _sub: Option<Subscription>,
}

impl Render for OsdView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .items_center()
            .gap(px(12.))
            .bg(theme::tok::panel().alpha(0.96))
            .border_1().border_color(theme::tok::border2())
            .rounded(px(12.))
            .px(px(16.)).py(px(12.))
            .font(theme::ui_font())
            .text_color(theme::tok::text())
            .child(
                div().size(px(32.)).rounded(px(8.))
                    .bg(theme::tok::accent_dim())
                    .flex().items_center().justify_center()
                    .text_size(px(14.)).font_weight(FontWeight::SEMIBOLD)
                    .text_color(theme::tok::accent())
                    .child(self.glyph.clone())
            )
            .child(
                div().flex().flex_col().gap(px(4.))
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(self.title.clone()))
                    .child(div().text_size(px(12.)).text_color(theme::tok::muted()).child(self.sub.clone()))
            )
            .with_animation(
                "osd-enter",
                Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                |el, d| el.opacity(d).mt(px((1.0 - d) * 8.0)),
            )
    }
}
