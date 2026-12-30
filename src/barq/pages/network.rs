//! Network page: recovery hero (laptop → Wi-Fi → globe), recovery switch +
//! count, six-item diagnostic checklist, actionable fixes on failures, speed
//! test, and deep repair.
use crate::barq::actions;
use crate::barq::state::*;
use crate::barq::theme::{mono_font, tok};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use gpui_kit::{
    Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px,
};
use gpui_kit::component::{Icon, switch::Switch};
use gpui_kit::assets::IconName;
use std::sync::{Arc, Mutex};

pub fn page(
    snap: &Snapshot,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let (diag, diag_running, speed, speed_running, busy) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (g.diag.clone(), g.diag_running, g.speed.clone(), g.speed_running, g.busy.is_some())
    };
    let slow_diag = slow.clone();
    let slow_speed = slow.clone();
    let slow_repair = slow.clone();
    let slow_fix = slow.clone();
    let snap_net = snap_arc.clone();
    let slow_net = slow.clone();
    let net_mon = snap.net_monitor;

    const ITEMS: [&str; 6] = ["网络硬件", "路由器", "IP地址", "本地配置安全", "网络代理", "上网流畅度"];

    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        // Recovery hero
        .child(
            panel()
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(page_title("断网恢复", "智能检测，断开时快速恢复"))
                        .child(div().flex_1())
                        .child(
                            div().when(busy, |d| d.opacity(0.45)).child(
                                Switch::new("net-page-mon-sw")
                                    .checked(net_mon)
                                    .color(tok::accent_fill())
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        if !is_busy(&slow_net) {
                                            let cur = crate::net::monitor_on();
                                            actions::toggle_net_monitor(!cur, &snap_net);
                                            cx.notify();
                                        }
                                    })),
                            ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(16.))
                        .bg(tok::inset())
                        .border_1()
                        .border_color(tok::border())
                        .rounded(px(12.))
                        .py(px(20.))
                        .px(px(16.))
                        .child(net_node("笔记本", IconName::Laptop, net_mon))
                        .child(net_dots(net_mon))
                        .child(net_node("Wi-Fi", IconName::Wifi, net_mon))
                        .child(net_dots(net_mon))
                        .child(net_node("外网", IconName::Globe, net_mon)),
                )
                .child(
                    div()
                        .flex()
                        .justify_center()
                        .text_size(px(12.))
                        .font(mono_font())
                        .text_color(tok::muted())
                        .child(format!(
                            "已恢复 {} 次 · {}",
                            snap.repair_count,
                            if net_mon { "监测运行中（30s）" } else { "监测已关闭" }
                        )),
                ),
        )
        // Diagnostics panel
        .child(
            panel()
                .p(px(20.))
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(page_title("网络诊断", "检测连接状态，发现问题并尝试修复"))
                        .child(div().flex_1())
                        .child(btn(
                            "net-speed-btn",
                            if speed_running { "测速中…" } else { "测速" },
                            false,
                            !speed_running,
                            cx.listener(move |_, _, _, cx| {
                                actions::start_speedtest(&slow_speed);
                                cx.notify();
                            }),
                        ))
                        .child(btn(
                            "net-diag-btn",
                            if diag_running { "诊断中…" } else { "开始诊断" },
                            true,
                            !diag_running,
                            cx.listener(move |_, _, _, cx| {
                                actions::start_diag(&slow_diag);
                                cx.notify();
                            }),
                        )),
                )
                .child(
                    inset_rows().children(ITEMS.iter().enumerate().map(|(i, name)| {
                        let result = diag.as_ref().and_then(|d| d.get(i)).cloned();
                        let state = if diag_running {
                            1u8 // running
                        } else if let Some((_, _, ok)) = &result {
                            if *ok { 2 } else { 3 }
                        } else {
                            0
                        };
                        let detail = result.as_ref().map(|(_, d, _)| d.as_str()).unwrap_or("");
                        let (badge, bcolor) = match state {
                            1 => ("检测中", tok::accent()),
                            2 => ("✓ 正常", tok::green()),
                            3 => ("异常", tok::red()),
                            _ => ("待检测", tok::faint()),
                        };
                        let is_err = state == 3;
                        let icon = match i {
                            0 => IconName::Cpu,
                            1 => IconName::Wifi,
                            2 => IconName::Globe,
                            3 => IconName::Shield,
                            4 => IconName::SlidersHorizontal,
                            _ => IconName::Activity,
                        };
                        let fix = if state == 3 {
                            match i {
                                1 | 2 | 5 => Some(("刷新 DNS / 重新获取 IP", 0)),
                                3 => Some(("打开 hosts 文件", 1)),
                                4 => Some(("打开系统代理设置", 2)),
                                _ => None,
                            }
                        } else {
                            None
                        };
                        let slow_f = slow_fix.clone();
                        div()
                            .flex()
                            .flex_col()
                            .when(i > 0, |d| d.border_t_1().border_color(tok::border()))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .px(px(16.))
                                    .py(px(12.))
                                    .child(
                                        div()
                                            .size(px(32.))
                                            .rounded(px(8.))
                                            .bg(if is_err { tok::red().alpha(0.14) } else { tok::panel2() })
                                            .border_1()
                                            .border_color(if is_err { tok::red().alpha(0.45) } else { tok::border() })
                                            .flex()
                                            .items_center()
                                            .justify_center()
                                            .child(Icon::new(icon).size(px(16.)).text_color(if is_err { tok::red() } else { tok::muted() })),
                                    )
                                    .child(div().text_size(px(13.)).text_color(tok::text()).child(*name))
                                    .when(!detail.is_empty(), |d| {
                                        d.child(div().flex_1().min_w_0().truncate().text_size(px(12.)).text_color(tok::muted()).child(detail.to_string()))
                                    })
                                    .when(detail.is_empty(), |d| d.child(div().flex_1()))
                                    .when_some(fix, |d, (label, kind)| {
                                        d.child(
                                            div()
                                                .flex_shrink_0()
                                                .child(ghost_btn(
                                                    format!("net-fix-{i}"),
                                                    label,
                                                    cx.listener(move |_, _, _, cx| {
                                                        match kind {
                                                            0 => {
                                                                if need_admin(&slow_f) && claim_busy(&slow_f, "正在深度修复…") {
                                                                    actions::start_deep_repair(&slow_f);
                                                                }
                                                            }
                                                            1 => {
                                                                let _ = std::process::Command::new("notepad")
                                                                    .arg(r"C:\Windows\System32\drivers\etc\hosts")
                                                                    .spawn();
                                                            }
                                                            _ => {
                                                                let _ = std::process::Command::new("cmd")
                                                                    .args(["/c", "start", "ms-settings:network-proxy"])
                                                                    .spawn();
                                                            }
                                                        }
                                                        cx.notify();
                                                    }),
                                                )),
                                        )
                                    })
                                    .child(status_badge(badge, bcolor)),
                            )
                    })),
                )
                .when_some(
                    diag.as_ref().and_then(|d| d.get(6)).cloned(),
                    |d, (_, detail, ok)| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(if ok { tok::muted() } else { tok::amber() })
                                .child(format!("自动修复：{detail}")),
                        )
                    },
                )
                .when_some(speed, |d, s| {
                    d.child(
                        div()
                            .font(mono_font())
                            .text_size(px(12.))
                            .text_color(tok::accent())
                            .child(s),
                    )
                })
                .when(!diag_running && diag.is_some(), |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(btn(
                                "net-deep-repair",
                                "深度修复（重置 Winsock/TCP-IP）",
                                false,
                                !busy,
                                cx.listener(move |_, _, _, cx| {
                                    if need_admin(&slow_repair) && claim_busy(&slow_repair, "正在深度修复…") {
                                        actions::start_deep_repair(&slow_repair);
                                    }
                                    cx.notify();
                                }),
                            ))
                            .child(help_icon("重置 Winsock / TCP-IP 栈，完成后建议重启系统。")),
                    )
                }),
        )
}

fn net_node(label: &str, icon: IconName, on: bool) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .child(
            div()
                .size(px(48.))
                .rounded(px(12.))
                .bg(if on { tok::accent_dim() } else { tok::panel2() })
                .border_1()
                .border_color(if on { tok::accent() } else { tok::border2() })
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(icon).size(px(20.)).text_color(if on { tok::accent() } else { tok::faint() })),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(if on { tok::text() } else { tok::faint() })
                .child(label.to_string()),
        )
}

fn net_dots(on: bool) -> impl IntoElement {
    let col = if on { tok::accent() } else { tok::border2() };
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .children((0..4).map(|_| div().size(px(4.)).rounded_full().bg(col)))
}
