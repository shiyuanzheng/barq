//! Window shell: nav rail (no device header, no prose), status bar with real
//! daemon stats, right rail (event log + resident behavior), command palette,
//! toasts. Keyboard: Ctrl+K palette, Ctrl+, settings, 1/2/3 modes, Esc close.
use super::actions;
use super::state::*;
use super::theme::t;
use super::widgets::*;
use crate::events::{self, Level};
use crate::settings;
use crate::tray::{self, pages::*};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Sense, Stroke, Vec2};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[allow(dead_code)]
pub fn page_name(p: usize) -> &'static str {
    match p {
        OVERVIEW => "概览",
        PERF => "性能",
        NETWORK => "网络",
        POWER => "电源与电池",
        AV => "音视频",
        HARDWARE => "硬件信息",
        CLEAN => "清理",
        SETTINGS => "设置",
        _ => "概览",
    }
}

pub fn mode_cn(m: &str) -> &'static str {
    match m {
        "intelligent" => "均衡",
        "saving" => "节能",
        "performance" => "野兽",
        "geek" => "极速",
        _ => "未知",
    }
}

#[allow(dead_code)]
pub fn charge_cn(m: &str) -> &'static str {
    match m {
        "conservation" => "养护",
        "normal" => "常规",
        "rapid" => "快充",
        _ => "—",
    }
}

/// Charge limit percent for the battery viz tick (real driver semantics:
/// conservation holds 55–60%, normal 100%, rapid 100% fast).
pub fn charge_limit(charge: &str) -> Option<u8> {
    match charge {
        "conservation" => Some(60),
        "normal" | "rapid" => Some(100),
        _ => None,
    }
}

pub fn profile_cn(p: &str) -> &'static str {
    match p {
        "movie" => "电影",
        "music" => "音乐",
        "game" => "游戏",
        "personalize" => "个性化",
        "auto" => "自动",
        "voice" => "语音",
        "custom" => "定制",
        _ => "未知",
    }
}

// ---------- nav rail ----------

fn nav_row(ui: &mut egui::Ui, label: &str, page: usize, selected: bool, badge: Option<String>, kbd: Option<&str>) -> bool {
    let tk = t();
    let avail = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail, 32.0), Sense::hover());
    let resp = ui.interact(rect, egui::Id::new(("nav", page)), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 8, tk.accent_soft);
        p.rect_filled(
            Rect::from_min_size(pos2(rect.left() - 8.0, rect.top() + 6.0), Vec2::new(3.0, 20.0)),
            2,
            tk.accent,
        );
    } else if resp.hovered() {
        p.rect_filled(rect, 8, tk.hover);
    }
    let ink = if selected { tk.accent_ink } else if resp.hovered() { tk.text } else { tk.text2 };
    p.text(
        pos2(rect.left() + 8.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::new(13.5, egui::FontFamily::Proportional),
        ink,
    );
    let mut right = rect.right() - 8.0;
    if let Some(b) = badge {
        let font = FontId::new(10.5, egui::FontFamily::Monospace);
        let w = ui.fonts(|f| f.layout_no_wrap(b.clone(), font.clone(), tk.warn).size().x) + 16.0;
        let br = Rect::from_min_size(pos2(right - w, rect.center().y - 8.0), Vec2::new(w, 16.0));
        p.rect_filled(br, 8, tk.inset);
        p.rect_stroke(br, 8.0, Stroke::new(1.0_f32, tk.warn), egui::StrokeKind::Inside);
        p.text(br.center(), Align2::CENTER_CENTER, b, font, tk.warn);
        right -= w + 8.0;
    }
    if let Some(k) = kbd {
        let font = FontId::new(10.0, egui::FontFamily::Monospace);
        let w = ui.fonts(|f| f.layout_no_wrap(k.to_string(), font.clone(), tk.muted).size().x) + 8.0;
        let kr = Rect::from_min_size(pos2(right - w, rect.center().y - 8.0), Vec2::new(w, 16.0));
        p.rect_stroke(kr, 4.0, Stroke::new(1.0_f32, tk.border), egui::StrokeKind::Inside);
        p.text(kr.center(), Align2::CENTER_CENTER, k, font, tk.muted);
    }
    resp.clicked()
}

