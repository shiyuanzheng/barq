//! Overview: memory alert banner, three mode cards, six telemetry cards
//! (CPU/MEM/GPU/DISK/NET/BATTERY — temperature lives inside the CPU card),
//! per-core bars, quick toggles. All values are real samples; unreadable
//! sensors render "—".
use super::super::actions;
use super::super::shell::{charge_limit, profile_cn};
use super::super::state::*;
use super::super::theme::t;
use super::super::widgets::*;
use crate::events::{self, Level};
use crate::settings;
use crate::tray::{self, pages::*};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, Vec2};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Per-mode measured PL1 cache (watts). Filled from real MSR reads while a
/// mode is active; never seeded with example values.
static PL1_CACHE: Mutex<[f32; 4]> = Mutex::new([f32::NAN; 4]);

fn mode_idx(m: &str) -> usize {
    match m {
        "saving" => 0,
        "intelligent" => 1,
        "performance" | "geek" => 2,
        _ => 3,
    }
}

/// Sampler-side: record the measured PL1 for the active mode.
pub fn record_pl1(mode: &str, watts: f32) {
    if !watts.is_finite() {
        return;
    }
    let i = mode_idx(mode);
    if i < 3 {
        let mut g = PL1_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        g[i] = watts;
    }
}

fn cached_pl1(mode: &str) -> f32 {
    let i = mode_idx(mode);
    if i < 3 {
        PL1_CACHE.lock().unwrap_or_else(|e| e.into_inner())[i]
    } else {
        f32::NAN
    }
}

pub fn page(ui: &mut egui::Ui, snap: &Snapshot, snap_arc: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    mem_alert(ui, snap, slow, ctx);
    mode_cards(ui, snap, snap_arc, slow, ctx);
    telemetry(ui, snap, slow, ctx);
    ui.add_space(8.0);
    cores(ui, &snap.mon.cores, &snap.mon.core_kinds);
    quick_toggles(ui, snap, snap_arc, slow, ctx);
}

// ---------- memory alert ----------

fn mem_alert(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let tk = t();
    let pct = snap.mon.mem.last().copied().unwrap_or(f32::NAN);
    let threshold = settings::get_u64("mem_threshold", 92) as f32;
    if !(pct.is_finite() && pct >= threshold) {
        return;
    }
    let dismissed = slow
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .mem_alert_dismissed_at
        .map(|at| at.elapsed() < Duration::from_secs(30 * 60))
        .unwrap_or(false);
    if dismissed {
        return;
    }
    let top = crate::procs::latest().mem.first().cloned();
    let border = Color32::from_rgba_unmultiplied(tk.warn.r(), tk.warn.g(), tk.warn.b(), 115);
    let fill = Color32::from_rgba_unmultiplied(tk.warn.r(), tk.warn.g(), tk.warn.b(), 22);
    egui::Frame::new()
        .fill(fill)
        .stroke(Stroke::new(1.0_f32, border))
        .corner_radius(egui::CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(16, 8))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                // WARN tag
                let (r, _) = ui.allocate_exact_size(Vec2::new(44.0, 18.0), Sense::hover());
                ui.painter().rect_filled(r, 5, tk.warn);
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "WARN",
                    FontId::new(10.5, egui::FontFamily::Monospace),
                    tk.bg,
                );
                let top_txt = top
                    .map(|p| format!("{}（{:.0} MB）", p.name, p.ws_mb))
                    .unwrap_or_else(|| "—".into());
                ui.label(
                    egui::RichText::new(format!("内存 {:.0}%，占用最高：{top_txt}", pct))
                        .size(13.0)
                        .color(tk.text),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if btn(ui, "忽略", false, true).clicked() {
                        slow.lock().unwrap_or_else(|e| e.into_inner()).mem_alert_dismissed_at = Some(Instant::now());
                        events::log(Level::Info, "ui", "mem alert dismissed (30 min)");
                    }
                    if btn(ui, "查看", true, true).clicked() {
                        slow.lock().unwrap_or_else(|e| e.into_inner()).drawer = Some("mem");
                        ctx.request_repaint();
                    }
                });
            });
        });
    ui.add_space(12.0);
}

// ---------- mode cards ----------

