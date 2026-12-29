//! egui UI: spec v2.8 shell (rail / status bar / right rail), 7 pages +
//! settings, sampler thread with visibility-adaptive cadence, OSD + tray
//! flyout viewports. Win32 tray lives in tray.rs; backends are untouched.
pub mod actions;
pub mod drawer;
pub mod flyout;
pub mod osd;
pub mod pages;
pub mod shell;
pub mod state;
pub mod theme;
pub mod widgets;

use crate::{energy, events, net, settings, tray};
use eframe::egui::{self, Color32, Stroke};
use state::*;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tray::pages::*;

struct App {
    snap: Arc<Mutex<Snapshot>>,
    slow: Arc<Mutex<Slow>>,
    start: Instant,
    last_sys_poll: Instant,
}

pub fn run() {
    std::panic::set_hook(Box::new(|info| {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let line = format!("[epoch={t}] {info}");
        eprintln!("{line}");
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("thinkbook-lite-panic.log")) {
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
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ThinkBook Lite")
            .with_inner_size([1240.0, 780.0])
            .with_min_inner_size([980.0, 620.0]),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "ThinkBook Lite",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)) as Box<dyn eframe::App>)),
    ) {
        eprintln!("thinkbook-lite: eframe failed: {e}");
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        theme::init(&cc.egui_ctx);
        let mut drv = None;
        let snap = Arc::new(Mutex::new(collect(true, &mut drv)));
        spawn_sampler(cc.egui_ctx.clone(), snap.clone(), drv);
        tray::spawn(cc.egui_ctx.clone());
        let slow = Arc::new(Mutex::new(Slow::default()));
        events::log(events::Level::Ok, "daemon", format!("started · pid {}", std::process::id()));
        if std::env::var("TBLITE_AUTO_SENSOR").as_deref() == Ok("1") {
            sensor_enable_flow(&cc.egui_ctx, &slow);
        }
        App { snap, slow, start: Instant::now(), last_sys_poll: Instant::now() }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        // A restore (tray / flyout / OS) gives the window focus; clear the latch.
        if HIDDEN.load(Ordering::Relaxed) && ctx.input(|i| i.viewport().focused.unwrap_or(false)) {
            HIDDEN.store(false, Ordering::Relaxed);
            notify_visible();
        }
        let shown = !minimized && !HIDDEN.load(Ordering::Relaxed);
        let was_visible = VISIBLE.swap(shown, Ordering::Relaxed);
        if !was_visible && shown {
            notify_visible();
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if settings::get("close_action").as_deref() == Some("exit") {
                events::log(events::Level::Warn, "ui", "window close = exit (setting)");
                std::process::exit(0);
            }
            HIDDEN.store(true, Ordering::Relaxed);
            VISIBLE.store(false, Ordering::Relaxed);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            events::log(events::Level::Info, "ui", "window hidden to tray · daemon continues");
        }
        // follow-system theme poll (cheap; only when theme == system)
        if self.last_sys_poll.elapsed() > Duration::from_secs(10) {
            self.last_sys_poll = Instant::now();
            theme::poll_system(ctx);
        }
        // repaint throttle: continuous only where a looping animation is
        // actually on screen; everything else repaints on ticks / input
        let page_now = tray::PAGE.load(Ordering::Relaxed);
        let looping = theme::anim()
            && VISIBLE.load(Ordering::Relaxed)
            && sample_interval() > 0.0
            && match page_now {
                OVERVIEW | PERF => true,
                NETWORK => self.snap.lock().unwrap_or_else(|e| e.into_inner()).net_monitor,
                POWER => {
                    let g = self.snap.lock().unwrap_or_else(|e| e.into_inner());
                    !g.on_battery && g.battery.zip(shell::charge_limit(&g.charge)).map(|(b, l)| b < l).unwrap_or(false)
                }
                AV => self.snap.lock().unwrap_or_else(|e| e.into_inner()).dolby_on,
                _ => false,
            };
        if looping {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
        // While hidden: skip all main-window painting. Secondary surfaces
        // (flyout / OSD) still render below; the sampler keeps slow cadence.
        if !shown {
            flyout::draw(ctx, &self.snap, &self.slow);
            osd::draw(ctx);
            return;
        }
        // keyboard: Ctrl+K palette, Ctrl+, settings, 1/2/3 modes, Esc
        handle_keys(ctx, &self.snap, &self.slow);
        // drain tray / flyout mode requests
        let req = tray::MODE_REQ.swap(0, Ordering::Relaxed);
        if req > 0 {
            let src = match tray::MODE_REQ_SRC.load(Ordering::Relaxed) {
                1 => "tray",
                2 => "hotkey",
                _ => "ui",
            };
            let mode = ["saving", "intelligent", "performance"][req - 1];
            actions::switch_mode(mode, src, &self.snap, &self.slow, ctx);
        }

        let page = tray::PAGE.load(Ordering::Relaxed);
        let snap = self.snap.lock().unwrap_or_else(|e| e.into_inner()).clone();
        shell::title_strip(ctx, &self.slow);
        shell::status_bar(ctx, &snap, self.start);
        shell::sidebar(ctx, page, &snap);
        shell::right_rail(ctx, &snap, &self.slow);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(theme::t().bg).inner_margin(egui::Margin::symmetric(18, 16)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.set_max_width(860.0);
                    match page {
                        OVERVIEW => pages::overview::page(ui, &snap, &self.snap, &self.slow, ctx),
                        PERF => pages::perf::page(ui, &snap, &self.snap, &self.slow, ctx),
                        NETWORK => pages::network::page(ui, &snap, &self.slow, ctx),
                        POWER => pages::power::page(ui, &snap, &self.snap, &self.slow, ctx),
                        AV => pages::av::page(ui, &snap, &self.slow, ctx),
                        HARDWARE => pages::hardware::page(ui, &snap, &self.slow, ctx),
                        CLEAN => pages::cleanup::page(ui, &self.slow, ctx),
                        _ => pages::settings::page(ui, &snap, &self.slow, ctx),
                    }
                    ui.add_space(24.0);
                });
            });
        drawer::draw(ctx, &snap, &self.slow);
        shell::draw_palette(ctx, &self.snap, &self.slow);
        while let Some(ev) = crate::monitor::take_sensor_event() {
            let mut g = self.slow.lock().unwrap_or_else(|e| e.into_inner());
            toast(&mut g, ev, true);
        }
        shell::draw_toasts(ctx, &self.slow);
        draw_sensor_modal(ctx, &self.slow);
        // secondary surfaces (hidden = zero rendering)
        flyout::draw(ctx, &self.snap, &self.slow);
        osd::draw(ctx);
    }
}

