//! Global overlays: toast notifications + PawnIO sensor enable modal +
//! Ctrl+K command palette. In-place opacity fades (zero margin reflow).
use super::actions;
use super::pages;
use super::state::*;
use super::theme::{self, fs, lh, mono_font, radius, space, tok};
use super::widgets::{btn, keycap, status_dot};
use super::BarqApp;
use crate::{events, tray};
use gpui_kit::{
    Animation, AnimationExt as _, Context, FontWeight, IntoElement, ParentElement, SharedString,
    Styled, div, ease_out_quint, prelude::*, px,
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
        g.toasts.iter().map(|t| (t.id, t.msg.clone(), t.err)).collect()
    };
    let slow_click = slow.clone();
    Some(
        div()
            .absolute()
            .bottom(px(space::LG))
            .right(px(space::XL))
            .flex()
            .flex_col()
            .gap(px(space::SM))
            .max_w(px(380.))
            .children(active.into_iter().map(|(id, msg, err)| {
                let border = if err { tok::red().alpha(0.55) } else { tok::border2() };
                let dot_col = if err { tok::red() } else { tok::green() };
                let sl = slow_click.clone();
                div()
                    .id(SharedString::from(format!("toast-{id}")))
                    .flex()
                    .items_start()
                    .gap(px(space::MD))
                    .bg(tok::overlay())
                    .border_1()
                    .border_color(border)
                    .rounded(px(radius::SM))
                    .px(px(space::LG))
                    .py(px(space::MD))
                    .cursor_pointer()
                    .hover(|s| s.border_color(tok::accent()))
                    .active(|s| s.bg(tok::wash_pressed()))
                    .focus_visible(|s| s.border_color(tok::focus_ring()))
                    .child(div().pt(px(space::XS)).child(status_dot(dot_col)))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_size(px(fs::SUB))
                            .line_height(px(lh::SUB))
                            .text_color(tok::text())
                            .child(msg),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let mut g = sl.lock().unwrap_or_else(|e| e.into_inner());
                        g.toasts.retain(|t| t.id != id);
                        cx.notify();
                    }))
                    .with_animation(
                        SharedString::from(format!("toast-enter-{id}")),
                        Animation::new(theme::motion::dur(theme::motion::FAST_MS))
                            .with_easing(ease_out_quint()),
                        |el, d| el.opacity(d),
                    )
            })),
    )
}