fn mode_cards(ui: &mut egui::Ui, snap: &Snapshot, snap_arc: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let tk = t();
    sect(ui, "性能模式", "与 Fn+Q 双向同步", "keys 1 / 2 / 3");
    let modes: [(&'static str, &str, &str); 3] = [
        ("saving", "节能", "1"),
        ("intelligent", "均衡", "2"),
        ("performance", "野兽", "3"),
    ];
    let active = mode_idx(snap.perf);
    let gap = 8.0;
    let w = (ui.available_width() - gap * 2.0) / 3.0;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = gap;
        for (i, (m, name, key)) in modes.iter().enumerate() {
            let selected = i == active;
            let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 88.0), Sense::hover());
            let resp = ui.interact(rect, egui::Id::new(("mode", i)), Sense::click());
            let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
            let p = ui.painter();
            let hovered = resp.hovered();
            let fill = if selected { tk.accent_soft } else { tk.surface };
            p.rect_filled(rect, 11, fill);
            p.rect_stroke(
                rect,
                11.0,
                Stroke::new(1.0_f32, if selected { tk.accent } else if hovered { tk.border2 } else { tk.border }),
                egui::StrokeKind::Inside,
            );
            // key hint
            let kfont = FontId::new(10.0, egui::FontFamily::Monospace);
            let kr = Rect::from_min_size(pos2(rect.right() - 28.0, rect.top() + 8.0), Vec2::new(16.0, 16.0));
            p.rect_stroke(kr, 4.0, Stroke::new(1.0_f32, tk.border), egui::StrokeKind::Inside);
            p.text(kr.center(), Align2::CENTER_CENTER, *key, kfont, tk.muted);
            p.text(
                pos2(rect.left() + 16.0, rect.top() + 20.0),
                Align2::LEFT_CENTER,
                *name,
                FontId::new(15.0, egui::FontFamily::Proportional),
                if selected { tk.accent_ink } else { tk.text },
            );
            let pl1 = cached_pl1(m);
            let (val, unit) = if pl1.is_finite() {
                (format!("{:.0}", pl1), " W 上限 · 实测")
            } else {
                ("—".to_string(), " W 上限")
            };
            p.text(
                pos2(rect.left() + 16.0, rect.bottom() - 24.0),
                Align2::LEFT_CENTER,
                val,
                FontId::new(20.0, egui::FontFamily::Monospace),
                tk.text,
            );
            let vw = ui.fonts(|f| {
                f.layout_no_wrap(
                    if pl1.is_finite() { format!("{:.0}", pl1) } else { "—".into() },
                    FontId::new(20.0, egui::FontFamily::Monospace),
                    tk.text,
                )
                .size()
                .x
            });
            p.text(
                pos2(rect.left() + 16.0 + vw + 6.0, rect.bottom() - 22.0),
                Align2::LEFT_CENTER,
                unit,
                FontId::new(11.0, egui::FontFamily::Proportional),
                tk.text2,
            );
            if resp.clicked() {
                actions::switch_mode(m, "ui", snap_arc, slow, ctx);
            }
        }
    });
    if snap.perf == "geek" {
        ui.add_space(6.0);
        ui.label(egui::RichText::new("极速叠加运行中（野兽 + 全速散热）").size(11.5).color(tk.warn));
    }
    if snap.perf == "unknown" {
        ui.add_space(6.0);
        ui.label(egui::RichText::new("模式读取失败（LITSSVC 注册表不可读）").size(11.5).color(tk.warn));
    }
}

// ---------- telemetry ----------

