//! Global overlays: toast notifications + PawnIO sensor enable modal +
//! Ctrl+K command palette.
use super::actions;
use super::pages;
use super::state::*;
use super::theme::{self, mono_font, tok};
use super::widgets::{btn, keycap};
use super::BarqApp;
use crate::{events, tray};
use gpui_kit::{
    Animation, AnimationExt as _, Context, FontWeight, IntoElement, ParentElement, SharedString,
    Styled, div, ease_out_quint, prelude::*, px, rgb,
};
use gpui_kit::component::{Icon, scroll::ScrollableElement as _};
use gpui_kit::assets::IconName;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const TOAST_TTL: Duration = Duration::from_secs(4);

/// Prune expired toasts and render active ones bottom-right.
pub fn toasts(
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> Option<impl IntoElement> {
    let active: Vec<(u64, String, bool)> = {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        g.toasts.retain(|t| t.at.elapsed() < TOAST_TTL);
        if g.toasts.is_empty() {
            return None;
        }
        g.toasts
            .iter()
            .map(|t| (t.id, t.msg.clone(), t.err))
            .collect()
    };
    let slow_click = slow.clone();
    Some(
        div()
            .absolute()
            .bottom(px(16.))
            .right(px(20.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .max_w(px(380.))
            .children(active.into_iter().map(|(id, msg, err)| {
                let border = if err { tok::red().alpha(0.6) } else { tok::border2() };
                let accent = if err { tok::red() } else { tok::green() };
                let sl = slow_click.clone();
                div()
                    .id(SharedString::from(format!("toast-{id}")))
                    .flex()
                    .items_start()
                    .gap(px(12.))
                    .bg(tok::panel2())
                    .border_1()
                    .border_color(border)
                    .rounded(px(8.))
                    .px(px(16.))
                    .py(px(12.))
                    .cursor_pointer()
                    .child(div().size(px(8.)).mt(px(4.)).rounded_full().bg(accent))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(tok::text())
                            .line_height(px(18.))
                            .child(msg),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let mut g = sl.lock().unwrap_or_else(|e| e.into_inner());
                        g.toasts.retain(|t| t.id != id);
                        cx.notify();
                    }))
                    .with_animation(
                        SharedString::from(format!("toast-enter-{id}")),
                        Animation::new(Duration::from_millis(theme::motion::TOAST_MS))
                            .with_easing(ease_out_quint()),
                        |el, d| el.opacity(d).mr(px(-(1.0 - d) * 28.0)),
                    )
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
            .child(
                div()
                    .absolute()
                    .inset_0()
                    .bg(rgb(0x000000).alpha(0.55))
                    .with_animation(
                        "sensor-scrim-enter",
                        Animation::new(Duration::from_millis(150)).with_easing(ease_out_quint()),
                        |el, d| el.opacity(d),
                    ),
            )
            .child(
                div()
                    .relative()
                    .w(px(432.))
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .bg(tok::window())
                    .border_1()
                    .border_color(tok::border2())
                    .rounded(px(12.))
                    .p(px(20.))
                    .child(
                        div()
                            .text_size(px(16.))
                            .font_weight(FontWeight::SEMIBOLD)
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
                    )
                    .with_animation(
                        "sensor-modal-enter",
                        Animation::new(Duration::from_millis(theme::motion::OVERLAY_MS))
                            .with_easing(ease_out_quint()),
                        |el, d| el.opacity(d).mt(px(-(1.0 - d) * 12.0)),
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
        PaletteAction {
            label: "打开事件日志文件",
            group: "日志",
            run: |_, _| {
                crate::ffi::open_in_explorer(&events::log_path());
            },
        },
    ]
}

/// Run the currently selected command (for Enter key).
pub fn palette_run_selected(snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    let (q, idx) = {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        g.palette_open = false;
        let q = g.palette_query.trim().to_string();
        let idx = g.palette_idx;
        g.palette_idx = 0;
        (q, idx)
    };
    let acts = palette_actions();
    let matched: Vec<PaletteAction> = acts
        .into_iter()
        .filter(|a| q.is_empty() || a.label.contains(&q) || a.group.contains(&q))
        .collect();
    if !matched.is_empty() {
        let clamped = idx.min(matched.len() - 1);
        (matched[clamped].run)(snap, slow);
    }
}

pub fn palette(
    snap: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> Option<impl IntoElement> {
    let (open, query, raw_idx) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (g.palette_open, g.palette_query.clone(), g.palette_idx)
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
    let selected_idx = if matched.is_empty() { 0 } else { raw_idx.min(matched.len() - 1) };
    let slow_scrim = slow.clone();
    let display_query = if query.is_empty() {
        "搜索设置或动作".to_string()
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
                    }))
                    .with_animation(
                        "palette-scrim-enter",
                        Animation::new(Duration::from_millis(150)).with_easing(ease_out_quint()),
                        |el, d| el.opacity(d),
                    ),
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
                            .child(Icon::new(IconName::Search).size(px(16.)).text_color(tok::faint()))
                            .child(div().flex_1().text_size(px(14.)).text_color(query_color).child(display_query))
                            .child(keycap("Esc")),
                    )
                    .child(
                        div()
                            .max_h(px(320.))
                            .overflow_y_scrollbar()
                            .p(px(8.))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .when(matched.is_empty(), |d| {
                                d.child(
                                    div()
                                        .px(px(12.))
                                        .py(px(12.))
                                        .text_size(px(13.))
                                        .text_color(tok::muted())
                                        .child("无匹配动作"),
                                )
                            })
                            .children(matched.into_iter().enumerate().map(|(pos, (i, a))| {
                                let is_sel = pos == selected_idx;
                                let s_arc = snap.clone();
                                let sl = slow.clone();
                                let run = a.run;
                                div()
                                    .id(SharedString::from(format!("pal-{i}")))
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .px(px(12.))
                                    .py(px(8.))
                                    .rounded(px(8.))
                                    .cursor_pointer()
                                    .when(is_sel, |d| d.bg(tok::panel2()))
                                    .when(!is_sel, |d| d.hover(|s| s.bg(tok::panel2())))
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_size(px(13.))
                                            .text_color(if is_sel { tok::accent() } else { tok::text() })
                                            .when(is_sel, |d| d.font_weight(FontWeight::MEDIUM))
                                            .child(a.label),
                                    )
                                    .child(div().font(mono_font()).text_size(px(11.)).text_color(tok::muted()).child(a.group))
                                    .when(is_sel, |d| d.child(keycap("Enter")))
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        let mut g = sl.lock().unwrap_or_else(|e| e.into_inner());
                                        g.palette_open = false;
                                        g.palette_idx = 0;
                                        drop(g);
                                        run(&s_arc, &sl);
                                        cx.notify();
                                    }))
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .px(px(16.))
                            .py(px(8.))
                            .border_t_1()
                            .border_color(tok::border())
                            .bg(tok::inset())
                            .font(mono_font())
                            .text_size(px(11.))
                            .text_color(tok::faint())
                            .child("↑↓ 选择 · Enter 执行 · Esc 关闭"),
                    )
                    .with_animation(
                        "palette-box-enter",
                        Animation::new(Duration::from_millis(theme::motion::OVERLAY_MS))
                            .with_easing(ease_out_quint()),
                        |el, d| el.opacity(d).mt(px(-(1.0 - d) * 12.0)),
                    ),
            ),
    )
}
