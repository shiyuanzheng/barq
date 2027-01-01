//! Performance page (refined-v2): one panel — left cyan/graphite gauge + mode
//! name + description, right radio mode list with one-line descriptions and a
//! bottom 4-stat strip (unreadable values render —). CPU big-chart panel fills
//! the width with the current value in its title row. Below: only the needed
//! policy rows. No orange gauge, no duplicated core matrix.
use crate::barq::actions;
use crate::barq::state::*;
use crate::barq::theme::{self, fs, lh, radius, space, tok, ui_font};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::events::{self, Level};
use crate::settings;
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{
    AnimationExt as _, Bounds, Context, FontWeight, Hsla, IntoElement, ParentElement, PathBuilder,
    SharedString, SpringAnimation, Styled, canvas, div, point, prelude::*, px,
};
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
    let eff_perf = effective_str(slow, "perf", snap.perf);
    let _perf_pending = is_pending(slow, "perf");
    let eff_usb = effective_str(slow, "usb", &snap.usb);
    let usb_pending = is_pending(slow, "usb");

    let desc = match eff_perf.as_str() {
        "saving" => "降低功耗与发热，续航优先",
        "intelligent" => "性能与噪声的日常平衡",
        "performance" => "最大限度发挥性能，温度和噪声相应提高",
        "geek" => "野兽 + 全速散热叠加，性能最大化",
        _ => "模式读取失败",
    };

    let active_idx = match eff_perf.as_str() {
        "saving" => 0,
        "intelligent" => 1,
        "performance" | "geek" => 2,
        _ => 1,
    };

    let unplug_on = settings::get_bool("unplug_saving", false);

    let cur_temp = settings::get_u64("temp_threshold", 95);

    let usb_idx = match eff_usb.as_str() {
        "off" => 0,
        "sleep" => 1,
        "always" => 2,
        _ => 0,
    };
    let snap_usb = snap_arc.clone();
    let slow_usb = slow.clone();
    let _usb_enabled = !usb_pending && snap.usb != "?";

    // Real stats; unreadable renders — (never fabricated).
    let m = &snap.mon;
    let cpu_now = m.cpu.last().copied().unwrap_or(f32::NAN);
    let cpu_txt = if cpu_now.is_finite() { format!("{cpu_now:.0}") } else { "—".into() };
    let freq_txt = if m.sensor_state == 1 {
        // cpu_sub is like "均值 36% · 3.4 GHz · 温度 —"; pull the GHz part honestly.
        m.cards.cpu_sub.split("·").map(|s| s.trim()).find(|s| s.contains("GHz")).unwrap_or("—").to_string()
    } else {
        "—".into()
    };
    let temp_val = if m.sensor_state == 1 && m.temp_c.is_finite() { Some(m.temp_c) } else { None };
    let temp_txt = temp_val.map(|t| format!("{t:.0}°C")).unwrap_or_else(|| "—".into());
    let temp_color = match temp_val {
        Some(t) if t >= 90.0 => tok::red(),
        Some(t) if t >= 80.0 => tok::amber(),
        Some(_) => tok::green(),
        None => tok::text(),
    };
    let cpu_pwr_txt = if m.sensor_state == 1 && m.cpu_power_w.is_finite() {
        format!("{:.1}", m.cpu_power_w)
    } else {
        "—".into()
    };
    let pl1 = crate::monitor::pl1_watts();
    let pl1_txt = if pl1.is_finite() { format!("{pl1:.0}") } else { "—".into() };

    let p_avg_e_avg = {
        let cores = &m.cores;
        let kinds = &m.core_kinds;
        let avg = |want: u8| {
            let vals: Vec<f32> = cores.iter().enumerate()
                .filter(|(i, _)| kinds.get(*i).copied() == Some(want))
                .filter_map(|(_, v)| v.is_finite().then_some(*v))
                .collect();
            if vals.is_empty() { None } else { Some(vals.iter().sum::<f32>() / vals.len() as f32) }
        };
        let p = avg(b'P');
        let e = avg(b'E');
        format!(
            "P 核平均 {} · E 核平均 {}",
            p.map(|v| format!("{v:.0}%")).unwrap_or_else(|| "—".into()),
            e.map(|v| format!("{v:.0}%")).unwrap_or_else(|| "—".into()),
        )
    };

    div()
        .flex()
        .flex_col()
        .gap(px(space::SM))
        .child(
            div()
                .flex()
                .items_center()
                .pb(px(space::XS))
                .child(page_title("性能", ""))
                .child(div().flex_1())
                .child(meta_pill(
                    "perf-fnq-pill",
                    "Fn+Q 双向同步",
                    Some("支持键盘 Fn+Q 快捷键与界面双向实时同步"),
                )),
        )
        // One panel: gauge left, radios + stats right.
        .child(
            panel().child(
                div()
                    .flex()
                    .items_stretch()
                    .child(
                        div()
                            .w(px(340.))
                            .flex_shrink_0()
                            .border_r_1()
                            .border_color(tok::border())
                            .py(px(space::LG))
                            .px(px(space::MD))
                            .flex()
                            .flex_col()
                            .items_center()
                            .child(mode_gauge(active_idx))
                            .child(
                                div()
                                    .mt(px(space::SM))
                                    .font(ui_font())
                                    .text_size(px(15.))
                                    .line_height(px(20.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tok::text())
                                    .child(format!("当前：{}模式", mode_cn(&eff_perf))),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w(px(260.))
                            .px(px(space::XL))
                            .py(px(space::LG))
                            .flex()
                            .flex_col()
                            .child(
                                div()
                                    .max_w(px(420.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(space::SM))
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(space::SM))
                                            .children(
                                                [
                                                    ("saving", "节能", IconName::BatteryCharging, tok::green()),
                                                    ("intelligent", "均衡", IconName::Gauge, tok::accent()),
                                                    ("performance", "野兽", IconName::Zap, tok::amber()),
                                                ]
                                                .into_iter()
                                                .map(|(m, label, icon, col)| {
                                                    let selected = match eff_perf.as_str() {
                                                        "geek" => m == "performance",
                                                        p => p == m,
                                                    };
                                                    let s_arc = snap_arc.clone();
                                                    let sl = slow.clone();
                                                    div()
                                                        .id(SharedString::from(format!("perf-pill-{m}")))
                                                        .flex_1()
                                                        .h(px(48.))
                                                        .px(px(space::MD))
                                                        .rounded(px(radius::SM))
                                                        .bg(if selected { col.alpha(0.14) } else { tok::inset() })
                                                        .when(selected, |d| d.shadow_xs())
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .gap(px(8.))
                                                        .cursor_pointer()
                                                        .hover(|s| s.bg(if selected { col.alpha(0.18) } else { tok::wash_hover() }))
                                                        .on_click(cx.listener(move |_, _, _, cx| {
                                                            if !is_pending(&sl, "perf") {
                                                                actions::switch_mode(m, "ui", &s_arc, &sl);
                                                                cx.notify();
                                                            }
                                                        }))
                                                        .child(
                                                            Icon::new(icon)
                                                                .size(px(16.))
                                                                .text_color(if selected { col } else { tok::muted() }),
                                                        )
                                                        .child(
                                                            div()
                                                                .text_size(px(fs::BODY))
                                                                .line_height(px(lh::BODY))
                                                                .font_weight(if selected { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
                                                                .text_color(if selected { col } else { tok::muted() })
                                                                .child(label),
                                                        )
                                                }),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(fs::SUB))
                                            .line_height(px(lh::SUB))
                                            .text_color(tok::muted())
                                            .child(desc),
                                    ),
                            )
                            .child(div().flex_1())
                            // Bottom 5-stat strip: CPU %, Freq, Live RAPL Power, Color-coded Temp, PL1.
                            .child(
                                div()
                                    .mt(px(space::LG))
                                    .pt(px(space::MD))
                                    .border_t_1()
                                    .border_color(tok::border())
                                    .grid()
                                    .grid_cols(5)
                                    .gap(px(space::SM))
                                    .child(stat_cell("CPU 占用", &cpu_txt, "%", tok::text()))
                                    .child(stat_cell("频率", &freq_txt, "", tok::text()))
                                    .child(stat_cell("实时功耗", &cpu_pwr_txt, "W", tok::text()))
                                    .child(stat_cell("温度", &temp_txt, "", temp_color))
                                    .child(stat_cell("功耗上限", &pl1_txt, "W", tok::muted())),
                            ),
                    ),
            ),
        )
        .child(sect("CPU 占用", "近 60 秒 · 连续滚动", &p_avg_e_avg))
        .child(
            panel()
                .px(px(space::LG))
                .py(px(space::MD))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(space::SM))
                        .child(div().text_size(px(fs::SECTION)).line_height(px(lh::SECTION)).font_weight(FontWeight::MEDIUM).text_color(tok::text()).child("总占用"))
                        .child(div().text_size(px(fs::META)).line_height(px(lh::META)).text_color(tok::faint()).child(format!("采样 {}s · 渲染连续", if m.sample_secs > 0.0 { format!("{}", m.sample_secs) } else { "暂停".into() })))
                        .child(div().flex_1())
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(space::XS))
                                .child(div().font(ui_font()).text_size(px(20.)).line_height(px(24.)).font_weight(FontWeight::NORMAL).text_color(tok::text()).child(cpu_txt.clone()))
                                .when(cpu_now.is_finite(), |d| d.child(div().text_size(px(fs::META)).line_height(px(lh::META)).text_color(tok::muted()).child("%"))),
                        ),
                )
                .child(div().pt(px(space::SM)).child(big_chart(&snap.mon.cpu, 100.0, tok::metric_cpu(), 118.0, "perf-cpu-big"))),
        )
        .child(
            rows()
                .child(row_desc(
                    "拔电自动切节能",
                    Some("拔掉电源自动切节能，插回恢复原模式"),
                    barq_switch(
                        "perf-unplug-sw",
                        unplug_on,
                        false,
                        tok::accent_fill(),
                        cx.listener(move |_, _, _, cx| {
                            let next = !settings::get_bool("unplug_saving", false);
                            settings::set_bool("unplug_saving", next);
                            events::log(
                                Level::Info,
                                "ui",
                                format!("unplug-to-saving = {}", if next { "on" } else { "off" }),
                            );
                            cx.notify();
                        }),
                    ),
                ))
                .child(row_desc(
                    "温度告警阈值",
                    Some("持续超过阈值时告警（OSD + 日志）"),
                    range_slider(
                        "perf-temp-sl",
                        80,
                        100,
                        1,
                        cur_temp,
                        "°C",
                        true,
                        cx,
                        move |v, _| {
                            settings::set_u64("temp_threshold", v);
                            events::log(Level::Info, "ui", format!("temp threshold = {v}°C"));
                        },
                    ),
                ))
                .child(row_desc(
                    "USB 常供电",
                    Some("关机/睡眠时 USB 口是否继续供电"),
                    seg_enabled(
                        "perf-usb-seg",
                        &["关闭", "睡眠供电", "始终供电"],
                        usb_idx,
                        snap.usb != "?",
                        cx,
                        move |i, _| {
                            if !is_pending(&slow_usb, "usb")
                                && snap_usb.lock().unwrap_or_else(|e| e.into_inner()).usb != "?"
                            {
                                let m = ["off", "sleep", "always"][i];
                                actions::set_usb(m, &snap_usb, &slow_usb);
                            }
                        },
                    ),
                )),
        )
}

