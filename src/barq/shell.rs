//! Shell: custom titlebar (Barq + feather-lightning logo), status bar,
//! left nav rail, right rail (event log + resident behavior).
//! DESIGN-final v2.8 layout. 4px grid. No dead vertical holes.
use super::state::*;
use super::theme::{tok, mono_font};
use crate::{events, settings, tray};
use gpui_kit::{
    div, px, rgb, Context, FontWeight, IntoElement, ParentElement, SharedString, Styled,
    Window, MouseButton, WindowControlArea, prelude::*,
};
use gpui_kit::component::{Icon, Sizable as _, scroll::ScrollableElement as _};
use gpui_kit::assets::IconName;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Barq logo: feather + lightning mark (inline SVG from BRAND logo.svg,
/// simplified to flat accent tile for titlebar).
fn barq_mark() -> impl IntoElement {
    div()
        .size(px(20.))
        .rounded(px(5.))
        .bg(tok::accent())
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(0x06202f))
                .child("B"),
        )
}

pub fn titlebar(
    start: Instant,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    div()
        .id("titlebar")
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(42.))
        .px(px(14.))
        .bg(tok::window())
        .border_b_1()
        .border_color(tok::border())
        .window_control_area(WindowControlArea::Drag)
        .on_mouse_down(MouseButton::Left, |_, window, _| {
            window.start_window_move();
        })
        .child(barq_mark())
        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("Barq"))
        .child(
            div().font(mono_font()).text_size(px(11.)).text_color(tok::faint())
                .child("v0.2 · for ThinkBook 14+")
        )
        .child(div().flex_1())
        // window buttons
        .child(win_btn("min-btn", "—", cx, |_, window, _| { window.minimize_window(); }))
        .child(win_btn("max-btn", "▢", cx, |_, window, _| { window.zoom_window(); }))
        .child(
            div()
                .id("close-btn")
                .w(px(44.)).h(px(34.))
                .flex().items_center().justify_center()
                .rounded(px(7.))
                .cursor_pointer()
                .text_color(tok::muted())
                .hover(|s| s.bg(tok::red()).text_color(tok::text()))
                .child("✕")
                .on_click(cx.listener(|_, _, window, cx| {
                    // close = hide to tray (unless setting says exit)
                    if settings::get("close_action").as_deref() == Some("exit") {
                        events::log(events::Level::Warn, "ui", "window close = exit (setting)");
                        std::process::exit(0);
                    }
                    super::hide_to_tray(window, cx);
                }))
        )
}

fn win_btn(
    id: &str,
    glyph: &str,
    cx: &mut Context<super::BarqApp>,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(SharedString::from(id.to_string()))
        .w(px(44.)).h(px(34.))
        .flex().items_center().justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .text_color(tok::muted())
        .hover(|s| s.bg(tok::panel2()).text_color(tok::text()))
        .child(glyph.to_string())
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
    let ac_txt = if snap.on_battery { "电池供电" } else { "AC 接入" };
    let admin_txt = if is_admin() { "管理员" } else { "标准用户" };
    div()
        .flex()
        .items_center()
        .gap(px(22.))
        .px(px(14.))
        .py(px(7.))
        .bg(tok::inset())
        .border_b_1()
        .border_color(tok::border())
        .font(mono_font())
        .text_size(px(11.5))
        .text_color(tok::muted())
        .child(
            div().flex().items_center().gap(px(6.))
                .child(div().size(px(7.)).rounded_full().bg(tok::green()))
                .child("daemon running")
        )
        .child(format!("pid {}", std::process::id()))
        .child(format!("uptime {uptime}"))
        .child(format!("self {self_txt}"))
        .child(format!("采样 {sample_txt}"))
        .child(div().flex_1())
        .child(div().text_color(tok::faint()).child(format!("{ac_txt} · {admin_txt} · 实测数据")))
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
        .flex()
        .flex_col()
        .bg(tok::window())
        .border_r_1()
        .border_color(tok::border())
        .px(px(10.))
        .py(px(14.))
        .child(nav_item(0, page, IconName::LayoutDashboard, "概览", None,
            if mem_badge { Some(format!("MEM {:.0}%", mem_pct)) } else { None }, cx))
        .child(section_label("CONTROL"))
        .child(nav_item(1, page, IconName::Zap, "性能", Some("Fn+Q"), None, cx))
        .child(nav_item(2, page, IconName::Wifi, "网络", None, None, cx))
        .child(nav_item(3, page, IconName::BatteryCharging, "电源与电池", None, None, cx))
        .child(nav_item(4, page, IconName::Volume2, "音视频", None, None, cx))
        .child(section_label("SYSTEM"))
        .child(nav_item(5, page, IconName::Cpu, "硬件信息", None, None, cx))
        .child(nav_item(6, page, IconName::Trash, "清理", None, None, cx))
        .child(nav_item(7, page, IconName::Settings, "设置", Some("Ctrl+,"), None, cx))
        .child(div().flex_1())
        .child(
            div().flex().items_center().gap(px(6.))
                .px(px(10.)).pt(px(10.))
                .border_t_1().border_color(tok::border())
                .child(div().size(px(7.)).rounded_full().bg(tok::green()))
                .child(div().text_size(px(12.)).text_color(tok::muted()).child("daemon"))
        )
}

