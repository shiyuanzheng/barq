//! GPUI UI entry: BarqApp entity, theme/font init, sampler bridge,
//! flyout + OSD window management, tray integration, Barq rename.
//! Phase 1: skeleton + overview real data + decision-gate measurements.
pub mod actions;
pub mod charts;
pub mod drawer;
pub mod overlays;
pub mod overview;
pub mod pages;
pub mod sampler;
pub mod shell;
pub mod state;
pub mod telemetry_detail;
pub mod theme;
pub mod widgets;
pub mod osd_state;

use crate::{events, net, settings, tray};
use gpui_kit::{
    Animation, AnimationExt as _, AnyWindowHandle, App, AssetSource, Bounds, Context, Entity,
    EntityId, FontWeight, IntoElement, ParentElement, Pixels, Render, SharedString, Styled,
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
// The five Dolby mode icons MUST be registered here: the default Assets
// bundle has no clapperboard/music/gamepad-2 SVG, so an unregistered
// IconName renders nothing (an empty disc).
icon_assets!(BarqIcons, [
    Zap, Wifi, Volume2, Trash, Monitor, Gauge, Activity, Fan, Thermometer,
    Laptop, Globe, Shield, HardDrive, Copy, Eye, EyeOff, Search,
    ChevronLeft, ChevronRight, ChevronUp, ChevronDown, Minus, Square, X, Check,
    SlidersHorizontal, Clapperboard, Music, Gamepad2, Mic, Moon,
    LayoutDashboard, Cpu, Download, File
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

/// Absolute log path next to the exe: a daemon started by Task Scheduler has
/// cwd=System32 (unwritable), which silently dropped all diagnostics there.
fn log_file_path(name: &str) -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join(name)))
        .unwrap_or_else(|| std::path::PathBuf::from(name))
}

pub fn log(msg: &str) {
    let ms = START.get().map(|t| t.elapsed().as_millis()).unwrap_or(0);
    let line = format!("[{ms:>6} ms] {msg}\n");
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_file_path("barq-log.txt")) {
        let _ = f.write_all(line.as_bytes());
    }
    // eprint! panics when stderr is a closed/invalid handle (GUI subsystem,
    // daemon started without a console) — write best-effort instead.
    let _ = std::io::Write::write_all(&mut std::io::stderr(), line.as_bytes());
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
                    tray::PAGE.store(p.min(DEVICES), Ordering::Relaxed);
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
    let init_w = std::env::var("BARQ_INIT_WIDTH").ok().and_then(|s| s.parse::<f32>().ok()).unwrap_or(1280.0);
    let init_h = std::env::var("BARQ_INIT_HEIGHT").ok().and_then(|s| s.parse::<f32>().ok()).unwrap_or(780.0);
    let bounds = if std::env::var("BARQ_INIT_WIDTH").is_ok() {
        Bounds::centered(None, size(px(init_w), px(init_h)), cx)
    } else {
        saved.unwrap_or_else(|| Bounds::centered(None, size(px(init_w), px(init_h)), cx))
    };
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

