//! Network page: recovery hero (laptop → Wi-Fi → globe dotted animation),
//! recovery switch + count, six-item diagnostic checklist with per-item
//! spinner → check, actionable fixes on failures, speed test.
use super::super::actions;
use super::super::state::*;
use super::super::theme::{anim, t};
use super::super::widgets::*;
use eframe::egui::{self, Align2, Color32, FontId, Sense, Stroke, Vec2};
use std::sync::{Arc, Mutex};

pub fn page(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let tk = t();
    // ---- recovery hero ----
    panel(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("断网恢复").size(19.0).strong().color(tk.text));
                ui.add_space(2.0);
                ui.label(egui::RichText::new("智能检测，断开时快速恢复").size(12.5).color(tk.text2));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if switch(ui, snap.net_monitor, true).clicked() {
                    actions::toggle_net_monitor(!snap.net_monitor, ctx);
                }
            });
        });
        net_hero(ui, snap.net_monitor, ctx);
        ui.vertical_centered(|ui| {
            ui.label(
                egui::RichText::new(format!("已恢复 {} 次 · {}", snap.repair_count, if snap.net_monitor { "监测运行中（30s）" } else { "监测已关闭" }))
                    .size(13.0)
                    .color(tk.text2),
            );
        });
    });
    ui.add_space(12.0);
    // ---- diagnostics ----
    panel(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("网络诊断").size(19.0).strong().color(tk.text));
                ui.add_space(2.0);
                ui.label(egui::RichText::new("检测连接状态，发现问题并尝试修复").size(12.5).color(tk.text2));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (diag_running, speed_running) = {
                    let g = slow.lock().unwrap_or_else(|e| e.into_inner());
                    (g.diag_running, g.speed_running)
                };
                if btn(ui, if diag_running { "诊断中…" } else { "开始诊断" }, true, !diag_running).clicked() {
                    actions::start_diag(ctx, slow);
                }
                if btn(ui, if speed_running { "测速中…" } else { "测速" }, false, !speed_running).clicked() {
                    actions::start_speedtest(ctx, slow);
                }
            });
        });
        ui.add_space(12.0);
        let (diag, diag_running, speed, busy) = {
            let g = slow.lock().unwrap_or_else(|e| e.into_inner());
            (g.diag.clone(), g.diag_running, g.speed.clone(), g.busy.is_some())
        };
        const ITEMS: [&str; 6] = ["网络硬件", "路由器", "IP地址", "本地配置安全", "网络代理", "上网流畅度"];
        // progressive reveal: rows appear one by one while running
        let shown = if diag_running {
            let n = ((ctx.animate_value_with_time(egui::Id::new("diag_reveal"), 6.0, 2.4)) as usize).min(6);
            ctx.request_repaint_after(std::time::Duration::from_millis(120));
            n
        } else {
            6
        };
        for (i, name) in ITEMS.iter().enumerate() {
            let result = diag.as_ref().and_then(|d| d.get(i)).cloned();
            let state = if diag_running && i >= shown {
                0 // pending
            } else if diag_running {
                1 // running
            } else if let Some((_, _, ok)) = &result {
                if *ok { 2 } else { 3 }
            } else {
                0
            };
            diag_row(ui, i, name, result.as_ref().map(|(_, d, _)| d.as_str()).unwrap_or(""), state, ctx);
            // actionable fix on failure
            if state == 3 {
                ui.horizontal(|ui| {
                    ui.add_space(46.0);
                    let fix = match i {
                        1 | 2 | 5 => Some(("刷新 DNS / 重新获取 IP", 0)),
                        3 => Some(("打开 hosts 文件", 1)),
                        4 => Some(("打开系统代理设置", 2)),
                        _ => None,
                    };
                    if let Some((label, kind)) = fix {
                        if btn(ui, label, false, !busy || kind > 0).clicked() {
                            match kind {
                                0 => {
                                    if need_admin(slow, ctx) && claim_busy(slow, "正在深度修复…") {
                                        actions::start_deep_repair(ctx, slow);
                                    }
                                }
                                1 => {
                                    let _ = std::process::Command::new("notepad")
                                        .arg(r"C:\Windows\System32\drivers\etc\hosts")
                                        .spawn();
                                }
                                _ => {
                                    let _ = std::process::Command::new("cmd")
                                        .args(["/c", "start", "ms-settings:network-proxy"])
                                        .spawn();
                                }
                            }
                        }
                    }
                });
                ui.add_space(6.0);
            }
        }
        // 7th row: auto-repair status note (kept from the legacy diag)
        if let Some(d) = &diag {
            if let Some((_, detail, ok)) = d.get(6) {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.add_space(46.0);
                    ui.label(
                        egui::RichText::new(format!("自动修复：{detail}"))
                            .size(11.5)
                            .color(if *ok { tk.muted } else { tk.warn }),
                    );
                });
            }
        }
        if let Some(s) = &speed {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(s).font(FontId::new(12.0, egui::FontFamily::Monospace)).color(tk.accent_ink));
        }
        if !diag_running && diag.is_some() {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if btn(ui, "深度修复（重置 Winsock/TCP-IP）", false, !busy).clicked()
                    && need_admin(slow, ctx)
                    && claim_busy(slow, "正在深度修复…")
                {
                    actions::start_deep_repair(ctx, slow);
                }
                ui.label(egui::RichText::new("完成后建议重启").size(11.5).color(tk.muted));
            });
        }
    });
}

