//! Telemetry detail drawer: scrim + right panel with big canvas chart +
//! parameter rows. Metric identity color is invariant across accent changes.
//! Opened by clicking a telemetry card or WARN banner; Esc / scrim / X closes.
use super::state::*;
use super::theme::{self, fs, lh, mono_font, space, tok};
use super::widgets::*;
use super::BarqApp;
use gpui_kit::{
    Animation, AnimationExt as _, Context, FontWeight, IntoElement, ParentElement, SharedString,
    Styled, div, ease_out_quint, prelude::*, px,
};
use gpui_kit::assets::IconName;
use std::sync::{Arc, Mutex};

pub fn draw(
    snap: &Snapshot,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> Option<impl IntoElement> {
    let (key, closing) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(k) = g.drawer {
            (k, false)
        } else if let Some(k) = g.drawer_closing_key {
            (k, true)
        } else {
            return None;
        }
    };
    let m = &snap.mon;
    let (title, series, ymax, color) = match key {
        "cpu" => ("CPU", &m.cpu, 100.0, tok::metric_cpu()),
        "mem" => ("内存", &m.mem, 100.0, tok::metric_mem()),
        "gpu" => ("GPU", &m.gpu, 100.0, tok::metric_gpu()),
        "disk" => ("磁盘", &m.rw, m.cards.disk_ymax, tok::metric_disk()),
        _ => ("网络", &m.net, m.cards.net_ymax, tok::metric_net()),
    };
    let slow_scrim = slow.clone();
    let slow_close = slow.clone();
    let slow_sensor = slow.clone();
    let dash = "—";
    let fmt_opt = |v: f32, f: &dyn Fn(f32) -> String| {
        if v.is_finite() { f(v) } else { dash.to_string() }
    };

    let detail_rows = match key {
        "cpu" => {
            let cpu_now = fmt_opt(m.cpu.last().copied().unwrap_or(f32::NAN), &|v| format!("{v:.0}%"));
            let eff_freq = if m.sensor_state == 1 { m.cards.cpu_sub.clone() } else { dash.into() };
            let temp = fmt_opt(m.temp_c, &|v| format!("{v:.0}°C"));
            let pl1 = fmt_opt(crate::monitor::pl1_watts(), &|v| format!("{v:.0} W"));
            rows()
                .child(row(false, "占用", None, row_val(&cpu_now)))
                .child(row(true, "有效频率", Some("APERF/MPERF 实测；需启用传感器。"), row_val(&eff_freq)))
                .child(row(true, "温度", Some("Intel 封装温度 MSR；需启用传感器。"), row_val(&temp)))
                .child(row(true, "功耗上限 PL1", Some("MSR 0x610 实测；需启用传感器。"), row_val(&pl1)))
                .child(row(true, "风扇转速", Some("EC PWM 无读取通道，本机不可读。"), row_val(dash)))
                .when(m.sensor_state != 1, |d| {
                    d.child(row(
                        true,
                        "传感器",
                        None,
                        btn(
                            "drawer-enable-sensor",
                            "启用传感器",
                            false,
                            true,
                            cx.listener(move |_, _, _, cx| {
                                slow_sensor.lock().unwrap_or_else(|e| e.into_inner()).open_sensor_modal();
                                cx.notify();
                            }),
                        ),
                    ))
                })
                .into_any_element()
        }
        "mem" => rows()
            .child(row(false, "已用 / 总量", None, row_val(&m.cards.mem_big)))
            .child(row(true, "占用", None, row_val(&m.cards.mem_sub)))
            .into_any_element(),
        "gpu" => {
            let ded = fmt_opt(m.gpu_ded_mb, &|v| format!("{v:.0} MB"));
            let hw = crate::hwinfo::hw();
            let model = if hw.gpu.is_empty() { dash.to_string() } else { hw.gpu.clone() };
            rows()
                .child(row(false, "占用最高引擎", None, row_val(&m.cards.gpu_sub)))
                .child(row(true, "专用显存", None, row_val(&ded)))
                .child(row(
                    true,
                    "型号",
                    None,
                    div()
                        .max_w(px(212.))
                        .truncate()
                        .font(mono_font())
                        .text_size(px(fs::SUB)).line_height(px(lh::SUB))
                        .text_color(tok::muted())
                        .child(model),
                ))
                .into_any_element()
        }
        "disk" => rows()
            .child(row(false, "读写速率", None, row_val(&format!("{} {}", m.cards.disk_big, m.cards.disk_unit))))
            .child(row(true, "活动", None, row_val(&m.cards.disk_sub)))
            .child(row(true, "SMART", Some("完整 SMART 属性无读取通道；温度/磨损见硬件信息页。"), row_val(dash)))
            .into_any_element(),
        _ => rows()
            .child(row(false, "吞吐", None, row_val(&format!("{} {}", m.cards.net_big, m.cards.net_unit))))
            .child(row(true, "收 / 发", None, row_val(&m.cards.net_sub)))
            .child(row(true, "自动恢复", None, row_val(if snap.net_monitor { "运行中" } else { "关" })))
            .into_any_element(),
    };

    let mem_procs = if key == "mem" {
        let top = crate::procs::latest();
        if top.mem.is_empty() {
            static SPAWNING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if !SPAWNING.swap(true, std::sync::atomic::Ordering::Relaxed) {
                std::thread::spawn(|| {
                    crate::procs::sample();
                    SPAWNING.store(false, std::sync::atomic::Ordering::Relaxed);
                    crate::tray::wake_ui();
                });
            }
        }
        Some(
            div()
                .flex()
                .flex_col()
                .gap(px(space::SM))
                .pt(px(space::XS))
                .child(
                    div()
                        .text_size(px(fs::SECTION)).line_height(px(lh::SECTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tok::text())
                        .child("占用最高进程"),
                )
                .child(
                    rows()
                        .when(top.mem.is_empty(), |d| {
                            d.child(row(false, "采样中…", None, row_val("—")))
                        })
                        .children(top.mem.iter().enumerate().map(|(i, p)| {
                            row(i > 0, &p.name, None, row_val(&format!("{:.0} MB", p.ws_mb)))
                        })),
                ),
        )
    } else {
        None
    };

    let anim_dur = theme::motion::dur(if closing { theme::motion::FAST_MS } else { theme::motion::BASE_MS });
    let phase_tag = if closing { "exit" } else { "enter" };

    // Absolute overlay + smooth enter/exit fade (zero layout reflow!)
    Some(
        div()
            .absolute()
            .inset_0()
            .overflow_hidden()
            .child(
                div()
                    .id("drawer-scrim")
                    .absolute()
                    .inset_0()
                    .bg(tok::scrim())
                    .cursor_pointer()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        slow_scrim.lock().unwrap_or_else(|e| e.into_inner()).request_close_drawer();
                        cx.notify();
                    }))
                    .with_animation(
                        SharedString::from(format!("drawer-scrim-{key}-{phase_tag}")),
                        Animation::new(anim_dur).with_easing(ease_out_quint()),
                        move |el, d| el.opacity(if closing { 1.0 - d } else { d }),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .bottom_0()
                    .right_0()
                    .w(px(400.))
                    .flex()
                    .flex_col()
                    .gap(px(space::MD))
                    .bg(tok::overlay())
                    .border_l_1()
                    .border_color(tok::border2())
                    .p(px(space::XL))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::SM))
                            .child(status_dot(color))
                            .child(
                                div()
                                    .text_size(px(fs::SECTION)).line_height(px(lh::SECTION))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tok::text())
                                    .child(title),
                            )
                            .child(div().flex_1())
                            .child(ghost_icon_btn_tip(
                                "drawer-close",
                                IconName::X,
                                "",
                                "关闭 (Esc)",
                                cx.listener(move |_, _, _, cx| {
                                    slow_close.lock().unwrap_or_else(|e| e.into_inner()).request_close_drawer();
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(big_chart(series, ymax, color, 140.0, &format!("drawer-chart-{key}")))
                    .child(
                        div()
                            .font(mono_font())
                            .text_size(px(fs::META)).line_height(px(lh::META))
                            .text_color(tok::faint())
                            .child(format!("近 {} 个采样点 · 间隔 {}s", series.len(), m.sample_secs)),
                    )
                    .child(detail_rows)
                    .when_some(mem_procs, |d, el| d.child(el))
                    .with_animation(
                        SharedString::from(format!("drawer-panel-{key}-{phase_tag}")),
                        Animation::new(anim_dur).with_easing(ease_out_quint()),
                        move |el, d| {
                            let p = if closing { 1.0 - d } else { d };
                            el.opacity(p).mr(px(-(1.0 - p) * 20.0))
                        },
                    ),
            ),
    )
}
