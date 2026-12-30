//! Performance page: mode meter + radio pills (节能/智能/野兽), one-line
//! mode description, unplug-to-saving policy, geek overlay switch, temp
//! threshold, USB power row, CPU big chart + per-core bars.
use crate::barq::actions;
use crate::barq::overview;
use crate::barq::state::*;
use crate::barq::theme::{self, mono_font, tok};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::events::{self, Level};
use crate::settings;
use gpui_kit::{
    AnimationExt as _, Bounds, Context, FontWeight, IntoElement, ParentElement, PathBuilder,
    SpringAnimation, Styled, canvas, div, point, prelude::*, px,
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
    let snap_usb = snap_arc.clone();
    let slow_usb = slow.clone();
    let usb_enabled = !busy && snap.usb != "?";

    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            panel()
                .p(px(20.))
                .gap(px(16.))
                .child(page_title_tip(
                    "性能切换",
                    "Fn+Q 快速切换",
                    Some("与键盘 Fn+Q 双向同步；切换后 OSD 短暂提示。功耗上限为传感器实测值，读不到显示 —。"),
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(24.))
                        // Left: semicircular instrument gauge
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(240.))
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(8.))
                                .bg(tok::inset())
                                .border_1()
                                .border_color(tok::border())
                                .rounded(px(12.))
                                .p(px(16.))
                                .child(mode_gauge(active_idx))
                                .child(
                                    div()
                                        .font(mono_font())
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tok::text())
                                        .child(pl1_label),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(tok::muted())
                                        .child(desc),
                                ),
                        )
                        // Right: mode pills
                        .child(
                            div()
                                .w(px(220.))
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .children([
                                    ("saving", "节能模式"),
                                    ("intelligent", "均衡模式"),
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
                        .color(tok::accent_fill())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let next = !settings::get_bool("unplug_saving", false);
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
                                if !is_busy(&slow_geek) {
                                    let cur = snap_geek.lock().unwrap_or_else(|e| e.into_inner()).perf;
                                    if matches!(cur, "performance" | "geek") {
                                        actions::set_geek(cur != "geek", &snap_geek, &slow_geek);
                                        cx.notify();
                                    }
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
                            if !is_busy(&slow_usb) && snap_usb.lock().unwrap_or_else(|e| e.into_inner()).usb != "?" {
                                let m = ["off", "sleep", "always"][i];
                                actions::set_usb(m, &snap_usb, &slow_usb);
                            }
                        }),
                    ),
                )),
        )
        .child(sect("CPU", "", "近 60 采样"))
        .child(panel().child(big_chart(&snap.mon.cpu, 100.0, tok::accent(), 140.0, "perf-cpu-big")))
        .child(overview::per_core_bars_pub(&snap.mon.cores, &snap.mon.core_kinds))
}

fn mode_gauge(active_idx: usize) -> impl IntoElement {
    let needle_deg: f32 = match active_idx {
        0 => 150.0,
        1 => 90.0,
        _ => 30.0,
    };
    let needle_col = match active_idx {
        0 => tok::muted(),
        1 => tok::accent(),
        _ => tok::amber(),
    };
    // P2-8: taller container & centered label so "均衡" clears the blue arc cleanly.
    div()
        .relative()
        .w(px(236.))
        .h(px(130.))
        .child(
            div()
                .size_full()
                .with_spring(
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
                                    let cy = bounds.origin.y.as_f32() + bounds.size.height.as_f32() - 12.0;
                                    let r = 78.0_f32;
                                    let segs = [
                                        (180.0_f32, 124.0_f32, tok::faint().alpha(if active_idx == 0 { 0.95 } else { 0.45 })),
                                        (118.0_f32, 62.0_f32, tok::accent().alpha(if active_idx == 1 { 1.0 } else { 0.35 })),
                                        (56.0_f32, 0.0_f32, tok::amber().alpha(if active_idx == 2 { 1.0 } else { 0.35 })),
                                    ];
                                    for (start_d, end_d, col) in segs {
                                        let mut b = PathBuilder::stroke(px(12.));
                                        let steps = 20;
                                        for i in 0..=steps {
                                            let a = (start_d + (end_d - start_d) * (i as f32 / steps as f32)).to_radians();
                                            let p = point(px(cx + r * a.cos()), px(cy - r * a.sin()));
                                            if i == 0 { b.move_to(p); } else { b.line_to(p); }
                                        }
                                        if let Ok(path) = b.build() {
                                            window.paint_path(path, col);
                                        }
                                    }
                                    // Needle smoothly swept by spring angle
                                    let na = deg.to_radians();
                                    let tip = point(px(cx + (r - 16.0) * na.cos()), px(cy - (r - 16.0) * na.sin()));
                                    let mut nb = PathBuilder::stroke(px(3.));
                                    nb.move_to(point(px(cx), px(cy)));
                                    nb.line_to(tip);
                                    if let Ok(np) = nb.build() {
                                        window.paint_path(np, needle_col);
                                    }
                                    // Center pivot ring
                                    let mut pb = PathBuilder::fill();
                                    for i in 0..=20 {
                                        let a = (i as f32 / 20.0) * std::f32::consts::TAU;
                                        let p = point(px(cx + 8.0 * a.cos()), px(cy + 8.0 * a.sin()));
                                        if i == 0 { pb.move_to(p); } else { pb.line_to(p); }
                                    }
                                    if let Ok(pp) = pb.build() {
                                        window.paint_path(pp, tok::inset());
                                    }
                                    let mut pr = PathBuilder::stroke(px(2.5));
                                    for i in 0..=20 {
                                        let a = (i as f32 / 20.0) * std::f32::consts::TAU;
                                        let p = point(px(cx + 8.0 * a.cos()), px(cy + 8.0 * a.sin()));
                                        if i == 0 { pr.move_to(p); } else { pr.line_to(p); }
                                    }
                                    if let Ok(pp) = pr.build() {
                                        window.paint_path(pp, needle_col);
                                    }
                                },
                            )
                            .size_full(),
                        )
                    },
                ),
        )
        .child(
            div()
                .absolute()
                .bottom(px(0.))
                .left(px(4.))
                .text_size(px(10.))
                .font(mono_font())
                .text_color(if active_idx == 0 { tok::text() } else { tok::faint() })
                .child("节能"),
        )
        .child(
            div()
                .absolute()
                .top(px(6.))
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .text_size(px(10.))
                .font(mono_font())
                .text_color(if active_idx == 1 { tok::accent() } else { tok::faint() })
                .child("均衡"),
        )
        .child(
            div()
                .absolute()
                .bottom(px(0.))
                .right(px(4.))
                .text_size(px(10.))
                .font(mono_font())
                .text_color(if active_idx == 2 { tok::amber() } else { tok::faint() })
                .child("野兽"),
        )
}
