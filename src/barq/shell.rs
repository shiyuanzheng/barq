//! Shell: custom titlebar (Barq logo), minimal status bar, collapsible left
//! nav rail (auto icon-only on narrow windows), and overlay right event-log rail.
//! Strict token-by-role compliance (DESIGN-system-barq.md).
use super::state::*;
use super::theme::{self, fs, h, lh, mono_font, radius, space, tok};
use super::widgets::{ghost_btn, keycap, status_dot};
use crate::events::{self, Level};
use crate::{settings, tray};
use gpui_kit::{
    AnimationExt as _, Context, FontWeight, IntoElement, ParentElement, SharedString, SpringAnimation,
    Styled, Window, WindowControlArea, div, img, prelude::*, px,
};
use gpui_kit::component::{Icon, scroll::ScrollableElement as _, tooltip::Tooltip};
use gpui_kit::assets::IconName;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Instant;

/// Barq logo loaded from embedded res/logo-centered-256.png.
fn barq_mark() -> impl IntoElement {
    img("barq-logo.png")
        .size(px(24.))
        .rounded(px(radius::SM))
}

pub fn titlebar(
    _snap: &Snapshot,
    _start: Instant,
    slow: &Arc<Mutex<Slow>>,
    rail_open: bool,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let slow_pal = slow.clone();
    let slow_rail = slow.clone();
    // Only the dedicated spacer carries WindowControlArea::Drag so WM_NCHITTEST
    // never swallows child button clicks.
    div()
        .id("titlebar")
        .flex()
        .items_center()
        .gap(px(space::SM))
        .h(px(44.))
        .pl(px(space::LG))
        .pr(px(space::SM))
        .bg(tok::sidebar())
        .border_b_1()
        .border_color(tok::border())
        .child(
            div()
                .id("titlebar-drag")
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .window_control_area(WindowControlArea::Drag)
                .child(barq_mark())
                .child(
                    div()
                        .text_size(px(fs::SECTION))
                        .line_height(px(lh::SECTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::text())
                        .child("Barq"),
                ),
        )
        // refined-v2: no AC pill in the titlebar (status lives in sidebar foot).
        // Command palette trigger (210px search field)
        .child(
            div()
                .id("tb-palette-btn")
                .w(px(212.))
                .flex()
                .items_center()
                .gap(px(space::SM))
                .h(px(h::TOOLBAR))
                .px(px(space::SM))
                .rounded(px(radius::SM))
                .bg(tok::inset())
                .border_1()
                .border_color(tok::border())
                .cursor_pointer()
                .hover(|s| s.border_color(tok::border2()).bg(tok::wash_hover()))
                .active(|s| s.bg(tok::wash_pressed()))
                .focus_visible(|s| s.border_color(tok::focus_ring()))
                .child(Icon::new(IconName::Search).size(px(12.)).text_color(tok::faint()))
                .child(div().flex_1().text_size(px(fs::SUB)).line_height(px(lh::SUB)).text_color(tok::muted()).child("搜索命令"))
                .child(keycap("Ctrl+K"))
                .on_click(cx.listener(move |_, _, _, cx| {
                    let mut g = slow_pal.lock().unwrap_or_else(|e| e.into_inner());
                    if g.palette_open {
                        g.request_close_palette();
                    } else {
                        g.open_palette();
                    }
                    cx.notify();
                })),
        )
        // Event log icon button (refined-v2: icon only, no text chip)
        .child(
            div()
                .id("tb-rail-btn")
                .size(px(h::TOOLBAR))
                .rounded(px(radius::SM))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(rail_open, |d| d.bg(tok::wash_selected()))
                .hover(|s| s.bg(tok::panel2()))
                .active(|s| s.bg(tok::wash_pressed()))
                .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
                .tooltip(|w, cx| Tooltip::new("事件日志").build(w, cx))
                .child(
                    Icon::new(IconName::Activity)
                        .size(px(16.))
                        .text_color(if rail_open { tok::accent() } else { tok::muted() }),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    let mut g = slow_rail.lock().unwrap_or_else(|e| e.into_inner());
                    let next = !g.right_rail_open;
                    if next {
                        g.open_rail();
                    } else {
                        g.request_close_rail();
                    }
                    settings::set_bool("right_rail", next);
                    cx.notify();
                })),
        )
        // Window buttons
        .child(win_btn("min-btn", IconName::Minus, "最小化", cx, |_, window, _| { window.minimize_window(); }))
        .child(win_btn("max-btn", IconName::Square, "最大化 / 还原", cx, |_, window, _| { window.zoom_window(); }))
        .child(
            div()
                .id("close-btn")
                .w(px(36.))
                .h(px(h::CTRL))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::SM))
                .cursor_pointer()
                .text_color(tok::muted())
                .hover(|s| s.bg(tok::red()).text_color(tok::on_danger()))
                .active(|s| s.bg(tok::red().alpha(0.82)))
                .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
                .tooltip(|w, cx| Tooltip::new("关闭").build(w, cx))
                .child(Icon::new(IconName::X).size(px(16.)))
                .on_click(cx.listener(|_, _, window, cx| {
                    if settings::get("close_action").as_deref() == Some("exit") {
                        events::log(events::Level::Warn, "ui", "window close = exit (setting)");
                        crate::shutdown_tray_window();
                        std::thread::sleep(std::time::Duration::from_millis(60));
                        std::process::exit(0);
                    }
                    super::hide_to_tray(window, cx);
                })),
        )
}

