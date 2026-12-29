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
    App, AssetSource, Bounds, Context, FontWeight, IntoElement, ParentElement,
    Render, SharedString, Styled, Subscription, Window, WindowBackgroundAppearance,
    WindowBounds, WindowKind, WindowOptions, div, point, prelude::*, px, size,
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
icon_assets!(BarqIcons, [Zap, Wifi, Volume2, Trash, Monitor, Gauge, Activity, Fan, Thermometer]);

struct CombinedAssets;
impl AssetSource for CombinedAssets {
    fn load(&self, path: &str) -> gpui_kit::Result<Option<Cow<'static, [u8]>>> {
        match gpui_kit::assets::Assets.load(path)? {
            Some(data) => Ok(Some(data)),
            None => BarqIcons.load(path),
        }
    }
    fn list(&self, path: &str) -> gpui_kit::Result<Vec<SharedString>> {
        let mut items = gpui_kit::assets::Assets.list(path)?;
        items.extend(BarqIcons.list(path)?);
        Ok(items)
    }
}

static START: OnceLock<Instant> = OnceLock::new();
static FIRST_FRAME: OnceLock<Instant> = OnceLock::new();

pub fn log(msg: &str) {
    let ms = START.get().map(|t| t.elapsed().as_millis()).unwrap_or(0);
    let line = format!("[{ms:>6} ms] {msg}\n");
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open("barq-log.txt") {
        let _ = f.write_all(line.as_bytes());
    }
    eprint!("{line}");
}

/// Hide the main window to tray (close handler).
pub fn hide_to_tray(window: &mut Window, cx: &mut Context<BarqApp>) {
    HIDDEN.store(true, Ordering::Relaxed);
    VISIBLE.store(false, Ordering::Relaxed);
    tray::hide_main_window();
    events::log(events::Level::Info, "ui", "window hidden to tray · daemon continues");
    cx.notify();
}

pub fn run() {
    let _ = START.set(Instant::now());
    log("process main() entered (GPUI)");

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
    net::start_monitor(settings::get_bool("net_monitor", true));
    crate::wait_single_instance();
    if tray::instance_running() {
        return;
    }

    let (tx, rx) = std::sync::mpsc::channel::<tray::UiCmd>();
    tray::set_ui_tx(tx);
    tray::spawn();

    let mut drv = None;
    let snap = Arc::new(Mutex::new(collect(true, &mut drv)));
    let slow = Arc::new(Mutex::new(Slow::default()));
    sampler::spawn(snap.clone(), drv);
    events::log(events::Level::Ok, "daemon", format!("started · pid {}", std::process::id()));

    gpui_kit::application()
        .with_assets(CombinedAssets)
        .run(move |cx: &mut App| {
            log("application run callback");
            gpui_kit::init(cx);
            theme::apply_theme(cx);
            let names = cx.text_system().all_font_names();
            let has = |n: &str| names.iter().any(|f| f == n);
            log(&format!(
                "fonts: Segoe UI Variable Text={} YaHei UI={} Cascadia Mono={} (total {})",
                has("Segoe UI Variable Text"), has("Microsoft YaHei UI"), has("Cascadia Mono"), names.len()
            ));

            let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
            let snap2 = snap.clone();
            let slow2 = slow.clone();
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: None,
                    is_resizable: true,
                    window_min_size: Some(size(px(960.), px(640.))),
                    ..Default::default()
                },
                cx,
                move |window, cx| {
                    let app = cx.new(|cx| BarqApp::new(window, cx, snap2, slow2, rx));
                    app
                },
            )
            .detach_and_log_err(cx);
            log("main window open requested");
            cx.activate(true);
        });
    log("application run() returned (exit)");
}

pub struct BarqApp {
    snap: Arc<Mutex<Snapshot>>,
    slow: Arc<Mutex<Slow>>,
    start: Instant,
    focus_handle: gpui_kit::FocusHandle,
    flyout_handle: Option<gpui_kit::AnyWindowHandle>,
    osd_handle: Option<gpui_kit::AnyWindowHandle>,
    osd_until: Option<Instant>,
    _subs: Vec<Subscription>,
}