fn nav_label(ui: &mut egui::Ui, label: &str) {
    ui.add_space(12.0);
    ui.label(
        egui::RichText::new(label)
            .font(FontId::new(10.5, egui::FontFamily::Monospace))
            .color(t().muted),
    );
    ui.add_space(4.0);
}

pub fn sidebar(ctx: &egui::Context, page: usize, snap: &Snapshot) {
    let tk = t();
    let mem_pct = snap.mon.mem.last().copied().unwrap_or(f32::NAN);
    let threshold = settings::get_u64("mem_threshold", 92) as f32;
    let mem_badge = if mem_pct.is_finite() && mem_pct >= threshold {
        Some(format!("MEM {:.0}%", mem_pct))
    } else {
        None
    };
    egui::SidePanel::left("rail")
        .exact_width(196.0)
        .resizable(false)
        .frame(egui::Frame::new().fill(tk.sidebar).inner_margin(egui::Margin::symmetric(8, 16)).stroke(Stroke::new(1.0_f32, tk.border)))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            // daemon status dot pinned to the bottom (no prose, per spec)
            egui::TopBottomPanel::bottom("railfoot")
                .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 8)))
                .show_inside(ui, |ui| {
                    ui.horizontal(|ui| {
                        let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                        ui.painter().circle_filled(r.center(), 3.5, tk.ok);
                        ui.label(
                            egui::RichText::new("daemon")
                                .font(FontId::new(11.0, egui::FontFamily::Monospace))
                                .color(tk.text2),
                        );
                    });
                });
            if nav_row(ui, "概览", OVERVIEW, page == OVERVIEW, mem_badge, None) {
                tray::PAGE.store(OVERVIEW, Ordering::Relaxed);
            }
            nav_label(ui, "CONTROL");
            if nav_row(ui, "性能", PERF, page == PERF, None, Some("Fn+Q")) {
                tray::PAGE.store(PERF, Ordering::Relaxed);
            }
            if nav_row(ui, "网络", NETWORK, page == NETWORK, None, None) {
                tray::PAGE.store(NETWORK, Ordering::Relaxed);
            }
            if nav_row(ui, "电源与电池", POWER, page == POWER, None, None) {
                tray::PAGE.store(POWER, Ordering::Relaxed);
            }
            if nav_row(ui, "音视频", AV, page == AV, None, None) {
                tray::PAGE.store(AV, Ordering::Relaxed);
            }
            nav_label(ui, "SYSTEM");
            if nav_row(ui, "硬件信息", HARDWARE, page == HARDWARE, None, None) {
                tray::PAGE.store(HARDWARE, Ordering::Relaxed);
            }
            if nav_row(ui, "清理", CLEAN, page == CLEAN, None, None) {
                tray::PAGE.store(CLEAN, Ordering::Relaxed);
            }
            if nav_row(ui, "设置", SETTINGS, page == SETTINGS, None, Some("Ctrl+,")) {
                tray::PAGE.store(SETTINGS, Ordering::Relaxed);
            }
        });
}

// ---------- title strip + status bar ----------

