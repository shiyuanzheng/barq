//! Hardware inventory page: colored icon tiles + category + model + mono
//! spec line. Copy config / hide-show (mask instead of blur — egui has no
//! blur). Only real reads; missing values render "—".
use super::super::state::*;
use super::super::theme::t;
use super::super::widgets::*;
use crate::hwinfo;
use eframe::egui::{self, Align2, Color32, FontId, Sense, Stroke, Vec2};
use std::sync::{Arc, Mutex};

struct Item {
    cat: &'static str,
    model: String,
    spec: String,
    color: Color32,
    glyph: &'static str,
}

fn items(snap: &Snapshot) -> Vec<Item> {
    let tk = t();
    let hw = hwinfo::hw();
    let batt = hwinfo::battery();
    let dash = || "—".to_string();
    let mut v = vec![
        Item {
            cat: "处理器",
            model: if hw.cpu.is_empty() { dash() } else { hw.cpu.clone() },
            spec: if hw.cpu_spec.is_empty() { dash() } else { hw.cpu_spec.clone() },
            color: tk.accent_ink, glyph: "▦",
        },
        Item {
            cat: "内存",
            model: if hw.mem_model.is_empty() { dash() } else { hw.mem_model.clone() },
            spec: if hw.mem_spec.is_empty() { dash() } else { hw.mem_spec.clone() },
            color: tk.violet, glyph: "▤",
        },
    ];
    if hw.disks.is_empty() {
        v.push(Item { cat: "存储", model: dash(), spec: dash(), color: tk.warn, glyph: "▣" });
    }
    for (model, spec) in &hw.disks {
        v.push(Item { cat: "存储", model: model.clone(), spec: spec.clone(), color: tk.warn, glyph: "▣" });
    }
    v.push(Item {
        cat: "显卡",
        model: if hw.gpu.is_empty() { dash() } else { hw.gpu.clone() },
        spec: if hw.gpu_spec.is_empty() { dash() } else { hw.gpu_spec.clone() },
        color: tk.err, glyph: "▩",
    });
    v.push(Item {
        cat: "Wi-Fi",
        model: if hw.wifi.is_empty() { dash() } else { hw.wifi.clone() },
        spec: if hw.wifi_spec.is_empty() { dash() } else { hw.wifi_spec.clone() },
        color: tk.ok, glyph: "⌁",
    });
    let full = batt.full_mwh.map(|m| format!("满充 {:.1} Wh", m as f64 / 1000.0)).unwrap_or_else(|| "满充 —".into());
    let cycles = batt.cycles.map(|c| format!("循环 {c} 次")).unwrap_or_else(|| "循环 —".into());
    v.push(Item {
        cat: "电池",
        model: if batt.model.is_empty() { dash() } else { batt.model.clone() },
        spec: format!("{full} · {cycles}"),
        color: tk.ok, glyph: "▭",
    });
    v.push(Item {
        cat: "整机",
        model: if hw.machine.is_empty() { dash() } else { hw.machine.clone() },
        spec: if hw.bios.is_empty() { "BIOS —".into() } else { format!("BIOS {}", hw.bios) },
        color: tk.text2, glyph: "▢",
    });
    let _ = snap;
    v
}

pub fn page(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let tk = t();
    let hidden = slow.lock().unwrap_or_else(|e| e.into_inner()).hw_hidden;
    let list = items(snap);
    panel(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("本机配置").size(19.0).strong().color(tk.text));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ghost_btn(ui, if hidden { "◌" } else { "◉" }).on_hover_text(if hidden { "显示" } else { "隐藏" }).clicked() {
                    slow.lock().unwrap_or_else(|e| e.into_inner()).hw_hidden = !hidden;
                }
                if ghost_btn(ui, "⧉").on_hover_text("复制配置").clicked() {
                    let text = list
                        .iter()
                        .map(|it| format!("{}: {} · {}", it.cat, it.model, it.spec))
                        .collect::<Vec<_>>()
                        .join("\n");
                    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
                    match hwinfo::copy_text(&text) {
                        Ok(()) => toast(&mut g, "配置已复制", false),
                        Err(e) => toast(&mut g, e, true),
                    }
                    ctx.request_repaint();
                }
            });
        });
        ui.add_space(8.0);
        for (i, it) in list.iter().enumerate() {
            if i > 0 {
                let w = ui.available_width();
                let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 1.0), Sense::hover());
                ui.painter().hline(rect.x_range(), rect.center().y, Stroke::new(1.0_f32, tk.border));
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                // tile
                let (r, _) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
                let p = ui.painter();
                let fill = Color32::from_rgba_unmultiplied(it.color.r(), it.color.g(), it.color.b(), 36);
                p.rect_filled(r, 12, fill);
                p.text(r.center(), Align2::CENTER_CENTER, it.glyph, FontId::new(18.0, egui::FontFamily::Proportional), it.color);
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(egui::RichText::new(it.cat).size(12.5).color(tk.text2));
                    if hidden {
                        masked(ui, &it.model, 15.0);
                        masked(ui, &it.spec, 12.5);
                    } else {
                        ui.label(egui::RichText::new(&it.model).size(15.0).strong().color(tk.text));
                        ui.label(
                            egui::RichText::new(&it.spec)
                                .font(FontId::new(12.5, egui::FontFamily::Monospace))
                                .color(tk.text2),
                        );
                    }
                });
            });
            ui.add_space(8.0);
        }
        if !hwinfo::hw().ready {
            ui.add_space(4.0);
            ui.label(egui::RichText::new("硬件清单读取中…").size(11.5).color(tk.muted));
        }
    });
}

/// Privacy mask: solid rounded blocks sized like the text (egui has no blur).
fn masked(ui: &mut egui::Ui, text: &str, size: f32) {
    let tk = t();
    let font = FontId::new(size, egui::FontFamily::Proportional);
    let w = ui.fonts(|f| f.layout_no_wrap(text.to_string(), font.clone(), tk.text).size().x).min(ui.available_width());
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w.max(40.0), size + 6.0), Sense::hover());
    ui.painter().rect_filled(rect, 4, tk.panel2);
}