//! Telemetry detail drawer: big chart + real parameter rows, Esc closes.
//! Opened by clicking a telemetry card; MEM also lists top processes.
use super::state::*;
use super::theme::t;
use super::widgets::*;
use eframe::egui::{self, Color32, Sense, Stroke};
use std::sync::{Arc, Mutex};

pub fn draw(ctx: &egui::Context, snap: &Snapshot, slow: &Arc<Mutex<Slow>>) {
    let key = slow.lock().unwrap_or_else(|e| e.into_inner()).drawer;
    let Some(key) = key else { return };
    let tk = t();
    // scrim
    egui::Area::new(egui::Id::new("drawer_scrim"))
        .order(egui::Order::Foreground)
        .interactable(true)
        .show(ctx, |ui| {
            let r = ctx.screen_rect();
            let resp = ui.allocate_rect(r, Sense::click());
            ui.painter().rect_filled(r, 0, Color32::from_black_alpha(80));
            if resp.clicked() {
                slow.lock().unwrap_or_else(|e| e.into_inner()).drawer = None;
            }
        });
    let m = &snap.mon;
    let (title, series, ymax, color, unit) = match key {
        "cpu" => ("CPU", &m.cpu, 100.0, tk.mon_cpu, "%"),
        "mem" => ("内存", &m.mem, 100.0, tk.mon_mem, "%"),
        "gpu" => ("GPU", &m.gpu, 100.0, tk.mon_gpu, "%"),
        "disk" => ("磁盘", &m.rw, m.cards.disk_ymax, tk.mon_disk, "B/s"),
        _ => ("网络", &m.net, m.cards.net_ymax, tk.ok, "B/s"),
    };
    let mut close = false;
    egui::SidePanel::right("drawer")
        .exact_width(390.0)
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(tk.window)
                .inner_margin(egui::Margin::same(20))
                .stroke(Stroke::new(1.0_f32, tk.border2)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new(title).size(17.0).strong().color(tk.text));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ghost_btn(ui, "✕").clicked() {
                        close = true;
                    }
                });
            });
            ui.add_space(12.0);
            big_chart(ui, series, ymax, color, 120.0, unit);
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(format!("近 {} 个采样点 · 间隔 {}s", series.len(), m.sample_secs))
                    .size(11.0)
                    .color(tk.muted),
            );
            ui.add_space(12.0);
            let dash = "—";
            let fmt_opt = |v: f32, f: &dyn Fn(f32) -> String| if v.is_finite() { f(v) } else { dash.to_string() };
            rows(ui, |ui| {
                match key {
                    "cpu" => {
                        row(ui, false, "占用", None, |ui| row_val(ui, &fmt_opt(m.cpu.last().copied().unwrap_or(f32::NAN), &|v| format!("{v:.0}%"))));
                        row(ui, true, "有效频率", Some("APERF/MPERF 实测；需启用传感器。"), |ui| {
                            let s = if m.sensor_state == 1 { m.cards.cpu_sub.clone() } else { dash.into() };
                            row_val(ui, &s);
                        });
                        row(ui, true, "温度", Some("Intel 封装温度 MSR；需启用传感器。"), |ui| row_val(ui, &fmt_opt(m.temp_c, &|v| format!("{v:.0}°C"))));
                        row(ui, true, "功耗上限 PL1", Some("MSR 0x610 实测；需启用传感器。"), |ui| {
                            let pl1 = crate::monitor::pl1_watts();
                            row_val(ui, &fmt_opt(pl1, &|v| format!("{v:.0} W")));
                        });
                        row(ui, true, "风扇转速", Some("EC PWM 无读取通道，本机不可读。"), |ui| row_val(ui, dash));
                        if m.sensor_state != 1 {
                            row(ui, true, "传感器", None, |ui| {
                                if btn(ui, "启用传感器", false, true).clicked() {
                                    slow.lock().unwrap_or_else(|e| e.into_inner()).sensor_modal = true;
                                }
                            });
                        }
                    }
                    "mem" => {
                        row(ui, false, "已用 / 总量", None, |ui| row_val(ui, &m.cards.mem_big));
                        row(ui, true, "占用", None, |ui| row_val(ui, &m.cards.mem_sub));
                    }
                    "gpu" => {
                        row(ui, false, "占用最高引擎", None, |ui| row_val(ui, &m.cards.gpu_sub));
                        row(ui, true, "专用显存", None, |ui| row_val(ui, &fmt_opt(m.gpu_ded_mb, &|v| format!("{v:.0} MB"))));
                        let hw = crate::hwinfo::hw();
                        row(ui, true, "型号", None, |ui| {
                            let name = if hw.gpu.is_empty() { dash } else { &hw.gpu };
                            row_val(ui, &super::pages::overview::ellipsize(ui, name, 200.0, &egui::FontId::new(12.0, egui::FontFamily::Monospace)));
                        });
                    }
                    "disk" => {
                        row(ui, false, "读写速率", None, |ui| row_val(ui, &format!("{} {}", m.cards.disk_big, m.cards.disk_unit)));
                        row(ui, true, "活动", None, |ui| row_val(ui, &m.cards.disk_sub));
                        row(ui, true, "SMART", Some("完整 SMART 属性无读取通道；温度/磨损见硬件信息页。"), |ui| row_val(ui, dash));
                    }
                    _ => {
                        row(ui, false, "吞吐", None, |ui| row_val(ui, &format!("{} {}", m.cards.net_big, m.cards.net_unit)));
                        row(ui, true, "收 / 发", None, |ui| row_val(ui, &m.cards.net_sub));
                        row(ui, true, "自动恢复", None, |ui| row_val(ui, if snap.net_monitor { "运行中" } else { "关" }));
                    }
                }
            });
            if key == "mem" {
                ui.add_space(12.0);
                ui.label(egui::RichText::new("占用最高进程").size(13.0).strong().color(tk.text));
                ui.add_space(8.0);
                let top = crate::procs::latest();
                rows(ui, |ui| {
                    if top.mem.is_empty() {
                        row(ui, false, "采样中…", None, |_| {});
                    }
                    for (i, p) in top.mem.iter().enumerate() {
                        row(ui, i > 0, &p.name, None, |ui| row_val(ui, &format!("{:.0} MB", p.ws_mb)));
                    }
                });
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                close = true;
            }
        });
    if close {
        slow.lock().unwrap_or_else(|e| e.into_inner()).drawer = None;
    }
}