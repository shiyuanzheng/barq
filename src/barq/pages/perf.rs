//! Performance page (Batch 5 / Phase 1): single top panel with 3 horizontal
//! compact mode cards (Leaf / Ring / Flame geometric vector anchors + real PL1),
//! 5-stat strip below, full-width CPU chart, and non-duplicative policy rows.
use crate::barq::actions;
use crate::barq::state::*;
use crate::barq::theme::{fs, lh, mono_font, radius, space, tok, ui_font};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::events::{self, Level};
use crate::settings;
use gpui_kit::{
    Bounds, Context, FontWeight, Hsla, IntoElement, ParentElement, PathBuilder, SharedString,
    Styled, canvas, div, point, prelude::*, px,
};
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ModeMeta {
    pub key: &'static str,
    pub icon_kind: &'static str,
    pub title: &'static str,
    pub desc: &'static str,
}

pub(crate) fn mode_meta(key: &str) -> ModeMeta {
    match key {
        "saving" => ModeMeta {
            key: "saving",
            icon_kind: "leaf",
            title: "节能模式",
            desc: "下调 PL1/PL2 功耗上限与风扇策略，续航优先",
        },
        "performance" | "geek" => ModeMeta {
            key: "performance",
            icon_kind: "flame",
            title: "野兽模式",
            desc: "拉高 PL1/PL2 功耗上限并放宽散热，释放峰值性能",
        },
        _ => ModeMeta {
            key: "intelligent",
            icon_kind: "ring",
            title: "均衡模式",
            desc: "动态调整功耗上限与散热曲线，平衡性能与静音",
        },
    }
}

pub(crate) fn format_pl1_watts(pl1: f32) -> String {
    if pl1.is_finite() && pl1 > 0.0 {
        format!("{pl1:.0}")
    } else {
        "—".into()
    }
}