/// Modal confirming PawnIO IntelMSR sensor enablement (smooth open + close).
pub fn sensor_modal(slow: &Arc<Mutex<Slow>>, cx: &mut Context<BarqApp>) -> Option<impl IntoElement> {
    let (open, closing) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (g.sensor_modal, !g.sensor_modal && g.modal_closing_at.is_some())
    };
    if !open && !closing {
        return None;
    }
    let slow_scrim = slow.clone();
    let slow_cancel = slow.clone();
    let slow_ok = slow.clone();
    let anim_dur = theme::motion::dur(if closing { theme::motion::FAST_MS } else { theme::motion::BASE_MS });
    let phase = if closing { "exit" } else { "enter" };
    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("sensor-scrim")
                    .absolute()
                    .inset_0()
                    .bg(tok::scrim())
                    .cursor_pointer()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        slow_scrim.lock().unwrap_or_else(|e| e.into_inner()).request_close_sensor_modal();
                        cx.notify();
                    }))
                    .with_animation(
                        SharedString::from(format!("sensor-scrim-{phase}")),
                        Animation::new(anim_dur).with_easing(ease_out_quint()),
                        move |el, d| el.opacity(if closing { 1.0 - d } else { d }),
                    ),
            )
            .child(
                div()
                    .relative()
                    .w(px(432.))
                    .flex()
                    .flex_col()
                    .gap(px(space::LG))
                    .bg(tok::overlay())
                    .border_1()
                    .border_color(tok::border2())
                    .rounded(px(radius::MD))
                    .p(px(space::XL))
                    .child(
                        div()
                            .text_size(px(fs::SECTION)).line_height(px(lh::SECTION))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tok::text())
                            .child("启用 CPU 传感器（PawnIO）"),
                    )
                    .child(
                        div()
                            .text_size(px(fs::BODY))
                            .text_color(tok::muted())
                            .line_height(px(20.))
                            .child("启用后将通过已签名的 PawnIO 驱动加载官方 IntelMSR.bin 模块，用于读取 CPU 封装温度、有效频率、实时功耗和 PL1 功耗上限。需要管理员权限。"),
                    )
                    .child(
                        div()
                            .font(mono_font())
                            .text_size(px(fs::META)).line_height(px(lh::META))
                            .text_color(tok::faint())
                            .child("SHA256 校验 · 仅本机只读 MSR"),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(space::SM))
                            .child(btn(
                                "sensor-cancel",
                                "取消",
                                false,
                                true,
                                cx.listener(move |_, _, _, cx| {
                                    slow_cancel.lock().unwrap_or_else(|e| e.into_inner()).request_close_sensor_modal();
                                    cx.notify();
                                }),
                            ))
                            .child(btn(
                                "sensor-confirm",
                                "启用",
                                true,
                                true,
                                cx.listener(move |_, _, _, cx| {
                                    slow_ok.lock().unwrap_or_else(|e| e.into_inner()).request_close_sensor_modal();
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
                        SharedString::from(format!("sensor-modal-{phase}")),
                        Animation::new(anim_dur).with_easing(ease_out_quint()),
                        move |el, d| {
                            let p = if closing { 1.0 - d } else { d };
                            el.opacity(p)
                        },
                    ),
            ),
    )
}

