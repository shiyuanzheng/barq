//! Power & battery page: battery outline with fill + conservation band,
//! AC state, charge-mode pills (养护75–80%/常规100%/智能快充), charge-to-full-once,
//! flip-to-boot, smart saver row, health facts, 24h usage trend.
use crate::barq::actions;
use crate::barq::overview::charge_limit_label;
use crate::barq::state::*;
use crate::barq::theme::{mono_font, tok};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::saver;
use gpui_kit::{
    Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px, relative,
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
    let conservation = snap.charge == "conservation";
    let limit_lbl = charge_limit_label(&snap.charge);
    let sub_txt = match (snap.on_battery, limit_lbl) {
        (true, _) => "电池供电".to_string(),
        (false, Some(l)) if conservation => format!("电源供电 · 电量维持在 {l}"),
        (false, _) => "电源供电".to_string(),
    };
    let full_once_active = saver::full_once_active();
    let full_once_enabled = !busy && !snap.on_battery && snap.charge == "conservation" && !full_once_active;
    let prev_charge = snap.charge.clone();
    let slow_fo = slow.clone();
    let snap_flip = snap_arc.clone();
    let slow_flip = slow.clone();
    let snap_sv = snap_arc.clone();
    let slow_sv = slow.clone();
    let snap_ch = snap_arc.clone();
    let saver_on = snap.saver_on;

    let design_txt = batt.design_mwh.map(|m| format!("{:.1} Wh", m as f64 / 1000.0)).unwrap_or_else(|| "—".into());
    let health_pct = match (batt.full_mwh, batt.design_mwh) {
        (Some(f), Some(d)) if d > 0 => Some(f as f64 / d as f64 * 100.0),
        _ => None,
    };
    let health_txt = health_pct.map(|h| format!("{h:.1}%")).unwrap_or_else(|| "—".into());
    let health_color = match health_pct {
        Some(h) if h >= 80.0 => tok::green(),
        Some(h) if h >= 60.0 => tok::amber(),
        Some(_) => tok::red(),
        None => tok::muted(),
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
                .p(px(20.))
                .gap(px(20.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(page_title("电源与电池", &format!("{model} · 满充 {full} · 循环 {cycles} 次")))
                        .child(div().flex_1())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .px(px(10.))
                                .py(px(4.))
                                .rounded_full()
                                .bg(ac_color.alpha(0.14))
                                .border_1()
                                .border_color(ac_color.alpha(0.35))
                                .child(div().size(px(6.)).rounded_full().bg(ac_color))
                                .when(!snap.on_battery, |d| {
                                    d.child(Icon::new(IconName::Zap).size(px(12.)).text_color(ac_color))
                                })
                                .child(div().font(mono_font()).text_size(px(12.)).text_color(ac_color).child(ac_txt)),
                        ),
                )
                // Battery viz + big percent
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(24.))
                        .child(battery_viz(pct_val, conservation, snap.on_battery))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .gap(px(4.))
                                .child(
                                    div()
                                        .font(mono_font())
                                        .text_size(px(40.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tok::text())
                                        .child(pct_txt),
                                )
                                .child(div().text_size(px(12.)).text_color(tok::muted()).child(sub_txt))
                                .when(full_once_active, |d| {
                                    d.child(div().text_size(px(12.)).text_color(tok::accent()).child("临时充满进行中，充满后自动恢复上限"))
                                }),
                        ),
                )
                // Rows left (inset well), charge pills right
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(20.))
                        .child(
                            div().flex_1().min_w(px(240.)).child(
                                inset_rows()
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
                                                    .color(tok::accent_fill())
                                                    .on_click(cx.listener(move |_, _, _, cx| {
                                                        if !is_busy(&slow_flip) {
                                                            let cur = snap_flip.lock().unwrap_or_else(|e| e.into_inner()).flip.unwrap_or(false);
                                                            actions::set_flip(!cur, &snap_flip, &slow_flip);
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
                                                div().when(busy, |d| d.opacity(0.45)).child(
                                                    Switch::new("power-saver-sw")
                                                        .checked(saver_on)
                                                        .color(tok::accent_fill())
                                                        .on_click(cx.listener(move |_, _, _, cx| {
                                                            if !is_busy(&slow_sv) {
                                                                let cur = snap_sv.lock().unwrap_or_else(|e| e.into_inner()).saver_on;
                                                                actions::set_saver(!cur, None, &snap_sv, &slow_sv);
                                                                cx.notify();
                                                            }
                                                        })),
                                                ),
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
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .child(div().text_size(px(12.)).text_color(tok::muted()).child("充电模式"))
                                        .child(help_icon("ThinkBook EnergyDrv 硬件仅支持此三档（无独立 80% 档）；ThinkBook 14 G4+ IAP 实测养护区间为 75–80%。")),
                                )
                                .children([
                                    ("conservation", "养护 75–80%"),
                                    ("normal", "常规 100%"),
                                    ("rapid", "智能快充"),
                                ].into_iter().map(|(m, label)| {
                                    let sn = snap_ch.clone();
                                    let sl = slow.clone();
                                    pill(
                                        format!("power-charge-{m}"),
                                        label,
                                        snap.charge == m,
                                        !busy && snap.charge != "?",
                                        cx.listener(move |_, _, _, cx| {
                                            if !is_busy(&sl) {
                                                actions::set_charge(m, &sn, &sl);
                                                cx.notify();
                                            }
                                        }),
                                    )
                                })),
                        ),
                ),
        )
        // 5-column horizontal KPI strip
        .child(
            panel()
                .p(px(0.))
                .overflow_hidden()
                .child(
                    div()
                        .flex()
                        .items_stretch()
                        .child(kpi_card(
                            false,
                            "设计容量",
                            Some("优先读取 WMI BatteryStaticData，失败时回退 powercfg /batteryreport（部分机型需管理员）。"),
                            &design_txt,
                            tok::text(),
                            16.,
                        ))
                        .child(kpi_card(true, "满充容量", None, &full, tok::text(), 16.))
                        .child(kpi_card(
                            true,
                            "健康度",
                            Some("健康度 = 满充容量 / 设计容量；任一项不可读时显示 —。"),
                            &health_txt,
                            health_color,
                            16.,
                        ))
                        .child(kpi_card(
                            true,
                            "循环次数",
                            None,
                            &if cycles == "—" { "—".to_string() } else { format!("{cycles} 次") },
                            tok::text(),
                            16.,
                        ))
                        .child(kpi_card(true, "电源计划", None, plan_txt, tok::text(), 14.)),
                ),
        )
        // 24h trend
        .child(sect("用电统计", "电量趋势 · 真实采样", &range))
        .child(
            panel().child(
                if snap.mon.batt_hist.len() >= 2 {
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .relative()
                                .w_full()
                                .h(px(140.))
                                .child(big_chart(&snap.mon.batt_hist, 100.0, tok::accent(), 140.0, "power-batt-hist"))
                                .when(conservation, |d| {
                                    d.child(
                                        div()
                                            .absolute()
                                            .left_0()
                                            .right_0()
                                            .top(relative(0.20))
                                            .h(relative(0.05))
                                            .bg(tok::amber().alpha(0.16))
                                            .border_t_1()
                                            .border_b_1()
                                            .border_color(tok::amber().alpha(0.55)),
                                    )
                                    .child(
                                        div()
                                            .absolute()
                                            .right(px(8.))
                                            .top(relative(0.20))
                                            .mt(px(-16.))
                                            .font(mono_font())
                                            .text_size(px(10.))
                                            .text_color(tok::amber())
                                            .child("75–80%"),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .justify_between()
                                .px(px(4.))
                                .font(mono_font())
                                .text_size(px(10.))
                                .text_color(tok::faint())
                                .children(
                                    if span >= 24 * 60 {
                                        vec!["-24h", "-18h", "-12h", "-6h", "现在"]
                                    } else {
                                        vec!["起点", "", "", "", "现在"]
                                    }
                                    .into_iter()
                                    .map(|t| div().child(t)),
                                ),
                        )
                        .into_any_element()
                } else {
                    div()
                        .h(px(80.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(12.))
                        .text_color(tok::faint())
                        .child("采样积累中（每分钟一点，重启不丢失）")
                        .into_any_element()
                },
            ),
        )
}

fn kpi_card(
    border_left: bool,
    label: &str,
    tip: Option<&str>,
    value: &str,
    val_color: gpui_kit::Hsla,
    val_px: f32,
) -> impl IntoElement {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(6.))
        .min_w_0()
        .px(px(16.))
        .py(px(14.))
        .when(border_left, |d| d.border_l_1().border_color(tok::border()))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().text_size(px(12.)).text_color(tok::muted()).child(label.to_string()))
                .when_some(tip, |d, t| d.child(help_icon(t))),
        )
        .child(
            div()
                .font(mono_font())
                .text_size(px(val_px))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(val_color)
                .overflow_hidden()
                .child(value.to_string()),
        )
}

fn battery_viz(pct: u8, conservation: bool, on_battery: bool) -> impl IntoElement {
    let frac = (pct.min(100) as f32) / 100.0;
    let fill_color = if pct <= 20 && on_battery {
        tok::red()
    } else if on_battery {
        tok::amber()
    } else {
        tok::green()
    };
    div()
        .relative()
        .when(conservation, |d| d.pt(px(20.)))
        .child(
            div()
                .flex()
                .items_center()
                .child(
                    div()
                        .relative()
                        .w(px(256.))
                        .h(px(96.))
                        .rounded(px(12.))
                        .border_2()
                        .border_color(tok::border2())
                        .bg(tok::inset())
                        .p(px(4.))
                        .child(
                            div()
                                .relative()
                                .size_full()
                                .rounded(px(8.))
                                .overflow_hidden()
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(frac))
                                        .rounded(px(8.))
                                        .bg(fill_color),
                                )
                                // Subtle instrument grid lines at 20/40/60/80%
                                .children([0.20f32, 0.40, 0.60, 0.80].into_iter().map(|pos| {
                                    div()
                                        .absolute()
                                        .top_0()
                                        .bottom_0()
                                        .left(relative(pos))
                                        .w(px(1.))
                                        .bg(tok::text().alpha(0.08))
                                })),
                        )
                        // Conservation calibration band at 75–80%
                        .when(conservation, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .top(px(-2.))
                                    .bottom(px(-2.))
                                    .left(relative(0.75))
                                    .w(relative(0.05))
                                    .bg(tok::amber().alpha(0.22))
                                    .border_l_1()
                                    .border_r_1()
                                    .border_color(tok::amber()),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .top(px(-20.))
                                    .left(relative(0.775))
                                    .ml(px(-32.))
                                    .font(mono_font())
                                    .text_size(px(10.))
                                    .text_color(tok::amber())
                                    .child("养护 75–80%"),
                            )
                        }),
                )
                // Positive terminal nub flush against outer shell
                .child(
                    div()
                        .w(px(6.))
                        .h(px(32.))
                        .rounded_r(px(4.))
                        .bg(tok::border2()),
                ),
        )
}