pub fn title_strip(ctx: &egui::Context, slow: &Arc<Mutex<Slow>>) {
    let tk = t();
    egui::TopBottomPanel::top("titlestrip")
        .frame(
            egui::Frame::new()
                .fill(tk.surface)
                .inner_margin(egui::Margin::symmetric(16, 4))
                .stroke(Stroke::new(0.0_f32, tk.border)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                // mark
                let (r, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                ui.painter().rect_filled(r, 5, tk.accent);
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "T",
                    FontId::new(11.0, egui::FontFamily::Monospace),
                    if super::theme::is_dark() { tk.bg } else { Color32::WHITE },
                );
                ui.label(egui::RichText::new("ThinkBook Lite").size(13.0).strong().color(tk.text));
                ui.label(
                    egui::RichText::new(concat!("v", env!("CARGO_PKG_VERSION"), " · rust · daemon+ui"))
                        .font(FontId::new(11.0, egui::FontFamily::Monospace))
                        .color(tk.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = egui::Button::new(
                        egui::RichText::new("⌕ 搜索  Ctrl K")
                            .size(12.0)
                            .color(tk.muted),
                    )
                    .fill(tk.inset)
                    .stroke(Stroke::new(1.0_f32, tk.border))
                    .corner_radius(egui::CornerRadius::same(8))
                    .min_size(Vec2::new(0.0, 26.0));
                    if ui.add(b).clicked() {
                        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
                        g.palette_open = true;
                        g.palette_focus = true;
                    }
                });
            });
        });
}

pub fn status_bar(ctx: &egui::Context, snap: &Snapshot, start: Instant) {
    let tk = t();
    let m = &snap.mon;
    egui::TopBottomPanel::top("statusbar")
        .frame(
            egui::Frame::new()
                .fill(tk.inset)
                .inner_margin(egui::Margin::symmetric(16, 4))
                .stroke(Stroke::new(1.0_f32, tk.border)),
        )
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 18.0;
                let mono = |s: String| egui::RichText::new(s).font(FontId::new(11.5, egui::FontFamily::Monospace)).color(tk.text2);
                let item = |ui: &mut egui::Ui, k: &str, v: String| {
                    ui.label(egui::RichText::new(k).font(FontId::new(11.5, egui::FontFamily::Monospace)).color(tk.muted));
                    ui.label(mono(v));
                };
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (r, _) = ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                    ui.painter().circle_filled(r.center(), 3.5, tk.ok);
                    item(ui, "daemon", "running".into());
                });
                item(ui, "pid", std::process::id().to_string());
                item(ui, "uptime", crate::selfstat::uptime(start));
                let sc = if m.self_cpu.is_finite() { format!("{:.1}% CPU", m.self_cpu) } else { "—".into() };
                let sm = if m.self_mem_mb.is_finite() { format!("{:.0} MB", m.self_mem_mb) } else { "—".into() };
                item(ui, "self", format!("{sc} · {sm}"));
                let cadence = if m.sample_secs <= 0.0 {
                    "事件驱动（已暂停）".to_string()
                } else {
                    format!("{}s（{}）", m.sample_secs, m.sample_note)
                };
                item(ui, "采样", cadence);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ac = if snap.on_battery { "电池供电" } else { "AC 接入" };
                    let admin = if is_admin() { "管理员" } else { "普通模式" };
                    ui.label(
                        egui::RichText::new(format!("{ac} · {admin} · 实测数据"))
                            .font(FontId::new(11.0, egui::FontFamily::Monospace))
                            .color(tk.muted),
                    );
                });
            });
        });
}

// ---------- right rail ----------

