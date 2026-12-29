//! Global overlays: toast notifications + PawnIO sensor enable modal +
//! Ctrl+K command palette.
use super::actions;
use super::pages;
use super::state::*;
use super::theme::{mono_font, tok};
use super::widgets::btn;
use super::BarqApp;
use crate::{events, tray};
use gpui_kit::{
    Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px, rgb,
};
use gpui_kit::component::scroll::ScrollableElement as _;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const TOAST_TTL: Duration = Duration::from_secs(4);

/// Prune expired toasts and render active ones bottom-right.
pub fn toasts(slow: &Arc<Mutex<Slow>>, cx: &mut Context<BarqApp>) -> Option<impl IntoElement> {
    let active: Vec<(usize, String, bool)> = {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        g.toasts.retain(|t| t.at.elapsed() < TOAST_TTL);
        if g.toasts.is_empty() {
            return None;
        }
        g.toasts
            .iter()
            .enumerate()
            .map(|(i, t)| (i, t.msg.clone(), t.err))
            .collect()
    };
    let slow_click = slow.clone();
    Some(
        div()
            .absolute()
            .bottom(px(18.))
            .right(px(320.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .max_w(px(380.))
            .children(active.into_iter().map(|(i, msg, err)| {
                let border = if err { tok::red().alpha(0.65) } else { tok::border2() };
                let accent = if err { tok::red() } else { tok::green() };
                let sl = slow_click.clone();
                div()
                    .id(SharedString::from(format!("toast-{i}")))
                    .flex()
                    .items_start()
                    .gap(px(10.))
                    .bg(tok::panel2())
                    .border_1()
                    .border_color(border)
                    .rounded(px(10.))
                    .px(px(14.))
                    .py(px(10.))
                    .cursor_pointer()
                    .child(div().size(px(8.)).mt(px(5.)).rounded_full().bg(accent))
                    .child(
                        div()
                            .text_size(px(12.5))
                            .text_color(tok::text())
                            .line_height(px(18.))
                            .child(msg),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let mut g = sl.lock().unwrap_or_else(|e| e.into_inner());
                        if i < g.toasts.len() {
                            g.toasts.remove(i);
                        }
                        cx.notify();
                    }))
            })),
    )
}

/// Modal confirming PawnIO IntelMSR sensor enablement.
pub fn sensor_modal(slow: &Arc<Mutex<Slow>>, cx: &mut Context<BarqApp>) -> Option<impl IntoElement> {
    let open = slow.lock().unwrap_or_else(|e| e.into_inner()).sensor_modal;
    if !open {
        return None;
    }
    let slow_cancel = slow.clone();
    let slow_ok = slow.clone();
    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgb(0x000000).alpha(0.55))
            .child(
                div()
                    .w(px(420.))
                    .flex()
                    .flex_col()
                    .gap(px(14.))
                    .bg(tok::window())
                    .border_1()
                    .border_color(tok::border2())
                    .rounded(px(12.))
                    .p(px(20.))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(tok::text())
                            .child("启用 CPU 传感器（PawnIO）"),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .text_color(tok::muted())
                            .line_height(px(20.))
                            .child("启用后将通过已签名的 PawnIO 驱动加载官方 IntelMSR.bin 模块，用于读取 CPU 封装温度、有效频率和 PL1 功耗上限。需要管理员权限。"),
                    )
                    .child(
                        div()
                            .font(mono_font())
                            .text_size(px(11.))
                            .text_color(tok::faint())
                            .child("SHA256 校验 · 仅本机只读 MSR"),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(10.))
                            .child(btn(
                                "sensor-cancel",
                                "取消",
                                false,
                                true,
                                cx.listener(move |_, _, _, cx| {
                                    slow_cancel.lock().unwrap_or_else(|e| e.into_inner()).sensor_modal = false;
                                    cx.notify();
                                }),
                            ))
                            .child(btn(
                                "sensor-confirm",
                                "启用",
                                true,
                                true,
                                cx.listener(move |_, _, _, cx| {
                                    slow_ok.lock().unwrap_or_else(|e| e.into_inner()).sensor_modal = false;
                                    let s2 = slow_ok.clone();
                                    std::thread::spawn(move || {
                                        let r = crate::monitor::sensor_start();
                                        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                                        match &r {
                                            Ok(msg) => {
                                                events::log(events::Level::Ok, "daemon", "sensor enabled (PawnIO IntelMSR)");
                                                toast(&mut g, msg.clone(), false);
                                            }
                                            Err(e) => {
                                                events::log(events::Level::Err, "daemon", format!("sensor enable failed: {e}"));
                                                toast(&mut g, format!("启用失败：{e}"), true);
                                            }
                                        }
                                        drop(g);
                                        crate::tray::wake_ui();
                                    });
                                    cx.notify();
                                }),
                            )),
                    ),
            ),
    )
}

// ---- Ctrl+K command palette ----

struct PaletteAction {
    label: &'static str,
    group: &'static str,
    run: fn(&Arc<Mutex<Snapshot>>, &Arc<Mutex<Slow>>),
}

