//! Shell: custom titlebar (Barq logo), status bar, left nav rail, collapsible right rail.
//! DESIGN-final v2.8 layout. 4px grid.
use super::state::*;
use super::theme::{tok, mono_font};
use super::widgets::{ghost_btn, keycap, row, rows, seg};
use crate::events::{self, Level};
use crate::{settings, tray};
use gpui_kit::{
    Animation, AnimationExt as _, Context, FontWeight, IntoElement, ParentElement, SharedString,
    Styled, Window, WindowControlArea, div, ease_out_quint, img, prelude::*, px, rgb,
};
use gpui_kit::component::{Icon, scroll::ScrollableElement as _, switch::Switch};
use gpui_kit::assets::IconName;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Barq logo loaded from embedded res/logo-centered-256.png.
fn barq_mark() -> impl IntoElement {
    img("barq-logo.png")
        .size(px(22.))
        .rounded(px(5.))
}

pub fn titlebar(
    _start: Instant,
    slow: &Arc<Mutex<Slow>>,
    rail_open: bool,
    show_rail_toggle: bool,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let slow_pal = slow.clone();
    let slow_rail = slow.clone();
    // P1-1: Only the dedicated spacer carries WindowControlArea::Drag so the OS
    // WM_NCHITTEST never returns HTCAPTION over child buttons (close/min/max/palette).
    div()
        .id("titlebar")
        .flex()
        .items_center()
        .gap(px(8.))
        .h(px(40.))
        .pl(px(16.))
        .pr(px(8.))
        .bg(tok::window())
        .border_b_1()
        .border_color(tok::border())
        .child(
            div()
                .id("titlebar-drag")
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .gap(px(8.))
                .window_control_area(WindowControlArea::Drag)
                .child(barq_mark())
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("Barq"))
                .child(
                    div().font(mono_font()).text_size(px(11.)).text_color(tok::faint())
                        .child("v0.2 · ThinkBook 14+")
                ),
        )
        // Right rail collapse/expand toggle (P1-6)
        .when(show_rail_toggle, |d| {
            d.child(
                div()
                    .id("tb-rail-btn")
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .h(px(28.))
                    .px(px(8.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(if rail_open { tok::accent().alpha(0.35) } else { tok::border() })
                    .bg(if rail_open { tok::accent_dim() } else { tok::inset() })
                    .text_size(px(11.))
                    .text_color(if rail_open { tok::accent() } else { tok::muted() })
                    .cursor_pointer()
                    .hover(|s| s.border_color(tok::border2()).bg(tok::panel2()))
                    .active(|s| s.opacity(0.82))
                    .child(Icon::new(IconName::Activity).size(px(13.)).text_color(if rail_open { tok::accent() } else { tok::muted() }))
                    .child("日志")
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let mut g = slow_rail.lock().unwrap_or_else(|e| e.into_inner());
                        let next = !g.right_rail_open;
                        g.right_rail_open = next;
                        settings::set_bool("right_rail", next);
                        cx.notify();
                    })),
            )
        })
        // Command palette trigger
        .child(
            div()
                .id("tb-palette-btn")
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(28.))
                .px(px(8.))
                .rounded(px(6.))
                .bg(tok::inset())
                .border_1()
                .border_color(tok::border())
                .cursor_pointer()
                .hover(|s| s.border_color(tok::border2()).bg(tok::panel2()))
                .active(|s| s.opacity(0.82))
                .child(Icon::new(IconName::Search).size(px(14.)).text_color(tok::faint()))
                .child(div().text_size(px(12.)).text_color(tok::muted()).child("命令"))
                .child(keycap("Ctrl+K"))
                .on_click(cx.listener(move |_, _, _, cx| {
                    let mut g = slow_pal.lock().unwrap_or_else(|e| e.into_inner());
                    g.palette_open = true;
                    g.palette_query.clear();
                    g.palette_idx = 0;
                    g.palette_focus = true;
                    cx.notify();
                }))
        )
        // Window buttons
        .child(win_btn("min-btn", IconName::Minus, cx, |_, window, _| { window.minimize_window(); }))
        .child(win_btn("max-btn", IconName::Square, cx, |_, window, _| { window.zoom_window(); }))
        .child(
            div()
                .id("close-btn")
                .w(px(36.)).h(px(28.))
                .flex().items_center().justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .text_color(tok::muted())
                .hover(|s| s.bg(tok::red()).text_color(rgb(0xffffff)))
                .active(|s| s.opacity(0.82))
                .child(Icon::new(IconName::X).size(px(14.)))
                .on_click(cx.listener(|_, _, window, cx| {
                    if settings::get("close_action").as_deref() == Some("exit") {
                        events::log(events::Level::Warn, "ui", "window close = exit (setting)");
                        crate::shutdown_tray_window();
                        std::thread::sleep(std::time::Duration::from_millis(60));
                        std::process::exit(0);
                    }
                    super::hide_to_tray(window, cx);
                }))
        )
}