impl BarqApp {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        snap: Arc<Mutex<Snapshot>>,
        slow: Arc<Mutex<Slow>>,
        rx: std::sync::mpsc::Receiver<tray::UiCmd>,
    ) -> Self {
        log("BarqApp::new (first view construction)");
        // Store HWND for tray hide/show/wake.
        if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) {
            let raw = handle.as_raw();
            if let raw_window_handle::RawWindowHandle::Win32(h) = raw {
                let _ = tray::MAIN_HWND.set(h.hwnd.get());
                log(&format!("main HWND stored: {}", h.hwnd.get()));
            }
        }

        // Close = hide to tray.
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            if settings::get("close_action").as_deref() == Some("exit") {
                events::log(events::Level::Warn, "ui", "window close = exit (setting)");
                std::process::exit(0);
            }
            HIDDEN.store(true, Ordering::Relaxed);
            VISIBLE.store(false, Ordering::Relaxed);
            tray::hide_main_window();
            events::log(events::Level::Info, "ui", "window hidden to tray · daemon continues");
            weak.update(cx, |_, cx| cx.notify()).ok();
            false // cancel close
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

        // Foreground poller: drain UiCmd from sampler/tray, notify, manage OSD/flyout.
        let weak2 = cx.weak_entity();
        let snap3 = snap.clone();
        let slow3 = slow.clone();
        cx.spawn(async move |_, cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(50)).await;
                let mut got_notify = false;
                let mut got_flyout = false;
                while let Ok(cmd) = rx.try_recv() {
                    match cmd {
                        tray::UiCmd::Notify => got_notify = true,
                        tray::UiCmd::ToggleFlyout => got_flyout = true,
                    }
                }
                // Drain tray mode requests.
                let req = tray::MODE_REQ.swap(0, Ordering::Relaxed);
                if req > 0 {
                    let src = match tray::MODE_REQ_SRC.load(Ordering::Relaxed) {
                        1 => "tray", 2 => "hotkey", _ => "ui",
                    };
                    let mode = ["saving", "intelligent", "performance"][req - 1];
                    let snap4 = snap3.clone();
                    let slow4 = slow3.clone();
                    weak2.update(cx, |_, cx| {
                        actions::switch_mode(mode, src, &snap4, &slow4);
                        cx.notify();
                    }).ok();
                    got_notify = true;
                }
                if got_flyout {
                    weak2.update(cx, |this, cx| {
                        this.toggle_flyout(cx);
                    }).ok();
                }
                // Drain sensor events into toasts.
                if let Some(ev) = crate::monitor::take_sensor_event() {
                    let s_ev = slow3.clone();
                    weak2.update(cx, |_, cx| {
                        toast(&mut s_ev.lock().unwrap_or_else(|e| e.into_inner()), ev, true);
                        cx.notify();
                    }).ok();
                    got_notify = true;
                }
                // OSD lifecycle.
                weak2.update(cx, |this, cx| {
                    this.sync_osd(cx);
                }).ok();
                if got_notify {
                    weak2.update(cx, |_, cx| cx.notify()).ok();
                }
                if weak2.upgrade().is_none() {
                    break;
                }
            }
        })
        .detach();

        // Sensor auto-enable (env flag, same as egui version).
        if std::env::var("TBLITE_AUTO_SENSOR").as_deref() == Ok("1") {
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

        let focus_handle = cx.focus_handle();
        window.focus(&focus_handle, cx);

        Self {
            snap,
            slow,
            start: Instant::now(),
            focus_handle,
            flyout_handle: None,
            osd_handle: None,
            osd_until: None,
            _subs: vec![sub_vis, sub_act],
        }
    }

    fn toggle_flyout(&mut self, cx: &mut Context<Self>) {
        if let Some(h) = self.flyout_handle.take() {
            h.update(cx, |_, window, _| window.remove_window()).ok();
            log("flyout closed (toggle)");
            return;
        }
        let snap = self.snap.clone();
        let slow = self.slow.clone();
        // Position near tray (bottom-right of primary display work area).
        let bounds = Bounds::from_corners(point(px(1180.), px(500.)), point(px(1500.), px(800.)));
        let task = gpui_kit::open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                kind: WindowKind::PopUp,
                focus: true,
                is_resizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                window_min_size: Some(size(px(320.), px(300.))),
                ..Default::default()
            },
            cx,
            move |window, cx| {
                cx.new(|cx| Flyout::new(window, cx, snap, slow))
            },
        );
        let weak = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            if let Ok((handle, _view)) = task.await {
                weak.update(cx, |this, cx| {
                    this.flyout_handle = Some(handle);
                    cx.notify();
                }).ok();
            }
        })
        .detach();
        log("flyout open requested");
    }

    fn sync_osd(&mut self, cx: &mut Context<Self>) {
        let pending = osd::pending();
        if !pending {
            if let Some(h) = self.osd_handle.take() {
                h.update(cx, |_, window, _| window.remove_window()).ok();
                osd::clear();
                self.osd_until = None;
            }
            return;
        }
        let st = match osd::take_pending() {
            Some(s) => s,
            None => return,
        };
        // If already showing the same until, skip.
        if self.osd_until == Some(st.until) && self.osd_handle.is_some() {
            return;
        }
        // Close old if any.
        if let Some(h) = self.osd_handle.take() {
            h.update(cx, |_, window, _| window.remove_window()).ok();
        }
        self.osd_until = Some(st.until);
        let until = st.until;
        // Position: bottom-center of primary display work area.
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
                // Apply WS_EX_TRANSPARENT | WS_EX_NOACTIVATE via HWND FFI.
                apply_osd_exstyle(window);
                cx.new(|cx| OsdView { title, sub, glyph, until, _sub: None })
            },
        );
        let weak = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            if let Ok((handle, _view)) = task.await {
                weak.update(cx, |this, cx| {
                    this.osd_handle = Some(handle);
                    cx.notify();
                }).ok();
            }
        })
        .detach();
        log(&format!("OSD open: {} / {}", st.title, st.sub));
    }
}

