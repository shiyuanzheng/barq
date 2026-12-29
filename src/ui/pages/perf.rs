//! Performance page: gauge needle + radio pills (节能/智能/野兽), one-line
//! mode description, unplug-to-saving policy, temperature threshold, CPU
//! big chart + per-core bars, USB power row, geek overlay extra switch.
use super::super::actions;
use super::super::shell::mode_cn;
use super::super::state::*;
use super::super::theme::{anim, t};
use super::super::widgets::*;
use crate::events::{self, Level};
use crate::settings;
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Sense, Stroke, Vec2};
use std::sync::{Arc, Mutex};

pub fn page(ui: &mut egui::Ui, snap: &Snapshot, snap_arc: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let tk = t();
    let busy = is_busy(slow);
    panel(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("性能切换").size(19.0).strong().color(tk.text));
            help(ui, "与键盘 Fn+Q 双向同步；切换后 OSD 短暂提示。功耗上限为传感器实测值，读不到显示 —。");
        });
        ui.add_space(4.0);
        ui.label(egui::RichText::new("Fn+Q 快速切换").size(12.5).color(tk.text2));
        ui.add_space(12.0);
        // hero: gauge left, pills right
        let pills_w = 200.0;
        let gauge_w = (ui.available_width() - pills_w - 24.0).max(240.0);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                gauge(ui, gauge_w, snap, ctx);
            });
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_width(pills_w);
                ui.spacing_mut().item_spacing.y = 8.0;
                for (m, label) in [("saving", "节能模式"), ("intelligent", "智能模式"), ("performance", "野兽模式")] {
                    let selected = match snap.perf {
                        "geek" => m == "performance",
                        p => p == m,
                    };
                    if pill(ui, label, selected, !busy).clicked() {
                        actions::switch_mode(m, "ui", snap_arc, slow, ctx);
                    }
                }
            });
        });
        ui.add_space(8.0);
        let desc = match snap.perf {
            "saving" => "续航优先，风扇最安静",
            "intelligent" => "性能与噪声平衡，日常推荐",
            "performance" => "最大限度发挥性能，温度和噪声相应提高",
            "geek" => "野兽 + 全速散热叠加，性能最大化",
            _ => "模式读取失败",
        };
        ui.vertical_centered(|ui| {
            ui.label(egui::RichText::new(desc).size(13.0).color(tk.text2));
        });
    });
    ui.add_space(12.0);
    rows(ui, |ui| {
        row(ui, false, "拔电自动切节能", Some("拔掉电源时自动切到节能模式（policy），插回后恢复拔电前的模式并写日志。"), |ui| {
            let on = settings::get_bool("unplug_saving", false);
            if switch(ui, on, true).clicked() {
                settings::set_bool("unplug_saving", !on);
                events::log(Level::Info, "ui", format!("unplug-to-saving = {}", if !on { "on" } else { "off" }));
            }
        });
        row(ui, true, "全速散热叠加（极速）", Some("野兽模式基础上叠加 EnergyDrv 全速散热 IOCTL。噪音显著增大。"), |ui| {
            let on = snap.perf == "geek";
            let enabled = !busy && matches!(snap.perf, "performance" | "geek");
            if switch(ui, on, enabled).clicked() {
                actions::set_geek(!on, snap_arc, slow, ctx);
            }
        });
        row(ui, true, "温度告警阈值", Some("持续超过阈值时告警（OSD + 日志）。需启用传感器。"), |ui| {
            let cur = settings::get_u64("temp_threshold", 95);
            let opts = [80u64, 85, 90, 95, 100];
            let idx = opts.iter().position(|&o| o == cur).unwrap_or(3);
            if let Some(i) = seg(ui, &["80°", "85°", "90°", "95°", "100°"], idx, true) {
                settings::set_u64("temp_threshold", opts[i]);
                events::log(Level::Info, "ui", format!("temp threshold = {}°C", opts[i]));
            }
        });
        row(ui, true, "USB 常供电", Some("关机/睡眠时 USB 口是否继续供电（EnergyDrv）。"), |ui| {
            let idx = match snap.usb.as_str() {
                "off" => 0,
                "sleep" => 1,
                "always" => 2,
                _ => 0,
            };
            if let Some(i) = seg(ui, &["关闭", "睡眠供电", "始终供电"], idx, !busy && snap.usb != "?") {
                let m = ["off", "sleep", "always"][i];
                actions::set_usb(m, slow, ctx);
            }
        });
    });
    sect(ui, "CPU", "", "近 60 采样");
    panel(ui, |ui| {
        big_chart(ui, &snap.mon.cpu, 100.0, tk.mon_cpu, 110.0, "%");
    });
    ui.add_space(8.0);
    cores(ui, &snap.mon.cores, &snap.mon.core_kinds);
}

