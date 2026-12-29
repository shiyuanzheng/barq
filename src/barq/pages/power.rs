//! Power & battery page: battery outline with fill + conservation tick,
//! AC state, charge-mode pills (养护60/常规100/快充), charge-to-full-once,
//! flip-to-boot, smart saver row, health facts, 24h usage trend.
use crate::barq::actions;
use crate::barq::overview::charge_limit;
use crate::barq::state::*;
use crate::barq::theme::{mono_font, tok};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::saver;
use gpui_kit::{
    Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px, relative,
};
use gpui_kit::component::switch::Switch;
use std::sync::{Arc, Mutex};

pub fn page(
    snap: &Snapshot,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let busy = is_busy(slow);
    let batt = crate::hwinfo::battery();
    let model = if batt.model.is_empty() { "—".to_string() } else { batt.model.clone() };
    let full = batt.full_mwh.map(|m| format!("{:.1} Wh", m as f64 / 1000.0)).unwrap_or_else(|| "—".into());
    let cycles = batt.cycles.map(|c| c.to_string()).unwrap_or_else(|| "—".into());

    let (ac_txt, ac_color) = if snap.on_battery {
        ("电池供电", tok::amber())
    } else {
        ("AC 供电中", tok::green())
    };
    let pct_val = snap.battery.unwrap_or(0);
    let pct_txt = snap.battery.map(|p| format!("{p}%")).unwrap_or_else(|| "—".into());
    let limit = charge_limit(&snap.charge);
    let sub_txt = match (snap.on_battery, limit) {
        (true, _) => "电池供电".to_string(),
        (false, Some(l)) if l < 100 => format!("电源供电 · 充电至 {l}% 停止"),
        (false, _) => "电源供电".to_string(),
    };
    let full_once_active = saver::full_once_active();
    let full_once_enabled = !busy && !snap.on_battery && snap.charge == "conservation" && !full_once_active;
    let prev_charge = snap.charge.clone();
    let slow_fo = slow.clone();
    let slow_flip = slow.clone();
    let snap_sv = snap_arc.clone();
    let slow_sv = slow.clone();
    let saver_on = snap.saver_on;

    let design_txt = batt.design_mwh.map(|m| format!("{:.1} Wh", m as f64 / 1000.0)).unwrap_or_else(|| "—".into());
    let health_txt = match (batt.full_mwh, batt.design_mwh) {
        (Some(f), Some(d)) if d > 0 => format!("{:.0}%", f as f64 / d as f64 * 100.0),
        _ => "—".into(),
    };
    let plan_txt = if snap.plan.is_empty() { "读取中…" } else { &snap.plan };

    let span = crate::history::span_minutes();
    let range = if span >= 24 * 60 {
        "近 24h".to_string()
    } else if span > 0 {
        format!("自记录起 {} 分钟", span)
    } else {
        "记录中…".to_string()
    };

    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            panel()
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(page_title("电源与电池", &format!("{model} · 满充容量 {full} · 循环 {cycles} 次")))
                        .child(div().flex_1())
                        .child(div().font(mono_font()).text_size(px(12.)).text_color(ac_color).child(ac_txt)),
                )
                // Battery viz + big percent
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(24.))
                        .child(battery_viz(pct_val, limit, snap.on_battery))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .font(mono_font())
                                        .text_size(px(40.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(tok::text())
                                        .child(pct_txt),
                                )
                                .child(div().text_size(px(12.5)).text_color(tok::muted()).child(sub_txt))
                                .when(full_once_active, |d| {
                                    d.child(div().text_size(px(11.5)).text_color(tok::accent()).child("临时充满进行中，充满后自动恢复上限"))
                                }),
                        ),
                )
                // Rows left, charge pills right
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(20.))
                        .child(
                            div().flex_1().min_w(px(240.)).child(
                                rows()
                                    .child(row(
                                        false,
                                        "临时充满一次",
                                        Some("切到常规充电直至 100%，充满后自动恢复原上限（policy 写日志）。"),
                                        btn(
                                            "power-full-once",
                                            "开始",
                                            false,
                                            full_once_enabled,
                                            cx.listener(move |_, _, _, cx| {
                                                actions::full_once(&prev_charge, &slow_fo);
                                                cx.notify();
                                            }),
                                        ),
                                    ))
                                    .child(row(
                                        true,
                                        "开盖开机",
                                        Some("UEFI 设置，重启后生效；读写需管理员。"),
                                        match snap.flip {
                                            Some(on) => div().when(busy, |d| d.opacity(0.45)).child(
                                                Switch::new("power-flip-sw")
                                                    .checked(on)
                                                    .color(tok::accent())
                                                    .on_click(cx.listener(move |_, _, _, cx| {
                                                        if !busy {
                                                            actions::set_flip(!on, &slow_flip);
                                                            cx.notify();
                                                        }
                                                    })),
                                            ).into_any_element(),
                                            None => div()
                                                .flex()
                                                .items_center()
                                                .gap(px(8.))
                                                .child(row_val("需提权"))
                                                .child(div().opacity(0.4).child(Switch::new("power-flip-dis").checked(false)))
                                                .into_any_element(),
                                        },
                                    ))
                                    .child(row(
                                        true,
                                        "智能续航",
                                        Some("切换电源计划并限制后台处理器状态。"),
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(8.))
                                            .when(saver_on, |d| {
                                                d.child(row_val(if snap.saver_mode == "extreme" { "极致" } else { "均衡" }))
                                            })
                                            .child(
                                                Switch::new("power-saver-sw")
                                                    .checked(saver_on)
                                                    .color(tok::accent())
                                                    .on_click(cx.listener(move |_, _, _, cx| {
                                                        if !busy {
                                                            actions::set_saver(!saver_on, None, &snap_sv, &slow_sv);
                                                            cx.notify();
                                                        }
                                                    })),
                                            ),
                                    )),
                            ),
                        )
                        .child(
                            div()
                                .w(px(200.))
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .children([
                                    ("conservation", "养护 60%"),
                                    ("normal", "常规 100%"),
                                    ("rapid", "智能快充"),
                                ].into_iter().map(|(m, label)| {
                                    let sl = slow.clone();
                                    pill(
                                        format!("power-charge-{m}"),
                                        label,
                                        snap.charge == m,
                                        !busy && snap.charge != "?",
                                        cx.listener(move |_, _, _, cx| {
                                            actions::set_charge(m, &sl);
                                            cx.notify();
                                        }),
                                    )
                                }))
                                .child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(tok::faint())
                                        .pt(px(2.))
                                        .child("本机支持档位；养护实际维持 55–60%"),
                                ),
                        ),
                ),
        )
        // Health facts
        .child(
            rows()
                .child(row(
                    false,
                    "设计容量",
                    Some("本机 WMI BatteryStaticData 读取失败，无设计容量来源；不做估算。"),
                    row_val(&design_txt),
                ))
                .child(row(
                    true,
                    "健康度",
                    Some("健康度 = 满充容量 / 设计容量；设计容量读不到，无法计算。"),
                    row_val(&health_txt),
                ))
                .child(row(true, "电源计划", None, row_val(plan_txt))),
        )
        // 24h trend
        .child(sect("用电统计", "电量趋势 · 真实采样", &range))
        .child(
            panel().child(
                if snap.mon.batt_hist.len() >= 2 {
                    big_chart(&snap.mon.batt_hist, 100.0, tok::green(), 120.0, "power-batt-hist")
                        .into_any_element()
                } else {
                    div()
                        .h(px(80.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.5))
                        .text_color(tok::faint())
                        .child("采样积累中（每分钟一点，重启不丢失）")
                        .into_any_element()
                },
            ),
        )
}

