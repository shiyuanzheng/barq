//! A/V page: Dolby concentric breathing rings + profile pills + switch,
//! super-resolution guidance row (no fake toggle — Intel exposes no public
//! switch API), speaker denoise switch.
use super::super::actions;
use super::super::shell::profile_cn;
use super::super::state::*;
use super::super::theme::{anim, t};
use super::super::widgets::*;
use crate::media;
use eframe::egui::{self, Align2, Color32, FontId, Sense, Vec2};
use std::sync::{Arc, Mutex};

pub fn page(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let tk = t();
    let busy = is_busy(slow);
    panel(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("杜比音效").size(19.0).strong().color(tk.text));
                ui.add_space(2.0);
                ui.label(
                    egui::RichText::new(if snap.dolby_avail { "多种模式，提升听觉体验" } else { "本机未检测到 Dolby DAX 组件" })
                        .size(12.5)
                        .color(tk.text2),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if switch(ui, snap.dolby_on, snap.dolby_avail && !busy).clicked() {
                    actions::set_dolby(!snap.dolby_on, slow, ctx);
                }
            });
        });
        ui.add_space(8.0);
        let pills_w = 200.0;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                rings(ui, (ui.available_width() - pills_w - 24.0).max(240.0), snap.dolby_on, ctx);
            });
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_width(pills_w);
                ui.spacing_mut().item_spacing.y = 8.0;
                if snap.dolby_avail {
                    // real ProfileList only; canonical order first
                    let order = ["movie", "music", "game", "voice", "personalize"];
                    let mut shown: Vec<&str> = order
                        .iter()
                        .copied()
                        .filter(|k| snap.dolby_profiles.iter().any(|p| p == k))
                        .collect();
                    for p in &snap.dolby_profiles {
                        if !shown.contains(&p.as_str()) && shown.len() < 6 {
                            shown.push(p.as_str());
                        }
                    }
                    for k in shown {
                        if pill(ui, profile_cn(k), snap.dolby_profile == k, snap.dolby_on && !busy).clicked() {
                            actions::set_dolby_profile(k.to_string(), slow, ctx);
                        }
                    }
                } else {
                    ui.label(egui::RichText::new("安装 Dolby DAX 组件后可用").size(12.5).color(tk.muted));
                }
            });
        });
        if snap.dolby_avail {
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if btn(ui, "打开 Dolby Access（个性化调音）", false, true).clicked() {
                    media::open_dolby_access();
                }
                ui.label(egui::RichText::new("开关/切换会重启 Dolby 服务，声音中断约 2–4 秒").size(11.5).color(tk.muted));
            });
        }
    });
    ui.add_space(12.0);
    rows(ui, |ui| {
        row(ui, false, "超级分辨率", Some("由 Intel 显卡驱动提供（Video Super Resolution），无公开开关接口；在 Intel 控制中心「视频」页开启。"), |ui| {
            if snap.vsr_avail {
                if btn(ui, "打开 Intel 显卡控制中心", false, true).clicked() {
                    media::open_intel_graphics();
                }
            } else {
                row_val(ui, "本机不支持");
            }
        });
        row(ui, true, "扬声器降噪", Some("关闭系统音频增强，纯净人声播放，适合线上会议；切换会重启音频服务，声音中断约 1 秒。"), |ui| {
            if switch(ui, snap.denoise_on, !busy).clicked() {
                actions::set_denoise(!snap.denoise_on, slow, ctx);
            }
        });
    });
}

/// Concentric breathing rings; breathe only when Dolby is on + anim enabled.
fn rings(ui: &mut egui::Ui, w: f32, on: bool, ctx: &egui::Context) {
    let tk = t();
    let h = 240.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let breathe = if on && anim() {
        let t0 = ctx.input(|i| i.time) as f32;
        (t0 * std::f32::consts::TAU / 3.0).sin() * 0.018 + 1.0
    } else {
        1.0
    };
    let a = tk.accent;
    let mix = |f: u8| Color32::from_rgba_unmultiplied(a.r(), a.g(), a.b(), f);
    p.circle_filled(c, 112.0 * breathe, mix(if on { 18 } else { 8 }));
    p.circle_filled(c, 84.0 * breathe, mix(if on { 30 } else { 12 }));
    p.circle_filled(c, 56.0, if on { a } else { tk.panel2 });
    // music glyph
    p.text(
        c,
        Align2::CENTER_CENTER,
        "♪",
        FontId::new(34.0, egui::FontFamily::Proportional),
        if on {
            if super::super::theme::is_dark() { tk.bg } else { Color32::WHITE }
        } else {
            tk.muted
        },
    );
}