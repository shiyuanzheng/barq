//! Cleanup page: donut of category shares + total, scan → check → recycle.
//! Delete button disabled until something is checked; nothing is ever
//! deleted silently, everything goes to the Recycle Bin (recoverable).
use super::super::state::*;
use super::super::theme::t;
use super::super::widgets::*;
use crate::clean::{self, CleanCat};
use crate::events::{self, Level};
use eframe::egui::{self, Align2, Color32, FontId, Sense, Stroke, Vec2};
use std::sync::{Arc, Mutex};

pub fn start_scan(slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        if g.clean_scanning {
            return;
        }
        g.clean_scanning = true;
        g.clean_scan = None;
        g.clean_selected.clear();
    }
    events::log(Level::Info, "ui", "cleanup scan started");
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let cats = clean::scan(1);
        let total: u64 = cats.iter().map(|c| c.bytes).sum();
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.clean_selected = vec![false; cats.len()];
        g.clean_scan = Some(cats);
        g.clean_scanning = false;
        events::log(Level::Ok, "ui", format!("cleanup scan: {} found", clean::fmt_size(total)));
        drop(g);
        c2.request_repaint();
    });
    ctx.request_repaint();
}

fn start_recycle(slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let (paths, n_cats, bytes) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        let Some(cats) = &g.clean_scan else { return };
        let mut paths = Vec::new();
        let mut n = 0;
        let mut bytes = 0u64;
        for (i, c) in cats.iter().enumerate() {
            if g.clean_selected.get(i).copied().unwrap_or(false) {
                paths.extend(c.paths.iter().cloned());
                n += 1;
                bytes += c.bytes;
            }
        }
        (paths, n, bytes)
    };
    if paths.is_empty() {
        return;
    }
    if !claim_busy(slow, "正在删除到回收站…") {
        return;
    }
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let (ok, fail) = clean::recycle(&paths);
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        g.busy_at = None;
        // drop recycled paths from the inventory; rescan for exact sizes
        if let Some(cats) = g.clean_scan.as_mut() {
            for c in cats.iter_mut() {
                c.paths.retain(|p| p.exists());
                if c.paths.is_empty() {
                    c.bytes = 0;
                    c.count = 0;
                }
            }
        }
        g.clean_selected = vec![false; g.clean_scan.as_ref().map(|c| c.len()).unwrap_or(0)];
        events::log(
            if fail == 0 { Level::Ok } else { Level::Warn },
            "ui",
            format!("cleanup: {n_cats} categories, {ok} items → recycle bin ({})", clean::fmt_size(bytes)),
        );
        let msg = if fail == 0 {
            format!("已删除 {ok} 项到回收站（约 {}），可恢复", clean::fmt_size(bytes))
        } else {
            format!("已删除 {ok} 项，{fail} 项失败（占用中或权限不足）")
        };
        toast(&mut g, msg, fail > 0);
        drop(g);
        c2.request_repaint();
    });
    ctx.request_repaint();
}