fn section_label(text: &str) -> impl IntoElement {
    div()
        .font(mono_font())
        .text_size(px(10.5))
        .text_color(tok::faint())
        .pt(px(13.))
        .pb(px(5.))
        .px(px(10.))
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
        .flex()
        .items_center()
        .gap(px(9.))
        .px(px(10.))
        .py(px(7.))
        .rounded(px(8.))
        .cursor_pointer()
        .when(selected, |d| d.bg(tok::accent_dim()))
        .when(!selected, |d| d.hover(|s| s.bg(tok::panel2())))
        .child(
            Icon::new(icon).size(px(15.))
                .text_color(if selected { tok::accent() } else { tok::muted() })
        )
        .child(
            div().text_size(px(13.5))
                .text_color(if selected { tok::accent() } else { tok::muted() })
                .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
                .child(label.to_string())
        )
        .child(div().flex_1())
        .when_some(badge, |d, b| d.child(
            div().font(mono_font()).text_size(px(10.5)).text_color(tok::amber())
                .border_1().border_color(rgb(0x5a431c)).bg(rgb(0x2a2010))
                .rounded_full().px(px(7.)).child(b)
        ))
        .when_some(kbd, |d, k| d.child(
            div().font(mono_font()).text_size(px(10.)).text_color(tok::faint())
                .border_1().border_color(tok::border()).rounded(px(4.)).px(px(4.))
                .child(k.to_string())
        ))
        .on_click(cx.listener(move |_, _, _, cx| {
            tray::PAGE.store(ix, Ordering::Relaxed);
            cx.notify();
        }))
}