fn handle_keys(ctx: &egui::Context, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    let (ctrl_k, ctrl_comma, esc, digits) = ctx.input(|i| {
        let cmd = i.modifiers.ctrl || i.modifiers.command;
        (
            cmd && i.key_pressed(egui::Key::K),
            cmd && i.key_pressed(egui::Key::Comma),
            i.key_pressed(egui::Key::Escape),
            [i.key_pressed(egui::Key::Num1), i.key_pressed(egui::Key::Num2), i.key_pressed(egui::Key::Num3)],
        )
    });
    let typing = ctx.memory(|m| m.focused().is_some());
    if ctrl_k {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        g.palette_open = !g.palette_open;
        g.palette_focus = true;
        g.palette_query.clear();
    }
    if ctrl_comma {
        tray::PAGE.store(SETTINGS, Ordering::Relaxed);
    }
    if esc {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        if g.palette_open {
            g.palette_open = false;
        } else if g.drawer.is_some() {
            g.drawer = None;
        } else if g.sensor_modal {
            g.sensor_modal = false;
        }
    }
    if !typing && !ctrl_k && !ctrl_comma {
        let no_mods = ctx.input(|i| !i.modifiers.ctrl && !i.modifiers.alt && !i.modifiers.command && !i.modifiers.shift);
        if no_mods {
            for (i, pressed) in digits.iter().enumerate() {
                if *pressed {
                    let mode = ["saving", "intelligent", "performance"][i];
                    actions::switch_mode(mode, "hotkey", snap, slow, ctx);
                }
            }
        }
    }
}

// ---------- sampler ----------

