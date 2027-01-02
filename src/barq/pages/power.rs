//! Power & battery page: balanced 2-column hero control panel (continuous
//! battery silhouette + live power/thermal/plan strip on left, charge mode
//! pills + charge-to-full-once action on right), pixel-aligned 2x3 battery
//! lifecycle & power-extremes grid, and 24h usage trend.
use crate::barq::actions;
use crate::barq::overview::charge_limit_label;
use crate::barq::state::*;
use crate::barq::theme::{fs, lh, mono_font, radius, space, tok, ui_font};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::saver;
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px, relative};
use std::sync::{Arc, Mutex};

pub fn page(
    snap: &Snapshot,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let eff_charge = effective_str(slow, "charge", &snap.charge);
    let fo_pending = is_pending(slow, "full_once");

    let batt = crate::hwinfo::battery();
    let model = if batt.model.is_empty() {
        "—".to_string()
    } else {
        batt.model.clone()
    };
    let full = batt
        .full_mwh
        .map(|m| format!("{:.1} Wh", m as f64 / 1000.0))
        .unwrap_or_else(|| "—".into());
    let cycles = batt.cycles.map(|c| c.to_string()).unwrap_or_else(|| "—".into());

    let (ac_txt, ac_color) = if snap.on_battery {
        ("电池供电", tok::amber())
    } else {
        ("AC 供电中", tok::muted())
    };
    let pct_val = snap.battery.unwrap_or(0);
    let pct_txt = snap.battery.map(|p| format!("{p}%")).unwrap_or_else(|| "—".into());
    let conservation = eff_charge == "conservation";
    let limit_lbl = charge_limit_label(&eff_charge);
    let sub_txt = match (snap.on_battery, limit_lbl) {
        (true, _) => "电池供电中".to_string(),
        (false, Some(_)) if conservation && pct_val > 80 => {
            "电源供电 · 当前高于养护上限，将自然回落至 80% 以下".to_string()
        }
        (false, Some(l)) if conservation => format!("电源供电 · 电量维持在 {l}"),
        (false, _) => "电源供电中".to_string(),
    };
    let full_once_active = saver::full_once_active();
    let full_once_enabled =
        !fo_pending && !snap.on_battery && eff_charge == "conservation" && !full_once_active;
    let prev_charge = snap.charge.clone();
    let slow_fo = slow.clone();
    let snap_ch = snap_arc.clone();

    let design_txt = batt
        .design_mwh
        .map(|m| format!("{:.1} Wh", m as f64 / 1000.0))
        .unwrap_or_else(|| "—".into());
    let health_pct = match (batt.full_mwh, batt.design_mwh) {
        (Some(f), Some(d)) if d > 0 => Some(f as f64 / d as f64 * 100.0),
        _ => None,
    };
    let health_txt = health_pct.map(|h| format!("{h:.1}%")).unwrap_or_else(|| "—".into());
    let health_color = match health_pct {
        Some(h) if h >= 80.0 => tok::text(),
        Some(h) if h >= 60.0 => tok::amber(),
        Some(_) => tok::red(),
        None => tok::muted(),
    };
    let plan_txt = if snap.plan.is_empty() {
        "读取中…"
    } else {
        &snap.plan
    };

    let mb = &snap.mon.batt;
    let temp_txt = mb
        .temp_c
        .map(|c| format!("{c:.1} °C"))
        .unwrap_or_else(|| "—".into());
    let temp_color = match mb.temp_c {
        Some(c) if c >= 45.0 => tok::red(),
        Some(c) if c >= 40.0 => tok::amber(),
        Some(_) => tok::text(),
        None => tok::muted(),
    };
    let live_w = mb
        .watts()
        .map(|w| {
            if w > 0.05 {
                format!("充电 +{w:.1} W")
            } else if w < -0.05 {
                format!("放电 −{:.1} W", w.abs())
            } else {
                "待机 0.0 W".to_string()
            }
        })
        .unwrap_or_else(|| "—".into());
    let minmax_w = match (snap.mon.batt_min_w, snap.mon.batt_max_w) {
        (Some(lo), Some(hi)) => format!("{lo:+.1} / {hi:+.1} W"),
        _ => "—".into(),
    };
    let mfg_txt = match (&mb.manufacture_date, &mb.first_use_date) {
        (Some(m), Some(f)) => format!("{m} · 首用 {f}"),
        (Some(m), None) => m.clone(),
        (None, Some(f)) => format!("首用 {f}"),
        (None, None) => "固件未上报".into(),
    };

    let span = crate::history::span_minutes();
    let range = if span >= 24 * 60 {
        "近 24h".to_string()
    } else if span > 0 {
        format!("自记录起 {} 分钟", span)
    } else {
        "记录中…".to_string()
    };

    let (trend_min, trend_max) = {
        let mut lo = f32::INFINITY;
        let mut hi = f32::NEG_INFINITY;
        for &v in &snap.mon.batt_hist {
            if v.is_finite() {
                lo = lo.min(v);
                hi = hi.max(v);
            }
        }
        if conservation {
            lo = lo.min(75.0);
            hi = hi.max(80.0);
        }
        if !lo.is_finite() || !hi.is_finite() {
            (65.0, 90.0)
        } else {
            let mut lo = (lo - 5.0).floor().clamp(0.0, 95.0);
            let mut hi = (hi + 5.0).ceil().clamp(lo + 20.0, 100.0);
            if hi - lo < 20.0 {
                lo = (hi - 20.0).max(0.0);
                hi = (lo + 20.0).min(100.0);
            }
            (lo, hi)
        }
    };
    let trend_range = (trend_max - trend_min).max(1.0);
    let care_top = ((trend_max - 80.0) / trend_range).clamp(0.0, 1.0);
    let care_h = (5.0 / trend_range).clamp(0.02, 1.0);

    div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        // Page header outside the panel (consistent with perf / network / devices)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::MD))
                .child(page_title("电源与电池", ""))
                .child(div().flex_1())
                .child({
                    let batt_id_hidden = slow.lock().unwrap_or_else(|e| e.into_inner()).batt_id_hidden;
                    let slow_bid = slow.clone();
                    let mut parts = vec![model.clone()];
                    if !batt.manufacturer.is_empty() {
                        parts.push(batt.manufacturer.clone());
                    }
                    if !batt.hardware_id.is_empty() {
                        let id_disp = if batt_id_hidden { "***" } else { batt.hardware_id.as_str() };
                        parts.push(format!("ID {id_disp}"));
                    }
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::XS))
                        .min_w_0()
                        .child(
                            div()
                                .font(mono_font())
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::faint())
                                .truncate()
                                .child(parts.join(" · ")),
                        )
                        .when(!batt.hardware_id.is_empty(), |d| {
                            d.child(ghost_icon_btn(
                                "power-batt-id-toggle",
                                if batt_id_hidden { IconName::Eye } else { IconName::EyeOff },
                                if batt_id_hidden { "显示电池 ID" } else { "隐藏" },
                                cx.listener(move |_, _, _, cx| {
                                    let mut g = slow_bid.lock().unwrap_or_else(|e| e.into_inner());
                                    g.batt_id_hidden = !batt_id_hidden;
                                    cx.notify();
                                }),
                            ))
                        })
                })
                .child(
                    div()
                        .w(px(1.))
                        .h(px(12.))
                        .bg(tok::border())
                        .flex_shrink_0(),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::SM))
                        .flex_shrink_0()
                        .child(status_dot(if snap.on_battery { tok::amber() } else { tok::muted() }))
                        .when(!snap.on_battery, |d| {
                            d.child(Icon::new(IconName::Zap).size(px(12.)).text_color(tok::muted()))
                        })
                        .child(
                            div()
                                .font(mono_font())
                                .text_size(px(fs::SUB))
                                .line_height(px(lh::SUB))
                                .text_color(ac_color)
                                .child(ac_txt),
                        ),
                ),
        )
        // Balanced 2-column hero panel:
        // Left = Battery silhouette + Hero % + Live 3-stat strip (Power / Temp / Plan)
        // Right = Charge Mode 3-tier selector + Charge-to-Full-Once action
        .child(
            panel().child(
                div()
                    .flex()
                    .items_stretch()
                    // Left column: visual state + live telemetry strip
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(340.))
                            .p(px(space::LG))
                            .border_r_1()
                            .border_color(tok::border())
                            .flex()
                            .flex_col()
                            .justify_between()
                            .gap(px(space::LG))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(space::XL))
                                    .flex_wrap()
                                    .child(battery_viz(pct_val, conservation, snap.on_battery))
                                    .child(
                                        div()
                                            .flex()
                                            .flex_col()
                                            .gap(px(space::XS))
                                            .min_w(px(120.))
                                            .child(
                                                div()
                                                    .font(ui_font())
                                                    .text_size(px(fs::HERO))
                                                    .line_height(px(lh::HERO))
                                                    .font_weight(FontWeight::NORMAL)
                                                    .text_color(tok::text())
                                                    .child(pct_txt),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(fs::SUB))
                                                    .line_height(px(lh::SUB))
                                                    .text_color(tok::muted())
                                                    .child(sub_txt),
                                            )
                                            .when(full_once_active, |d| {
                                                d.child(
                                                    div()
                                                        .text_size(px(fs::META))
                                                        .line_height(px(lh::META))
                                                        .text_color(tok::accent())
                                                        .child("临时充满进行中，充满后自动恢复上限"),
                                                )
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .pt(px(space::MD))
                                    .border_t_1()
                                    .border_color(tok::border())
                                    .grid()
                                    .grid_cols(3)
                                    .gap(px(space::MD))
                                    .child(hero_stat("实时充放功率", &live_w, tok::text()))
                                    .child(hero_stat("电池温度", if temp_txt == "—" { "固件未上报" } else { &temp_txt }, if temp_txt == "—" { tok::faint() } else { temp_color }))
                                    .child(hero_stat("电源计划", plan_txt, tok::text())),
                            ),
                    )
                    // Right column: Charge mode pills + Charge-to-full-once action
                    .child(
                        div()
                            .w(px(320.))
                            .flex_shrink_0()
                            .p(px(space::LG))
                            .flex()
                            .flex_col()
                            .justify_between()
                            .gap(px(space::MD))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(space::SM))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .justify_between()
                                            .gap(px(space::SM))
                                            .child(
                                                div()
                                                    .text_size(px(fs::SUB))
                                                    .line_height(px(lh::SUB))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(tok::muted())
                                                    .child("充电模式"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(fs::META))
                                                    .line_height(px(lh::META))
                                                    .text_color(tok::faint())
                                                    .child("EnergyDrv 硬件三档"),
                                            ),
                                    )
                                    .children(
                                        [
                                            ("conservation", "养护模式", "75–80%"),
                                            ("normal", "常规模式", "100%"),
                                            ("rapid", "智能快充", "快速补电"),
                                        ]
                                        .into_iter()
                                        .map(|(m, label, sub)| {
                                            let sn = snap_ch.clone();
                                            let sl = slow.clone();
                                            let selected = eff_charge == m;
                                            let enabled = snap.charge != "?";
                                            div()
                                                .id(SharedString::from(format!("power-charge-{m}")))
                                                .h(px(36.))
                                                .px(px(space::MD))
                                                .rounded(px(radius::SM))
                                                .flex()
                                                .items_center()
                                                .justify_between()
                                                .gap(px(space::SM))
                                                .bg(if selected { tok::wash_selected() } else { tok::inset() })
                                                .when(selected, |d| d.shadow_xs())
                                                .when(enabled, |d| {
                                                    d.cursor_pointer()
                                                        .hover(|s| s.bg(if selected { tok::accent().alpha(0.20) } else { tok::wash_hover() }))
                                                        .active(|s| s.bg(tok::wash_pressed()))
                                                })
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(space::SM))
                                                        .child(
                                                            div()
                                                                .size(px(12.))
                                                                .rounded_full()
                                                                .border_1()
                                                                .border_color(if selected { tok::accent() } else { tok::faint().alpha(0.6) })
                                                                .flex()
                                                                .items_center()
                                                                .justify_center()
                                                                .when(selected, |d| {
                                                                    d.child(div().size(px(6.)).rounded_full().bg(tok::accent()))
                                                                }),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(fs::BODY))
                                                                .line_height(px(lh::BODY))
                                                                .font_weight(if selected { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                                                                .text_color(if selected { tok::accent() } else if enabled { tok::text() } else { tok::disabled_text() })
                                                                .child(label),
                                                        ),
                                                )
                                                .child(
                                                    div()
                                                        .font(mono_font())
                                                        .text_size(px(fs::META))
                                                        .line_height(px(lh::META))
                                                        .text_color(if selected { tok::accent() } else { tok::faint() })
                                                        .child(sub),
                                                )
                                                .when(enabled, |d| {
                                                    d.on_click(cx.listener(move |_, _, _, cx| {
                                                        if !is_pending(&sl, "charge") {
                                                            actions::set_charge(m, &sn, &sl);
                                                            cx.notify();
                                                        }
                                                    }))
                                                })
                                        }),
                                    ),
                            )
                            .child(
                                div()
                                    .pt(px(space::MD))
                                    .border_t_1()
                                    .border_color(tok::border())
                                    .flex()
                                    .items_center()
                                    .justify_between()
                                    .gap(px(space::SM))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .flex()
                                            .flex_col()
                                            .gap(px(2.))
                                            .child(
                                                div()
                                                    .text_size(px(fs::BODY))
                                                    .line_height(px(lh::BODY))
                                                    .text_color(tok::text())
                                                    .child("临时充满一次"),
                                            )
                                            .child(
                                                div()
                                                    .text_size(px(fs::META))
                                                    .line_height(px(lh::META))
                                                    .text_color(tok::muted())
                                                    .child(if conservation {
                                                        "养护模式下临时充至 100%，满后自动恢复"
                                                    } else {
                                                        "仅养护模式下可用（当前已允许充至 100%）"
                                                    }),
                                            ),
                                    )
                                    .child(btn(
                                        "power-full-once",
                                        if fo_pending { "启动中…" } else { "开始" },
                                        false,
                                        full_once_enabled,
                                        cx.listener(move |_, _, _, cx| {
                                            actions::full_once(&prev_charge, &slow_fo);
                                            cx.notify();
                                        }),
                                    )),
                            ),
                    ),
            ),
        )
        // Unified 2x3 aligned battery lifecycle & power-extremes panel
        .child(
            panel()
                .child(
                    div()
                        .grid()
                        .grid_cols(3)
                        .child(kpi_card(
                            false,
                            "设计容量",
                            Some("优先读取 WMI BatteryStaticData，失败时回退 powercfg /batteryreport（部分机型需管理员）。"),
                            &design_txt,
                            tok::text(),
                            fs::SECTION,
                        ))
                        .child(kpi_card(true, "满充容量", None, &full, tok::text(), fs::SECTION))
                        .child(kpi_card(
                            true,
                            "健康度",
                            Some("健康度 = 满充容量 / 设计容量；任一项不可读时显示 —。"),
                            &health_txt,
                            health_color,
                            fs::SECTION,
                        )),
                )
                .child(
                    div()
                        .border_t_1()
                        .border_color(tok::border())
                        .grid()
                        .grid_cols(3)
                        .child(kpi_card(
                            false,
                            "循环次数",
                            None,
                            &if cycles == "—" {
                                "—".to_string()
                            } else {
                                format!("{cycles} 次")
                            },
                            tok::text(),
                            fs::BODY,
                        ))
                        .child(kpi_card(
                            true,
                            "本次最小 / 最大功率",
                            None,
                            &minmax_w,
                            tok::text(),
                            fs::BODY,
                        ))
                        .child(kpi_card(
                            true,
                            "出厂 / 首次使用",
                            None,
                            &mfg_txt,
                            tok::text(),
                            fs::BODY,
                        )),
                ),
        )
        // 24h trend (fixed metric_batt identity color)
        .child(sect("电量趋势", &format!("真实采样 · 显示 {:.0}–{:.0}%", trend_min, trend_max), &range))
        .child(panel().p(px(space::LG)).child(if snap.mon.batt_hist.len() >= 2 {
            div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(
                    div()
                        .relative()
                        .w_full()
                        .h(px(168.))
                        .child(big_chart_range(
                            &snap.mon.batt_hist,
                            trend_min,
                            trend_max,
                            tok::metric_batt(),
                            168.0,
                            "power-batt-hist",
                        ))
                        .when(conservation, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .left(px(40.))
                                    .right_0()
                                    .top(relative(care_top))
                                    .h(relative(care_h))
                                    .bg(tok::amber().alpha(0.14))
                                    .border_t_1()
                                    .border_b_1()
                                    .border_color(tok::amber().alpha(0.45)),
                            )
                            .child(
                                div()
                                    .absolute()
                                    .right(px(space::SM))
                                    .top(relative(care_top))
                                    .mt(px(-16.))
                                    .font(mono_font())
                                    .text_size(px(fs::META)).line_height(px(lh::META))
                                    .text_color(tok::amber())
                                    .child("75–80%"),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .pl(px(40.))
                        .pr(px(space::XS))
                        .font(mono_font())
                        .text_size(px(fs::META)).line_height(px(lh::META))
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
                .text_size(px(fs::SUB)).line_height(px(lh::SUB))
                .text_color(tok::faint())
                .child("采样积累中（每分钟一点，重启不丢失）")
                .into_any_element()
        }))
}

fn hero_stat(label: &str, value: &str, val_color: gpui_kit::Hsla) -> impl IntoElement {
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .text_size(px(fs::META))
                .line_height(px(lh::META))
                .text_color(tok::muted())
                .child(label.to_string()),
        )
        .child(
            div()
                .font(ui_font())
                .text_size(px(fs::BODY))
                .line_height(px(lh::BODY))
                .font_weight(FontWeight::MEDIUM)
                .text_color(val_color)
                .truncate()
                .child(value.to_string()),
        )
}