pub fn right_rail(ctx: &egui::Context, snap: &Snapshot, slow: &Arc<Mutex<Slow>>) {
    if ctx.screen_rect().width() < 1120.0 {
        return; // narrow window: rail folds away (log still on disk)
    }
    let tk = t();
    egui::SidePanel::right("side")
        .exact_width(300.0)
        .resizable(false)
        .frame(
            egui::Frame::new()
                .fill(tk.sidebar)
                .inner_margin(egui::Margin::symmetric(16, 16))
                .stroke(Stroke::new(1.0_f32, tk.border)),
        )
        .show(ctx, |ui| {
            ui.label(egui::RichText::new("事件日志").size(13.0).strong().color(tk.text));
            ui.add_space(8.0);
            let log_h = 240.0;
            egui::Frame::new()
                .fill(tk.inset)
                .stroke(Stroke::new(1.0_f32, tk.border))
                .corner_radius(egui::CornerRadius::same(10))
                .inner_margin(egui::Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(log_h)
                        .stick_to_bottom(true)
                        .show(ui, |ui| {
                            ui.set_min_height(log_h - 16.0);
                            let font = FontId::new(11.0, egui::FontFamily::Monospace);
                            for e in events::recent().iter().rev().take(80).rev() {
                                let color = match e.level {
                                    Level::Ok => tk.ok,
                                    Level::Warn => tk.warn,
                                    Level::Err => tk.err,
                                    Level::Acc => tk.accent_ink,
                                    Level::Info => tk.text2,
                                };
                                ui.horizontal_wrapped(|ui| {
                                    ui.spacing_mut().item_spacing.x = 6.0;
                                    ui.label(egui::RichText::new(events::fmt_time(e.ts)).font(font.clone()).color(tk.muted));
                                    ui.label(egui::RichText::new(format!("[{}]", e.source)).font(font.clone()).color(tk.muted));
                                    ui.label(egui::RichText::new(&e.msg).font(font.clone()).color(color));
                                });
                            }
                        });
                });
            ui.add_space(16.0);
            ui.label(egui::RichText::new("常驻行为").size(13.0).strong().color(tk.text));
            ui.add_space(8.0);
            let kv = |ui: &mut egui::Ui, k: &str, v: &str| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(k).size(12.5).color(tk.text2));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(egui::RichText::new(v).font(FontId::new(12.0, egui::FontFamily::Monospace)).color(tk.text));
                    });
                });
                ui.add_space(6.0);
            };
            let autostart = settings::get_bool("autostart", false);
            kv(ui, "开机自启（daemon）", if autostart { "on" } else { "off" });
            let close_hide = settings::get("close_action").as_deref() != Some("exit");
            kv(ui, "关闭窗口", if close_hide { "隐藏到托盘" } else { "退出" });
            kv(ui, "窗口隐藏时采样", "5s / 事件驱动");
            let m = &snap.mon;
            let sc = if m.self_cpu.is_finite() { format!("{:.1}%", m.self_cpu) } else { "—".into() };
            let sm = if m.self_mem_mb.is_finite() { format!("{:.0} MB", m.self_mem_mb) } else { "—".into() };
            kv(ui, "自身占用", &format!("{sc} · {sm}"));
            ui.add_space(4.0);
            rows(ui, |ui| {
                row(ui, false, "模式切换 OSD", None, |ui| {
                    let on = settings::get_bool("osd", true);
                    if switch(ui, on, true).clicked() {
                        settings::set_bool("osd", !on);
                        events::log(Level::Info, "ui", format!("osd = {}", if !on { "on" } else { "off" }));
                    }
                });
                row(ui, true, "阈值告警", Some("仅内存/温度持续超限时提醒，单次尖峰不打扰。阈值在设置 → 通知。"), |ui| {
                    let on = settings::get_bool("alerts", true);
                    if switch(ui, on, true).clicked() {
                        settings::set_bool("alerts", !on);
                        events::log(Level::Info, "ui", format!("threshold alerts = {}", if !on { "on" } else { "off" }));
                    }
                });
                row(ui, true, "采样间隔", None, |ui| {
                    let cur = sample_interval();
                    let idx = match cur {
                        x if x <= 0.0 => 2,
                        x if x >= 5.0 => 1,
                        _ => 0,
                    };
                    if let Some(i) = seg(ui, &["1s", "5s", "暂停"], idx, true) {
                        let v = ["1", "5", "0"][i];
                        settings::set("sample_secs", v);
                        events::log(Level::Info, "ui", format!("sample interval = {}s", v));
                        notify_visible();
                        ctx.request_repaint();
                    }
                });
            });
        });
}

// ---------- command palette ----------