fn spawn_sampler(ctx: egui::Context, snap: Arc<Mutex<Snapshot>>, drv: Option<energy::Energy>) {
    let mut drv = drv.map(DrvHandle);
    std::thread::spawn(move || {
        let mut tick = 0u64;
        let mut was_visible = true;
        let mut prev_mode: &'static str = snap.lock().unwrap_or_else(|e| e.into_inner()).perf;
        let mut prev_ac = snap.lock().unwrap_or_else(|e| e.into_inner()).on_battery;
        let mut pre_unplug_mode: Option<&'static str> = None;
        let mut mem_over_since: Option<Instant> = None;
        let mut temp_over_since: Option<Instant> = None;
        let mut mem_alerted = false;
        let mut temp_alerted = false;
        let mut batt_alerted = false;
        let mut last_batt_refresh = Instant::now() - Duration::from_secs(300);
        loop {
            let visible = VISIBLE.load(Ordering::Relaxed);
            let interval = sample_interval();
            if !visible || interval <= 0.0 {
                // Hidden to tray: 5s slow telemetry cadence, no UI repaint.
                // Paused (visible): charts frozen, light state check every 5s
                // keeps mode/AC consistent; actions wake us via notify_visible.
                was_visible = false;
                let note = if visible { 2 } else { 1 };
                crate::monitor::publish_meta_last(if visible { 0.0 } else { 5.0 }, note);
                let (lock, cv) = &VIS_WAKE;
                let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    let vis_now = VISIBLE.load(Ordering::Relaxed);
                    let int_now = sample_interval();
                    if vis_now != visible || (int_now <= 0.0) != (interval <= 0.0) {
                        break;
                    }
                    let (g2, timeout) = cv.wait_timeout(g, Duration::from_secs(5)).unwrap_or_else(|e| e.into_inner());
                    g = g2;
                    let vis_now = VISIBLE.load(Ordering::Relaxed);
                    let int_now = sample_interval();
                    if vis_now != visible || (int_now <= 0.0) != (interval <= 0.0) {
                        break;
                    }
                    if !visible {
                        // hidden: keep slow history alive
                        crate::monitor::sample();
                        let (sc, sm) = crate::selfstat::sample();
                        crate::monitor::publish_meta(sc, sm, 5.0, 1);
                    }
                    tick += 1;
                    collect_into(&snap, &mut drv, false, tick);
                    policies(&snap, &mut prev_mode, &mut prev_ac, &mut pre_unplug_mode);
                    crate::saver::full_once_tick();
                    crate::history::tick(crate::saver::battery_percent());
                    if osd::pending() || (!timeout.timed_out() && visible) {
                        // OSD must render even while hidden; a visible paused
                        // window repaints after action wakes
                        ctx.request_repaint();
                    }
                }
                drop(g);
                continue;
            }
            crate::monitor::sample();
            let fresh = !was_visible;
            was_visible = true;
            let (sc, sm) = crate::selfstat::sample();
            let note = if interval <= 0.0 { 2 } else { 0 };
            crate::monitor::publish_meta(sc, sm, interval, note);
            if fresh || tick % 2 == 0 {
                collect_into(&snap, &mut drv, fresh, tick);
            } else {
                snap.lock().unwrap_or_else(|e| e.into_inner()).mon = crate::monitor::snapshot();
            }
            if tick % 2 == 0 {
                crate::procs::sample();
            }
            if last_batt_refresh.elapsed() > Duration::from_secs(300) {
                last_batt_refresh = Instant::now();
                std::thread::spawn(crate::hwinfo::refresh_battery);
            }
            policies(&snap, &mut prev_mode, &mut prev_ac, &mut pre_unplug_mode);
            alerts(&snap, &mut mem_over_since, &mut temp_over_since, &mut mem_alerted, &mut temp_alerted, &mut batt_alerted);
            crate::saver::full_once_tick();
            crate::history::tick(crate::saver::battery_percent());
            pages::overview::record_pl1(prev_mode, crate::monitor::pl1_watts());
            ctx.request_repaint();
            tick += 1;
            let sleep = interval;
            std::thread::sleep(Duration::from_secs_f32(sleep));
        }
    });
}