fn win_btn(
    id: &str,
    icon: IconName,
    tip: &'static str,
    _cx: &mut Context<super::BarqApp>,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(SharedString::from(id.to_string()))
        .w(px(36.))
        .h(px(h::CTRL))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::SM))
        .cursor_pointer()
        .hover(|s| s.bg(tok::wash_hover()))
        .active(|s| s.bg(tok::wash_pressed()))
        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
        .tooltip(move |w, cx| Tooltip::new(tip).build(w, cx))
        .child(Icon::new(icon).size(px(12.)).text_color(tok::muted()))
        .on_click(on_click)
}

pub fn nav_rail(
    page: usize,
    collapsed: bool,
    snap: &Snapshot,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let mem_pct = snap.mon.mem.last().copied().unwrap_or(f32::NAN);
    let mem_th = settings::get_u64("mem_threshold", 92) as f32;
    let mem_badge = mem_pct.is_finite() && mem_pct >= mem_th;
    let target_w = if collapsed { 56.0_f32 } else { 202.0_f32 };
    let slow_nav = slow.clone();
    let anim_on = theme::motion::enabled();

    let _ = (snap, mem_pct, mem_th, mem_badge);
    let rail = div()
        .w(px(target_w))
        .flex_shrink_0()
        .overflow_hidden()
        .flex()
        .flex_col()
        .gap(px(2.))
        .bg(tok::sidebar())
        .border_r_1()
        .border_color(tok::border())
        .px(px(12.))
        .py(px(space::LG))
        .child(nav_item(
            0,
            page,
            collapsed,
            IconName::LayoutDashboard,
            "概览",
            None,
            None,
            cx,
        ))
        .when(!collapsed, |d| d.child(section_label("控制")))
        .when(collapsed, |d| d.child(div().h(px(space::SM))))
        .child(nav_item(1, page, collapsed, IconName::Zap, "性能", Some("Fn+Q"), None, cx))
        .child(nav_item(2, page, collapsed, IconName::Wifi, "网络", None, None, cx))
        .child(nav_item(3, page, collapsed, IconName::BatteryCharging, "电源与电池", None, None, cx))
        .child(nav_item(4, page, collapsed, IconName::Volume2, "音视频", None, None, cx))
        .child(nav_item(tray::pages::DEVICES, page, collapsed, IconName::SlidersHorizontal, "设备控制", None, None, cx))
        .when(!collapsed, |d| d.child(section_label("系统")))
        .when(collapsed, |d| d.child(div().h(px(space::SM))))
        .child(nav_item(5, page, collapsed, IconName::Cpu, "硬件信息", None, None, cx))
        .child(nav_item(6, page, collapsed, IconName::Trash, "清理", None, None, cx))
        .child(div().flex_1())
        .child(
            div()
                .border_t_1()
                .border_color(tok::border())
                .pt(px(space::SM))
                .mt(px(space::SM))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(nav_item(7, page, collapsed, IconName::Settings, "设置", Some("Ctrl+,"), None, cx))
                .child(
                    div()
                        .id("nav-collapse-btn")
                        .flex()
                        .items_center()
                        .when(collapsed, |d| d.justify_center())
                        .h(px(h::NAV))
                        .gap(px(space::SM))
                        .px(px(if collapsed { 0.0 } else { space::MD }))
                        .rounded(px(radius::SM))
                        .cursor_pointer()
                        .text_color(tok::muted())
                        .hover(|s| s.bg(tok::wash_hover()).text_color(tok::text()))
                        .active(|s| s.bg(tok::wash_pressed()))
                        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
                        .when(collapsed, |d| {
                            d.tooltip(|w, cx| Tooltip::new("展开侧栏").build(w, cx))
                        })
                        .child(
                            Icon::new(if collapsed {
                                IconName::ChevronRight
                            } else {
                                IconName::ChevronLeft
                            })
                            .size(px(16.))
                            .text_color(tok::muted()),
                        )
                        .when(!collapsed, |d| {
                            d.child(
                                div()
                                    .text_size(px(fs::SUB))
                                    .line_height(px(lh::SUB))
                                    .text_color(tok::muted())
                                    .child("收起侧栏"),
                            )
                        })
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let mut g = slow_nav.lock().unwrap_or_else(|e| e.into_inner());
                            let next = !g.nav_collapsed;
                            g.nav_collapsed = next;
                            settings::set_bool("nav_collapsed", next);
                            cx.notify();
                        })),
                ),
        );
    if anim_on {
        rail.with_spring(
            "nav-rail-width",
            SpringAnimation::new(theme::motion::SPRING_SNAPPY)
                .to(target_w)
                .with_epsilon(0.5),
            |el, cur_w| el.w(px(cur_w)),
        )
        .into_any_element()
    } else {
        rail.into_any_element()
    }
}