fn win_btn(
    id: &str,
    icon: IconName,
    _cx: &mut Context<super::BarqApp>,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(SharedString::from(id.to_string()))
        .w(px(36.)).h(px(28.))
        .flex().items_center().justify_center()
        .rounded(px(6.))
        .cursor_pointer()
        .hover(|s| s.bg(tok::panel2()))
        .active(|s| s.opacity(0.82))
        .child(Icon::new(icon).size(px(14.)).text_color(tok::muted()))
        .on_click(on_click)
}

pub fn status_bar(snap: &Snapshot, start: Instant) -> impl IntoElement {
    let uptime = crate::selfstat::uptime(start);
    let self_cpu = snap.mon.self_cpu;
    let self_mem = snap.mon.self_mem_mb;
    let self_txt = if self_cpu.is_finite() && self_mem.is_finite() {
        format!("{:.1}% CPU · {:.0} MB", self_cpu, self_mem)
    } else {
        "—".into()
    };
    let sample_txt = format!("{}s（{}）", snap.mon.sample_secs, snap.mon.sample_note);
    let ac_txt = if snap.on_battery { "电池供电" } else { "交流供电" };
    let admin_txt = if is_admin() { "管理员" } else { "标准用户" };
    div()
        .flex()
        .items_center()
        .h(px(32.))
        .gap(px(16.))
        .px(px(16.))
        .bg(tok::inset())
        .border_b_1()
        .border_color(tok::border())
        .font(mono_font())
        .text_size(px(11.))
        .text_color(tok::muted())
        .child(
            div().flex().items_center().gap(px(8.))
                .child(div().size(px(8.)).rounded_full().bg(tok::green()))
                .child("daemon 运行中")
        )
        .child(format!("PID {}", tray::daemon_pid()))
        .child(format!("运行 {uptime}"))
        .child(format!("自身 {self_txt}"))
        .child(format!("采样 {sample_txt}"))
        .child(div().flex_1())
        .child(div().text_color(tok::faint()).child(format!("{ac_txt} · {admin_txt}")))
}

