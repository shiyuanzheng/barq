//! Power & battery page: big battery outline with fill + conservation tick,
//! AC state, charge-mode pills (real driver capability: 养护60/常规100/快充),
//! charge-to-full-once, flip-to-boot, health facts (real reads only),
//! 24h usage trend from our own samples, smart saver row.
use super::super::actions;
use super::super::shell::charge_limit;
use super::super::state::*;
use super::super::theme::{anim, t};
use super::super::widgets::*;
use crate::saver;
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, Vec2};
use std::sync::{Arc, Mutex};

pub fn page(ui: &mut egui::Ui, snap: &Snapshot, snap_arc: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let tk = t();
    let busy = is_busy(slow);
    let batt = crate::hwinfo::battery();
    panel(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("电源与电池").size(19.0).strong().color(tk.text));
                ui.add_space(2.0);
                let model = if batt.model.is_empty() { "—".to_string() } else { batt.model.clone() };
                let full = batt.full_mwh.map(|m| format!("{:.1} Wh", m as f64 / 1000.0)).unwrap_or_else(|| "—".into());
                let cycles = batt.cycles.map(|c| c.to_string()).unwrap_or_else(|| "—".into());
                ui.label(
                    egui::RichText::new(format!("{model} · 满充容量 {full} · 循环 {cycles} 次"))
                        .size(12.5)
                        .color(tk.text2),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let (txt, color) = if snap.on_battery { ("电池供电", tk.warn) } else { ("AC 供电中", tk.ok) };
                ui.label(egui::RichText::new(txt).font(FontId::new(12.0, egui::FontFamily::Monospace)).color(color));
            });
        });
        ui.add_space(20.0);
        // battery viz + big percent
        ui.horizontal(|ui| {
            battery_viz(ui, snap, ctx);
            ui.add_space(24.0);
            ui.vertical(|ui| {
                let pct = snap.battery.map(|p| format!("{p}%")).unwrap_or_else(|| "—".into());
                ui.label(egui::RichText::new(pct).font(FontId::new(42.0, egui::FontFamily::Monospace)).color(tk.text));
                ui.add_space(2.0);
                let limit = charge_limit(&snap.charge);
                let sub = match (snap.on_battery, limit) {
                    (true, _) => "电池供电".to_string(),
                    (false, Some(l)) if l < 100 => format!("电源供电 · 充电至 {l}% 停止"),
                    (false, _) => "电源供电".to_string(),
                };
                ui.label(egui::RichText::new(sub).size(12.5).color(tk.text2));
                if saver::full_once_active() {
                    ui.add_space(4.0);
                    ui.label(egui::RichText::new("临时充满进行中，充满后自动恢复上限").size(11.5).color(tk.accent_ink));
                }
            });
        });
        ui.add_space(16.0);
        // rows left, charge pills right
        let pills_w = 200.0;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                let w = (ui.available_width() - pills_w - 24.0).max(260.0);
                ui.set_width(w);
                rows(ui, |ui| {
                    row(ui, false, "临时充满一次", Some("切到常规充电直至 100%，充满后自动恢复原上限（policy 写日志）。"), |ui| {
                        let enabled = !busy && !snap.on_battery && snap.charge == "conservation" && !saver::full_once_active();
                        if btn(ui, "开始", false, enabled).clicked() {
                            actions::full_once(&snap.charge, slow, ctx);
                        }
                    });
                    row(ui, true, "开盖开机", Some("UEFI 设置，重启后生效；读写需管理员。"), |ui| {
                        match snap.flip {
                            Some(on) => {
                                if switch(ui, on, !busy).clicked() {
                                    actions::set_flip(!on, slow, ctx);
                                }
                            }
                            None => {
                                row_val(ui, "需提权");
                                switch(ui, false, false);
                            }
                        }
                    });
                    row(ui, true, "智能续航", Some("切换电源计划并限制后台处理器状态。"), |ui| {
                        if snap.saver_on {
                            row_val(ui, if snap.saver_mode == "extreme" { "极致" } else { "均衡" });
                        }
                        if switch(ui, snap.saver_on, !busy).clicked() {
                            actions::set_saver(!snap.saver_on, None, snap_arc, slow, ctx);
                        }
                    });
                });
            });
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_width(pills_w);
                ui.spacing_mut().item_spacing.y = 8.0;
                for (m, label) in [("conservation", "养护 60%"), ("normal", "常规 100%"), ("rapid", "智能快充")] {
                    if pill(ui, label, snap.charge == m, !busy && snap.charge != "?").clicked() {
                        actions::set_charge(m, slow, ctx);
                    }
                }
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new("本机支持档位；养护实际维持 55–60%")
                        .size(11.0)
                        .color(tk.muted),
                );
            });
        });
    });
    // health facts
    ui.add_space(12.0);
    rows(ui, |ui| {
        row(ui, false, "设计容量", Some("本机 WMI BatteryStaticData 读取失败，无设计容量来源；不做估算。"), |ui| {
            let v = batt.design_mwh.map(|m| format!("{:.1} Wh", m as f64 / 1000.0)).unwrap_or_else(|| "—".into());
            row_val(ui, &v);
        });
        row(ui, true, "健康度", Some("健康度 = 满充容量 / 设计容量；设计容量读不到，无法计算。"), |ui| {
            let v = match (batt.full_mwh, batt.design_mwh) {
                (Some(f), Some(d)) if d > 0 => format!("{:.0}%", f as f64 / d as f64 * 100.0),
                _ => "—".into(),
            };
            row_val(ui, &v);
        });
        row(ui, true, "电源计划", None, |ui| {
            row_val(ui, if snap.plan.is_empty() { "读取中…" } else { &snap.plan });
        });
    });
    // 24h trend
    let span = crate::history::span_minutes();
    let range = if span >= 24 * 60 {
        "近 24h".to_string()
    } else if span > 0 {
        format!("自记录起 {} 分钟", span)
    } else {
        "记录中…".to_string()
    };
    sect(ui, "用电统计", "电量趋势 · 真实采样", &range);
    panel(ui, |ui| {
        if snap.mon.batt_hist.len() >= 2 {
            big_chart(ui, &snap.mon.batt_hist, 100.0, tk.ok, 110.0, "%");
        } else {
            ui.set_min_height(80.0);
            ui.vertical_centered(|ui| {
                ui.add_space(28.0);
                ui.label(egui::RichText::new("采样积累中（每分钟一点，重启不丢失）").size(12.5).color(tk.muted));
            });
        }
    });
}