/// Apply WS_EX_TRANSPARENT | WS_EX_NOACTIVATE to the OSD window (click-through,
/// no focus steal). Decision-gate verification item.
fn apply_osd_exstyle(window: &mut Window) {
    use raw_window_handle::HasWindowHandle as _;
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
        let snap = self.snap.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let slow = self.slow.clone();
        let snap_arc = self.snap.clone();

        let drawer_el = drawer::draw(&snap, &slow, cx);
        let palette_el = overlays::palette(&snap_arc, &slow, cx);
        let modal_el = overlays::sensor_modal(&slow, cx);
        let toasts_el = overlays::toasts(&slow, cx);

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
                    g.palette_focus = true;
                    cx.notify();
                    return;
                }
                if ks.modifiers.control && key == "," {
                    tray::PAGE.store(SETTINGS, Ordering::Relaxed);
                    cx.notify();
                    return;
                }
                let palette_open = this.slow.lock().unwrap_or_else(|e| e.into_inner()).palette_open;
                if palette_open {
                    if key == "escape" {
                        this.slow.lock().unwrap_or_else(|e| e.into_inner()).palette_open = false;
                        cx.notify();
                    } else if key == "backspace" {
                        this.slow.lock().unwrap_or_else(|e| e.into_inner()).palette_query.pop();
                        cx.notify();
                    } else if key == "enter" {
                        overlays::palette_run_first(&this.snap, &this.slow);
                        cx.notify();
                    } else if !ks.modifiers.control && !ks.modifiers.alt {
                        if let Some(ch) = ks.key_char.as_deref() {
                            this.slow.lock().unwrap_or_else(|e| e.into_inner()).palette_query.push_str(ch);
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
                if !ks.modifiers.control && !ks.modifiers.alt && !ks.modifiers.shift {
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
            .child(shell::titlebar(self.start, cx))
            .child(shell::status_bar(&snap, self.start))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .overflow_hidden()
                    .child(shell::nav_rail(page, &snap, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .px(px(18.))
                            .py(px(16.))
                            .overflow_y_scrollbar()
                            .map(|this| match page {
                                OVERVIEW => this.child(overview::page(&snap, &snap_arc, &slow, cx)),
                                PERF => this.child(pages::perf::page(&snap, &snap_arc, &slow, cx)),
                                NETWORK => this.child(pages::network::page(&snap, &slow, cx)),
                                POWER => this.child(pages::power::page(&snap, &snap_arc, &slow, cx)),
                                AV => this.child(pages::av::page(&snap, &slow, cx)),
                                HARDWARE => this.child(pages::hardware::page(&snap, &slow, cx)),
                                CLEAN => this.child(pages::cleanup::page(&slow, cx)),
                                _ => this.child(pages::settings::page(&snap, &slow, cx)),
                            })
                    )
                    .child(shell::right_rail(&snap, &slow, cx))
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
                window.remove_window();
                cx.notify();
            }
        });
        Self { snap, slow, _sub: sub }
    }
}