/// Modal for real China-mainland-first network speedtest (download / upload / ping / jitter).
pub fn speedtest_modal(slow: &Arc<Mutex<Slow>>, cx: &mut Context<BarqApp>) -> Option<impl IntoElement> {
    let (open, closing, st) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (
            g.speedtest_modal_open,
            !g.speedtest_modal_open && g.speedtest_closing_at.is_some(),
            g.speedtest.clone(),
        )
    };
    if !open && !closing {
        return None;
    }
    let slow_scrim = slow.clone();
    let slow_close = slow.clone();
    let slow_start = slow.clone();
    let slow_cancel = slow.clone();
    let slow_node = slow.clone();
    let running = matches!(
        st.phase,
        crate::net::SpeedPhase::Latency
            | crate::net::SpeedPhase::Download
            | crate::net::SpeedPhase::Upload
    );
    let phase_label = match st.phase {
        crate::net::SpeedPhase::Idle => "就绪 · 国内节点优先自动选优",
        crate::net::SpeedPhase::Latency => "正在探测节点延迟与抖动…",
        crate::net::SpeedPhase::Download => "正在测试下载带宽…",
        crate::net::SpeedPhase::Upload => "正在测试上传带宽…",
        crate::net::SpeedPhase::Done => "测速完成",
        crate::net::SpeedPhase::Error => "测速异常",
        crate::net::SpeedPhase::Cancelled => "已取消",
    };
    let active_series: &[f32] = match st.phase {
        crate::net::SpeedPhase::Upload if !st.up_samples.is_empty() => &st.up_samples,
        _ => &st.down_samples,
    };
    let chart_color = match st.phase {
        crate::net::SpeedPhase::Upload => tok::metric_disk(),
        _ => tok::metric_net(),
    };
    let chart_ymax = active_series
        .iter()
        .copied()
        .fold(20.0_f32, f32::max)
        * 1.25;
    let fmt_opt = |v: Option<f64>, unit: &str| match v {
        Some(x) if x.is_finite() => format!("{x:.1} {unit}"),
        _ => "—".to_string(),
    };
    let active_node_label = if !st.active_node.is_empty() {
        st.active_node.clone()
    } else {
        crate::net::SPEED_NODES
            .get(st.node_idx)
            .map(|n| n.label.to_string())
            .unwrap_or_else(|| "自动选优（国内优先）".to_string())
    };
    let anim_dur = theme::motion::dur(if closing { theme::motion::FAST_MS } else { theme::motion::BASE_MS });
    let phase = if closing { "exit" } else { "enter" };

    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(
                div()
                    .id("speedtest-scrim")
                    .absolute()
                    .inset_0()
                    .bg(tok::scrim())
                    .cursor_pointer()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        slow_scrim.lock().unwrap_or_else(|e| e.into_inner()).request_close_speedtest_modal();
                        cx.notify();
                    }))
                    .with_animation(
                        SharedString::from(format!("speedtest-scrim-{phase}")),
                        Animation::new(anim_dur).with_easing(ease_out_quint()),
                        move |el, d| el.opacity(if closing { 1.0 - d } else { d }),
                    ),
            )
            .child(
                div()
                    .relative()
                    .w(px(620.))
                    .max_h(px(640.))
                    .flex()
                    .flex_col()
                    .gap(px(space::MD))
                    .bg(tok::overlay())
                    .border_1()
                    .border_color(tok::border2())
                    .rounded(px(radius::MD))
                    .p(px(space::XL))
                    .overflow_hidden()
                    // Header
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::SM))
                            .child(status_dot(if running { tok::accent() } else if st.error.is_some() { tok::red() } else { tok::metric_net() }))
                            .child(
                                div()
                                    .text_size(px(fs::SECTION))
                                    .line_height(px(lh::SECTION))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tok::text())
                                    .child("网络测速"),
                            )
                            .child(
                                div()
                                    .text_size(px(fs::META))
                                    .line_height(px(lh::META))
                                    .text_color(tok::muted())
                                    .child(phase_label),
                            )
                            .child(div().flex_1())
                            .child(super::widgets::ghost_icon_btn_tip(
                                "speedtest-modal-close",
                                IconName::X,
                                "",
                                "关闭 (Esc)",
                                cx.listener(move |_, _, _, cx| {
                                    slow_close.lock().unwrap_or_else(|e| e.into_inner()).request_close_speedtest_modal();
                                    cx.notify();
                                }),
                            )),
                    )
                    // Node selector row
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .flex_wrap()
                            .gap(px(space::XS))
                            .children(crate::net::SPEED_NODES.iter().enumerate().map(|(i, n)| {
                                let selected = i == st.node_idx;
                                let sl = slow_node.clone();
                                div()
                                    .id(SharedString::from(format!("st-node-{i}")))
                                    .h(px(26.))
                                    .px(px(space::SM))
                                    .rounded(px(radius::SM))
                                    .flex()
                                    .items_center()
                                    .border_1()
                                    .border_color(if selected { tok::accent() } else { tok::border() })
                                    .bg(if selected { tok::wash_selected() } else { tok::inset() })
                                    .text_size(px(fs::META))
                                    .line_height(px(lh::META))
                                    .text_color(if selected { tok::text() } else { tok::muted() })
                                    .cursor_pointer()
                                    .when(!running, |d| {
                                        d.hover(|s| s.bg(tok::wash_hover())).on_click(cx.listener(move |_, _, _, cx| {
                                            sl.lock().unwrap_or_else(|e| e.into_inner()).speedtest.node_idx = i;
                                            cx.notify();
                                        }))
                                    })
                                    .child(n.label)
                            }))
                            .child(div().flex_1())
                            .child(
                                div()
                                    .font(mono_font())
                                    .text_size(px(fs::META))
                                    .line_height(px(lh::META))
                                    .text_color(tok::faint())
                                    .child(format!("当前：{active_node_label}")),
                            ),
                    )
                    // 4 primary metrics
                    .child(
                        div()
                            .grid()
                            .grid_cols(4)
                            .gap(px(space::SM))
                            .child(st_metric_tile("下载", &fmt_opt(st.down_mbps, "Mbps"), tok::metric_net()))
                            .child(st_metric_tile("上传", &fmt_opt(st.up_mbps, "Mbps"), tok::metric_disk()))
                            .child(st_metric_tile("延迟", &fmt_opt(st.latency_ms, "ms"), tok::text()))
                            .child(st_metric_tile("抖动", &fmt_opt(st.jitter_ms, "ms"), tok::muted())),
                    )
                    // Live throughput curve
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(space::XS))
                            .child(super::widgets::big_chart(
                                active_series,
                                chart_ymax,
                                chart_color,
                                108.0,
                                "speedtest-modal-chart",
                            ))
                            .child(
                                div()
                                    .font(mono_font())
                                    .text_size(px(fs::META))
                                    .line_height(px(lh::META))
                                    .text_color(tok::faint())
                                    .child(st.note.clone().unwrap_or_else(|| {
                                        "自动优先中国大陆直连节点，节点不通时自动切换并区分节点故障与本机断网".to_string()
                                    })),
                            ),
                    )
                    // Error diagnostic banner (node issue vs local network issue)
                    .when_some(st.error.clone(), |d, err| {
                        d.child(
                            div()
                                .rounded(px(radius::SM))
                                .bg(tok::red().alpha(0.10))
                                .border_1()
                                .border_color(tok::red().alpha(0.40))
                                .px(px(space::MD))
                                .py(px(space::SM))
                                .text_size(px(fs::SUB))
                                .line_height(px(lh::SUB))
                                .text_color(tok::red())
                                .child(err),
                        )
                    })
                    // Action row
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::SM))
                            .child(if running {
                                btn(
                                    "st-modal-cancel",
                                    "取消测速",
                                    false,
                                    true,
                                    cx.listener(move |_, _, _, cx| {
                                        actions::cancel_speedtest(&slow_cancel);
                                        cx.notify();
                                    }),
                                )
                                .into_any_element()
                            } else {
                                btn(
                                    "st-modal-start",
                                    "开始测速",
                                    true,
                                    true,
                                    cx.listener(move |_, _, _, cx| {
                                        actions::start_speedtest(&slow_start);
                                        cx.notify();
                                    }),
                                )
                                .into_any_element()
                            })
                            .child(div().flex_1())
                            .child(
                                div()
                                    .font(mono_font())
                                    .text_size(px(fs::META))
                                    .line_height(px(lh::META))
                                    .text_color(tok::faint())
                                    .child(format!("历史 {} 条", st.history.len())),
                            ),
                    )
                    // History list (last 4 records)
                    .when(!st.history.is_empty(), |d| {
                        d.child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .border_t_1()
                                .border_color(tok::border())
                                .pt(px(space::SM))
                                .children(st.history.iter().take(4).map(|rec| {
                                    let down_txt = rec
                                        .down_mbps
                                        .map(|d| format!("↓ {d:.1} Mbps"))
                                        .unwrap_or_else(|| "↓ —".to_string());
                                    let up_txt = rec
                                        .up_mbps
                                        .map(|u| format!("↑ {u:.1}"))
                                        .unwrap_or_else(|| "↑ —".to_string());
                                    let lat_txt = rec
                                        .latency_ms
                                        .map(|l| format!("{l:.0}ms"))
                                        .unwrap_or_else(|| "—".to_string());
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(space::SM))
                                        .py(px(3.))
                                        .font(mono_font())
                                        .text_size(px(fs::META))
                                        .line_height(px(lh::META))
                                        .child(div().text_color(tok::faint()).child(rec.timestamp.clone()))
                                        .child(div().flex_1().truncate().text_color(tok::muted()).child(rec.node_label.clone()))
                                        .child(div().text_color(tok::text()).child(down_txt))
                                        .child(div().text_color(tok::muted()).child(up_txt))
                                        .child(div().text_color(tok::faint()).child(lat_txt))
                                })),
                        )
                    })
                    .with_animation(
                        SharedString::from(format!("speedtest-modal-{phase}")),
                        Animation::new(anim_dur).with_easing(ease_out_quint()),
                        move |el, d| {
                            let p = if closing { 1.0 - d } else { d };
                            el.opacity(p)
                        },
                    ),
            ),
    )
}