pub fn page(
    snap: &Snapshot,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let eff_perf = effective_str(slow, "perf", snap.perf);
    let eff_usb = effective_str(slow, "usb", &snap.usb);
    let usb_pending = is_pending(slow, "usb");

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

    // Real stats; unreadable renders — (never fabricated).
    let m = &snap.mon;
    let cpu_now = m.cpu.last().copied().unwrap_or(f32::NAN);
    let cpu_txt = if cpu_now.is_finite() { format!("{cpu_now:.0}") } else { "—".into() };
    let freq_txt = if m.sensor_state == 1 {
        m.cards
            .cpu_sub
            .split('·')
            .map(|s| s.trim())
            .find(|s| s.contains("GHz"))
            .unwrap_or("—")
            .to_string()
    } else {
        "—".into()
    };
    let temp_val = if m.sensor_state == 1 && m.temp_c.is_finite() {
        Some(m.temp_c)
    } else {
        None
    };
    let temp_txt = temp_val
        .map(|t| format!("{t:.0}°C"))
        .unwrap_or_else(|| "—".into());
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
    let pl1_txt = format_pl1_watts(pl1);
    let lim = &m.thermal_power.power_limits;
    let pl2_txt = lim
        .pl2_w
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| format!("{v:.0} W"))
        .unwrap_or_else(|| "—".into());
    let tau_txt = lim
        .tau_s
        .filter(|v| v.is_finite() && *v > 0.0)
        .map(|v| format!("{v:.0}s"))
        .unwrap_or_else(|| "—".into());
    let lock_txt = if m.sensor_state != 1 {
        "需开启传感器"
    } else if lim.locked {
        "已锁定（固件只读）"
    } else {
        "未锁定"
    };
    let throttle_txt = if m.sensor_state != 1 {
        "需开启传感器".to_string()
    } else if lim.throttle_reasons.is_empty() {
        "未触发限频".to_string()
    } else {
        lim.throttle_reasons.join(" · ")
    };

    let p_avg_e_avg = {
        let cores = &m.cores;
        let kinds = &m.core_kinds;
        let avg = |want: u8| {
            let vals: Vec<f32> = cores
                .iter()
                .enumerate()
                .filter(|(i, _)| kinds.get(*i).copied() == Some(want))
                .filter_map(|(_, v)| v.is_finite().then_some(*v))
                .collect();
            if vals.is_empty() {
                None
            } else {
                Some(vals.iter().sum::<f32>() / vals.len() as f32)
            }
        };
        let p = avg(b'P');
        let e = avg(b'E');
        format!(
            "P 核平均 {} · E 核平均 {}",
            p.map(|v| format!("{v:.0}%")).unwrap_or_else(|| "—".into()),
            e.map(|v| format!("{v:.0}%")).unwrap_or_else(|| "—".into()),
        )
    };

    let modes = [
        (mode_meta("saving"), tok::green()),
        (mode_meta("intelligent"), tok::accent()),
        (mode_meta("performance"), tok::amber()),
    ];

    div()
        .flex()
        .flex_col()
        .gap(px(space::SM))
        .pb(px(space::XXL))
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
        // Single cohesive top panel: 3 horizontal compact mode cards + 5-stat strip below.
        .child(
            panel()
                .px(px(space::LG))
                .py(px(space::LG))
                .flex()
                .flex_col()
                .gap(px(space::MD))
                .child(
                    div()
                        .grid()
                        .grid_cols(3)
                        .gap(px(space::MD))
                        .children(modes.into_iter().map(|(meta, col)| {
                            let selected = match eff_perf.as_str() {
                                "geek" => meta.key == "performance",
                                p => p == meta.key,
                            };
                            let pl1_badge = if selected && pl1_txt != "—" {
                                format!("实测 PL1 {pl1_txt} W")
                            } else if selected {
                                "当前生效".into()
                            } else {
                                "点击切换".into()
                            };
                            let s_arc = snap_arc.clone();
                            let sl = slow.clone();
                            let key = meta.key;
                            div()
                                .id(SharedString::from(format!("perf-pill-{key}")))
                                .p(px(space::MD))
                                .rounded(px(radius::MD))
                                .bg(if selected { col.alpha(0.13) } else { tok::inset() })
                                .when(selected, |d| d.shadow_xs())
                                .flex()
                                .flex_col()
                                .gap(px(space::SM))
                                .cursor_pointer()
                                .hover(|s| {
                                    s.bg(if selected {
                                        col.alpha(0.17)
                                    } else {
                                        tok::wash_hover()
                                    })
                                })
                                .active(|s| s.bg(tok::wash_pressed()))
                                .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    if !is_pending(&sl, "perf") {
                                        actions::switch_mode(key, "ui", &s_arc, &sl);
                                        cx.notify();
                                    }
                                }))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .gap(px(space::SM))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(space::SM))
                                                .child(
                                                    div()
                                                        .size(px(32.))
                                                        .flex_shrink_0()
                                                        .rounded(px(radius::SM))
                                                        .bg(if selected {
                                                            col.alpha(0.18)
                                                        } else {
                                                            tok::panel()
                                                        })
                                                        .flex()
                                                        .items_center()
                                                        .justify_center()
                                                        .child(mode_vector_icon(
                                                            meta.icon_kind,
                                                            if selected { col } else { tok::muted() },
                                                        )),
                                                )
                                                .child(
                                                    div()
                                                        .text_size(px(fs::SECTION))
                                                        .line_height(px(lh::SECTION))
                                                        .font_weight(if selected {
                                                            FontWeight::SEMIBOLD
                                                        } else {
                                                            FontWeight::MEDIUM
                                                        })
                                                        .text_color(if selected {
                                                            col
                                                        } else {
                                                            tok::text()
                                                        })
                                                        .child(meta.title),
                                                ),
                                        )
                                        .child(
                                            div()
                                                .font(mono_font())
                                                .text_size(px(fs::META))
                                                .line_height(px(lh::META))
                                                .text_color(if selected {
                                                    col
                                                } else {
                                                    tok::faint()
                                                })
                                                .child(pl1_badge),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(fs::SUB))
                                        .line_height(px(lh::SUB))
                                        .text_color(tok::muted())
                                        .child(meta.desc),
                                )
                        })),
                )
                // Bottom 5-stat strip: CPU %, Freq, Live RAPL Power, Color-coded Temp, PL1.
                .child(
                    div()
                        .pt(px(space::MD))
                        .border_t_1()
                        .border_color(tok::border())
                        .grid()
                        .grid_cols(5)
                        .gap(px(space::SM))
                        .child(stat_cell("CPU 占用", &cpu_txt, "%", tok::text()))
                        .child(stat_cell("频率", &freq_txt, "", tok::text()))
                        .child(stat_cell("实时功耗（含核显）", &cpu_pwr_txt, "W", tok::text()))
                        .child(stat_cell("温度", &temp_txt, "", temp_color))
                        .child(stat_cell("长时上限 PL1", &pl1_txt, "W", tok::muted())),
                )
                .child(
                    div()
                        .pt(px(space::SM))
                        .border_t_1()
                        .border_color(tok::border())
                        .flex()
                        .items_center()
                        .flex_wrap()
                        .gap(px(space::MD))
                        .font(mono_font())
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(tok::muted())
                        .child(format!("短时上限 PL2：{pl2_txt}"))
                        .child(format!("时间窗：{tau_txt}"))
                        .child(format!("MSR 锁：{lock_txt}"))
                        .child(
                            div()
                                .text_color(if !lim.throttle_reasons.is_empty() {
                                    tok::amber()
                                } else {
                                    tok::muted()
                                })
                                .child(format!("限频状态：{throttle_txt}")),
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
                        .child(
                            div()
                                .text_size(px(fs::SECTION))
                                .line_height(px(lh::SECTION))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(tok::text())
                                .child("总占用"),
                        )
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::faint())
                                .child(format!(
                                    "采样 {}s · 渲染连续",
                                    if m.sample_secs > 0.0 {
                                        format!("{}", m.sample_secs)
                                    } else {
                                        "暂停".into()
                                    }
                                )),
                        )
                        .child(div().flex_1())
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(space::XS))
                                .child(
                                    div()
                                        .font(ui_font())
                                        .text_size(px(20.))
                                        .line_height(px(24.))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(tok::text())
                                        .child(cpu_txt.clone()),
                                )
                                .when(cpu_now.is_finite(), |d| {
                                    d.child(
                                        div()
                                            .text_size(px(fs::META))
                                            .line_height(px(lh::META))
                                            .text_color(tok::muted())
                                            .child("%"),
                                    )
                                }),
                        ),
                )
                .child(div().pt(px(space::SM)).child(big_chart(
                    &snap.mon.cpu,
                    100.0,
                    tok::metric_cpu(),
                    118.0,
                    "perf-cpu-big",
                )))
                .child(
                    div()
                        .pt(px(space::SM))
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(tok::faint())
                        .child("风扇转速：当前 ThinkBook 14+ (21CX) 固件未通过标准接口上报 EC 风扇转速，不展示估算值。"),
                ),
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
                        !usb_pending && snap.usb != "?",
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
        .child(
            div()
                .text_size(px(fs::META))
                .line_height(px(lh::META))
                .text_color(tok::faint())
                .child(label.to_string()),
        )
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(space::XS))
                .child(
                    div()
                        .font(ui_font())
                        .text_size(px(18.))
                        .line_height(px(24.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(val_color)
                        .child(value.to_string()),
                )
                .when(!unit.is_empty() && value != "—", |d| {
                    d.child(
                        div()
                            .text_size(px(fs::META))
                            .line_height(px(lh::META))
                            .text_color(tok::muted())
                            .child(unit.to_string()),
                    )
                }),
        )
}