fn section_label(text: &str) -> impl IntoElement {
    div()
        .text_size(px(fs::META))
        .line_height(px(15.))
        .font_weight(FontWeight::MEDIUM)
        .text_color(tok::faint())
        .pt(px(space::LG))
        .pb(px(space::XS))
        .px(px(space::SM))
        .child(text.to_string())
}

/// Instant navigation selection: wash_selected + crisp 3px left accent bar
/// rendered on the exact same frame (no fade-in delay or gap).
fn nav_item(
    ix: usize,
    active: usize,
    collapsed: bool,
    icon: IconName,
    label: &str,
    kbd: Option<&str>,
    badge: Option<String>,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let selected = ix == active;
    let tip_text = label.to_string();
    let badge_present = badge.is_some();
    div()
        .id(SharedString::from(format!("nav-{ix}")))
        .relative()
        .flex()
        .items_center()
        .when(collapsed, |d| d.justify_center())
        .h(px(h::NAV))
        .gap(px(space::SM))
        .px(px(if collapsed { 0.0 } else { space::MD }))
        .rounded(px(radius::SM))
        .cursor_pointer()
        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
        .when(selected, |d| {
            d.bg(tok::wash_selected())
                .child(
                div()
                    .absolute()
                    .left(px(0.))
                    .top(px(8.))
                    .bottom(px(8.))
                    .w(px(3.))
                    .rounded_r(px(2.))
                    .bg(tok::accent()),
            )
        })
        .when(!selected, |d| {
            d.hover(|s| s.bg(tok::wash_hover())).active(|s| s.bg(tok::wash_pressed()))
        })
        .when(collapsed, |d| {
            d.tooltip(move |w, cx| Tooltip::new(tip_text.clone()).build(w, cx))
        })
        .child(
            Icon::new(icon)
                .size(px(16.))
                .text_color(if selected { tok::accent() } else { tok::muted() }),
        )
        .when(!collapsed, |d| {
            d.child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_size(px(fs::BODY))
                    .line_height(px(lh::BODY))
                    .text_color(if selected { tok::text() } else { tok::muted() })
                    .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
                    .child(label.to_string()),
            )
            .child(div().flex_1())
            .when_some(badge, |d, b| {
                d.child(
                    div()
                        .h(px(20.))
                        .px(px(space::XS))
                        .flex()
                        .items_center()
                        .font(mono_font())
                        .text_size(px(fs::META)).line_height(px(lh::META))
                        .text_color(tok::amber())
                        .bg(tok::amber().alpha(0.12))
                        .border_1()
                        .border_color(tok::amber().alpha(0.32))
                        .rounded(px(radius::XS))
                        .child(b),
                )
            })
            .when_some(kbd, |d, k| d.child(keycap(k)))
        })
        .when(collapsed && badge_present, |d| {
            d.child(
                div()
                    .absolute()
                    .top(px(8.))
                    .right(px(8.))
                    .child(status_dot(tok::amber())),
            )
        })
        .on_click(cx.listener(move |_, _, _, cx| {
            tray::PAGE.store(ix, Ordering::Relaxed);
            cx.notify();
        }))
}