fn stat_cell(label: &str, value: &str, unit: &str, val_color: Hsla) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .min_w_0()
        .child(div().text_size(px(fs::META)).line_height(px(lh::META)).text_color(tok::faint()).child(label.to_string()))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(space::XS))
                .child(div().font(ui_font()).text_size(px(18.)).line_height(px(24.)).font_weight(FontWeight::NORMAL).text_color(val_color).child(value.to_string()))
                .when(!unit.is_empty() && value != "—", |d| {
                    d.child(div().text_size(px(fs::META)).line_height(px(lh::META)).text_color(tok::muted()).child(unit.to_string()))
                }),
        )
}

/// Cyan/graphite gauge — NO orange. Track is a quiet graphite arc; the active
/// portion is the accent cyan; needle is light text color with a spring.
fn mode_gauge(active_idx: usize) -> impl IntoElement {
    let needle_deg: f32 = match active_idx {
        0 => 152.0,
        1 => 90.0,
        _ => 28.0,
    };
    div()
        .relative()
        .w(px(296.))
        .h(px(174.))
        .child(div().size_full().with_spring(
            "perf-gauge-needle",
            SpringAnimation::new(theme::motion::SPRING_SNAPPY)
                .to(needle_deg)
                .with_epsilon(0.2),
            move |el, deg| {
                el.child(
                    canvas(
                        move |_, _, _| {},
                        move |bounds: Bounds<_>, _, window, _| {
                            let cx = bounds.origin.x.as_f32() + bounds.size.width.as_f32() / 2.0;
                            let cy = bounds.origin.y.as_f32() + bounds.size.height.as_f32() - 28.0;
                            let r = 100.0_f32;
                            // 3 distinct color-coded arc zones: Saving (green), Balanced (accent), Performance (amber).
                            let zones: [(f32, f32, Hsla, bool); 3] = [
                                (180.0, 124.0, tok::green(), active_idx == 0),
                                (118.0, 62.0, tok::accent(), active_idx == 1),
                                (56.0, 0.0, tok::amber(), active_idx >= 2),
                            ];
                            for (start_d, end_d, col, is_active) in zones {
                                let mut seg = PathBuilder::stroke(px(if is_active { 14. } else { 11. }));
                                let steps = 18;
                                for i in 0..=steps {
                                    let a = (start_d - (start_d - end_d) * (i as f32 / steps as f32)).to_radians();
                                    let p = point(px(cx + r * a.cos()), px(cy - r * a.sin()));
                                    if i == 0 { seg.move_to(p); } else { seg.line_to(p); }
                                }
                                if let Ok(path) = seg.build() {
                                    window.paint_path(path, if is_active { col } else { col.alpha(0.24) });
                                }
                            }
                            // Needle.
                            let na = deg.to_radians();
                            let tip = point(px(cx + (r - 22.0) * na.cos()), px(cy - (r - 22.0) * na.sin()));
                            let mut nb = PathBuilder::stroke(px(3.));
                            nb.move_to(point(px(cx), px(cy)));
                            nb.line_to(tip);
                            if let Ok(np) = nb.build() {
                                window.paint_path(np, tok::text());
                            }
                            // Hub.
                            let mut pb = PathBuilder::fill();
                            for i in 0..=20 {
                                let a = (i as f32 / 20.0) * std::f32::consts::TAU;
                                let p = point(px(cx + 8.5 * a.cos()), px(cy + 8.5 * a.sin()));
                                if i == 0 { pb.move_to(p); } else { pb.line_to(p); }
                            }
                            if let Ok(pp) = pb.build() {
                                window.paint_path(pp, tok::panel());
                            }
                            let mut pr = PathBuilder::stroke(px(2.5));
                            for i in 0..=20 {
                                let a = (i as f32 / 20.0) * std::f32::consts::TAU;
                                let p = point(px(cx + 8.5 * a.cos()), px(cy + 8.5 * a.sin()));
                                if i == 0 { pr.move_to(p); } else { pr.line_to(p); }
                            }
                            if let Ok(pp) = pr.build() {
                                window.paint_path(pp, tok::faint());
                            }
                        },
                    )
                    .size_full(),
                )
            },
        ))
        // Center visual mode emblem badge distinguishing 节能 / 均衡 / 野兽 at a glance
        .child({
            let (emblem_icon, emblem_col) = match active_idx {
                0 => (IconName::BatteryCharging, tok::green()),
                1 => (IconName::SlidersHorizontal, tok::accent()),
                _ => (IconName::Zap, tok::amber()),
            };
            div()
                .absolute()
                .top(px(56.))
                .left(px(129.))
                .size(px(38.))
                .rounded_full()
                .bg(emblem_col.alpha(0.14))
                .border_1()
                .border_color(emblem_col.alpha(0.36))
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(emblem_icon).size(px(18.)).text_color(emblem_col))
        })
        .child(
            div()
                .absolute()
                .bottom(px(2.))
                .left(px(6.))
                .flex()
                .items_center()
                .gap(px(3.))
                .text_size(px(fs::SUB))
                .line_height(px(16.))
                .font(ui_font())
                .text_color(if active_idx == 0 { tok::green() } else { tok::faint() })
                .child(Icon::new(IconName::BatteryCharging).size(px(12.)).text_color(if active_idx == 0 { tok::green() } else { tok::faint() }))
                .child("节能"),
        )
        .child(
            div()
                .absolute()
                .top(px(2.))
                .left_0()
                .right_0()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(3.))
                .text_size(px(fs::SUB))
                .line_height(px(16.))
                .font(ui_font())
                .text_color(if active_idx == 1 { tok::accent() } else { tok::faint() })
                .child(Icon::new(IconName::SlidersHorizontal).size(px(12.)).text_color(if active_idx == 1 { tok::accent() } else { tok::faint() }))
                .child("均衡"),
        )
        .child(
            div()
                .absolute()
                .bottom(px(2.))
                .right(px(6.))
                .w(px(52.))
                .flex()
                .justify_center()
                .text_size(px(fs::SUB))
                .line_height(px(16.))
                .font(ui_font())
                .text_color(if active_idx == 2 { tok::text() } else { tok::faint() })
                .child("野兽"),
        )
}