pub fn run_ui(entry: UiEntry, uac_declined: bool) {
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

    // Phase 1 ("waiting is a bug"): NEVER block the first frame on synchronous
    // monitor::sample(), EnergyDrv, or powercfg. Load last known snapshot cache
    // (<1 ms) and let the background sampler thread populate live telemetry ASAP.
    let init_snap = if matches!(entry, UiEntry::Osd(..)) {
        Snapshot::default()
    } else {
        load_cached_snapshot()
    };
    log("snapshot cache loaded (async first sample)");
    let snap = Arc::new(Mutex::new(init_snap));
    let mut slow_init = Slow::with_settings();
    if let Ok(dev) = std::env::var("BARQ_INIT_DETAIL") {
        if !dev.trim().is_empty() {
            slow_init.detail_device = Some(dev.trim().to_string());
            if let Ok(t) = std::env::var("BARQ_INIT_DETAIL_TAB") {
                slow_init.detail_tab = t.trim().parse().unwrap_or(0);
            }
        }
    }
    let slow = Arc::new(Mutex::new(slow_init));
    if uac_declined && !matches!(entry, UiEntry::Osd(..)) {
        toast(
            &mut slow.lock().unwrap_or_else(|e| e.into_inner()),
            "已取消管理员授权，当前以标准用户运行（硬件写入与部分系统清理受限）",
            true,
        );
    }
    if !matches!(entry, UiEntry::Osd(..)) {
        sampler::spawn(snap.clone(), slow.clone(), None);
    }

    gpui_kit::application()
        .with_assets(CombinedAssets)
        .with_quit_mode(gpui_kit::QuitMode::LastWindowClosed)
        .run(move |cx: &mut App| {
            log("application run callback");
            gpui_kit::init(cx);
            theme::apply_theme(cx);

            if let UiEntry::Osd(title, sub, glyph) = entry {
                let dur_ms = osd::osd_duration_ms();
                let st = osd::OsdState {
                    seq: 1,
                    title,
                    sub,
                    icon_kind: osd::normalize_icon_kind(&glyph).into(),
                    until: Instant::now() + Duration::from_millis(dur_ms),
                    opacity: osd::osd_opacity(),
                    position: osd::osd_position(),
                };
                let task = open_osd_window(cx, st);
                cx.spawn(async move |cx| {
                    let opened = task.await;
                    cx.background_executor()
                        .timer(Duration::from_millis(dur_ms))
                        .await;
                    if let Some((_, entity, _)) = opened {
                        if theme::motion::enabled() {
                            cx.update(|cx| {
                                entity.update(cx, |v, cx| {
                                    v.exiting = true;
                                    cx.notify();
                                });
                            });
                            cx.background_executor()
                                .timer(Duration::from_millis(theme::motion::FAST_MS + 20))
                                .await;
                        }
                    }
                    std::process::exit(0);
                })
                .detach();
                return;
            }

            // Sensor auto-enable: honor explicit BARQ_AUTO_SENSOR=1 or persisted user
            // preference when PawnIO driver is present (fails quietly if unprivileged).
            let env_auto = std::env::var("BARQ_AUTO_SENSOR").as_deref() == Ok("1");
            let pref_auto = settings::get_bool("sensor_enabled", true);
            if env_auto || pref_auto {
                let slow4 = slow.clone();
                std::thread::spawn(move || {
                    if !env_auto && !crate::telemetry::sensors::probe_pawnio_driver_present() {
                        return;
                    }
                    let r = crate::monitor::sensor_start();
                    match &r {
                        Ok(msg) => {
                            events::log(events::Level::Ok, "daemon", "sensor enabled (PawnIO IntelMSR)");
                            if env_auto {
                                let mut g = slow4.lock().unwrap_or_else(|e| e.into_inner());
                                toast(&mut g, msg.clone(), false);
                            }
                        }
                        Err(e) => {
                            log(&format!("sensor auto-start skipped: {e}"));
                            if env_auto {
                                events::log(events::Level::Err, "daemon", format!("sensor enable failed: {e}"));
                                let mut g = slow4.lock().unwrap_or_else(|e| e.into_inner());
                                toast(&mut g, format!("启用失败：{e}"), true);
                            }
                        }
                    }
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
                let mut osd_handle: Option<(AnyWindowHandle, Entity<OsdView>, String)> = None;
                let mut osd_seq: u64 = 0;
                let mut osd_exiting_at: Option<Instant> = None;
                let mut frame_count: u64 = 0;
                let mut frame_window_start = Instant::now();
                let mut last_frame_at: Option<Instant> = None;
                let mut frame_dts_ms: Vec<f32> = Vec::with_capacity(512);
                loop {
                    let rx_bg = rx_arc.clone();
                    let page_now = tray::PAGE.load(Ordering::Relaxed);
                    let chart_page = matches!(
                        page_now,
                        OVERVIEW | PERF | POWER | HARDWARE | NETWORK
                    );
                    let has_closing = slow_loop
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .has_closing_overlay();
                    let animating = chart_page
                        && VISIBLE.load(Ordering::Relaxed)
                        && settings::get_bool("anim", true)
                        && sample_interval() > 0.0;
                    let wait_ms = if animating {
                        8
                    } else if has_closing || osd_exiting_at.is_some() || osd_handle.is_some() {
                        24
                    } else {
                        500
                    };
                    let cmds: Vec<tray::UiCmd> = cx
                        .background_executor()
                        .spawn(async move {
                            let g = rx_bg.lock().unwrap_or_else(|e| e.into_inner());
                            let mut out = Vec::new();
                            if let Ok(first) = g.recv_timeout(Duration::from_millis(wait_ms)) {
                                out.push(first);
                                while let Ok(more) = g.try_recv() {
                                    out.push(more);
                                }
                            }
                            out
                        })
                        .await;
                    let mut got_notify = !cmds.is_empty() || animating;
                    if animating {
                        let now_f = Instant::now();
                        if let Some(prev_f) = last_frame_at {
                            frame_dts_ms.push(now_f.saturating_duration_since(prev_f).as_secs_f32() * 1000.0);
                        }
                        last_frame_at = Some(now_f);
                        frame_count += 1;
                        if frame_window_start.elapsed() >= Duration::from_secs(5) {
                            let fps = frame_count as f64
                                / frame_window_start.elapsed().as_secs_f64();
                            let p95_ms = if frame_dts_ms.is_empty() {
                                0.0
                            } else {
                                frame_dts_ms.sort_by(|a, b| a.total_cmp(b));
                                let idx = ((frame_dts_ms.len() as f32 * 0.95).ceil() as usize)
                                    .saturating_sub(1)
                                    .min(frame_dts_ms.len() - 1);
                                frame_dts_ms[idx]
                            };
                            let (cpu, ws) = crate::selfstat::sample();
                            log(&format!(
                                "chart frame driver {fps:.1} fps · p95 {p95_ms:.1} ms (target ~90) · ui cpu {cpu:.1}% · ws {ws:.0} MB"
                            ));
                            frame_count = 0;
                            frame_dts_ms.clear();
                            frame_window_start = Instant::now();
                        }
                    } else {
                        last_frame_at = None;
                    }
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

                    if slow_loop
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .tick_closing_overlays()
                    {
                        got_notify = true;
                    }

                    // OSD lifecycle: in-place update on rapid triggers + smooth exit fade.
                    let pending = osd::pending();
                    if !pending {
                        if let Some((h, ref entity, _)) = osd_handle {
                            if theme::motion::enabled() {
                                match osd_exiting_at {
                                    None => {
                                        osd_exiting_at = Some(Instant::now());
                                        let ent = entity.clone();
                                        cx.update(|cx| {
                                            ent.update(cx, |v, cx| {
                                                v.exiting = true;
                                                cx.notify();
                                            });
                                        });
                                    }
                                    Some(t) if t.elapsed() >= Duration::from_millis(theme::motion::FAST_MS + 16) => {
                                        cx.update(|cx| {
                                            let _ = h.update(cx, |_, window, _| window.remove_window());
                                        });
                                        osd_handle = None;
                                        osd_exiting_at = None;
                                        osd::clear();
                                    }
                                    _ => {}
                                }
                            } else {
                                cx.update(|cx| {
                                    let _ = h.update(cx, |_, window, _| window.remove_window());
                                });
                                osd_handle = None;
                                osd_exiting_at = None;
                                osd::clear();
                            }
                        }
                    } else if let Some(st) = osd::take_pending() {
                        osd_exiting_at = None;
                        if osd_seq != st.seq || osd_handle.is_none() {
                            osd_seq = st.seq;
                            let same_pos = osd_handle
                                .as_ref()
                                .map(|(_, _, pos)| pos == &st.position)
                                .unwrap_or(false);
                            if same_pos {
                                if let Some((_, ref entity, _)) = osd_handle {
                                    let ent = entity.clone();
                                    cx.update(|cx| {
                                        ent.update(cx, |v, cx| {
                                            v.apply_state(&st);
                                            cx.notify();
                                        });
                                    });
                                }
                            } else {
                                let old = osd_handle.take();
                                let task = cx.update(|cx| {
                                    if let Some((old_h, _, _)) = old {
                                        let _ = old_h.update(cx, |_, window, _| window.remove_window());
                                    }
                                    open_osd_window(cx, st)
                                });
                                osd_handle = task.await;
                            }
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

fn open_osd_window(
    cx: &mut App,
    st: osd::OsdState,
) -> Task<Option<(AnyWindowHandle, Entity<OsdView>, String)>> {
    let display = cx.primary_display();
    let (w, h) = (324.0_f32, 68.0_f32);
    let margin = 28.0_f32;
    let pos_key = st.position.clone();
    let pos = if let Some(d) = display {
        let vb = d.visible_bounds();
        let left = vb.origin.x.as_f32();
        let top = vb.origin.y.as_f32();
        let vw = vb.size.width.as_f32();
        let vh = vb.size.height.as_f32();
        let x = match pos_key.as_str() {
            "tl" | "bl" => left + margin,
            "tr" | "br" => left + vw - w - margin,
            _ => left + (vw - w) / 2.0,
        };
        let y = match pos_key.as_str() {
            "tl" | "tc" | "tr" => top + margin,
            _ => top + vh - h - 72.0,
        };
        point(px(x), px(y))
    } else {
        point(px(600.), px(600.))
    };
    let bounds = Bounds::from_corners(pos, point(px(pos.x.as_f32() + w), px(pos.y.as_f32() + h)));
    let init_st = st.clone();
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
            cx.new(|_| OsdView {
                seq: init_st.seq,
                title: init_st.title,
                sub: init_st.sub,
                icon_kind: init_st.icon_kind,
                opacity: init_st.opacity,
                exiting: false,
                _sub: None,
            })
        },
    );
    let log_title = st.title;
    let log_sub = st.sub;
    cx.spawn(async move |_| match task.await {
        Ok((handle, entity)) => {
            log(&format!("OSD open ({pos_key}): {log_title} / {log_sub}"));
            Some((handle, entity, pos_key))
        }
        Err(e) => {
            log(&format!("OSD open failed: {e:?}"));
            None
        }
    })
}

pub fn perf_diag_enabled() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(|| std::env::var("BARQ_PERF_DIAG").as_deref() == Ok("1"))
}

pub fn perf_log(msg: &str) {
    if !perf_diag_enabled() {
        return;
    }
    let ms = START.get().map(|t| t.elapsed().as_millis()).unwrap_or(0);
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(log_file_path("barq-perf.log")) {
        use std::io::Write;
        let _ = writeln!(f, "[{ms:>6} ms] {msg}");
    }
}

pub struct BarqApp {
    snap: Arc<Mutex<Snapshot>>,
    slow: Arc<Mutex<Slow>>,
    start: Instant,
    focus_handle: gpui_kit::FocusHandle,
    scroll_handle: gpui_kit::ScrollHandle,
    last_page: usize,
    /// Cached snapshot cloned only when SNAP_REV advances (Phase 2 render isolation).
    cached_snap: Snapshot,
    cached_rev: u64,
    /// Cached event-log tail so sampling ticks don't re-read/re-sort logs needlessly.
    cached_events: Vec<events::Event>,
    cached_events_at: Option<Instant>,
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

        theme::apply_window_backdrop(window);

        // Follow system appearance changes when theme == "system" (P1-5).
        let sub_app = window.observe_window_appearance(|window, cx| {
            if settings::get("theme").as_deref() == Some("system") {
                theme::apply_theme(cx);
                theme::apply_window_backdrop(window);
            }
        });

        let focus_handle = cx.focus_handle();
        let scroll_handle = gpui_kit::ScrollHandle::new();
        let last_page = tray::PAGE.load(Ordering::Relaxed);
        let cached_snap = snap.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let cached_rev = SNAP_REV.load(Ordering::Relaxed);
        window.focus(&focus_handle, cx);

        Self {
            snap,
            slow,
            start,
            focus_handle,
            scroll_handle,
            last_page,
            cached_snap,
            cached_rev,
            cached_events: events::recent_rev(60),
            cached_events_at: Some(Instant::now()),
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
        let t_render = if perf_diag_enabled() { Some(Instant::now()) } else { None };
        if FIRST_FRAME.get().is_none() {
            let _ = FIRST_FRAME.set(Instant::now());
            let ms = START.get().map(|t| t.elapsed().as_millis()).unwrap_or(0);
            log(&format!("first render of main window (cold start {ms} ms)"));
        }
        let page = tray::PAGE.load(Ordering::Relaxed);
        // P2-2: Reset scroll position on page change; keep detail_device when jumping to HARDWARE.
        if page != self.last_page {
            self.scroll_handle.set_offset(point(px(0.), px(0.)));
            if page != HARDWARE {
                self.slow.lock().unwrap_or_else(|e| e.into_inner()).detail_from_overview = false;
            }
            self.last_page = page;
        }
        let rev = SNAP_REV.load(Ordering::Relaxed);
        if rev != self.cached_rev {
            self.cached_snap = self.snap.lock().unwrap_or_else(|e| e.into_inner()).clone();
            self.cached_rev = rev;
        }
        let snap = &self.cached_snap;
        let slow = self.slow.clone();
        let snap_arc = self.snap.clone();
        if let Some(t0) = t_render {
            perf_log(&format!("render page={page} rev={rev} setup={}us", t0.elapsed().as_micros()));
        }

        let drawer_el = drawer::draw(&snap, &slow, cx);
        let palette_el = overlays::palette(&snap_arc, &slow, cx);
        let modal_el = overlays::sensor_modal(&slow, cx);
        let speedtest_el = overlays::speedtest_modal(&slow, cx);
        let toasts_el = overlays::toasts(&slow, cx);
        let vp_w = window.viewport_size().width.as_f32();
        let (rail_open, rail_closing, user_nav_collapsed, log_hovered) = {
            let g = slow.lock().unwrap_or_else(|e| e.into_inner());
            (
                g.right_rail_open,
                !g.right_rail_open && g.rail_closing_at.is_some(),
                g.nav_collapsed,
                g.log_hovered,
            )
        };
        let auto_collapse = vp_w < 1120.0;
        let nav_collapsed = user_nav_collapsed || auto_collapse;
        let nav_w = if nav_collapsed { 56.0 } else { 202.0 };
        let content_width = (vp_w - nav_w - 54.0).max(320.0);

        // Refresh cached event-log tail only when right rail is open & not hovered
        // (Argus discipline: freeze list order while pointer hovers).
        if rail_open && !log_hovered {
            let should_refresh = self
                .cached_events_at
                .map(|t| t.elapsed() >= Duration::from_millis(900))
                .unwrap_or(true);
            if should_refresh {
                self.cached_events = events::recent_rev(60);
                self.cached_events_at = Some(Instant::now());
            }
        }
        let slow_rail_scrim = slow.clone();

        div()
            .id("barq-root")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme::tok::bg())
            .text_color(theme::tok::text())
            .font(theme::ui_font())
            .text_size(px(theme::fs::BODY))
            .line_height(px(18.))
            .track_focus(&self.focus_handle)
            .on_key_down(cx.listener(|this, ev: &gpui_kit::KeyDownEvent, _, cx| {
                let ks = &ev.keystroke;
                let key = ks.key.as_str();
                if ks.modifiers.control && key == "k" {
                    let mut g = this.slow.lock().unwrap_or_else(|e| e.into_inner());
                    if g.palette_open {
                        g.request_close_palette();
                    } else {
                        g.open_palette();
                    }
                    cx.notify();
                    return;
                }
                if ks.modifiers.control && key == "," {
                    tray::PAGE.store(SETTINGS, Ordering::Relaxed);
                    cx.notify();
                    return;
                }
                if ks.modifiers.alt && ks.modifiers.shift && key.eq_ignore_ascii_case("r") {
                    actions::cycle_display_hz(&this.slow);
                    cx.notify();
                    return;
                }
                let (palette_open, modal_open, drawer_open) = {
                    let g = this.slow.lock().unwrap_or_else(|e| e.into_inner());
                    (g.palette_open, g.sensor_modal || g.speedtest_modal_open, g.drawer.is_some())
                };
                if palette_open {
                    if key == "escape" {
                        this.slow.lock().unwrap_or_else(|e| e.into_inner()).request_close_palette();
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
                let page = tray::PAGE.load(Ordering::Relaxed);
                if key == "escape" {
                    let mut g = this.slow.lock().unwrap_or_else(|e| e.into_inner());
                    if g.speedtest_modal_open {
                        g.request_close_speedtest_modal();
                        cx.notify();
                    } else if g.sensor_modal {
                        g.request_close_sensor_modal();
                        cx.notify();
                    } else if g.drawer.is_some() {
                        g.request_close_drawer();
                        cx.notify();
                    } else if g.right_rail_open {
                        g.request_close_rail();
                        settings::set_bool("right_rail", false);
                        cx.notify();
                    } else if page == CLEAN && g.clean.tab == CleanTab::Social && g.clean.social_query_active {
                        g.clean.social_query_active = false;
                        cx.notify();
                    } else if page == HARDWARE && g.detail_from_overview {
                        g.detail_from_overview = false;
                        drop(g);
                        tray::PAGE.store(OVERVIEW, Ordering::Relaxed);
                        cx.notify();
                    } else if page == SETTINGS {
                        drop(g);
                        tray::PAGE.store(OVERVIEW, Ordering::Relaxed);
                        cx.notify();
                    }
                    return;
                }
                if !modal_open && !drawer_open && page == CLEAN {
                    let active = {
                        let g = this.slow.lock().unwrap_or_else(|e| e.into_inner());
                        g.clean.tab == CleanTab::Social && g.clean.social_query_active
                    };
                    if active {
                        if key == "backspace" {
                            let mut g = this.slow.lock().unwrap_or_else(|e| e.into_inner());
                            g.clean.social_query.pop();
                            g.clean.social_selected.clear();
                            cx.notify();
                        } else if !ks.modifiers.control && !ks.modifiers.alt {
                            if let Some(ch) = ks.key_char.as_deref() {
                                let mut g = this.slow.lock().unwrap_or_else(|e| e.into_inner());
                                g.clean.social_query.push_str(ch);
                                g.clean.social_selected.clear();
                                cx.notify();
                            }
                        }
                        return;
                    }
                }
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
            .child(shell::titlebar(snap, self.start, &slow, rail_open, cx))
            .child(
                div()
                    .relative()
                    .flex()
                    .flex_1()
                    .overflow_hidden()
                    .child(shell::nav_rail(page, nav_collapsed, &snap, &slow, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .bg(theme::tok::paper())
                            .child({
                                let dual_scroll = page == HARDWARE
                                    && slow.lock().unwrap_or_else(|e| e.into_inner()).hw_tab == 0;
                                let px_v = px(match settings::get("density").as_deref() {
                                    Some("compact") => 16.0,
                                    Some("loose") => 28.0,
                                    _ => 22.0,
                                });
                                let py_v = px(match settings::get("density").as_deref() {
                                    Some("compact") => 16.0,
                                    Some("loose") => 26.0,
                                    _ => 20.0,
                                });
                                let inner = div()
                                    .w_full()
                                    .min_w_0()
                                    .when(dual_scroll, |d| d.flex_1().h_full().min_h_0().flex().flex_col().overflow_hidden())
                                    .map(|this| match page {
                                        OVERVIEW => this.child(overview::page(&snap, &snap_arc, &slow, content_width, cx)),
                                        PERF => this.child(pages::perf::page(&snap, &snap_arc, &slow, cx)),
                                        NETWORK => this.child(pages::network::page(&snap, &snap_arc, &slow, content_width, cx)),
                                        POWER => this.child(pages::power::page(&snap, &snap_arc, &slow, cx)),
                                        AV => this.child(pages::av::page(&snap, &snap_arc, &slow, cx)),
                                        HARDWARE => this.child(pages::hardware::page(&snap, &snap_arc, &slow, content_width, cx)),
                                        DEVICES => this.child(pages::devices::page(&snap, &snap_arc, &slow, cx)),
                                        CLEAN => this.child(pages::cleanup::page(&slow, cx)),
                                        _ => this.child(pages::settings::page(&snap, &slow, cx)),
                                    })
                                    .with_animation(
                                        SharedString::from(format!("page-enter-{page}")),
                                        Animation::new(theme::motion::dur(theme::motion::FAST_MS))
                                            .with_easing(ease_out_quint()),
                                        |el, d| el.opacity(0.65 + 0.35 * d),
                                    );
                                let host = div()
                                    .id(SharedString::from(format!("main-scroll-{page}-{dual_scroll}")))
                                    .flex_1()
                                    .min_h_0()
                                    .min_w_0()
                                    .flex()
                                    .flex_col()
                                    .px(px_v)
                                    .py(py_v)
                                    .bg(theme::tok::paper());
                                if dual_scroll {
                                    host.overflow_hidden().child(inner).into_any_element()
                                } else {
                                    host.overflow_x_hidden()
                                        .track_scroll(&self.scroll_handle)
                                        .overflow_y_scrollbar()
                                        .child(inner)
                                        .into_any_element()
                                }
                            }),
                    )
                    // Overlay right rail with enter + exit animation (zero reflow of main content!)
                    .when(rail_open || rail_closing, |d| {
                        let closing = !rail_open;
                        let anim_dur = theme::motion::dur(if closing {
                            theme::motion::FAST_MS
                        } else {
                            theme::motion::BASE_MS
                        });
                        let phase = if closing { "exit" } else { "enter" };
                        d.child(
                            div()
                                .id("rail-overlay-scrim")
                                .absolute()
                                .inset_0()
                                .bg(theme::tok::scrim().alpha(0.35))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    let mut g = slow_rail_scrim.lock().unwrap_or_else(|e| e.into_inner());
                                    g.request_close_rail();
                                    settings::set_bool("right_rail", false);
                                    cx.notify();
                                }))
                                .with_animation(
                                    SharedString::from(format!("rail-scrim-{phase}")),
                                    Animation::new(anim_dur).with_easing(ease_out_quint()),
                                    move |el, d| el.opacity(if closing { 1.0 - d } else { d }),
                                ),
                        )
                        .child(
                            div()
                                .absolute()
                                .top_0()
                                .bottom_0()
                                .right_0()
                                .child(shell::right_rail(&snap, &self.cached_events, &slow, cx))
                                .with_animation(
                                    SharedString::from(format!("rail-panel-{phase}")),
                                    Animation::new(anim_dur).with_easing(ease_out_quint()),
                                    move |el, d| {
                                        let p = if closing { 1.0 - d } else { d };
                                        el.opacity(p)
                                    },
                                ),
                        )
                    }),
            )
            .when_some(drawer_el, |d, el| d.child(el))
            .when_some(palette_el, |d, el| d.child(el))
            .when_some(modal_el, |d, el| d.child(el))
            .when_some(speedtest_el, |d, el| d.child(el))
            .when_some(toasts_el, |d, el| d.child(el))
            .when(
                {
                    let cfg = osd::sensor_osd_config();
                    osd::should_show_sensor_osd(cfg.enabled, cfg.always_top, VISIBLE.load(Ordering::Relaxed))
                },
                |d| {
                let items = osd::format_sensor_osd_items(&snap.mon);
                if items.is_empty() {
                    return d;
                }
                d.child(
                    div()
                        .absolute()
                        .bottom(px(14.))
                        .right(px(20.))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(12.))
                        .py(px(6.))
                        .rounded_full()
                        .bg(theme::tok::overlay().alpha(0.94))
                        .shadow_md()
                        .border_1()
                        .border_color(theme::tok::border())
                        .children(items.into_iter().map(|item| {
                            let icon_col = match item.kind {
                                "cpu" => theme::tok::metric_cpu(),
                                "temp" => match item.severity {
                                    2 => theme::tok::red(),
                                    1 => theme::tok::amber(),
                                    _ => theme::tok::green(),
                                },
                                "power" => theme::tok::metric_disk(),
                                "gpu" => theme::tok::metric_gpu(),
                                "mem" => if item.severity > 0 { theme::tok::amber() } else { theme::tok::metric_mem() },
                                "batt" => match item.severity {
                                    2 => theme::tok::red(),
                                    1 => theme::tok::amber(),
                                    _ => theme::tok::metric_batt(),
                                },
                                _ => theme::tok::metric_net(),
                            };
                            let val_col = match item.severity {
                                2 => theme::tok::red(),
                                1 => theme::tok::amber(),
                                _ => theme::tok::text(),
                            };
                            let leading: gpui_kit::AnyElement = if item.kind == "batt" {
                                let fill_w = (item.batt_pct.unwrap_or(75) as f32 / 100.0 * 12.0).clamp(2.0, 12.0);
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(1.))
                                    .child(
                                        div()
                                            .w(px(16.))
                                            .h(px(9.))
                                            .p(px(1.5))
                                            .rounded(px(2.))
                                            .border_1()
                                            .border_color(icon_col)
                                            .child(div().h_full().w(px(fill_w)).rounded(px(1.)).bg(icon_col)),
                                    )
                                    .child(div().w(px(1.5)).h(px(4.)).rounded_r(px(1.)).bg(icon_col))
                                    .into_any_element()
                            } else {
                                let icon_name = match item.kind {
                                    "cpu" => gpui_kit::assets::IconName::Cpu,
                                    "temp" => gpui_kit::assets::IconName::Thermometer,
                                    "power" => gpui_kit::assets::IconName::Zap,
                                    "gpu" => gpui_kit::assets::IconName::Monitor,
                                    "mem" => gpui_kit::assets::IconName::Activity,
                                    _ => gpui_kit::assets::IconName::Wifi,
                                };
                                gpui_kit::component::Icon::new(icon_name)
                                    .size(px(13.))
                                    .text_color(icon_col)
                                    .into_any_element()
                            };
                            div()
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .child(leading)
                                .child(
                                    div()
                                        .font(theme::mono_font())
                                        .text_size(px(theme::fs::META))
                                        .line_height(px(14.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(val_col)
                                        .child(item.value),
                                )
                        })),
                )
            })
            .with_animation(
                "barq-root-enter",
                Animation::new(theme::motion::dur(theme::motion::FAST_MS))
                    .with_easing(ease_out_quint()),
                |el, d| el.opacity(0.85 + 0.15 * d),
            )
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
        use gpui_kit::component::Icon;
        use gpui_kit::assets::IconName;
        use theme::{fs, h, radius, space, tok};
        let snap = self.snap.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let eff_perf = effective_str(&self.slow, "perf", snap.perf);
        let mode = overview::mode_idx_pub(&eff_perf);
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
        let saver_on = effective_bool(&self.slow, "saver", snap.saver_on);
        let flip_state = snap.flip.map(|v| effective_bool(&self.slow, "flip", v));
        let snap2 = self.snap.clone();
        let slow2 = self.slow.clone();
        let snap_sv = self.snap.clone();
        let slow_sv = self.slow.clone();
        let snap_fl = self.snap.clone();
        let slow_fl = self.slow.clone();
        div()
            .size_full()
            .p(px(space::SM))
            .child(
                div()
                    .size_full()
                    .flex().flex_col()
                    .gap(px(space::MD))
                    .bg(tok::panel())
                    .border_1().border_color(tok::border2())
                    .rounded(px(radius::MD))
                    .p(px(space::LG))
                    .text_color(tok::text())
                    .font(theme::ui_font())
                    // Header (unified Barq feather logo)
                    .child(
                        div().flex().items_center().gap(px(space::SM))
                            .child(gpui_kit::img("barq-logo.png").size(px(20.)).rounded(px(radius::XS)))
                            .child(div().text_size(px(fs::SECTION)).line_height(px(theme::lh::SECTION)).font_weight(FontWeight::MEDIUM).child("Barq"))
                            .child(div().flex_1())
                            .child(
                                div().flex().items_center().gap(px(space::XS))
                                    .text_size(px(fs::META)).line_height(px(theme::lh::META))
                                    .child(widgets::status_dot(if snap.on_battery { tok::amber() } else { tok::muted() }))
                                    .child(div().text_color(tok::muted()).child(format!("{ac} · {batt} · ")))
                                    .child(
                                        div()
                                            .text_color(if mem_warn { tok::amber() } else { tok::muted() })
                                            .child(mem_pct_txt)
                                    )
                            )
                    )
                    // 3-mode selector with 3px bottom/left signature indicator
                    .child(
                        div().grid().grid_cols(3).gap(px(space::SM))
                            .children(modes.iter().enumerate().map(|(i, label)| {
                                let selected = i == mode;
                                let m = mode_strs[i];
                                let snap3 = snap2.clone();
                                let slow3 = slow2.clone();
                                div()
                                    .id(SharedString::from(format!("fly-mode-{i}")))
                                    .relative()
                                    .overflow_hidden()
                                    .flex().items_center().justify_center()
                                    .h(px(h::NAV))
                                    .rounded(px(radius::SM))
                                    .border_1().cursor_pointer()
                                    .border_color(if selected { tok::border2() } else { tok::border() })
                                    .bg(if selected { tok::wash_selected() } else { tok::inset() })
                                    .text_size(px(fs::BODY)).line_height(px(theme::lh::BODY))
                                    .text_color(if selected { tok::text() } else { tok::muted() })
                                    .hover(|s| s.bg(if selected { tok::wash_selected() } else { tok::wash_hover() }))
                                    .active(|s| s.bg(tok::wash_pressed()))
                                    .focus_visible(|s| s.border_color(tok::focus_ring()))
                                    .when(selected, |d| {
                                        d.font_weight(FontWeight::MEDIUM)
                                            .child(
                                                div()
                                                    .absolute()
                                                    .left(px(0.))
                                                    .top(px(8.))
                                                    .bottom(px(8.))
                                                    .w(px(3.))
                                                    .rounded_r(px(2.))
                                                    .bg(tok::accent()),
                                            )
                                    })
                                    .child(*label)
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        actions::switch_mode(m, "tray", &snap3, &slow3);
                                        cx.notify();
                                    }))
                            }))
                    )
                    // Mini telemetry tiles with fixed metric identity colors
                    .child(
                        div().grid().grid_cols(2).gap(px(space::SM))
                            .child(
                                div().flex().items_center().justify_between()
                                    .px(px(space::MD)).py(px(space::SM)).rounded(px(radius::SM))
                                    .bg(tok::inset())
                                    .child(
                                        div().flex().items_center().gap(px(space::XS))
                                            .child(widgets::status_dot(tok::metric_cpu()))
                                            .child(div().text_size(px(fs::META)).line_height(px(theme::lh::META)).text_color(tok::faint()).child("CPU"))
                                    )
                                    .child(div().text_size(px(fs::SUB)).line_height(px(theme::lh::SUB)).font_weight(FontWeight::MEDIUM).text_color(tok::text()).child(cpu_txt))
                            )
                            .child(
                                div().flex().items_center().justify_between()
                                    .px(px(space::MD)).py(px(space::SM)).rounded(px(radius::SM))
                                    .bg(tok::inset())
                                    .when(mem_warn, |d| d.border_1().border_color(tok::amber().alpha(0.5)))
                                    .child(
                                        div().flex().items_center().gap(px(space::XS))
                                            .child(widgets::status_dot(if mem_warn { tok::amber() } else { tok::metric_mem() }))
                                            .child(div().text_size(px(fs::META)).line_height(px(theme::lh::META)).text_color(tok::faint()).child("MEM"))
                                    )
                                    .child(div().text_size(px(fs::SUB)).line_height(px(theme::lh::SUB)).font_weight(FontWeight::MEDIUM).text_color(if mem_warn { tok::amber() } else { tok::text() }).child(mem_big_txt))
                            )
                    )
                    // Quick toggles & status
                    .child(
                        div().flex().flex_col()
                            .child(
                                div().flex().items_center().justify_between().min_h(px(h::CTRL)).py(px(space::XS)).border_t_1().border_color(tok::border())
                                    .child(div().text_size(px(fs::SUB)).line_height(px(theme::lh::SUB)).text_color(tok::muted()).child("智能续航"))
                                    .child(widgets::barq_switch(
                                        "fly-saver-sw",
                                        saver_on,
                                        false,
                                        tok::accent_fill(),
                                        cx.listener(move |_, _, _, cx| {
                                            if !is_pending(&slow_sv, "saver") {
                                                let cur = effective_bool(&slow_sv, "saver", snap_sv.lock().unwrap_or_else(|e| e.into_inner()).saver_on);
                                                actions::set_saver(!cur, None, &snap_sv, &slow_sv);
                                                cx.notify();
                                            }
                                        }),
                                    ))
                            )
                            .child(
                                div().flex().items_center().justify_between().min_h(px(h::CTRL)).py(px(space::XS)).border_t_1().border_color(tok::border())
                                    .child(div().text_size(px(fs::SUB)).line_height(px(theme::lh::SUB)).text_color(tok::muted()).child("开盖开机"))
                                    .child(match flip_state {
                                        Some(on) => widgets::barq_switch(
                                            "fly-flip-sw",
                                            on,
                                            false,
                                            tok::accent_fill(),
                                            cx.listener(move |_, _, _, cx| {
                                                if !is_pending(&slow_fl, "flip") {
                                                    let cur = effective_bool(&slow_fl, "flip", snap_fl.lock().unwrap_or_else(|e| e.into_inner()).flip.unwrap_or(false));
                                                    actions::set_flip(!cur, &snap_fl, &slow_fl);
                                                    cx.notify();
                                                }
                                            }),
                                        ).into_any_element(),
                                        None => div().text_size(px(fs::META)).line_height(px(theme::lh::META)).text_color(tok::faint()).child("需提权").into_any_element(),
                                    })
                            )
                            .child({
                                let sys_dark = crate::light_switch::is_scope_dark(crate::light_switch::target_scope());
                                div().id("fly-light-switch")
                                    .flex().items_center().justify_between().min_h(px(h::CTRL)).py(px(space::XS))
                                    .border_t_1().border_color(tok::border())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(tok::wash_hover()))
                                    .child(
                                        div().flex().items_center().gap(px(space::XS))
                                            .child(
                                                Icon::new(if sys_dark { IconName::Moon } else { IconName::Sun })
                                                    .size(px(13.))
                                                    .text_color(if sys_dark { tok::accent() } else { tok::amber() }),
                                            )
                                            .child(div().text_size(px(fs::SUB)).line_height(px(theme::lh::SUB)).text_color(tok::muted()).child("系统浅深色")),
                                    )
                                    .child(
                                        div().font(theme::mono_font()).text_size(px(fs::META)).line_height(px(theme::lh::META))
                                            .text_color(if sys_dark { tok::accent() } else { tok::amber() })
                                            .child(if sys_dark { "深色 · 切换" } else { "浅色 · 切换" }),
                                    )
                                    .on_click(cx.listener(|_, _, _, cx| {
                                        let _ = crate::light_switch::toggle_manual("tray");
                                        theme::apply_theme(cx);
                                        cx.notify();
                                    }))
                            })
                            .child(fly_row_col("电池养护", &limit_txt, if snap.on_battery { tok::amber() } else { tok::muted() }))
                            .child(fly_row_col("断网恢复", if snap.net_monitor { "运行中" } else { "已关闭" }, if snap.net_monitor { tok::muted() } else { tok::faint() }))
                    )
                    .child(div().flex_1())
                    // Footer actions
                    .child(
                        div().flex().items_center().gap(px(space::SM))
                            .child(
                                div().id("fly-open-main")
                                    .flex_1()
                                    .flex().items_center().justify_center().gap(px(space::XS))
                                    .h(px(h::CTRL))
                                    .rounded(px(radius::SM))
                                    .bg(tok::inset())
                                    .border_1().border_color(tok::border2())
                                    .text_size(px(fs::SUB)).line_height(px(theme::lh::SUB))
                                    .text_color(tok::text())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(tok::wash_hover()))
                                    .active(|s| s.bg(tok::wash_pressed()))
                                    .focus_visible(|s| s.border_color(tok::focus_ring()))
                                    .child(Icon::new(IconName::ExternalLink).size(px(12.)).text_color(tok::muted()))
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
                                    .size(px(h::CTRL))
                                    .flex().items_center().justify_center()
                                    .rounded(px(radius::SM))
                                    .bg(tok::inset())
                                    .border_1().border_color(tok::border2())
                                    .cursor_pointer()
                                    .hover(|s| s.bg(tok::wash_hover()))
                                    .active(|s| s.bg(tok::wash_pressed()))
                                    .focus_visible(|s| s.border_color(tok::focus_ring()))
                                    .child(Icon::new(IconName::Settings).size(px(16.)).text_color(tok::muted()))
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
                        Animation::new(theme::motion::dur(theme::motion::BASE_MS)).with_easing(ease_out_quint()),
                        |el, d| el.opacity(d),
                    )
            )
    }
}

fn fly_row_col(label: &str, val: &str, color: gpui_kit::Hsla) -> impl IntoElement {
    div()
        .flex().items_center().justify_between()
        .min_h(px(theme::h::TOOLBAR))
        .border_t_1().border_color(theme::tok::border())
        .text_size(px(theme::fs::SUB)).line_height(px(theme::lh::SUB))
        .text_color(theme::tok::muted())
        .child(label.to_string())
        .child(div().text_size(px(theme::fs::SUB)).line_height(px(theme::lh::SUB)).text_color(color).child(val.to_string()))
}

// ---- OSD view ----
struct OsdView {
    seq: u64,
    title: String,
    sub: String,
    icon_kind: String,
    opacity: f32,
    exiting: bool,
    _sub: Option<Subscription>,
}

impl OsdView {
    fn apply_state(&mut self, st: &osd::OsdState) {
        self.seq = st.seq;
        self.title = st.title.clone();
        self.sub = st.sub.clone();
        self.icon_kind = st.icon_kind.clone();
        self.opacity = st.opacity;
        self.exiting = false;
    }
}

impl Render for OsdView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let opa = self.opacity.clamp(0.45, 1.0);
        let exiting = self.exiting;
        let anim_id = if exiting {
            SharedString::from(format!("osd-exit-{}", self.seq))
        } else {
            SharedString::from("osd-enter")
        };
        let anim_dur = theme::motion::dur(if exiting {
            theme::motion::FAST_MS
        } else {
            theme::motion::BASE_MS
        });
        let (accent, icon_name) = match self.icon_kind.as_str() {
            "saving" => (theme::tok::green(), gpui_kit::assets::IconName::BatteryCharging),
            "intelligent" => (theme::tok::accent(), gpui_kit::assets::IconName::Gauge),
            "performance" => (theme::tok::amber(), gpui_kit::assets::IconName::Zap),
            "sound" => (theme::tok::accent(), gpui_kit::assets::IconName::Volume2),
            "mic" => (theme::tok::accent(), gpui_kit::assets::IconName::Mic),
            "sun" => (theme::tok::amber(), gpui_kit::assets::IconName::Sun),
            "moon" => (theme::tok::accent(), gpui_kit::assets::IconName::Moon),
            "display" => (theme::tok::accent(), gpui_kit::assets::IconName::Monitor),
            "power" => (theme::tok::amber(), gpui_kit::assets::IconName::BatteryCharging),
            _ => (theme::tok::accent(), gpui_kit::assets::IconName::SlidersHorizontal),
        };
        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .flex()
            .items_center()
            .gap(px(theme::space::MD))
            .bg(theme::tok::overlay().alpha(opa))
            .shadow_md()
            .border_1()
            .border_color(theme::tok::border().alpha((opa + 0.08).min(1.0)))
            .rounded(px(theme::radius::LG))
            .px(px(theme::space::LG))
            .py(px(theme::space::MD))
            .font(theme::ui_font())
            .text_color(theme::tok::text())
            .child(
                div()
                    .size(px(36.))
                    .flex_shrink_0()
                    .rounded_full()
                    .bg(accent.alpha(0.14))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(gpui_kit::component::Icon::new(icon_name).size(px(18.)).text_color(accent)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .truncate()
                            .text_size(px(theme::fs::SECTION))
                            .line_height(px(theme::lh::SECTION))
                            .font_weight(FontWeight::MEDIUM)
                            .child(self.title.clone()),
                    )
                    .child(
                        div()
                            .truncate()
                            .font(theme::mono_font())
                            .text_size(px(theme::fs::META))
                            .line_height(px(theme::lh::META))
                            .text_color(theme::tok::muted())
                            .child(self.sub.clone()),
                    ),
            )
            .with_animation(
                anim_id,
                Animation::new(anim_dur).with_easing(ease_out_quint()),
                move |el, d| {
                    let p = if exiting { 1.0 - d } else { d };
                    el.opacity(p)
                },
            )
    }
}


#[cfg(test)]
mod av_icon_asset_tests {
    use super::{AssetSource, CombinedAssets};
    use gpui_kit::assets::IconName;

    #[test]
    fn all_six_dolby_mode_icons_are_registered_assets() {
        let assets = CombinedAssets;
        let icons = [
            (IconName::Activity, "dynamic"),
            (IconName::Gamepad2, "game"),
            (IconName::Clapperboard, "movie"),
            (IconName::Music, "music"),
            (IconName::Mic, "voice"),
            (IconName::SlidersHorizontal, "personalize"),
        ];
        for (icon, mode) in icons {
            let loaded = assets
                .load(icon.path().as_ref())
                .map(|data| data.map(|b| !b.is_empty()).unwrap_or(false))
                .unwrap_or(false);
            assert!(loaded, "missing registered SVG for Dolby mode {mode}");
        }
    }

    #[test]
    fn all_barq_icons_load_non_empty() {
        let assets = CombinedAssets;
        let icons = [
            IconName::Zap,
            IconName::Wifi,
            IconName::Volume2,
            IconName::Trash,
            IconName::Monitor,
            IconName::Gauge,
            IconName::Activity,
            IconName::Fan,
            IconName::Thermometer,
            IconName::Laptop,
            IconName::Globe,
            IconName::Shield,
            IconName::HardDrive,
            IconName::Copy,
            IconName::Eye,
            IconName::EyeOff,
            IconName::Search,
            IconName::ChevronLeft,
            IconName::ChevronRight,
            IconName::ChevronUp,
            IconName::ChevronDown,
            IconName::Minus,
            IconName::Square,
            IconName::X,
            IconName::Check,
            IconName::SlidersHorizontal,
            IconName::Clapperboard,
            IconName::Music,
            IconName::Gamepad2,
            IconName::Mic,
            IconName::Moon,
            IconName::Sun,
            IconName::BatteryCharging,
            IconName::Settings,
            IconName::ExternalLink,
            IconName::LayoutDashboard,
            IconName::Cpu,
            IconName::Download,
            IconName::File,
        ];
        for icon in icons {
            let ok = assets
                .load(icon.path().as_ref())
                .ok()
                .flatten()
                .map(|b| !b.is_empty())
                .unwrap_or(false);
            assert!(ok, "Barq icon {:?} ({}) failed to load non-empty SVG", icon, icon.path());
        }
    }
}