fn diag_row(ui: &mut egui::Ui, i: usize, name: &str, detail: &str, state: u8, ctx: &egui::Context) {
    let tk = t();
    if i > 0 {
        let w = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
        ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0_f32, tk.border));
    }
    ui.horizontal(|ui| {
        ui.set_min_height(44.0);
        ui.spacing_mut().item_spacing.x = 12.0;
        // icon tile
        let (r, _) = ui.allocate_exact_size(Vec2::splat(30.0), Sense::hover());
        let p = ui.painter();
        let fill = Color32::from_rgba_unmultiplied(tk.accent.r(), tk.accent.g(), tk.accent.b(), 30);
        p.rect_filled(r, 9, fill);
        let glyph = ["▣", "⌁", "◎", "⛨", "⌗", "◐"][i];
        p.text(r.center(), Align2::CENTER_CENTER, glyph, FontId::new(14.0, egui::FontFamily::Proportional), tk.accent_ink);
        ui.label(egui::RichText::new(name).size(13.5).color(tk.text));
        ui.label(egui::RichText::new(detail).size(12.5).color(tk.text2));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let (sr, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
            let sp = ui.painter();
            let c = sr.center();
            match state {
                1 => {
                    // spinner arc
                    let t0 = ctx.input(|i| i.time) as f32;
                    let a = t0 * 6.0;
                    let pts: Vec<egui::Pos2> = (0..=10)
                        .map(|k| {
                            let ang = a + k as f32 * 0.45;
                            pos2(c.x + ang.cos() * 8.0, c.y + ang.sin() * 8.0)
                        })
                        .collect();
                    sp.add(egui::Shape::line(pts, Stroke::new(2.0_f32, tk.accent)));
                }
                2 => {
                    sp.circle_filled(c, 9.0, tk.ok);
                    sp.line_segment([pos2(c.x - 4.0, c.y), pos2(c.x - 1.0, c.y + 3.0)], Stroke::new(2.0_f32, Color32::WHITE));
                    sp.line_segment([pos2(c.x - 1.0, c.y + 3.0), pos2(c.x + 4.0, c.y - 3.0)], Stroke::new(2.0_f32, Color32::WHITE));
                }
                3 => {
                    sp.circle_filled(c, 9.0, tk.err);
                    sp.text(c, Align2::CENTER_CENTER, "!", FontId::new(12.0, egui::FontFamily::Monospace), Color32::WHITE);
                }
                _ => {
                    sp.circle_stroke(c, 8.0, Stroke::new(1.5_f32, tk.border2));
                }
            }
        });
    });
}

/// Laptop → dotted arc → Wi-Fi → globe. Dots pulse only when armed+anim.
fn net_hero(ui: &mut egui::Ui, armed: bool, ctx: &egui::Context) {
    let tk = t();
    let w = ui.available_width().min(520.0);
    let h = 150.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), h), Sense::hover());
    let p = ui.painter();
    let ox = rect.center().x - w / 2.0;
    let oy = rect.top();
    let at = |x: f32, y: f32| pos2(ox + x * w / 520.0, oy + y * h / 170.0);
    let accent = tk.accent_ink;
    let dim = Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 140);
    // laptop
    let screen = egui::Rect::from_min_max(at(52.0, 78.0), at(156.0, 144.0));
    p.rect_stroke(screen, 7.0, Stroke::new(2.5_f32, dim), egui::StrokeKind::Inside);
    let inner = egui::Rect::from_min_max(at(63.0, 89.0), at(145.0, 133.0));
    p.rect_filled(inner, 4.0, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 26));
    p.line_segment([at(42.0, 152.0), at(166.0, 152.0)], Stroke::new(3.0_f32, dim));
    // dotted arc laptop → wifi
    let phase = if armed && anim() {
        let t0 = ctx.input(|i| i.time) as f32;
        (t0 * 0.8) % 1.0
    } else {
        0.0
    };
    for k in 0..12 {
        let f = (k as f32 + phase) / 12.0;
        if f > 1.0 { continue; }
        // quadratic bezier (170,96) (255,30) (322,58)
        let q = |p0: f32, p1: f32, p2: f32| (1.0 - f) * (1.0 - f) * p0 + 2.0 * (1.0 - f) * f * p1 + f * f * p2;
        let pos = at(q(170.0, 255.0, 322.0), q(96.0, 30.0, 58.0));
        let alpha = if armed { 200 } else { 70 };
        p.circle_filled(pos, 2.2, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), alpha));
    }
    // wifi arcs
    let wifi_c = at(331.0, 84.0);
    for (r, lw) in [(44.0f32, 5.0f32), (27.0, 5.0)] {
        let rr = r * w / 520.0;
        let pts: Vec<egui::Pos2> = (0..=12)
            .map(|k| {
                let a = std::f32::consts::PI * 1.25 + k as f32 * std::f32::consts::PI * 0.5 / 12.0;
                pos2(wifi_c.x + a.cos() * rr, wifi_c.y + a.sin() * rr)
            })
            .collect();
        p.add(egui::Shape::line(pts, Stroke::new(lw, dim)));
    }
    p.circle_filled(wifi_c, 5.0, dim);
    // globe
    let g = at(448.0, 104.0);
    let gr = 42.0 * w / 520.0;
    p.circle_filled(g, gr, Color32::from_rgba_unmultiplied(accent.r(), accent.g(), accent.b(), 30));
    // tilted orbit ellipse
    let pts: Vec<egui::Pos2> = (0..=32)
        .map(|k| {
            let a = k as f32 * std::f32::consts::TAU / 32.0;
            let (ex, ey) = (a.cos() * gr * 1.38, a.sin() * gr * 0.4);
            let rot = -18.0f32.to_radians();
            pos2(g.x + ex * rot.cos() - ey * rot.sin(), g.y + ex * rot.sin() + ey * rot.cos())
        })
        .collect();
    p.add(egui::Shape::closed_line(pts, Stroke::new(2.0_f32, dim)));
}