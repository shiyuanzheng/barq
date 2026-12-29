//! Tray flyout (primary entry): borderless panel above the tray icon,
//! left-click toggles, focus loss collapses. Mode buttons / CPU+temp / MEM /
//! charge care / saver / open main window / quit (two-step confirm).
use super::shell::charge_limit;
use super::state::Snapshot;
use super::theme;
use super::widgets::switch;
use crate::settings;
use crate::tray;
use eframe::egui::{self, Align2, Color32, FontId, Sense, Stroke, Vec2, ViewportBuilder, ViewportCommand, ViewportId};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Set by the tray thread on left-click: Some(true) = show; the UI
/// thread opens/closes the viewport accordingly.
static FLYOUT_REQ: Mutex<Option<bool>> = Mutex::new(None);
static QUIT_ARM: Mutex<Option<Instant>> = Mutex::new(None);
/// Unfocused-since timestamp for the collapse grace period.
static UNFOCUS: Mutex<Option<Instant>> = Mutex::new(None);

/// Tray-thread entry: toggle request + wake the UI.
pub fn toggle_from_tray_ctx() {
    if let Some(ctx) = tray::ctx_for_flyout() {
        toggle_from_tray(&ctx);
    }
}

pub fn toggle_from_tray(ctx: &egui::Context) {
    if !settings::get_bool("flyout", true) {
        // flyout disabled: left click opens the main window instead
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        ctx.request_repaint();
        return;
    }
    let mut g = FLYOUT_REQ.lock().unwrap_or_else(|e| e.into_inner());
    let cur = g.unwrap_or(false);
    *g = Some(!cur);
    drop(g);
    ctx.request_repaint();
}