/// Crisp 18x18 geometric vector anchor icon for the 3 performance mode cards:
/// leaf (saving), concentric ring (intelligent), flame (performance).
fn mode_vector_icon(kind: &'static str, color: Hsla) -> impl IntoElement {
    canvas(
        move |_, _, _| {},
        move |bounds: Bounds<_>, _, window, _| {
            let x0 = bounds.origin.x.as_f32();
            let y0 = bounds.origin.y.as_f32();
            let w = bounds.size.width.as_f32();
            let h = bounds.size.height.as_f32();
            let cx = x0 + w * 0.5;
            let cy = y0 + h * 0.5;

            match kind {
                "leaf" => {
                    // Geometric leaf outline + midrib
                    let mut leaf = PathBuilder::stroke(px(1.6));
                    leaf.move_to(point(px(x0 + w * 0.20), px(y0 + h * 0.80)));
                    leaf.line_to(point(px(x0 + w * 0.26), px(y0 + h * 0.34)));
                    leaf.line_to(point(px(x0 + w * 0.78), px(y0 + h * 0.18)));
                    leaf.line_to(point(px(x0 + w * 0.72), px(y0 + h * 0.66)));
                    leaf.line_to(point(px(x0 + w * 0.20), px(y0 + h * 0.80)));
                    if let Ok(p) = leaf.build() {
                        window.paint_path(p, color);
                    }
                    let mut vein = PathBuilder::stroke(px(1.3));
                    vein.move_to(point(px(x0 + w * 0.22), px(y0 + h * 0.78)));
                    vein.line_to(point(px(x0 + w * 0.62), px(y0 + h * 0.36)));
                    if let Ok(p) = vein.build() {
                        window.paint_path(p, color.alpha(0.75));
                    }
                }
                "flame" => {
                    // Geometric flame silhouette
                    let mut flame = PathBuilder::stroke(px(1.6));
                    flame.move_to(point(px(cx), px(y0 + h * 0.14)));
                    flame.line_to(point(px(x0 + w * 0.76), px(y0 + h * 0.52)));
                    flame.line_to(point(px(x0 + w * 0.68), px(y0 + h * 0.80)));
                    flame.line_to(point(px(cx), px(y0 + h * 0.88)));
                    flame.line_to(point(px(x0 + w * 0.32), px(y0 + h * 0.80)));
                    flame.line_to(point(px(x0 + w * 0.24), px(y0 + h * 0.52)));
                    flame.line_to(point(px(cx), px(y0 + h * 0.14)));
                    if let Ok(p) = flame.build() {
                        window.paint_path(p, color);
                    }
                    let mut inner = PathBuilder::stroke(px(1.3));
                    inner.move_to(point(px(cx), px(y0 + h * 0.48)));
                    inner.line_to(point(px(x0 + w * 0.60), px(y0 + h * 0.70)));
                    inner.line_to(point(px(cx), px(y0 + h * 0.80)));
                    inner.line_to(point(px(x0 + w * 0.40), px(y0 + h * 0.70)));
                    inner.line_to(point(px(cx), px(y0 + h * 0.48)));
                    if let Ok(p) = inner.build() {
                        window.paint_path(p, color.alpha(0.7));
                    }
                }
                _ => {
                    // Balanced concentric ring
                    let r = w.min(h) * 0.36;
                    let mut ring = PathBuilder::stroke(px(1.7));
                    for i in 0..=24 {
                        let a = (i as f32 / 24.0) * std::f32::consts::TAU;
                        let p = point(px(cx + r * a.cos()), px(cy + r * a.sin()));
                        if i == 0 {
                            ring.move_to(p);
                        } else {
                            ring.line_to(p);
                        }
                    }
                    if let Ok(p) = ring.build() {
                        window.paint_path(p, color);
                    }
                    let r2 = w.min(h) * 0.13;
                    let mut dot = PathBuilder::fill();
                    for i in 0..=16 {
                        let a = (i as f32 / 16.0) * std::f32::consts::TAU;
                        let p = point(px(cx + r2 * a.cos()), px(cy + r2 * a.sin()));
                        if i == 0 {
                            dot.move_to(p);
                        } else {
                            dot.line_to(p);
                        }
                    }
                    if let Ok(p) = dot.build() {
                        window.paint_path(p, color);
                    }
                }
            }
        },
    )
    .size(px(18.))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mode_meta_returns_distinct_icons_and_titles() {
        let s = mode_meta("saving");
        let i = mode_meta("intelligent");
        let p = mode_meta("performance");
        assert_eq!(s.icon_kind, "leaf");
        assert_eq!(i.icon_kind, "ring");
        assert_eq!(p.icon_kind, "flame");
        assert_ne!(s.title, i.title);
        assert_ne!(i.title, p.title);
    }

    #[test]
    fn format_pl1_handles_nan_and_valid() {
        assert_eq!(format_pl1_watts(f32::NAN), "—");
        assert_eq!(format_pl1_watts(0.0), "—");
        assert_eq!(format_pl1_watts(45.2), "45");
    }
}