/// Semicircular gauge; needle angle springs toward the active mode.
fn gauge(ui: &mut egui::Ui, w: f32, snap: &Snapshot, ctx: &egui::Context) {
    let tk = t();
    let h = 200.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();
    let cx = rect.center().x;
    let cy = rect.bottom() - 44.0;
    let r = (w.min(320.0) / 2.0 - 20.0).min(120.0);
    // arc segments: saving (left), balanced (top), beast (right)
    let arc = |from: f32, to: f32, color: Color32| {
        let steps = 24;
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let a = std::f32::consts::PI + (from + (to - from) * i as f32 / steps as f32);
                pos2(cx + a.cos() * r, cy + a.sin() * r)
            })
            .collect();
        p.add(egui::Shape::line(pts, Stroke::new(14.0_f32, color)));
    };
    let seg_gap = 0.06;
    arc(0.10, std::f32::consts::FRAC_PI_3 - seg_gap, tk.panel2);
    arc(std::f32::consts::FRAC_PI_3 + seg_gap, std::f32::consts::PI * 2.0 / 3.0 - seg_gap, tk.track);
    arc(std::f32::consts::PI * 2.0 / 3.0 + seg_gap, std::f32::consts::PI - 0.10, tk.warn);
    // needle: -62° / 0° / +62° from vertical
    let target = match snap.perf {
        "saving" => -62.0f32,
        "intelligent" => 0.0,
        "performance" | "geek" => 62.0,
        _ => 0.0,
    };
    let angle = if anim() {
        ctx.animate_value_with_time(egui::Id::new("gauge_needle"), target, 0.7)
    } else {
        target
    };
    let rad = (angle - 90.0).to_radians();
    let tip = pos2(cx + rad.cos() * (r - 18.0), cy + rad.sin() * (r - 18.0));
    let base_l = pos2(cx + (rad + 2.4).cos() * 8.0, cy + (rad + 2.4).sin() * 8.0);
    let base_r = pos2(cx + (rad - 2.4).cos() * 8.0, cy + (rad - 2.4).sin() * 8.0);
    p.add(egui::Shape::convex_polygon(vec![tip, base_l, base_r], tk.warn, Stroke::NONE));
    p.circle_filled(pos2(cx, cy), 12.0, tk.surface);
    p.circle_stroke(pos2(cx, cy), 12.0, Stroke::new(3.5_f32, tk.warn));
    // label
    let pl1 = crate::monitor::pl1_watts();
    let label = if snap.perf == "geek" {
        "极速 · 全速散热".to_string()
    } else if pl1.is_finite() && matches!(snap.perf, "saving" | "intelligent" | "performance") {
        format!("{} · PL1 {:.0}W 实测", mode_cn(snap.perf), pl1)
    } else {
        format!("{} · 上限 —", mode_cn(snap.perf))
    };
    p.text(
        pos2(cx, rect.bottom() - 12.0),
        Align2::CENTER_CENTER,
        label,
        FontId::new(12.0, egui::FontFamily::Monospace),
        tk.text2,
    );
}