fn battery_viz(pct: u8, limit: Option<u8>, on_battery: bool) -> impl IntoElement {
    let frac = (pct.min(100) as f32) / 100.0;
    let fill_color = if pct <= 20 && on_battery {
        tok::red()
    } else if on_battery {
        tok::amber()
    } else {
        tok::green()
    };
    div()
        .flex()
        .items_center()
        .child(
            div()
                .relative()
                .w(px(220.))
                .h(px(88.))
                .rounded(px(12.))
                .border_2()
                .border_color(tok::border2())
                .bg(tok::inset())
                .p(px(6.))
                .child(
                    div()
                        .size_full()
                        .rounded(px(7.))
                        .overflow_hidden()
                        .child(
                            div()
                                .h_full()
                                .w(relative(frac))
                                .rounded(px(7.))
                                .bg(fill_color),
                        ),
                )
                // Conservation limit tick at 60%
                .when(limit == Some(60), |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(2.))
                            .bottom(px(2.))
                            .left(relative(0.60))
                            .w(px(2.))
                            .bg(tok::accent()),
                    )
                }),
        )
        // Positive terminal nub
        .child(
            div()
                .w(px(7.))
                .h(px(30.))
                .rounded_r(px(4.))
                .bg(tok::border2())
                .ml(px(3.)),
        )
}
