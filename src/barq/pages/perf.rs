//! Performance page: mode meter + radio pills (节能/智能/野兽), one-line
//! mode description, unplug-to-saving policy, geek overlay switch, temp
//! threshold, USB power row, CPU big chart + per-core bars.
use crate::barq::actions;
use crate::barq::overview;
use crate::barq::state::*;
use crate::barq::theme::{mono_font, tok};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::events::{self, Level};
use crate::settings;
use gpui_kit::{
    Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px,
};
use gpui_kit::component::switch::Switch;
use std::sync::{Arc, Mutex};

fn mode_cn(m: &str) -> &'static str {
    match m {
        "saving" => "节能",
        "intelligent" => "均衡",
        "performance" => "野兽",
        "geek" => "极速",
        _ => "未知",
    }
}

pub fn page(
    snap: &Snapshot,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let busy = is_busy(slow);
    let desc = match snap.perf {
        "saving" => "续航优先，风扇最安静",
        "intelligent" => "性能与噪声平衡，日常推荐",
        "performance" => "最大限度发挥性能，温度和噪声相应提高",
        "geek" => "野兽 + 全速散热叠加，性能最大化",
        _ => "模式读取失败",
    };
    let pl1 = crate::monitor::pl1_watts();
    let pl1_label = if snap.perf == "geek" {
        "极速 · 全速散热".to_string()
    } else if pl1.is_finite() && matches!(snap.perf, "saving" | "intelligent" | "performance") {
        format!("{} · PL1 {:.0}W 实测", mode_cn(snap.perf), pl1)
    } else {
        format!("{} · 上限 —", mode_cn(snap.perf))
    };

    let active_idx = match snap.perf {
        "saving" => 0,
        "intelligent" => 1,
        "performance" | "geek" => 2,
        _ => 1,
    };

    let unplug_on = settings::get_bool("unplug_saving", false);
    let geek_on = snap.perf == "geek";
    let geek_enabled = !busy && matches!(snap.perf, "performance" | "geek");
    let snap_geek = snap_arc.clone();
    let slow_geek = slow.clone();

    let cur_temp = settings::get_u64("temp_threshold", 95);
    let temp_opts = [80u64, 85, 90, 95, 100];
    let temp_idx = temp_opts.iter().position(|&o| o == cur_temp).unwrap_or(3);

    let usb_idx = match snap.usb.as_str() {
        "off" => 0,
        "sleep" => 1,
        "always" => 2,
        _ => 0,
    };
    let slow_usb = slow.clone();
    let usb_enabled = !busy && snap.usb != "?";

    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            panel()
                .gap(px(14.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(page_title("性能切换", "Fn+Q 快速切换"))
                        .child(help_icon("与键盘 Fn+Q 双向同步；切换后 OSD 短暂提示。功耗上限为传感器实测值，读不到显示 —。")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(20.))
                        // Left: visual tri-zone meter
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(220.))
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(14.))
                                .bg(tok::inset())
                                .border_1()
                                .border_color(tok::border())
                                .rounded(px(11.))
                                .p(px(20.))
                                .child(
                                    div()
                                        .w_full()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .children([
                                            ("节能", tok::green(), active_idx == 0),
                                            ("均衡", tok::accent(), active_idx == 1),
                                            ("野兽", tok::amber(), active_idx == 2),
                                        ].into_iter().map(|(lbl, col, is_act)| {
                                            div()
                                                .flex_1()
                                                .flex()
                                                .flex_col()
                                                .items_center()
                                                .gap(px(8.))
                                                .child(
                                                    div()
                                                        .w_full()
                                                        .h(px(if is_act { 12. } else { 8. }))
                                                        .rounded_full()
                                                        .bg(if is_act { col } else { tok::panel2() })
                                                        .border_1()
                                                        .border_color(if is_act { col } else { tok::border() }),
                                                )
                                                .child(
                                                    div()
                                                        .font(mono_font())
                                                        .text_size(px(11.5))
                                                        .text_color(if is_act { col } else { tok::faint() })
                                                        .when(is_act, |d| d.font_weight(FontWeight::BOLD))
                                                        .child(lbl),
                                                )
                                        })),
                                )
                                .child(
                                    div()
                                        .font(mono_font())
                                        .text_size(px(18.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(tok::text())
                                        .child(pl1_label),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.5))
                                        .text_color(tok::muted())
                                        .child(desc),
                                ),
                        )
                        // Right: mode pills
                        .child(
                            div()
                                .w(px(200.))
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .children([
                                    ("saving", "节能模式"),
                                    ("intelligent", "智能模式"),
                                    ("performance", "野兽模式"),
                                ].into_iter().map(|(m, label)| {
                                    let selected = match snap.perf {
                                        "geek" => m == "performance",
                                        p => p == m,
                                    };
                                    let s_arc = snap_arc.clone();
                                    let sl = slow.clone();
                                    pill(
                                        format!("perf-pill-{m}"),
                                        label,
                                        selected,
                                        !busy,
                                        cx.listener(move |_, _, _, cx| {
                                            actions::switch_mode(m, "ui", &s_arc, &sl);
                                            cx.notify();
                                        }),
                                    )
                                })),
                        ),
                ),
        )
        .child(
            rows()
                .child(row(
                    false,
                    "拔电自动切节能",
                    Some("拔掉电源时自动切到节能模式（policy），插回后恢复拔电前的模式并写日志。"),
                    Switch::new("perf-unplug-sw")
                        .checked(unplug_on)
                        .color(tok::accent())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let next = !unplug_on;
                            settings::set_bool("unplug_saving", next);
                            events::log(Level::Info, "ui", format!("unplug-to-saving = {}", if next { "on" } else { "off" }));
                            cx.notify();
                        })),
                ))
                .child(row(
                    true,
                    "全速散热叠加（极速）",
                    Some("野兽模式基础上叠加 EnergyDrv 全速散热 IOCTL。噪音显著增大。"),
                    div().when(!geek_enabled, |d| d.opacity(0.45)).child(
                        Switch::new("perf-geek-sw")
                            .checked(geek_on)
                            .color(tok::amber())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                if geek_enabled {
                                    actions::set_geek(!geek_on, &snap_geek, &slow_geek);
                                    cx.notify();
                                }
                            })),
                    ),
                ))
                .child(row(
                    true,
                    "温度告警阈值",
                    Some("持续超过阈值时告警（OSD + 日志）。需启用传感器。"),
                    seg("perf-temp-seg", &["80°", "85°", "90°", "95°", "100°"], temp_idx, cx, move |i, _| {
                        let v = temp_opts[i];
                        settings::set_u64("temp_threshold", v);
                        events::log(Level::Info, "ui", format!("temp threshold = {v}°C"));
                    }),
                ))
                .child(row(
                    true,
                    "USB 常供电",
                    Some("关机/睡眠时 USB 口是否继续供电（EnergyDrv）。"),
                    div().when(!usb_enabled, |d| d.opacity(0.45)).child(
                        seg("perf-usb-seg", &["关闭", "睡眠供电", "始终供电"], usb_idx, cx, move |i, _| {
                            if usb_enabled {
                                let m = ["off", "sleep", "always"][i];
                                actions::set_usb(m, &slow_usb);
                            }
                        }),
                    ),
                )),
        )
        .child(sect("CPU", "", "近 60 采样"))
        .child(panel().child(big_chart(&snap.mon.cpu, 100.0, tok::accent(), 120.0, "perf-cpu-big")))
        .child(overview::per_core_bars_pub(&snap.mon.cores, &snap.mon.core_kinds))
}