fn collect_into(snap: &Arc<Mutex<Snapshot>>, drv: &mut Option<DrvHandle>, fresh: bool, tick: u64) {
    let read_flip = fresh || tick == 0 || tray::PAGE.load(Ordering::Relaxed) == POWER || tray::PAGE.load(Ordering::Relaxed) == OVERVIEW;
    let mut inner = drv.take().map(|d| d.0);
    let mut s = collect(read_flip, &mut inner);
    *drv = inner.map(DrvHandle);
    let mut g = snap.lock().unwrap_or_else(|e| e.into_inner());
    if !read_flip {
        s.flip = g.flip;
    }
    // powercfg-free plan read is a registry hit; still keep the 60-tick cache
    if fresh || tick % 60 == 0 {
        s.plan = crate::saver::current_plan();
    } else {
        s.plan = g.plan.clone();
    }
    s.mon = crate::monitor::snapshot();
    *g = s;
}

/// Sampler-side policies: external mode change detection (Fn+Q), unplug →
/// saving, plug-back restore. All write event lines with their source.
fn policies(
    snap: &Arc<Mutex<Snapshot>>,
    prev_mode: &mut &'static str,
    prev_ac: &mut bool,
    pre_unplug: &mut Option<&'static str>,
) {
    let (mode, on_battery) = {
        let g = snap.lock().unwrap_or_else(|e| e.into_inner());
        (g.perf, g.on_battery)
    };
    if mode != *prev_mode {
        // UI-initiated switches already logged by actions; detect the rest
        // (Fn+Q / external tools) by checking whether we logged recently.
        if !actions_recently_logged_mode(mode) {
            events::log(events::Level::Acc, "Fn+Q", format!("mode: {} → {} (external)", *prev_mode, mode));
        }
        osd::show_mode(mode, !on_battery);
        *prev_mode = mode;
    }
    if on_battery != *prev_ac {
        events::log(
            events::Level::Info,
            "daemon",
            if on_battery { "ac: unplugged".to_string() } else { format!("ac: plugged · battery {}%", crate::saver::battery_percent().map(|p| p.to_string()).unwrap_or_else(|| "—".into())) },
        );
        if settings::get_bool("unplug_saving", false) {
            if on_battery && mode != "saving" {
                *pre_unplug = Some(mode);
                let e = energy::Energy::open().ok();
                match crate::its::set_mode("saving", e.as_ref()) {
                    Ok(()) => events::log(events::Level::Acc, "policy", format!("unplug: {} → saving", mode)),
                    Err(err) => events::log(events::Level::Err, "policy", format!("unplug switch failed: {err}")),
                }
            } else if !on_battery {
                if let Some(prev) = pre_unplug.take() {
                    if prev != "saving" {
                        let e = energy::Energy::open().ok();
                        match crate::its::set_mode(prev, e.as_ref()) {
                            Ok(()) => events::log(events::Level::Acc, "policy", format!("plug-back: saving → {}", prev)),
                            Err(err) => events::log(events::Level::Err, "policy", format!("plug-back restore failed: {err}")),
                        }
                    }
                }
            }
        }
        *prev_ac = on_battery;
    }
}

/// Whether the last event line is our own recent mode switch to `mode`
/// (avoids double-logging UI/tray switches as external Fn+Q).
fn actions_recently_logged_mode(mode: &str) -> bool {
    events::recent()
        .last()
        .map(|e| e.source != "Fn+Q" && e.msg.contains(&format!("→ {mode}")))
        .unwrap_or(false)
}