fn kpi_card(
    border_left: bool,
    label: &str,
    _tip: Option<&str>,
    value: &str,
    val_color: gpui_kit::Hsla,
    val_px: f32,
) -> impl IntoElement {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .min_w_0()
        .px(px(space::MD))
        .py(px(space::MD))
        .when(border_left, |d| d.border_l_1().border_color(tok::border()))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::XS))
                .child(div().text_size(px(fs::SUB)).line_height(px(lh::SUB)).text_color(tok::muted()).child(label.to_string())),
        )
        .child(
            div()
                .font(ui_font())
                .text_size(px(val_px)).line_height(px(val_px + 6.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(val_color)
                .overflow_hidden()
                .truncate()
                .child(value.to_string()),
        )
}


/// Unmistakable horizontal battery silhouette with continuous level fill,
/// clear 0–100% scale ruler, and highlighted 75–80% conservation care zone.
fn battery_viz(pct: u8, conservation: bool, on_battery: bool) -> impl IntoElement {
    let pct_f = (pct.min(100) as f32) / 100.0;
    let fill_color = if pct <= 20 && on_battery {
        tok::red()
    } else if on_battery {
        tok::amber()
    } else {
        tok::metric_batt()
    };
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .w(px(292.))
        .when(conservation, |d| {
            d.child(
                div()
                    .relative()
                    .w(px(282.))
                    .h(px(18.))
                    .child(
                        div()
                            .absolute()
                            .left(relative(0.775))
                            .ml(px(-48.))
                            .px(px(6.))
                            .h(px(18.))
                            .rounded(px(radius::XS))
                            .bg(tok::amber().alpha(0.14))
                            .border_1()
                            .border_color(tok::amber().alpha(0.45))
                            .flex()
                            .items_center()
                            .font(mono_font())
                            .text_size(px(fs::META))
                            .line_height(px(lh::META))
                            .text_color(tok::amber())
                            .child("养护 75–80%"),
                    ),
            )
        })
        // Battery shell + positive terminal cap
        .child(
            div()
                .flex()
                .items_center()
                .child(
                    div()
                        .relative()
                        .w(px(282.))
                        .h(px(74.))
                        .rounded(px(10.))
                        .bg(tok::inset())
                        .border_2()
                        .border_color(tok::border2())
                        .p(px(5.))
                        .child(
                            div()
                                .relative()
                                .size_full()
                                .rounded(px(5.))
                                .bg(tok::panel().alpha(0.45))
                                .overflow_hidden()
                                // Continuous proportional charge fill (no internal block dividers)
                                .child(
                                    div()
                                        .h_full()
                                        .w(relative(pct_f))
                                        .rounded(px(4.))
                                        .bg(fill_color.alpha(0.86)),
                                )
                                // Highlighted 75–80% conservation care zone band
                                .when(conservation, |d| {
                                    d.child(
                                        div()
                                            .absolute()
                                            .top_0()
                                            .bottom_0()
                                            .left(relative(0.75))
                                            .w(relative(0.05))
                                            .bg(tok::amber().alpha(0.24))
                                            .border_l_1()
                                            .border_r_1()
                                            .border_color(tok::amber().alpha(0.92)),
                                    )
                                }),
                        ),
                )
                // Positive terminal cap
                .child(
                    div()
                        .w(px(7.))
                        .h(px(28.))
                        .ml(px(2.))
                        .rounded_r(px(4.))
                        .bg(tok::border2()),
                ),
        )
        // 0% — 25% — 50% — 75% — 100% scale ruler aligned to the exact 268px inner fill track (7px inset)
        .child(
            div()
                .relative()
                .w(px(268.))
                .ml(px(7.))
                .h(px(16.))
                .font(mono_font())
                .text_size(px(fs::META))
                .line_height(px(lh::META))
                .text_color(tok::faint())
                .child(div().absolute().left_0().child("0%"))
                .child(div().absolute().left(relative(0.25)).ml(px(-10.)).child("25%"))
                .child(div().absolute().left(relative(0.50)).ml(px(-10.)).child("50%"))
                .child(
                    div()
                        .absolute()
                        .left(relative(0.75))
                        .ml(px(-10.))
                        .text_color(if conservation { tok::amber() } else { tok::faint() })
                        .child("75%"),
                )
                .child(div().absolute().right_0().child("100%")),
        )
}
