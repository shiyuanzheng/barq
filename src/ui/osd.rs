//! OSD: borderless always-on-top pill, ~1.5s, reports changes only (mode
//! switches from any source, sustained threshold alerts). Immediate-mode
//! egui viewport; hidden = zero rendering.
use super::theme;
use eframe::egui::{self, Align2, FontId, ViewportBuilder, ViewportCommand, ViewportId};
use std::sync::Mutex;
use std::time::{Duration, Instant};

struct OsdState {
    title: String,
    sub: String,
    glyph: String,
    until: Instant,
}

static OSD: Mutex<Option<OsdState>> = Mutex::new(None);

/// Queue an OSD (any thread). Respects the user's OSD switch for mode
/// changes; alerts have their own switch checked by the caller.
pub fn show(title: impl Into<String>, sub: impl Into<String>, glyph: impl Into<String>) {
    *OSD.lock().unwrap_or_else(|e| e.into_inner()) = Some(OsdState {
        title: title.into(),
        sub: sub.into(),
        glyph: glyph.into(),
        until: Instant::now() + Duration::from_millis(1500),
    });
}

/// Whether an OSD is waiting to be shown/expired (sampler uses this to wake
/// rendering while the main window is hidden).
pub fn pending() -> bool {
    OSD.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|s| s.until > Instant::now()).unwrap_or(false)
}

pub fn show_mode(mode: &str, ac: bool) {
    if !crate::settings::get_bool("osd", true) {
        return;
    }
    let (name, glyph) = match mode {
        "saving" => ("节能模式", "节"),
        "intelligent" => ("均衡模式", "衡"),
        "performance" => ("野兽模式", "兽"),
        "geek" => ("极速模式", "极"),
        _ => return,
    };
    let pl1 = crate::monitor::pl1_watts();
    let power = if pl1.is_finite() { format!("PL1 {:.0}W 实测", pl1) } else { "功耗上限 —".to_string() };
    let acs = if ac { "AC 接入" } else { "电池供电" };
    show(name, format!("{power} · {acs}"), glyph);
}

/// Render pass from App::update. Manages its own viewport.
pub fn draw(ctx: &egui::Context) {
    let st = {
        let mut g = OSD.lock().unwrap_or_else(|e| e.into_inner());
        match g.as_ref() {
            Some(s) if s.until > Instant::now() => Some((s.title.clone(), s.sub.clone(), s.glyph.clone(), s.until)),
            Some(_) => {
                *g = None;
                None
            }
            None => None,
        }
    };
    let id = ViewportId::from_hash_of("tblite_osd");
    match st {
        None => {
            ctx.send_viewport_cmd_to(id, ViewportCommand::Visible(false));
        }
        Some((title, sub, glyph, until)) => {
            let tk = theme::t();
            // position: bottom-center of the primary monitor work area
            let screen = ctx.input(|i| i.viewport().monitor_size.unwrap_or(egui::vec2(1920.0, 1080.0)));
            let (w, h) = (320.0, 64.0);
            let pos = egui::pos2((screen.x - w) / 2.0, screen.y - h - 88.0);
            ctx.show_viewport_immediate(
                id,
                ViewportBuilder::default()
                    .with_title("ThinkBook Lite OSD")
                    .with_inner_size([w, h])
                    .with_position(pos)
                    .with_decorations(false)
                    .with_always_on_top()
                    .with_taskbar(false)
                    .with_resizable(false)
                    .with_mouse_passthrough(true)
                    .with_active(false),
                |vctx, _class| {
                    if vctx.input(|i| i.viewport().close_requested()) {
                        *OSD.lock().unwrap_or_else(|e| e.into_inner()) = None;
                    }
                    egui::CentralPanel::default()
                        .frame(egui::Frame::new().fill(tk.surface).corner_radius(egui::CornerRadius::same(12)).inner_margin(egui::Margin::symmetric(16, 12)).stroke(egui::Stroke::new(1.0_f32, tk.border2)))
                        .show(vctx, |ui| {
                            ui.horizontal(|ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                let (r, _) = ui.allocate_exact_size(egui::Vec2::splat(34.0), egui::Sense::hover());
                                ui.painter().rect_filled(r, 9.0, tk.accent_soft);
                                ui.painter().text(r.center(), Align2::CENTER_CENTER, &glyph, FontId::new(15.0, egui::FontFamily::Proportional), tk.accent_ink);
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.label(egui::RichText::new(&title).size(14.0).strong().color(tk.text));
                                    ui.label(egui::RichText::new(&sub).size(11.5).color(tk.text2));
                                });
                            });
                        });
                    vctx.request_repaint_after(until.saturating_duration_since(Instant::now()));
                },
            );
            ctx.request_repaint_after(until.saturating_duration_since(Instant::now()) + Duration::from_millis(30));
        }
    }
}