/// Overlay right rail: Event log only (bottom control block removed per 2026-12-31 audit).
/// Rendered inside an absolute overlay layer so toggling it NEVER reflows main content.
pub fn right_rail(
    _snap: &Snapshot,
    events_list: &[events::Event],
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let slow_close = slow.clone();
    let slow_hover = slow.clone();
    let unread = slow.lock().unwrap_or_else(|e| e.into_inner()).unread_events;

    div()
        .w(px(320.))
        .h_full()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .bg(tok::overlay())
        .border_l_1()
        .border_color(tok::border2())
        .px(px(space::LG))
        .py(px(space::LG))
        .overflow_hidden()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .child(
                    div()
                        .text_size(px(fs::SECTION)).line_height(px(lh::SECTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tok::text())
                        .child("事件日志"),
                )
                .when(unread > 0, |d| {
                    d.child(
                        div()
                            .font(mono_font())
                            .text_size(px(fs::META)).line_height(px(lh::META))
                            .text_color(tok::accent())
                            .child(format!("+{unread}")),
                    )
                })
                .child(div().flex_1())
                .child(ghost_btn("rail-open-log", "文件", |_, _, _| {
                    crate::ffi::open_in_explorer(&events::log_path());
                }))
                .child(
                    div()
                        .id("rail-collapse")
                        .size(px(h::BADGE))
                        .rounded(px(radius::SM))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(tok::wash_hover()))
                        .active(|s| s.bg(tok::wash_pressed()))
                        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
                        .tooltip(|w, cx| Tooltip::new("关闭 (Esc)").build(w, cx))
                        .child(Icon::new(IconName::X).size(px(12.)).text_color(tok::muted()))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let mut g = slow_close.lock().unwrap_or_else(|e| e.into_inner());
                            g.request_close_rail();
                            settings::set_bool("right_rail", false);
                            cx.notify();
                        })),
                ),
        )
        // Event log scroll area (hover freezes order — Argus discipline)
        .child(
            div()
                .id("rail-log-wrap")
                .flex_1()
                .min_h(px(160.))
                .bg(tok::inset())
                .border_1()
                .border_color(tok::border())
                .rounded(px(radius::SM))
                .overflow_hidden()
                .on_hover(move |hovered, _, _| {
                    let mut g = slow_hover.lock().unwrap_or_else(|e| e.into_inner());
                    g.log_hovered = *hovered;
                    if !*hovered {
                        g.unread_events = 0;
                    }
                })
                .child(
                    div()
                        .id("rail-log-scroll")
                        .size_full()
                        .p(px(space::MD))
                        .overflow_y_scrollbar()
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(space::XS))
                                .font(mono_font())
                                .text_size(px(fs::META)).line_height(px(lh::META))
                                .when(events_list.is_empty(), |d| {
                                    d.child(div().text_color(tok::faint()).child("暂无事件"))
                                })
                                .children(events_list.iter().map(|e| {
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
                                        .gap(px(2.))
                                        .pb(px(space::XS))
                                        .border_b_1()
                                        .border_color(tok::border())
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(space::SM))
                                                .text_size(px(fs::META)).line_height(px(lh::META))
                                                .text_color(tok::faint())
                                                .child(events::fmt_time(e.ts))
                                                .child(format!("[{}]", e.source)),
                                        )
                                        .child(
                                            div()
                                                .text_color(color)
                                                .line_height(px(16.))
                                                .child(e.msg.clone()),
                                        )
                                })),
                        ),
                ),
        )
}