struct CardSpec {
    key: &'static str,
    label: &'static str,
    big: String,
    unit: &'static str,
    ctx: String,
    status: (&'static str, Color32),
    color: Color32,
    series: Vec<f32>,
    ymax: f32,
}

fn telemetry(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let tk = t();
    let m = &snap.mon;
    let c = &m.cards;
    let live = if m.sample_secs > 0.0 { format!("live · {}s", m.sample_secs) } else { "paused".into() };
    sect(ui, "遥测", "", &live);
    let sensor_on = m.sensor_state == 1;
    let cpu_ctx = if sensor_on {
        c.cpu_sub.clone()
    } else {
        format!("{} · 温度 —", c.cpu_sub)
    };
    let cpu_warn = sensor_on && m.temp_c >= settings::get_u64("temp_threshold", 95) as f32;
    let mem_pct = m.mem.last().copied().unwrap_or(f32::NAN);
    let mem_warn = mem_pct.is_finite() && mem_pct >= settings::get_u64("mem_threshold", 92) as f32;
    let disk_act = c.disk_sub.clone();
    let batt = snap.battery.map(|p| p.to_string()).unwrap_or_else(|| "—".into());
    let limit = charge_limit(&snap.charge);
    let batt_ctx = format!(
        "{} · 上限 {}",
        if snap.on_battery { "电池供电" } else { "电源供电" },
        limit.map(|l| format!("{l}%")).unwrap_or_else(|| "—".into())
    );
    let cards = [
        CardSpec {
            key: "cpu", label: "CPU",
            big: c.cpu_big.clone(), unit: "%",
            ctx: cpu_ctx,
            status: if cpu_warn { ("WARN", tk.warn) } else { ("OK", tk.ok) },
            color: tk.mon_cpu, series: m.cpu.clone(), ymax: 100.0,
        },
        CardSpec {
            key: "mem", label: "MEM",
            big: c.mem_big.clone(), unit: "G",
            ctx: c.mem_sub.clone(),
            status: if mem_warn { ("WARN", tk.warn) } else { ("OK", tk.ok) },
            color: tk.mon_mem, series: m.mem.clone(), ymax: 100.0,
        },
        CardSpec {
            key: "gpu", label: "GPU",
            big: c.gpu_big.clone(), unit: "%",
            ctx: if m.gpu_ded_mb.is_finite() {
                format!("{} · 显存 {:.0}M", c.gpu_sub, m.gpu_ded_mb)
            } else {
                c.gpu_sub.clone()
            },
            status: ("OK", tk.ok),
            color: tk.mon_gpu, series: m.gpu.clone(), ymax: 100.0,
        },
        CardSpec {
            key: "disk", label: "DISK",
            big: c.disk_big.clone(), unit: leak_unit(&c.disk_unit),
            ctx: disk_act,
            status: ("IDLE", tk.text2),
            color: tk.mon_disk, series: m.rw.clone(), ymax: c.disk_ymax,
        },
        CardSpec {
            key: "net", label: "NET",
            big: c.net_big.clone(), unit: leak_unit(&c.net_unit),
            ctx: c.net_sub.clone(),
            status: ("UP", tk.ok),
            color: tk.ok, series: m.net.clone(), ymax: c.net_ymax,
        },
        CardSpec {
            key: "batt", label: "BATTERY",
            big: batt, unit: "%",
            ctx: batt_ctx,
            status: if snap.on_battery { ("BAT", tk.warn) } else { ("AC", tk.ok) },
            color: tk.ok, series: m.batt_hist.clone(), ymax: 100.0,
        },
    ];
    let gap = 8.0;
    let w = (ui.available_width() - gap * 2.0) / 3.0;
    for row in cards.chunks(3) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for card in row {
                telemetry_card(ui, w, card, slow, ctx, m.sampled_at, m.sample_secs);
            }
        });
        ui.add_space(gap);
    }
}

/// Units come from a tiny fixed set; map them to 'static for CardSpec.
fn leak_unit(u: &str) -> &'static str {
    match u {
        "KB/s" => "KB/s",
        "MB/s" => "MB/s",
        "GB/s" => "GB/s",
        _ => "",
    }
}