/// Sustained-threshold alerts (2 min over threshold → one OSD + log).
fn alerts(
    snap: &Arc<Mutex<Snapshot>>,
    mem_since: &mut Option<Instant>,
    temp_since: &mut Option<Instant>,
    mem_alerted: &mut bool,
    temp_alerted: &mut bool,
    batt_alerted: &mut bool,
) {
    if !settings::get_bool("alerts", true) {
        return;
    }
    let g = snap.lock().unwrap_or_else(|e| e.into_inner());
    let mem_pct = g.mon.mem.last().copied().unwrap_or(f32::NAN);
    let mem_th = settings::get_u64("mem_threshold", 92) as f32;
    let temp_th = settings::get_u64("temp_threshold", 95) as f32;
    let batt_th = settings::get_u64("batt_threshold", 20) as u8;
    let temp = g.mon.temp_c;
    let battery = g.battery;
    let on_battery = g.on_battery;
    drop(g);
    let sustain = Duration::from_secs(120);
    // memory
    if mem_pct.is_finite() && mem_pct >= mem_th {
        let since = *mem_since.get_or_insert_with(Instant::now);
        if since.elapsed() >= sustain && !*mem_alerted {
            *mem_alerted = true;
            events::log(events::Level::Warn, "daemon", format!("mem: {:.0}% for {}s · no auto action", mem_pct, since.elapsed().as_secs()));
            osd::show("内存占用过高", format!("{:.0}% 已持续 {} 分钟", mem_pct, since.elapsed().as_secs() / 60), "存");
        }
    } else {
        *mem_since = None;
        *mem_alerted = false;
    }
    // temperature
    if temp.is_finite() && temp >= temp_th {
        let since = *temp_since.get_or_insert_with(Instant::now);
        if since.elapsed() >= sustain && !*temp_alerted {
            *temp_alerted = true;
            events::log(events::Level::Warn, "daemon", format!("temp: {:.0}°C for {}s", temp, since.elapsed().as_secs()));
            osd::show("CPU 温度过高", format!("{:.0}°C 已持续 {} 分钟", temp, since.elapsed().as_secs() / 60), "温");
        }
    } else {
        *temp_since = None;
        *temp_alerted = false;
    }
    // battery
    if on_battery && battery.map(|b| b <= batt_th).unwrap_or(false) {
        if !*batt_alerted {
            *batt_alerted = true;
            events::log(events::Level::Warn, "daemon", format!("battery: {}% (threshold {}%)", battery.unwrap_or(0), batt_th));
            osd::show("电量不足", format!("剩余 {}%", battery.unwrap_or(0)), "电");
        }
    } else if !on_battery || battery.map(|b| b > batt_th + 5).unwrap_or(false) {
        *batt_alerted = false;
    }
}

// ---------- sensor modal ----------

static SENSOR_BUSY: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn sensor_enable_flow(ctx: &egui::Context, slow: &Arc<Mutex<Slow>>) {
    if SENSOR_BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let ctx = ctx.clone();
    let slow = slow.clone();
    std::thread::spawn(move || {
        let r = crate::monitor::sensor_start();
        {
            let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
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
        }
        SENSOR_BUSY.store(false, Ordering::SeqCst);
        ctx.request_repaint();
    });
}

fn draw_sensor_modal(ctx: &egui::Context, slow: &Arc<Mutex<Slow>>) {
    if !slow.lock().unwrap_or_else(|e| e.into_inner()).sensor_modal {
        return;
    }
    let tk = theme::t();
    let body = if crate::monitor::driver_available() {
        "将下载官方 PawnIO 传感器模块（IntelMSR，约 80 KB，校验 SHA256 后缓存到本机），仅用于只读温度/功耗监测。"
    } else {
        "本机未检测到 PawnIO 驱动，请从官方 github.com/namazso/PawnIO releases 安装后重试。"
    };
    egui::Area::new(egui::Id::new("sensor_modal_dim"))
        .order(egui::Order::Foreground)
        .interactable(true)
        .show(ctx, |ui| {
            ui.painter().rect_filled(ctx.screen_rect(), 0, Color32::from_black_alpha(96));
            ui.allocate_rect(ctx.screen_rect(), egui::Sense::click());
        });
    let mut close = false;
    let mut go = false;
    egui::Area::new(egui::Id::new("sensor_modal"))
        .order(egui::Order::Tooltip)
        .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(tk.surface)
                .stroke(Stroke::new(1.0_f32, tk.border2))
                .corner_radius(egui::CornerRadius::same(12))
                .inner_margin(egui::Margin::same(20))
                .show(ui, |ui| {
                    ui.set_max_width(320.0);
                    ui.label(egui::RichText::new("启用传感器").strong().color(tk.text));
                    ui.add_space(8.0);
                    ui.label(egui::RichText::new(body).size(12.0).color(tk.text2));
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if widgets::btn(ui, "取消", false, true).clicked() {
                            close = true;
                        }
                        if widgets::btn(ui, "继续", true, crate::monitor::driver_available()).clicked() {
                            go = true;
                        }
                    });
                });
        });
    if close || go {
        slow.lock().unwrap_or_else(|e| e.into_inner()).sensor_modal = false;
    }
    if go {
        sensor_enable_flow(ctx, slow);
    }
}