fn st_metric_tile(label: &str, value: &str, val_color: gpui_kit::Hsla) -> impl IntoElement {
    div()
        .rounded(px(radius::SM))
        .bg(tok::inset())
        .border_1()
        .border_color(tok::border())
        .px(px(space::MD))
        .py(px(space::SM))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(fs::META))
                .line_height(px(lh::META))
                .text_color(tok::faint())
                .child(label.to_string()),
        )
        .child(
            div()
                .font(mono_font())
                .text_size(px(fs::SECTION))
                .line_height(px(lh::SECTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(val_color)
                .child(value.to_string()),
        )
}

// ---- Ctrl+K command palette ----

struct PaletteAction {
    label: &'static str,
    group: &'static str,
    icon: IconName,
    keywords: &'static str,
    active_mode: Option<&'static str>,
    run: fn(&Arc<Mutex<Snapshot>>, &Arc<Mutex<Slow>>),
}

fn palette_matches(a: &PaletteAction, q_lower: &str) -> bool {
    if q_lower.is_empty() {
        return true;
    }
    a.label.to_lowercase().contains(q_lower)
        || a.group.to_lowercase().contains(q_lower)
        || a.keywords.to_lowercase().contains(q_lower)
}

fn palette_actions() -> Vec<PaletteAction> {
    use tray::pages::*;
    vec![
        PaletteAction {
            label: "节能模式",
            group: "性能",
            icon: IconName::Zap,
            keywords: "jieneng saving power eco battery",
            active_mode: Some("saving"),
            run: |s, l| actions::switch_mode("saving", "ui", s, l),
        },
        PaletteAction {
            label: "均衡模式",
            group: "性能",
            icon: IconName::Zap,
            keywords: "junheng intelligent balanced auto",
            active_mode: Some("intelligent"),
            run: |s, l| actions::switch_mode("intelligent", "ui", s, l),
        },
        PaletteAction {
            label: "野兽模式",
            group: "性能",
            icon: IconName::Zap,
            keywords: "yeshou performance turbo geek beast",
            active_mode: Some("performance"),
            run: |s, l| actions::switch_mode("performance", "ui", s, l),
        },
        PaletteAction {
            label: "打开概览",
            group: "页面",
            icon: IconName::LayoutDashboard,
            keywords: "gailan overview home",
            active_mode: None,
            run: |_, _| { tray::PAGE.store(OVERVIEW, Ordering::Relaxed); },
        },
        PaletteAction {
            label: "打开性能",
            group: "页面",
            icon: IconName::Zap,
            keywords: "xingneng perf cpu",
            active_mode: None,
            run: |_, _| { tray::PAGE.store(PERF, Ordering::Relaxed); },
        },
        PaletteAction {
            label: "打开网络",
            group: "页面",
            icon: IconName::Wifi,
            keywords: "wangluo network wifi speedtest",
            active_mode: None,
            run: |_, _| { tray::PAGE.store(NETWORK, Ordering::Relaxed); },
        },
        PaletteAction {
            label: "打开电源与电池",
            group: "页面",
            icon: IconName::BatteryCharging,
            keywords: "dianyuan dianchi power battery",
            active_mode: None,
            run: |_, _| { tray::PAGE.store(POWER, Ordering::Relaxed); },
        },
        PaletteAction {
            label: "打开音视频",
            group: "页面",
            icon: IconName::Volume2,
            keywords: "yinshipin audio video dolby",
            active_mode: None,
            run: |_, _| { tray::PAGE.store(AV, Ordering::Relaxed); },
        },
        PaletteAction {
            label: "打开硬件信息",
            group: "页面",
            icon: IconName::Cpu,
            keywords: "yingjian hardware telemetry",
            active_mode: None,
            run: |_, _| { tray::PAGE.store(HARDWARE, Ordering::Relaxed); },
        },
        PaletteAction {
            label: "打开设备控制",
            group: "页面",
            icon: IconName::SlidersHorizontal,
            keywords: "shebei devices display eyecare",
            active_mode: None,
            run: |_, _| { tray::PAGE.store(DEVICES, Ordering::Relaxed); },
        },
        PaletteAction {
            label: "打开驱动更新",
            group: "页面",
            icon: IconName::Download,
            keywords: "qudong driver update",
            active_mode: None,
            run: |_, l| {
                l.lock().unwrap_or_else(|e| e.into_inner()).hw_tab = 2;
                tray::PAGE.store(HARDWARE, Ordering::Relaxed);
            },
        },
        PaletteAction {
            label: "打开清理",
            group: "页面",
            icon: IconName::Trash,
            keywords: "qingli clean disk",
            active_mode: None,
            run: |_, _| { tray::PAGE.store(CLEAN, Ordering::Relaxed); },
        },
        PaletteAction {
            label: "打开设置",
            group: "页面",
            icon: IconName::Settings,
            keywords: "shezhi settings config",
            active_mode: None,
            run: |_, _| { tray::PAGE.store(SETTINGS, Ordering::Relaxed); },
        },
        PaletteAction {
            label: "轮换屏幕刷新率 (Fn+R)",
            group: "显示",
            icon: IconName::Monitor,
            keywords: "shuaxinlv hz refresh fnr display",
            active_mode: None,
            run: |_, l| actions::cycle_display_hz(l),
        },
        PaletteAction {
            label: "切换杜比音效开关",
            group: "音频",
            icon: IconName::Volume2,
            keywords: "dubi dolby audio sound",
            active_mode: None,
            run: |s, l| {
                let cur = effective_bool(l, "dolby", s.lock().unwrap_or_else(|e| e.into_inner()).dolby_on);
                actions::set_dolby(!cur, s, l);
            },
        },
        PaletteAction {
            label: "轮换键盘背光（关/低/高）",
            group: "设备",
            icon: IconName::Sun,
            keywords: "jianpan beiguang kbd backlight",
            active_mode: None,
            run: |s, l| {
                let cur = effective_str(l, "kbd_bl", &s.lock().unwrap_or_else(|e| e.into_inner()).kbd_bl);
                let next = match cur.as_str() {
                    "off" => "low",
                    "low" => "high",
                    _ => "off",
                };
                actions::set_kbd_bl(next, s, l);
            },
        },
        PaletteAction {
            label: "切换系统浅色 / 深色模式",
            group: "外观",
            icon: IconName::Moon,
            keywords: "qianse shense theme dark light switch",
            active_mode: None,
            run: |_, _| {
                std::thread::spawn(|| {
                    let _ = crate::light_switch::toggle_manual("palette");
                });
            },
        },
        PaletteAction {
            label: "切换到系统浅色模式",
            group: "外观",
            icon: IconName::Sun,
            keywords: "qianse light theme",
            active_mode: None,
            run: |_, _| {
                std::thread::spawn(|| {
                    let _ = crate::light_switch::force_theme(false, "palette");
                });
            },
        },
        PaletteAction {
            label: "切换到系统深色模式",
            group: "外观",
            icon: IconName::Moon,
            keywords: "shense dark theme",
            active_mode: None,
            run: |_, _| {
                std::thread::spawn(|| {
                    let _ = crate::light_switch::force_theme(true, "palette");
                });
            },
        },
        PaletteAction {
            label: "网络诊断",
            group: "网络",
            icon: IconName::Activity,
            keywords: "zhenduan diag network",
            active_mode: None,
            run: |_, l| {
                actions::start_diag(l);
                tray::PAGE.store(NETWORK, Ordering::Relaxed);
            },
        },
        PaletteAction {
            label: "打开网络测速",
            group: "网络",
            icon: IconName::Wifi,
            keywords: "cesu speedtest network",
            active_mode: None,
            run: |_, _| {
                tray::PAGE.store(NETWORK, Ordering::Relaxed);
            },
        },
        PaletteAction {
            label: "临时充满一次",
            group: "电源",
            icon: IconName::BatteryCharging,
            keywords: "chongman full charge battery",
            active_mode: None,
            run: |s, l| {
                let charge = s.lock().unwrap_or_else(|e| e.into_inner()).charge.clone();
                actions::full_once(&charge, l);
            },
        },
        PaletteAction {
            label: "清理扫描",
            group: "维护",
            icon: IconName::Trash,
            keywords: "qingli saomiao clean scan",
            active_mode: None,
            run: |_, l| {
                tray::PAGE.store(CLEAN, Ordering::Relaxed);
                pages::cleanup::start_scan(l);
            },
        },
        PaletteAction {
            label: "打开事件日志文件",
            group: "日志",
            icon: IconName::File,
            keywords: "rizhi log events",
            active_mode: None,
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
        g.request_close_palette();
        let q = g.palette_query.trim().to_lowercase();
        let idx = g.palette_idx;
        g.palette_idx = 0;
        (q, idx)
    };
    let acts = palette_actions();
    let matched: Vec<PaletteAction> = acts
        .into_iter()
        .filter(|a| palette_matches(a, &q))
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
    let (open, closing, query, raw_idx) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (
            g.palette_open,
            !g.palette_open && g.palette_closing_at.is_some(),
            g.palette_query.clone(),
            g.palette_idx,
        )
    };
    if !open && !closing {
        return None;
    }
    let cur_perf = {
        let raw = snap.lock().unwrap_or_else(|e| e.into_inner()).perf;
        let eff = effective_str(slow, "perf", raw);
        if eff == "geek" { "performance".to_string() } else { eff }
    };
    let q_lower = query.trim().to_lowercase();
    let acts = palette_actions();
    let matched: Vec<(usize, &PaletteAction)> = acts
        .iter()
        .enumerate()
        .filter(|(_, a)| palette_matches(a, &q_lower))
        .collect();
    let matched_count = matched.len();
    let selected_idx = if matched.is_empty() { 0 } else { raw_idx.min(matched.len() - 1) };
    let slow_scrim = slow.clone();
    let display_query = if query.is_empty() {
        "搜索命令、页面或拼音（如 cesu / dolby）".to_string()
    } else {
        query.clone()
    };
    let query_color = if query.is_empty() { tok::faint() } else { tok::text() };
    let anim_dur = theme::motion::dur(if closing { theme::motion::FAST_MS } else { theme::motion::BASE_MS });
    let phase = if closing { "exit" } else { "enter" };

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
                    .bg(tok::scrim())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        slow_scrim.lock().unwrap_or_else(|e| e.into_inner()).request_close_palette();
                        cx.notify();
                    }))
                    .with_animation(
                        SharedString::from(format!("palette-scrim-{phase}")),
                        Animation::new(anim_dur).with_easing(ease_out_quint()),
                        move |el, d| el.opacity(if closing { 1.0 - d } else { d }),
                    ),
            )
            .child(
                div()
                    .relative()
                    .w(px(500.))
                    .flex()
                    .flex_col()
                    .bg(tok::overlay())
                    .border_1()
                    .border_color(tok::border2())
                    .rounded(px(radius::MD))
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::SM))
                            .px(px(space::LG))
                            .py(px(space::MD))
                            .border_b_1()
                            .border_color(tok::border())
                            .child(Icon::new(IconName::Search).size(px(16.)).text_color(tok::faint()))
                            .child(div().flex_1().text_size(px(fs::SECTION)).line_height(px(lh::SECTION)).text_color(query_color).child(display_query))
                            .child(keycap("Esc")),
                    )
                    .child(
                        div()
                            .max_h(px(340.))
                            .overflow_y_scrollbar()
                            .p(px(space::SM))
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .when(matched.is_empty(), |d| {
                                d.child(
                                    div()
                                        .px(px(space::MD))
                                        .py(px(space::MD))
                                        .text_size(px(fs::BODY)).line_height(px(lh::BODY))
                                        .text_color(tok::muted())
                                        .child("无匹配动作"),
                                )
                            })
                            .children(matched.into_iter().enumerate().map(|(pos, (i, a))| {
                                let is_sel = pos == selected_idx;
                                let is_active_mode = a.active_mode == Some(cur_perf.as_str());
                                let label_txt = if a.active_mode.is_some() {
                                    if is_active_mode {
                                        format!("{}（当前）", a.label)
                                    } else {
                                        format!("切换到{}", a.label)
                                    }
                                } else {
                                    a.label.to_string()
                                };
                                let s_arc = snap.clone();
                                let sl = slow.clone();
                                let run = a.run;
                                div()
                                    .id(SharedString::from(format!("pal-{i}")))
                                    .relative()
                                    .flex()
                                    .items_center()
                                    .gap(px(space::SM))
                                    .px(px(space::MD))
                                    .py(px(space::SM))
                                    .rounded(px(radius::SM))
                                    .cursor_pointer()
                                    .when(is_sel, |d| {
                                        d.bg(tok::wash_selected()).child(
                                            div()
                                                .absolute()
                                                .left(px(0.))
                                                .top(px(6.))
                                                .bottom(px(6.))
                                                .w(px(3.))
                                                .rounded_r(px(2.))
                                                .bg(tok::accent()),
                                        )
                                    })
                                    .when(!is_sel, |d| d.hover(|s| s.bg(tok::wash_hover())).active(|s| s.bg(tok::wash_pressed())))
                                    .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
                                    .child(
                                        Icon::new(if is_active_mode { IconName::Check } else { a.icon })
                                            .size(px(14.))
                                            .text_color(if is_active_mode {
                                                tok::green()
                                            } else if is_sel {
                                                tok::accent()
                                            } else {
                                                tok::faint()
                                            }),
                                    )
                                    .child(
                                        div()
                                            .flex_1()
                                            .text_size(px(fs::BODY)).line_height(px(lh::BODY))
                                            .text_color(if is_sel || is_active_mode { tok::text() } else { tok::muted() })
                                            .when(is_sel || is_active_mode, |d| d.font_weight(FontWeight::MEDIUM))
                                            .child(label_txt),
                                    )
                                    .child(div().text_size(px(fs::META)).line_height(px(lh::META)).text_color(tok::faint()).child(a.group))
                                    .when(is_sel, |d| d.child(keycap("Enter")))
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        let mut g = sl.lock().unwrap_or_else(|e| e.into_inner());
                                        g.request_close_palette();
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
                            .justify_between()
                            .gap(px(space::MD))
                            .px(px(space::LG))
                            .py(px(space::SM))
                            .border_t_1()
                            .border_color(tok::border())
                            .bg(tok::inset())
                            .font(mono_font())
                            .text_size(px(fs::META)).line_height(px(lh::META))
                            .text_color(tok::faint())
                            .child("↑↓ 选择 · Enter 执行 · Esc 关闭")
                            .child(format!(
                                "{}{}",
                                if matched_count > 8 { "可滚动 · " } else { "" },
                                format!("共 {matched_count} 项")
                            )),
                    )
                    .with_animation(
                        SharedString::from(format!("palette-box-{phase}")),
                        Animation::new(anim_dur).with_easing(ease_out_quint()),
                        move |el, d| {
                            let p = if closing { 1.0 - d } else { d };
                            el.opacity(p)
                        },
                    ),
            ),
    )
}
