//! Telemetry detail drawer: scrim + right panel with big chart + real
//! parameter rows. Opened by clicking a telemetry card or WARN banner;
//! Esc / scrim / ✕ closes. MEM also lists top processes.
use super::state::*;
use super::theme::{self, mono_font, tok};
use super::widgets::*;
use super::BarqApp;
use gpui_kit::{
    Animation, AnimationExt as _, Context, FontWeight, IntoElement, ParentElement, SharedString,
    Styled, div, ease_out_quint, prelude::*, px, rgb,
};
use gpui_kit::assets::IconName;
use std::sync::{Arc, Mutex};
use std::time::Duration;

pub fn draw(
    snap: &Snapshot,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> Option<impl IntoElement> {
    let key = slow.lock().unwrap_or_else(|e| e.into_inner()).drawer?;
    let m = &snap.mon;
    let (title, series, ymax, color) = match key {
        "cpu" => ("CPU", &m.cpu, 100.0, tok::accent()),
        "mem" => ("内存", &m.mem, 100.0, tok::accent()),
        "gpu" => ("GPU", &m.gpu, 100.0, tok::accent()),
        "disk" => ("磁盘", &m.rw, m.cards.disk_ymax, tok::accent()),
        _ => ("网络", &m.net, m.cards.net_ymax, tok::accent()),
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
                                slow_sensor.lock().unwrap_or_else(|e| e.into_inner()).sensor_modal = true;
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
                        .max_w(px(210.))
                        .overflow_hidden()
                        .font(mono_font())
                        .text_size(px(12.))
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
                .gap(px(8.))
                .pt(px(6.))
                .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::text()).child("占用最高进程"))
                .child(
                    rows().when(top.mem.is_empty(), |d| {
                        d.child(row(false, "采样中…", None, row_val("—")))
                    }).children(top.mem.iter().enumerate().map(|(i, p)| {
                        row(i > 0, &p.name, None, row_val(&format!("{:.0} MB", p.ws_mb)))
                    })),
                ),
        )
    } else {
        None
    };

    Some(
        div()
            .absolute()
            .inset_0()
            .flex()
            .overflow_hidden()
            .child(
                // Scrim (click to close)
                div()
                    .id("drawer-scrim")
                    .flex_1()
                    .bg(rgb(0x000000).alpha(0.45))
                    .cursor_pointer()
                    .on_click(cx.listener(move |_, _, _, cx| {
                        slow_scrim.lock().unwrap_or_else(|e| e.into_inner()).drawer = None;
                        cx.notify();
                    }))
                    .with_animation(
                        SharedString::from(format!("drawer-scrim-{key}")),
                        Animation::new(Duration::from_millis(theme::motion::OVERLAY_MS))
                            .with_easing(ease_out_quint()),
                        |el, d| el.opacity(d),
                    ),
            )
            .child(
                // Right drawer panel
                div()
                    .w(px(400.))
                    .h_full()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .bg(tok::window())
                    .border_l_1()
                    .border_color(tok::border2())
                    .p(px(20.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .child(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::text()).child(title))
                            .child(div().flex_1())
                            .child(ghost_icon_btn(
                                "drawer-close",
                                IconName::X,
                                "",
                                cx.listener(move |_, _, _, cx| {
                                    slow_close.lock().unwrap_or_else(|e| e.into_inner()).drawer = None;
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(big_chart(series, ymax, color, 136.0, &format!("drawer-chart-{key}")))
                    .child(
                        div()
                            .font(mono_font())
                            .text_size(px(11.))
                            .text_color(tok::faint())
                            .child(format!("近 {} 个采样点 · 间隔 {}s", series.len(), m.sample_secs)),
                    )
                    .child(detail_rows)
                    .when_some(mem_procs, |d, el| d.child(el))
                    .with_animation(
                        SharedString::from(format!("drawer-panel-{key}")),
                        Animation::new(Duration::from_millis(theme::motion::DRAWER_MS))
                            .with_easing(ease_out_quint()),
                        |el, d| el.mr(px(-(1.0 - d) * 400.0)),
                    ),
            ),
    )
}