struct PaletteAction {
    label: &'static str,
    group: &'static str,
    run: fn(&Arc<Mutex<Snapshot>>, &Arc<Mutex<Slow>>, &egui::Context),
}

fn palette_actions() -> Vec<PaletteAction> {
    fn mode(m: &'static str) -> fn(&Arc<Mutex<Snapshot>>, &Arc<Mutex<Slow>>, &egui::Context) {
        match m {
            "saving" => |s, l, c| actions::switch_mode("saving", "ui", s, l, c),
            "performance" => |s, l, c| actions::switch_mode("performance", "ui", s, l, c),
            _ => |s, l, c| actions::switch_mode("intelligent", "ui", s, l, c),
        }
    }
    fn go(p: usize) -> fn(&Arc<Mutex<Snapshot>>, &Arc<Mutex<Slow>>, &egui::Context) {
        // fn pointers can't capture; dispatch through a match on a static id
        match p {
            POWER => |_, _, _| { tray::PAGE.store(POWER, Ordering::Relaxed); },
            NETWORK => |_, _, _| { tray::PAGE.store(NETWORK, Ordering::Relaxed); },
            CLEAN => |_, _, _| { tray::PAGE.store(CLEAN, Ordering::Relaxed); },
            HARDWARE => |_, _, _| { tray::PAGE.store(HARDWARE, Ordering::Relaxed); },
            _ => |_, _, _| { tray::PAGE.store(SETTINGS, Ordering::Relaxed); },
        }
    }
    vec![
        PaletteAction { label: "切换到节能模式", group: "性能", run: mode("saving") },
        PaletteAction { label: "切换到均衡模式", group: "性能", run: mode("intelligent") },
        PaletteAction { label: "切换到野兽模式", group: "性能", run: mode("performance") },
        PaletteAction { label: "打开电源与电池", group: "页面", run: go(POWER) },
        PaletteAction { label: "打开硬件信息", group: "页面", run: go(HARDWARE) },
        PaletteAction { label: "打开设置", group: "页面", run: go(SETTINGS) },
        PaletteAction { label: "网络诊断", group: "网络", run: |_, l, c| actions::start_diag(c, l) },
        PaletteAction { label: "临时充满一次", group: "电源", run: |s, l, c| {
            let charge = s.lock().unwrap_or_else(|e| e.into_inner()).charge.clone();
            actions::full_once(&charge, l, c);
        } },
        PaletteAction { label: "清理扫描", group: "维护", run: |_, l, c| {
            tray::PAGE.store(CLEAN, Ordering::Relaxed);
            super::pages::cleanup::start_scan(l, c);
        } },
    ]
}