pub fn page(ui: &mut egui::Ui, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let tk = t();
    let (scan, selected, scanning, busy) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (g.clean_scan.clone(), g.clean_selected.clone(), g.clean_scanning, g.busy.is_some())
    };
    panel(ui, |ui| {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(egui::RichText::new("清理").size(19.0).strong().color(tk.text));
                ui.add_space(2.0);
                ui.label(egui::RichText::new("扫描后勾选，删除到回收站").size(12.5).color(tk.text2));
            });
            help(ui, "不会静默删除；回收站中的文件可恢复。跳过 1 天内与占用中的文件；不触碰个人文档。");
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if btn(ui, if scanning { "扫描中…" } else { "开始扫描" }, true, !scanning && !busy).clicked() {
                    start_scan(slow, ctx);
                }
            });
        });
        ui.add_space(16.0);
        let donut_w = 220.0;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                donut(ui, donut_w, scan.as_deref(), scanning);
            });
            ui.add_space(20.0);
            ui.vertical(|ui| {
                let w = (ui.available_width() - 8.0).max(240.0);
                ui.set_width(w);
                match &scan {
                    None => {
                        rows(ui, |ui| {
                            row(ui, false, if scanning { "扫描中…" } else { "尚未扫描" }, None, |_| {});
                        });
                    }
                    Some(cats) => {
                        let mut toggles: Vec<(usize, bool)> = Vec::new();
                        rows(ui, |ui| {
                            for (i, c) in cats.iter().enumerate() {
                                let checked = selected.get(i).copied().unwrap_or(false);
                                row(ui, i > 0, c.name, None, |ui| {
                                    let skipped = if c.skipped > 0 { format!(" · 跳过 {}", c.skipped) } else { String::new() };
                                    row_val(ui, &format!("{}{skipped}", clean::fmt_size(c.bytes)));
                                    if check(ui, checked, c.name) {
                                        toggles.push((i, !checked));
                                    }
                                });
                            }
                        });
                        if !toggles.is_empty() {
                            let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
                            for (i, v) in toggles {
                                if let Some(s) = g.clean_selected.get_mut(i) {
                                    *s = v;
                                }
                            }
                        }
                    }
                }
            });
        });
        ui.add_space(16.0);
        let n_checked = selected.iter().filter(|&&s| s).count();
        let label = if n_checked > 0 {
            format!("删除所选 {n_checked} 类到回收站")
        } else {
            "删除所选到回收站".to_string()
        };
        if btn(ui, &label, true, n_checked > 0 && !busy && !scanning).clicked() {
            start_recycle(slow, ctx);
        }
        if busy {
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.add(egui::Spinner::new().size(16.0));
                let msg = slow.lock().unwrap_or_else(|e| e.into_inner()).busy.clone().unwrap_or_default();
                ui.label(egui::RichText::new(msg).size(12.5).color(tk.accent_ink));
            });
        }
    });
}

fn cat_colors() -> [Color32; 4] {
    let tk = t();
    [tk.accent, tk.violet, tk.warn, tk.ok]
}

fn donut(ui: &mut egui::Ui, w: f32, scan: Option<&[CleanCat]>, scanning: bool) {
    let tk = t();
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(w), Sense::hover());
    let p = ui.painter();
    let c = rect.center();
    let r = w / 2.0 - 22.0;
    let lw = 20.0_f32;
    let colors = cat_colors();
    let parts: Vec<u64> = scan.map(|s| s.iter().map(|c| c.bytes).collect()).unwrap_or_default();
    let total: u64 = parts.iter().sum();
    if total == 0 {
        p.circle_stroke(c, r, Stroke::new(lw, tk.panel2));
    } else {
        let mut a = -std::f32::consts::FRAC_PI_2;
        for (i, v) in parts.iter().enumerate() {
            if *v == 0 {
                continue;
            }
            let sweep = *v as f32 / total as f32 * std::f32::consts::TAU;
            let steps = ((sweep * 24.0) as usize).max(2);
            let pts: Vec<egui::Pos2> = (0..=steps)
                .map(|k| {
                    let ang = a + 0.03 + (sweep - 0.06).max(0.0) * k as f32 / steps as f32;
                    pos2(c.x + ang.cos() * r, c.y + ang.sin() * r)
                })
                .collect();
            p.add(egui::Shape::line(pts, Stroke::new(lw, colors[i % 4])));
            a += sweep;
        }
    }
    let total_txt = if scanning {
        "…".to_string()
    } else if scan.is_some() {
        clean::fmt_size(total)
    } else {
        "—".to_string()
    };
    p.text(c - Vec2::new(0.0, 8.0), Align2::CENTER_CENTER, total_txt, FontId::new(20.0, egui::FontFamily::Monospace), tk.text);
    p.text(c + Vec2::new(0.0, 14.0), Align2::CENTER_CENTER, "可清理", FontId::new(11.5, egui::FontFamily::Proportional), tk.text2);
}