fn telemetry_card(ui: &mut egui::Ui, w: f32, card: &CardSpec, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context, snap_sampled_at: Instant, snap_sample_secs: f32) {
    let tk = t();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 128.0), Sense::hover());
    let resp = ui.interact(rect, egui::Id::new(("tele", card.key)), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    let hovered = resp.hovered();
    p.rect_filled(rect, 11, if hovered { tk.hover } else { tk.surface });
    let warn = card.status.0 == "WARN";
    p.rect_stroke(
        rect,
        11.0,
        Stroke::new(1.0_f32, if warn { tk.warn } else if hovered { tk.border2 } else { tk.border }),
        egui::StrokeKind::Inside,
    );
    let mono = FontId::new(11.0, egui::FontFamily::Monospace);
    let head_y = rect.top() + 18.0;
    p.text(pos2(rect.left() + 13.0, head_y), Align2::LEFT_CENTER, card.label, mono.clone(), tk.text2);
    p.text(pos2(rect.right() - 13.0, head_y), Align2::RIGHT_CENTER, card.status.0, mono.clone(), card.status.1);
    let big_font = FontId::new(24.0, egui::FontFamily::Monospace);
    let big_y = rect.top() + 44.0;
    p.text(pos2(rect.left() + 13.0, big_y), Align2::LEFT_CENTER, &card.big, big_font.clone(), tk.text);
    if !card.unit.is_empty() {
        let bw = ui.fonts(|f| f.layout_no_wrap(card.big.clone(), big_font.clone(), tk.text).size().x);
        p.text(
            pos2(rect.left() + 13.0 + bw + 4.0, big_y + 4.0),
            Align2::LEFT_CENTER,
            card.unit,
            FontId::new(12.0, egui::FontFamily::Monospace),
            tk.text2,
        );
    }
    // context line (ellipsized to card width)
    let ctx_font = FontId::new(11.0, egui::FontFamily::Monospace);
    let ctx_text = ellipsize(ui, &card.ctx, w - 26.0, &ctx_font);
    p.text(pos2(rect.left() + 13.0, rect.top() + 66.0), Align2::LEFT_CENTER, ctx_text, ctx_font, tk.text2);
    let area = Rect::from_min_size(pos2(rect.left() + 13.0, rect.bottom() - 44.0), Vec2::new(w - 26.0, 34.0));
    let phase = if super::super::theme::anim() && card.key != "batt" && snap_sample_secs > 0.0 {
        (snap_sampled_at.elapsed().as_secs_f32() / snap_sample_secs).min(1.0)
    } else {
        0.0
    };
    spark_phase(p, area, &card.series, card.ymax, card.color, phase);
    if resp.clicked() {
        if card.key == "batt" {
            tray::PAGE.store(POWER, Ordering::Relaxed);
        } else {
            let key: &'static str = match card.key {
                "cpu" => "cpu",
                "mem" => "mem",
                "gpu" => "gpu",
                "disk" => "disk",
                _ => "net",
            };
            slow.lock().unwrap_or_else(|e| e.into_inner()).drawer = Some(key);
        }
        ctx.request_repaint();
    }
}

pub fn ellipsize(ui: &egui::Ui, text: &str, max_w: f32, font: &FontId) -> String {
    let full = ui.fonts(|f| f.layout_no_wrap(text.to_string(), font.clone(), Color32::WHITE).size().x);
    if full <= max_w {
        return text.to_string();
    }
    let mut s = text.to_string();
    while !s.is_empty() {
        s.pop();
        let w = ui.fonts(|f| f.layout_no_wrap(format!("{s}…"), font.clone(), Color32::WHITE).size().x);
        if w <= max_w {
            return format!("{s}…");
        }
    }
    "…".into()
}

// ---------- quick toggles ----------

fn quick_toggles(ui: &mut egui::Ui, snap: &Snapshot, snap_arc: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    sect(ui, "快捷开关", "即时生效 · 写入事件日志", "");
    let busy = is_busy(slow);
    rows(ui, |ui| {
        row(ui, false, "智能续航", Some("切换 Windows 电源计划并限制后台处理器状态；拔电时生效极致档。"), |ui| {
            if switch(ui, snap.saver_on, !busy).clicked() {
                actions::set_saver(!snap.saver_on, None, snap_arc, slow, ctx);
            }
        });
        row(ui, true, "断网自动恢复", Some("每 30s 双探测点确认断网后自动刷新 DNS / 重新获取 IP；连续失败会停止并提示。"), |ui| {
            row_val(ui, &format!("已恢复 {} 次", snap.repair_count));
            if switch(ui, snap.net_monitor, true).clicked() {
                actions::toggle_net_monitor(!snap.net_monitor, ctx);
            }
        });
        row(ui, true, "网络诊断", Some("网络硬件 → 路由器 → IP → 本地配置 → 代理 → 外网，逐项检测。"), |ui| {
            if ghost_btn(ui, "›").clicked() {
                actions::start_diag(ctx, slow);
            }
        });
        row(ui, true, "杜比音效", None, |ui| {
            if snap.dolby_avail {
                row_val(ui, if snap.dolby_on { profile_cn(&snap.dolby_profile) } else { "关" });
                if switch(ui, snap.dolby_on, !busy).clicked() {
                    actions::set_dolby(!snap.dolby_on, slow, ctx);
                }
            } else {
                row_val(ui, "本机无杜比");
            }
        });
        row(ui, true, "扬声器降噪", Some("关闭系统音频增强，纯净人声播放；切换会重启音频服务，声音中断约 1 秒。"), |ui| {
            if switch(ui, snap.denoise_on, !busy).clicked() {
                actions::set_denoise(!snap.denoise_on, slow, ctx);
            }
        });
        row(ui, true, "开盖开机", Some("打开盖子自动开机（UEFI 设置，重启后生效）。读写需管理员。"), |ui| {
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
    });
}