pub fn draw_palette(ctx: &egui::Context, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    let open = slow.lock().unwrap_or_else(|e| e.into_inner()).palette_open;
    if !open {
        return;
    }
    let tk = t();
    // scrim
    egui::Area::new(egui::Id::new("palette_scrim"))
        .order(egui::Order::Foreground)
        .interactable(true)
        .show(ctx, |ui| {
            let r = ctx.screen_rect();
            let resp = ui.allocate_rect(r, Sense::click());
            ui.painter().rect_filled(r, 0, Color32::from_black_alpha(96));
            if resp.clicked() {
                slow.lock().unwrap_or_else(|e| e.into_inner()).palette_open = false;
            }
        });
    let mut close = false;
    let mut chosen: Option<usize> = None;
    let query = slow.lock().unwrap_or_else(|e| e.into_inner()).palette_query.clone();
    egui::Area::new(egui::Id::new("palette"))
        .order(egui::Order::Tooltip)
        .anchor(Align2::CENTER_TOP, [0.0, 72.0])
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(tk.window)
                .stroke(Stroke::new(1.0_f32, tk.border2))
                .corner_radius(egui::CornerRadius::same(12))
                .inner_margin(egui::Margin::same(0))
                .show(ui, |ui| {
                    ui.set_width(480.0);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.add_space(16.0);
                        let mut buf = slow.lock().unwrap_or_else(|e| e.into_inner()).palette_query.clone();
                        let te = egui::TextEdit::singleline(&mut buf)
                            .hint_text("搜索设置或动作")
                            .frame(false)
                            .font(FontId::new(15.0, egui::FontFamily::Proportional))
                            .desired_width(440.0);
                        let resp = ui.add(te);
                        let focus = slow.lock().unwrap_or_else(|e| e.into_inner()).palette_focus;
                        if focus {
                            resp.request_focus();
                            slow.lock().unwrap_or_else(|e| e.into_inner()).palette_focus = false;
                        }
                        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
                        if g.palette_query != buf {
                            g.palette_query = buf;
                        }
                        drop(g);
                        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                            close = true;
                        }
                    });
                    ui.add_space(8.0);
                    let (r, _) = ui.allocate_exact_size(Vec2::new(480.0, 1.0), Sense::hover());
                    ui.painter().hline(r.x_range(), r.center().y, Stroke::new(1.0_f32, tk.border));
                    let acts = palette_actions();
                    let q = query.trim();
                    let mut shown = 0;
                    egui::ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        ui.add_space(6.0);
                        for (i, a) in acts.iter().enumerate() {
                            if !q.is_empty() && !a.label.contains(q) && !a.group.contains(q) {
                                continue;
                            }
                            shown += 1;
                            let (rect, _) = ui.allocate_exact_size(Vec2::new(468.0, 36.0), Sense::hover());
                            let resp = ui.interact(rect, egui::Id::new(("pal", i)), Sense::click());
                            let p = ui.painter();
                            if resp.hovered() {
                                p.rect_filled(rect, 8, tk.panel2);
                            }
                            p.text(pos2(rect.left() + 12.0, rect.center().y), Align2::LEFT_CENTER, a.label, egui::TextStyle::Body.resolve(ui.style()), tk.text);
                            p.text(pos2(rect.right() - 12.0, rect.center().y), Align2::RIGHT_CENTER, a.group, FontId::new(11.0, egui::FontFamily::Monospace), tk.muted);
                            if resp.clicked() {
                                chosen = Some(i);
                            }
                        }
                        if shown == 0 {
                            ui.add_space(8.0);
                            ui.label(egui::RichText::new("无匹配动作").size(13.0).color(tk.text2));
                            ui.add_space(8.0);
                        }
                        ui.add_space(6.0);
                    });
                });
        });
    if close {
        slow.lock().unwrap_or_else(|e| e.into_inner()).palette_open = false;
    }
    if let Some(i) = chosen {
        slow.lock().unwrap_or_else(|e| e.into_inner()).palette_open = false;
        let acts = palette_actions();
        (acts[i].run)(snap, slow, ctx);
        ctx.request_repaint();
    }
}

// ---------- toasts ----------

pub fn draw_toasts(ctx: &egui::Context, slow: &Arc<Mutex<Slow>>) {
    let list: Vec<Toast> = {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        g.toasts.retain(|t| now.duration_since(t.at) < if t.err { std::time::Duration::from_secs(6) } else { std::time::Duration::from_secs(4) });
        g.toasts.clone()
    };
    if list.is_empty() {
        return;
    }
    let tk = t();
    egui::Area::new(egui::Id::new("toasts"))
        .anchor(egui::Align2::CENTER_BOTTOM, [0.0, -24.0])
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            for toast in list.iter().rev().take(3).rev() {
                egui::Frame::new()
                    .fill(if toast.err { tk.err } else { tk.text })
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.set_max_width(360.0);
                        ui.label(
                            egui::RichText::new(&toast.msg)
                                .size(13.0)
                                .color(if toast.err { Color32::WHITE } else { tk.bg }),
                        );
                    });
                ui.add_space(8.0);
            }
        });
}