impl Render for Flyout {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let snap = self.snap.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let mode = overview::mode_idx_pub(snap.perf);
        let mem_pct = snap.mon.mem.last().copied().unwrap_or(f32::NAN);
        let batt = snap.battery.map(|p| format!("{p}%")).unwrap_or_else(|| "—".into());
        let ac = if snap.on_battery { "电池" } else { "AC" };
        let modes = ["节能", "均衡", "野兽"];
        let mode_strs = ["saving", "intelligent", "performance"];
        let snap2 = self.snap.clone();
        let slow2 = self.slow.clone();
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
                    .child(
                        div().flex().items_baseline().gap(px(8.))
                            .child(div().text_size(px(13.5)).font_weight(FontWeight::SEMIBOLD).child("Barq"))
                            .child(div().font(theme::mono_font()).text_size(px(11.)).text_color(theme::tok::muted())
                                .child(format!("{ac} · {batt} · MEM {:.0}%", if mem_pct.is_finite() { mem_pct } else { 0.0 })))
                    )
                    .child(
                        div().grid().grid_cols(3).gap(px(7.))
                            .children(modes.iter().enumerate().map(|(i, label)| {
                                let selected = i == mode;
                                let m = mode_strs[i];
                                let snap3 = snap2.clone();
                                let slow3 = slow2.clone();
                                div()
                                    .id(SharedString::from(format!("fly-mode-{i}")))
                                    .flex().justify_center()
                                    .py(px(9.))
                                    .rounded(px(9.))
                                    .border_1().cursor_pointer()
                                    .border_color(if selected { theme::tok::accent() } else { theme::tok::border() })
                                    .bg(if selected { theme::tok::accent_dim() } else { theme::tok::inset() })
                                    .text_size(px(13.))
                                    .text_color(if selected { theme::tok::accent() } else { theme::tok::muted() })
                                    .when(selected, |d| d.font_weight(FontWeight::BOLD))
                                    .child(*label)
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        actions::switch_mode(m, "tray", &snap3, &slow3);
                                        cx.notify();
                                    }))
                            }))
                    )
                    .child(fly_row("智能续航", if snap.saver_on { "on" } else { "off" }))
                    .child(fly_row("供电", ac))
                    .child(div().flex_1())
                    .child(
                        div().id("fly-open-main")
                            .flex().justify_center()
                            .py(px(8.))
                            .rounded(px(8.))
                            .bg(theme::tok::inset())
                            .border_1().border_color(theme::tok::border())
                            .text_size(px(12.5))
                            .text_color(theme::tok::muted())
                            .cursor_pointer()
                            .hover(|s| s.bg(theme::tok::panel2()))
                            .child("打开主窗口")
                            .on_click(cx.listener(|_, _, _, cx| {
                                tray::show_main_window();
                                cx.notify();
                            }))
                    )
            )
    }
}

fn fly_row(label: &str, val: &str) -> impl IntoElement {
    div()
        .flex().justify_between()
        .py(px(7.))
        .border_t_1().border_color(theme::tok::border())
        .text_size(px(12.5))
        .text_color(theme::tok::muted())
        .child(label.to_string())
        .child(div().font(theme::mono_font()).text_color(theme::tok::text()).child(val.to_string()))
}

// ---- OSD view ----
struct OsdView {
    title: String,
    sub: String,
    glyph: String,
    until: Instant,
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
                div().size(px(34.)).rounded(px(9.))
                    .bg(theme::tok::accent_dim())
                    .flex().items_center().justify_center()
                    .text_size(px(15.)).font_weight(FontWeight::BOLD)
                    .text_color(theme::tok::accent())
                    .child(self.glyph.clone())
            )
            .child(
                div().flex().flex_col().gap(px(2.))
                    .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD).child(self.title.clone()))
                    .child(div().text_size(px(11.5)).text_color(theme::tok::muted()).child(self.sub.clone()))
            )
    }
}