pub fn draw(ctx: &egui::Context, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<super::state::Slow>>) {
    let req = *FLYOUT_REQ.lock().unwrap_or_else(|e| e.into_inner());
    let id = ViewportId::from_hash_of("tblite_flyout");
    if req != Some(true) {
        ctx.send_viewport_cmd_to(id, ViewportCommand::Visible(false));
        return;
    }
    let tk = theme::t();
    let (w, h) = (300.0, 332.0);
    // anchor above the tray: bottom-right of the monitor, taskbar allowance
    let screen = ctx.input(|i| i.viewport().monitor_size.unwrap_or(egui::vec2(1920.0, 1080.0)));
    let pos = egui::pos2(screen.x - w - 12.0, screen.y - h - 60.0);
    let mut close = false;
    let mut open_main = false;
    let mut quit = false;
    let snapshot = snap.lock().unwrap_or_else(|e| e.into_inner()).clone();
    // A freshly created viewport is unfocused until winit activates it; a
    // focus-loss close on the very first frame would kill it instantly.
    // Grace starts only after the window has been focused once (or after a
    // generous creation timeout for WMs that never give focus).
    static EVER_FOCUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    static CREATED_AT: Mutex<Option<Instant>> = Mutex::new(None);
    {
        let mut g = CREATED_AT.lock().unwrap_or_else(|e| e.into_inner());
        if g.is_none() {
            *g = Some(Instant::now());
            EVER_FOCUSED.store(false, Ordering::Relaxed);
        }
    }
    ctx.show_viewport_immediate(
        id,
        ViewportBuilder::default()
            .with_title("ThinkBook Lite")
            .with_inner_size([w, h])
            .with_position(pos)
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_resizable(false),
        |vctx, _class| {
            if vctx.input(|i| i.viewport().close_requested()) {
                close = true;
            }
            // focus loss collapses after a grace; only arm once the window
            // has actually held focus (or 3s after creation as a fallback)
            {
                let focused = vctx.input(|i| i.focused);
                if focused {
                    EVER_FOCUSED.store(true, Ordering::Relaxed);
                }
                let created = CREATED_AT.lock().unwrap_or_else(|e| e.into_inner()).unwrap_or_else(Instant::now);
                let may_close = EVER_FOCUSED.load(Ordering::Relaxed) || created.elapsed() > Duration::from_secs(3);
                let mut g = UNFOCUS.lock().unwrap_or_else(|e| e.into_inner());
                if focused || !may_close {
                    *g = None;
                    if !focused {
                        vctx.request_repaint_after(Duration::from_millis(200));
                    }
                } else {
                    match *g {
                        None => {
                            *g = Some(Instant::now());
                            vctx.request_repaint_after(Duration::from_millis(420));
                        }
                        Some(at) if at.elapsed() > Duration::from_millis(400) => close = true,
                        Some(_) => vctx.request_repaint_after(Duration::from_millis(120)),
                    }
                }
            }
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(tk.surface).corner_radius(egui::CornerRadius::same(12)).inner_margin(egui::Margin::same(14)).stroke(Stroke::new(1.0_f32, tk.border2)))
                .show(vctx, |ui| {
                    // header
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("ThinkBook Lite").size(13.5).strong().color(tk.text));
                        let ac = if snapshot.on_battery { "电池" } else { "AC" };
                        let batt = snapshot.battery.map(|b| format!("{b}%")).unwrap_or_else(|| "—".into());
                        ui.label(
                            egui::RichText::new(format!("{} · {ac} · {batt}", super::shell::mode_cn(snapshot.perf)))
                                .font(FontId::new(11.0, egui::FontFamily::Monospace))
                                .color(tk.text2),
                        );
                    });
                    ui.add_space(8.0);
                    // mode grid
                    let gap = 8.0;
                    let bw = (ui.available_width() - gap * 2.0) / 3.0;
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        for (i, (m, label)) in [("saving", "节能"), ("intelligent", "均衡"), ("performance", "野兽")].iter().enumerate() {
                            let active = match snapshot.perf {
                                "geek" => *m == "performance",
                                p => p == *m,
                            };
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(bw, 40.0), Sense::hover());
                            let resp = ui.interact(rect, egui::Id::new(("flymode", i)), Sense::click());
                            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                            let p = ui.painter();
                            p.rect_filled(rect, 9, if active { tk.accent_soft } else { tk.inset });
                            p.rect_stroke(rect, 9.0, Stroke::new(1.0_f32, if active { tk.accent } else if resp.hovered() { tk.border2 } else { tk.border }), egui::StrokeKind::Inside);
                            p.text(rect.center(), Align2::CENTER_CENTER, *label, egui::TextStyle::Button.resolve(ui.style()), if active { tk.accent_ink } else { tk.text2 });
                            if resp.clicked() {
                                tray::MODE_REQ_SRC.store(1, Ordering::Relaxed);
                                tray::MODE_REQ.store(i + 1, Ordering::Relaxed);
                                vctx.request_repaint();
                            }
                        }
                    });
                    ui.add_space(8.0);
                    let m = &snapshot.mon;
                    let kv = |ui: &mut egui::Ui, k: &str, v: String, warn: bool| {
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(k).size(12.5).color(tk.text2));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.label(egui::RichText::new(v).font(FontId::new(12.0, egui::FontFamily::Monospace)).color(if warn { tk.warn } else { tk.text }));
                            });
                        });
                        ui.add_space(8.0);
                    };
                    let temp = if m.temp_c.is_finite() { format!("{:.0}°C", m.temp_c) } else { "—".into() };
                    kv(ui, "CPU / 温度", format!("{}% · {temp}", m.cards.cpu_big), false);
                    let mem_pct = m.mem.last().copied().unwrap_or(f32::NAN);
                    let mem_warn = mem_pct.is_finite() && mem_pct >= settings::get_u64("mem_threshold", 92) as f32;
                    kv(ui, "内存", format!("{} · {:.0}%", m.cards.mem_big, if mem_pct.is_finite() { mem_pct } else { 0.0 }), mem_warn);
                    let limit = charge_limit(&snapshot.charge);
                    kv(ui, &format!("充电养护{}", limit.map(|l| format!("（上限 {l}%）")).unwrap_or_default()), if snapshot.charge == "conservation" { "on".into() } else { "off".into() }, false);
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new("智能续航").size(12.5).color(tk.text2));
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if switch(ui, snapshot.saver_on, !super::state::is_busy(slow)).clicked() {
                                super::actions::set_saver(!snapshot.saver_on, None, snap, slow, vctx);
                            }
                        });
                    });
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        let open = egui::Button::new(egui::RichText::new("打开主窗口").size(13.0).color(tk.text))
                            .fill(tk.panel2)
                            .stroke(Stroke::new(1.0_f32, tk.border2))
                            .corner_radius(egui::CornerRadius::same(8))
                            .min_size(Vec2::new(170.0, 32.0));
                        if ui.add(open).clicked() {
                            open_main = true;
                        }
                        let armed = QUIT_ARM.lock().unwrap_or_else(|e| e.into_inner()).map(|at| at.elapsed() < Duration::from_secs(4)).unwrap_or(false);
                        let quit_label = if armed { "确认退出？" } else { "退出…" };
                        let qb = egui::Button::new(egui::RichText::new(quit_label).size(13.0).color(if armed { Color32::WHITE } else { tk.text2 }))
                            .fill(if armed { tk.err } else { tk.panel2 })
                            .stroke(Stroke::new(1.0_f32, if armed { tk.err } else { tk.border2 }))
                            .corner_radius(egui::CornerRadius::same(8))
                            .min_size(Vec2::new(80.0, 32.0));
                        if ui.add(qb).clicked() {
                            if armed {
                                quit = true;
                            } else {
                                *QUIT_ARM.lock().unwrap_or_else(|e| e.into_inner()) = Some(Instant::now());
                                vctx.request_repaint_after(Duration::from_secs(4));
                            }
                        }
                    });
                });
        },
    );
    if open_main {
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        close = true;
    }
    if close {
        *FLYOUT_REQ.lock().unwrap_or_else(|e| e.into_inner()) = Some(false);
        *QUIT_ARM.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *UNFOCUS.lock().unwrap_or_else(|e| e.into_inner()) = None;
        *CREATED_AT.lock().unwrap_or_else(|e| e.into_inner()) = None;
        ctx.send_viewport_cmd_to(id, ViewportCommand::Visible(false));
    }
    if quit {
        crate::events::log(crate::events::Level::Warn, "tray", "quit requested (daemon stops)");
        std::process::exit(0);
    }
}