/// Battery outline: shell + fill (shimmer while charging) + limit tick.
fn battery_viz(ui: &mut egui::Ui, snap: &Snapshot, ctx: &egui::Context) {
    let tk = t();
    let w = 230.0;
    let h = 110.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w + 16.0, h), Sense::hover());
    let p = ui.painter();
    let shell = Rect::from_min_size(pos2(rect.left(), rect.top() + 8.0), Vec2::new(w, 90.0));
    p.rect_stroke(shell, 14.0, Stroke::new(2.5_f32, tk.border2), egui::StrokeKind::Inside);
    // nub
    let nub = Rect::from_min_size(pos2(shell.right() + 3.0, shell.center().y - 16.0), Vec2::new(7.0, 32.0));
    p.rect_filled(nub, egui::CornerRadius { nw: 0, ne: 5, sw: 0, se: 5 }, tk.border2);
    // fill
    let pct = snap.battery.unwrap_or(0) as f32 / 100.0;
    let inner = shell.shrink(6.0);
    let fill_w = inner.width() * pct.clamp(0.0, 1.0);
    if fill_w > 2.0 {
        let fill = Rect::from_min_size(inner.min, Vec2::new(fill_w, inner.height()));
        let color = if snap.battery.map(|b| b <= 20).unwrap_or(false) { tk.err } else { tk.ok };
        p.rect_filled(fill, 9.0, color);
        // shimmer while charging on AC below limit
        let charging = !snap.on_battery
            && snap.battery.zip(charge_limit(&snap.charge)).map(|(b, l)| b < l).unwrap_or(false);
        if charging && anim() {
            let t0 = ctx.input(|i| i.time) as f32;
            let phase = (t0 * 0.4) % 1.4 - 0.2;
            let band_x = fill.left() + fill.width() * phase;
            let band = Rect::from_min_max(
                pos2(band_x.max(fill.left()), fill.top()),
                pos2((band_x + 26.0).min(fill.right()), fill.bottom()),
            );
            if band.width() > 0.0 {
                let clip = p.with_clip_rect(fill);
                clip.rect_filled(band, 0.0, Color32::from_white_alpha(38));
            }
        }
    }
    // conservation tick
    if let Some(l) = charge_limit(&snap.charge) {
        if l < 100 {
            let x = inner.left() + inner.width() * l as f32 / 100.0;
            p.vline(x, (shell.top() - 6.0)..=(shell.bottom() + 6.0), Stroke::new(2.0_f32, tk.warn));
            p.text(
                pos2(x, shell.top() - 14.0),
                Align2::CENTER_CENTER,
                format!("养护 {l}%"),
                FontId::new(10.0, egui::FontFamily::Monospace),
                tk.warn,
            );
        }
    }
}