pub fn right_rail(
    snap: &Snapshot,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let evts = events::recent();
    let tail: Vec<_> = evts.iter().rev().take(60).cloned().collect();
    let autostart = settings::get_bool("autostart", false);
    let close_action = settings::get("close_action").unwrap_or_else(|| "hide".into());
    let close_txt = if close_action == "exit" { "退出" } else { "隐藏到托盘" };
    let self_cpu = snap.mon.self_cpu;
    let self_mem = snap.mon.self_mem_mb;
    let self_txt = if self_cpu.is_finite() && self_mem.is_finite() {
        format!("{:.1}% · {:.0} MB", self_cpu, self_mem)
    } else { "—".into() };
    let osd_on = settings::get_bool("osd", true);
    let alerts_on = settings::get_bool("alerts", true);
    let sample_ix = match settings::get("sample_secs").as_deref() {
        Some("5") => 1, Some("0") => 2, _ => 0,
    };

    div()
        .w(px(302.))
        .flex()
        .flex_col()
        .bg(tok::window())
        .border_l_1()
        .border_color(tok::border())
        .px(px(14.))
        .py(px(16.))
        .gap(px(14.))
        .overflow_y_scrollbar()
        // event log
        .child(
            div().flex().flex_col().gap(px(9.))
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("事件日志"))
                .child(
                    div()
                        .bg(tok::inset())
                        .border_1().border_color(tok::border())
                        .rounded(px(10.))
                        .p(px(12.))
                        .h(px(252.))
                        .overflow_y_scrollbar()
                        .font(mono_font())
                        .text_size(px(11.))
                        .line_height(px(20.))
                        .text_color(tok::muted())
                        .children(tail.iter().map(|e| {
                            let color = match e.level {
                                events::Level::Ok => tok::green(),
                                events::Level::Warn => tok::amber(),
                                events::Level::Err => tok::red(),
                                events::Level::Acc => tok::accent(),
                                events::Level::Info => tok::muted(),
                            };
                            div().flex().gap(px(6.))
                                .child(div().text_color(tok::faint()).child(events::fmt_time(e.ts)))
                                .child(div().text_color(color).child(format!("[{}]", e.source)))
                                .child(div().flex_1().text_color(tok::muted()).child(e.msg.clone()))
                        }))
                )
        )
        // resident behavior
        .child(
            div().flex().flex_col().gap(px(9.))
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child("常驻行为"))
                .child(kv_row("开机自启（daemon）", if autostart { "on" } else { "off" }))
                .child(kv_row("关闭窗口", close_txt))
                .child(kv_row("窗口隐藏时采样", "5s / 事件驱动"))
                .child(kv_row("自身占用", &self_txt))
                .child(
                    div().bg(tok::panel()).border_1().border_color(tok::border())
                        .rounded(px(11.)).mt(px(6.)).overflow_hidden()
                        .child(switch_row("模式切换 OSD", osd_on, "osd", cx))
                        .child(switch_row("阈值告警", alerts_on, "alerts", cx))
                        .child(
                            div().flex().items_center().px(px(14.)).py(px(10.))
                                .border_t_1().border_color(tok::border())
                                .child(div().text_size(px(13.5)).child("采样间隔"))
                                .child(div().flex_1())
                                .child(sample_seg(sample_ix, cx))
                        )
                )
        )
        // fill remaining space so no dead hole
        .child(div().flex_1())
}

fn kv_row(label: &str, val: &str) -> impl IntoElement {
    div()
        .flex().justify_between()
        .py(px(6.))
        .border_b_1().border_color(tok::border())
        .text_size(px(12.5))
        .text_color(tok::muted())
        .child(label.to_string())
        .child(div().font(mono_font()).font_weight(FontWeight::SEMIBOLD).text_color(tok::text()).child(val.to_string()))
}

fn switch_row(label: &str, checked: bool, key: &str, cx: &mut Context<super::BarqApp>) -> impl IntoElement {
    let key = key.to_string();
    div()
        .flex().items_center()
        .px(px(14.)).py(px(10.))
        .border_t_1().border_color(tok::border())
        .child(div().text_size(px(13.5)).child(label.to_string()))
        .child(div().flex_1())
        .child(
            gpui_kit::component::switch::Switch::new(SharedString::from(format!("rr-{key}")))
                .checked(checked)
                .color(tok::accent())
                .on_click(cx.listener(move |_, checked, _, cx| {
                    settings::set_bool(&key, *checked);
                    events::log(events::Level::Ok, "ui", format!("setting: {key} = {}", if *checked { "on" } else { "off" }));
                    cx.notify();
                }))
        )
}

fn sample_seg(ix: usize, cx: &mut Context<super::BarqApp>) -> impl IntoElement {
    use gpui_kit::component::tab::{Tab, TabBar};
    TabBar::new("sample-seg")
        .segmented()
        .small()
        .selected_index(ix)
        .child(Tab::new().label("1s"))
        .child(Tab::new().label("5s"))
        .child(Tab::new().label("暂停"))
        .on_click(cx.listener(|_, ix, _, cx| {
            let val = match ix { 1 => "5", 2 => "0", _ => "1" };
            settings::set("sample_secs", val);
            super::state::notify_visible();
            events::log(events::Level::Info, "ui", format!("sampling = {val}s"));
            cx.notify();
        }))
}

/// Placeholder page for phase-2 migrations.
pub fn migrating_page(label: &str) -> impl IntoElement {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::muted()).child(label.to_string()))
        .child(div().text_size(px(12.5)).text_color(tok::faint()).child("迁移中 · 第 2 期实现"))
}