fn palette_actions() -> Vec<PaletteAction> {
    use tray::pages::*;
    vec![
        PaletteAction { label: "切换到节能模式", group: "性能", run: |s, l| actions::switch_mode("saving", "ui", s, l) },
        PaletteAction { label: "切换到均衡模式", group: "性能", run: |s, l| actions::switch_mode("intelligent", "ui", s, l) },
        PaletteAction { label: "切换到野兽模式", group: "性能", run: |s, l| actions::switch_mode("performance", "ui", s, l) },
        PaletteAction { label: "打开概览", group: "页面", run: |_, _| { tray::PAGE.store(OVERVIEW, Ordering::Relaxed); } },
        PaletteAction { label: "打开性能", group: "页面", run: |_, _| { tray::PAGE.store(PERF, Ordering::Relaxed); } },
        PaletteAction { label: "打开网络", group: "页面", run: |_, _| { tray::PAGE.store(NETWORK, Ordering::Relaxed); } },
        PaletteAction { label: "打开电源与电池", group: "页面", run: |_, _| { tray::PAGE.store(POWER, Ordering::Relaxed); } },
        PaletteAction { label: "打开音视频", group: "页面", run: |_, _| { tray::PAGE.store(AV, Ordering::Relaxed); } },
        PaletteAction { label: "打开硬件信息", group: "页面", run: |_, _| { tray::PAGE.store(HARDWARE, Ordering::Relaxed); } },
        PaletteAction { label: "打开清理", group: "页面", run: |_, _| { tray::PAGE.store(CLEAN, Ordering::Relaxed); } },
        PaletteAction { label: "打开设置", group: "页面", run: |_, _| { tray::PAGE.store(SETTINGS, Ordering::Relaxed); } },
        PaletteAction { label: "网络诊断", group: "网络", run: |_, l| actions::start_diag(l) },
        PaletteAction {
            label: "临时充满一次",
            group: "电源",
            run: |s, l| {
                let charge = s.lock().unwrap_or_else(|e| e.into_inner()).charge.clone();
                actions::full_once(&charge, l);
            },
        },
        PaletteAction {
            label: "清理扫描",
            group: "维护",
            run: |_, l| {
                tray::PAGE.store(CLEAN, Ordering::Relaxed);
                pages::cleanup::start_scan(l);
            },
        },
    ]
}

/// Run the first command matching the current query (for Enter key).
pub fn palette_run_first(snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    let q = {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        g.palette_open = false;
        g.palette_query.trim().to_string()
    };
    let acts = palette_actions();
    if let Some(a) = acts.into_iter().find(|a| q.is_empty() || a.label.contains(&q) || a.group.contains(&q)) {
        (a.run)(snap, slow);
    }
}

pub fn palette(
    snap: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> Option<impl IntoElement> {
    let (open, query) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (g.palette_open, g.palette_query.clone())
    };
    if !open {
        return None;
    }
    let q = query.trim().to_string();
    let acts = palette_actions();
    let matched: Vec<(usize, &PaletteAction)> = acts
        .iter()
        .enumerate()
        .filter(|(_, a)| q.is_empty() || a.label.contains(&q) || a.group.contains(&q))
        .collect();
    let slow_scrim = slow.clone();
    let display_query = if query.is_empty() {
        "输入关键词搜索设置或动作…".to_string()
    } else {
        query.clone()
    };
    let query_color = if query.is_empty() { tok::faint() } else { tok::text() };

    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(72.))
            .child(
                div()
                    .id("palette-scrim")
                    .absolute()
                    .inset_0()
                    .bg(rgb(0x000000).alpha(0.45))
                    .on_click(cx.listener(move |_, _, _, cx| {
                        slow_scrim.lock().unwrap_or_else(|e| e.into_inner()).palette_open = false;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .relative()
                    .w(px(480.))
                    .flex()
                    .flex_col()
                    .bg(tok::window())
                    .border_1()
                    .border_color(tok::border2())
                    .rounded(px(12.))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .px(px(16.))
                            .py(px(12.))
                            .border_b_1()
                            .border_color(tok::border())
                            .child(div().text_size(px(14.)).text_color(tok::faint()).child("⌕"))
                            .child(div().flex_1().text_size(px(14.5)).text_color(query_color).child(display_query))
                            .child(
                                div()
                                    .font(mono_font())
                                    .text_size(px(10.))
                                    .text_color(tok::faint())
                                    .border_1()
                                    .border_color(tok::border())
                                    .rounded(px(4.))
                                    .px(px(5.))
                                    .child("ESC"),
                            ),
                    )
                    .child(
                        div()
                            .max_h(px(320.))
                            .overflow_y_scrollbar()
                            .p(px(6.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .when(matched.is_empty(), |d| {
                                d.child(
                                    div()
                                        .px(px(12.))
                                        .py(px(14.))
                                        .text_size(px(13.))
                                        .text_color(tok::muted())
                                        .child("无匹配动作"),
                                )
                            })
                            .children(matched.into_iter().map(|(i, a)| {
                                let s_arc = snap.clone();
                                let sl = slow.clone();
                                let run = a.run;
                                div()
                                    .id(SharedString::from(format!("pal-{i}")))
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .px(px(12.))
                                    .py(px(9.))
                                    .rounded(px(8.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(tok::panel2()))
                                    .child(div().text_size(px(13.5)).text_color(tok::text()).child(a.label))
                                    .child(div().font(mono_font()).text_size(px(11.)).text_color(tok::muted()).child(a.group))
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        sl.lock().unwrap_or_else(|e| e.into_inner()).palette_open = false;
                                        run(&s_arc, &sl);
                                        cx.notify();
                                    }))
                            })),
                    ),
            ),
    )
}