pub fn nav_rail(
    page: usize,
    snap: &Snapshot,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let mem_pct = snap.mon.mem.last().copied().unwrap_or(f32::NAN);
    let mem_th = settings::get_u64("mem_threshold", 92) as f32;
    let mem_badge = mem_pct.is_finite() && mem_pct >= mem_th;
    div()
        .w(px(196.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .bg(tok::window())
        .border_r_1()
        .border_color(tok::border())
        .px(px(12.))
        .py(px(12.))
        .child(nav_item(0, page, IconName::LayoutDashboard, "概览", None,
            if mem_badge { Some(format!("内存 {:.0}%", mem_pct)) } else { None }, cx))
        .child(section_label("控制"))
        .child(nav_item(1, page, IconName::Zap, "性能", Some("Fn+Q"), None, cx))
        .child(nav_item(2, page, IconName::Wifi, "网络", None, None, cx))
        .child(nav_item(3, page, IconName::BatteryCharging, "电源与电池", None, None, cx))
        .child(nav_item(4, page, IconName::Volume2, "音视频", None, None, cx))
        .child(section_label("系统"))
        .child(nav_item(5, page, IconName::Cpu, "硬件信息", None, None, cx))
        .child(nav_item(6, page, IconName::Trash, "清理", None, None, cx))
        .child(nav_item(7, page, IconName::Settings, "设置", Some("Ctrl+,"), None, cx))
}

fn section_label(text: &str) -> impl IntoElement {
    div()
        .text_size(px(11.))
        .text_color(tok::faint())
        .pt(px(16.))
        .pb(px(4.))
        .px(px(8.))
        .child(text.to_string())
}

fn nav_item(
    ix: usize,
    active: usize,
    icon: IconName,
    label: &str,
    kbd: Option<&str>,
    badge: Option<String>,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let selected = ix == active;
    div()
        .id(SharedString::from(format!("nav-{ix}")))
        .relative()
        .flex()
        .items_center()
        .h(px(36.))
        .gap(px(8.))
        .px(px(12.))
        .rounded(px(8.))
        .border_1()
        .cursor_pointer()
        .active(|s| s.opacity(0.82))
        .when(selected, |d| {
            d.bg(tok::accent_dim())
                .border_color(tok::accent().alpha(0.35))
                .child(
                    div()
                        .absolute()
                        .left(px(0.))
                        .top(px(6.))
                        .bottom(px(6.))
                        .w(px(3.))
                        .rounded_r(px(2.))
                        .bg(tok::accent())
                        .with_animation(
                            SharedString::from(format!("nav-ind-{ix}")),
                            Animation::new(Duration::from_millis(160)).with_easing(ease_out_quint()),
                            |el, d| el.opacity(d),
                        ),
                )
        })
        .when(!selected, |d| d.border_color(tok::window()).hover(|s| s.bg(tok::panel2())))
        .child(
            Icon::new(icon).size(px(16.))
                .text_color(if selected { tok::accent() } else { tok::muted() })
        )
        .child(
            div().text_size(px(13.))
                .text_color(if selected { tok::accent() } else { tok::muted() })
                .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
                .child(label.to_string())
        )
        .child(div().flex_1())
        .when_some(badge, |d, b| d.child(
            div().font(mono_font()).text_size(px(10.)).text_color(tok::amber())
                .border_1().border_color(tok::amber().alpha(0.4)).bg(tok::amber().alpha(0.1))
                .rounded(px(4.)).px(px(6.)).py(px(2.)).child(b)
        ))
        .when_some(kbd, |d, k| d.child(keycap(k)))
        .on_click(cx.listener(move |_, _, _, cx| {
            tray::PAGE.store(ix, Ordering::Relaxed);
            cx.notify();
        }))
}

/// Right rail: Event log + resident daemon behavior + quick toggles (P1-6).
pub fn right_rail(
    snap: &Snapshot,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    // Show newest events at the top so latest actions are visible without scrolling.
    let tail: Vec<events::Event> = events::recent_rev(60);
    let slow_close = slow.clone();
    let autostart = settings::get_bool("autostart", false);
    let close_hide = settings::get("close_action").as_deref() != Some("exit");
    let sc = if snap.mon.self_cpu.is_finite() { format!("{:.1}%", snap.mon.self_cpu) } else { "—".into() };
    let sm = if snap.mon.self_mem_mb.is_finite() { format!("{:.0} MB", snap.mon.self_mem_mb) } else { "—".into() };
    let osd_on = settings::get_bool("osd", true);
    let alerts_on = settings::get_bool("alerts", true);
    let cur_int = sample_interval();
    let int_idx = if cur_int <= 0.0 { 2 } else if cur_int >= 5.0 { 1 } else { 0 };

    div()
        .w(px(284.))
        .flex_shrink_0()
        .h_full()
        .flex()
        .flex_col()
        .gap(px(12.))
        .bg(tok::window())
        .border_l_1()
        .border_color(tok::border())
        .px(px(14.))
        .py(px(14.))
        .overflow_hidden()
        // Event log header
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::text()).child("事件日志"))
                .child(div().flex_1())
                .child(ghost_btn("rail-open-log", "文件", |_, _, _| {
                    crate::ffi::open_in_explorer(&events::log_path());
                }))
                .child(
                    div()
                        .id("rail-collapse")
                        .size(px(24.))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(tok::panel2()))
                        .child(Icon::new(IconName::ChevronRight).size(px(14.)).text_color(tok::muted()))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            slow_close.lock().unwrap_or_else(|e| e.into_inner()).right_rail_open = false;
                            settings::set_bool("right_rail", false);
                            cx.notify();
                        })),
                ),
        )
        // Event log scroll area
        .child(
            div()
                .id("rail-log-scroll")
                .flex_1()
                .min_h(px(160.))
                .bg(tok::inset())
                .border_1()
                .border_color(tok::border())
                .rounded(px(10.))
                .p(px(10.))
                .overflow_y_scrollbar()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .font(mono_font())
                        .text_size(px(11.))
                        .when(tail.is_empty(), |d| {
                            d.child(div().text_color(tok::faint()).child("暂无事件"))
                        })
                        .children(tail.into_iter().map(|e| {
                            let color = match e.level {
                                Level::Ok => tok::green(),
                                Level::Warn => tok::amber(),
                                Level::Err => tok::red(),
                                Level::Acc => tok::accent(),
                                Level::Info => tok::muted(),
                            };
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(1.))
                                .pb(px(4.))
                                .border_b_1()
                                .border_color(tok::border().alpha(0.5))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .text_size(px(10.))
                                        .text_color(tok::faint())
                                        .child(events::fmt_time(e.ts))
                                        .child(format!("[{}]", e.source)),
                                )
                                .child(
                                    div()
                                        .text_color(color)
                                        .line_height(px(15.))
                                        .child(e.msg),
                                )
                        })),
                ),
        )
        // Resident behavior section
        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::text()).child("常驻行为"))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(rail_kv("开机自启", if autostart { "on" } else { "off" }))
                .child(rail_kv("关闭窗口", if close_hide { "隐藏到托盘" } else { "退出" }))
                .child(rail_kv("隐藏采样", "5s / 事件驱动"))
                .child(rail_kv("自身占用", &format!("{sc} · {sm}"))),
        )
        .child(
            rows()
                .child(row(
                    false,
                    "模式 OSD",
                    None,
                    Switch::new("rail-osd-sw")
                        .checked(osd_on)
                        .color(tok::accent_fill())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let next = !settings::get_bool("osd", true);
                            settings::set_bool("osd", next);
                            events::log(Level::Info, "ui", format!("osd = {}", if next { "on" } else { "off" }));
                            cx.notify();
                        })),
                ))
                .child(row(
                    true,
                    "阈值告警",
                    Some("仅内存/温度持续超限时提醒，单次尖峰不打扰。"),
                    Switch::new("rail-alerts-sw")
                        .checked(alerts_on)
                        .color(tok::accent_fill())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let next = !settings::get_bool("alerts", true);
                            settings::set_bool("alerts", next);
                            events::log(Level::Info, "ui", format!("threshold alerts = {}", if next { "on" } else { "off" }));
                            cx.notify();
                        })),
                ))
                .child(row(
                    true,
                    "采样",
                    None,
                    seg("rail-sample-seg", &["1s", "5s", "暂停"], int_idx, cx, |i, _| {
                        let v = ["1", "5", "0"][i];
                        settings::set("sample_secs", v);
                        events::log(Level::Info, "ui", format!("sample interval = {}s", v));
                        notify_visible();
                    }),
                )),
        )
}

fn rail_kv(k: &str, v: &str) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .justify_between()
        .text_size(px(12.))
        .child(div().text_color(tok::muted()).child(k.to_string()))
        .child(div().font(mono_font()).text_size(px(11.)).text_color(tok::text()).child(v.to_string()))
}


