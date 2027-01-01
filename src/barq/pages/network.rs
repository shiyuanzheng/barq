//! Network page: compact real-telemetry recovery topology (laptop ↔ Wi-Fi/Router ↔ Internet),
//! responsive 50/50 split (breakpoint >= 820px) pairing a Speedtest-inspired inline arc-gauge
//! dashboard with the 6-item diagnostic checklist and deep repair.
use crate::barq::actions;
use crate::barq::charts;
use crate::barq::state::*;
use crate::barq::theme::{self, fs, lh, mono_font, radius, space, tok};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::net::{NetTopoInfo, SpeedPhase, SPEED_NODES};
use gpui_kit::assets::IconName;
use gpui_kit::component::chart::PieChart;
use gpui_kit::component::Icon;
use gpui_kit::{
    Animation, AnimationExt, Context, FontWeight, Hsla, IntoElement, ParentElement, SharedString,
    Styled, div, prelude::*, px,
};
use std::sync::{Arc, Mutex};

/// Responsive breakpoint for side-by-side 50/50 Speedtest + Diagnostics split.
const SPLIT_BREAKPOINT_PX: f32 = 820.0;

pub fn page(
    snap: &Snapshot,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    content_width: f32,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let (diag, diag_running, st, busy) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (
            g.diag.clone(),
            g.diag_running,
            g.speedtest.clone(),
            g.busy.is_some(),
        )
    };
    let topo = crate::net::topo_snapshot();
    let speed_running = matches!(
        st.phase,
        SpeedPhase::Latency | SpeedPhase::Download | SpeedPhase::Upload
    );
    let slow_diag = slow.clone();
    let slow_start = slow.clone();
    let slow_cancel = slow.clone();
    let slow_node = slow.clone();
    let slow_repair = slow.clone();
    let slow_fix = slow.clone();
    let snap_net = snap_arc.clone();
    let net_mon = snap.net_monitor;
    let wide = content_width >= SPLIT_BREAKPOINT_PX;

    div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(
            div()
                .flex()
                .items_center()
                .pb(px(space::XS))
                .child(page_title("网络", "")),
        )
        // 1. Compact Recovery & Real-Telemetry Topology Hero
        .child(recovery_hero(snap, &topo, net_mon, snap_net, cx))
        // 2. Side-by-side 50/50 Speedtest Dashboard + Network Diagnostics (stacks < 820px)
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .when(wide, |d| d.flex_row().items_start())
                .when(!wide, |d| d.flex_col())
                .gap(px(space::MD))
                .child(
                    div()
                        .when(wide, |d| d.flex_1().min_w_0())
                        .when(!wide, |d| d.w_full())
                        .child(speedtest_dashboard(
                            &st,
                            &topo,
                            speed_running,
                            slow_start,
                            slow_cancel,
                            slow_node,
                            cx,
                        )),
                )
                .child(
                    div()
                        .when(wide, |d| d.flex_1().min_w_0())
                        .when(!wide, |d| d.w_full())
                        .child(diagnostics_panel(
                            diag,
                            diag_running,
                            busy,
                            slow_diag,
                            slow_repair,
                            slow_fix,
                            cx,
                        )),
                ),
        )
}

fn recovery_hero(
    snap: &Snapshot,
    topo: &NetTopoInfo,
    net_mon: bool,
    snap_net: Arc<Mutex<Snapshot>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let mid_title = if topo.is_wifi {
        topo.ssid.clone().unwrap_or_else(|| "Wi-Fi".to_string())
    } else {
        "路由器 / 有线".to_string()
    };
    let mid_sub = match (topo.signal_pct, &topo.gw_ip) {
        (Some(sig), Some(ip)) => format!("信号 {sig}% · {ip}"),
        (Some(sig), None) => format!("信号 {sig}%"),
        (None, Some(ip)) => format!("网关 {ip}"),
        (None, None) => {
            if topo.probed { "未获取网关".to_string() } else { "探测中…".to_string() }
        }
    };
    let link1_label = if !topo.probed {
        "探测中".to_string()
    } else if let Some(ms) = topo.gw_ms {
        format!("{ms} ms")
    } else {
        "断开".to_string()
    };
    let link2_label = if !topo.probed {
        "探测中".to_string()
    } else if let Some(ms) = topo.ext_ms {
        format!("{ms} ms")
    } else {
        "不可达".to_string()
    };
    let ext_sub = if !topo.probed {
        "正在探测…".to_string()
    } else if topo.ext_ok {
        "223.5.5.5 可达".to_string()
    } else {
        "外网不可达".to_string()
    };
    let status_summary = if !topo.probed {
        "正在探测链路状态…"
    } else if topo.gw_ok && topo.ext_ok {
        "全链路连通正常"
    } else if !topo.gw_ok {
        "本机到路由器/Wi-Fi 链路断开"
    } else {
        "路由器可达，但外网链路中断"
    };

    panel()
        .p(px(space::LG))
        .gap(px(space::MD))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::MD))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(space::SM))
                                .child(
                                    div()
                                        .text_size(px(fs::SECTION))
                                        .line_height(px(lh::SECTION))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(tok::text())
                                        .child("断网恢复"),
                                )
                                .child(status_dot(if !topo.probed {
                                    tok::muted()
                                } else if topo.gw_ok && topo.ext_ok {
                                    tok::green()
                                } else {
                                    tok::red()
                                }))
                                .child(
                                    div()
                                        .text_size(px(fs::META))
                                        .line_height(px(lh::META))
                                        .text_color(if topo.probed && (!topo.gw_ok || !topo.ext_ok) {
                                            tok::red()
                                        } else {
                                            tok::muted()
                                        })
                                        .child(status_summary),
                                ),
                        )
                        .child(
                            div()
                                .font(mono_font())
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::faint())
                                .child(format!(
                                    "已自动恢复 {} 次 · {}",
                                    snap.repair_count,
                                    if net_mon { "后台 30s 监测运行中" } else { "自动恢复监测已关闭" }
                                )),
                        ),
                )
                .child(div().flex_1())
                .child(barq_switch(
                    "net-page-mon-sw",
                    net_mon,
                    false,
                    tok::accent_fill(),
                    cx.listener(move |_, _, _, cx| {
                        let cur = crate::net::monitor_on();
                        actions::toggle_net_monitor(!cur, &snap_net);
                        cx.notify();
                    }),
                )),
        )
        .child(
            div()
                .w_full()
                .rounded(px(radius::SM))
                .bg(tok::inset())
                .px(px(space::LG))
                .py(px(space::MD))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .child(net_node(
                    "本机",
                    if topo.is_wifi { "WLAN 已启用" } else { "网络适配器" },
                    IconName::Laptop,
                    true,
                    false,
                ))
                .child(net_link("topo-l1", &link1_label, topo.gw_ok, topo.probed))
                .child(net_node(
                    &mid_title,
                    &mid_sub,
                    IconName::Wifi,
                    topo.gw_ok || !topo.probed,
                    topo.probed && !topo.gw_ok,
                ))
                .child(net_link("topo-l2", &link2_label, topo.ext_ok, topo.probed))
                .child(net_node(
                    "外网",
                    &ext_sub,
                    IconName::Globe,
                    topo.ext_ok || !topo.probed,
                    topo.probed && !topo.ext_ok,
                )),
        )
}

fn net_node(
    label: &str,
    sub: &str,
    icon: IconName,
    healthy: bool,
    broken: bool,
) -> impl IntoElement {
    let bg = if broken {
        tok::red().alpha(0.14)
    } else if healthy {
        tok::metric_net().alpha(0.14)
    } else {
        tok::panel2()
    };
    let fg = if broken {
        tok::red()
    } else if healthy {
        tok::text()
    } else {
        tok::faint()
    };
    div()
        .w(px(164.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.))
        .child(
            div()
                .size(px(36.))
                .rounded_full()
                .bg(bg)
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(icon).size(px(16.)).text_color(fg)),
        )
        .child(
            div()
                .max_w(px(160.))
                .truncate()
                .text_size(px(fs::SUB))
                .line_height(px(lh::SUB))
                .font_weight(FontWeight::MEDIUM)
                .text_color(fg)
                .child(label.to_string()),
        )
        .child(
            div()
                .max_w(px(160.))
                .truncate()
                .font(mono_font())
                .text_size(px(fs::META))
                .line_height(px(lh::META))
                .text_color(if broken { tok::red() } else { tok::muted() })
                .child(sub.to_string()),
        )
}

fn net_link(id: &'static str, rtt_label: &str, ok: bool, probed: bool) -> impl IntoElement {
    let broken = probed && !ok;
    let col = if broken {
        tok::red()
    } else if ok {
        tok::metric_net()
    } else {
        tok::border2()
    };
    let animate = ok && theme::motion::enabled();
    div()
        .flex_1()
        .min_w(px(52.))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .children((0..4usize).map(|idx| {
                    let base = div().size(px(5.)).rounded_full().bg(col);
                    if animate {
                        base.with_animation(
                            SharedString::from(format!("{id}-dot-{idx}")),
                            Animation::new(std::time::Duration::from_millis(1200)).repeat(),
                            move |el, d| {
                                let phase = (d - idx as f32 * 0.22).rem_euclid(1.0);
                                let alpha = if phase < 0.35 {
                                    0.35 + (phase / 0.35) * 0.65
                                } else {
                                    (1.0 - (phase - 0.35) / 0.65).max(0.28)
                                };
                                el.opacity(alpha)
                            },
                        )
                        .into_any_element()
                    } else {
                        base.opacity(if broken { 0.85 } else { 0.45 }).into_any_element()
                    }
                })),
        )
        .child(
            div()
                .font(mono_font())
                .text_size(px(fs::META))
                .line_height(px(lh::META))
                .text_color(if broken { tok::red() } else { tok::faint() })
                .child(rtt_label.to_string()),
        )
}

/// Speedtest-inspired inline arc-gauge dashboard (occupies left 50% on >= 820px).
fn speedtest_dashboard(
    st: &SpeedtestState,
    topo: &NetTopoInfo,
    running: bool,
    slow_start: Arc<Mutex<Slow>>,
    slow_cancel: Arc<Mutex<Slow>>,
    slow_node: Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let phase_label = match st.phase {
        SpeedPhase::Idle => "就绪",
        SpeedPhase::Latency => "探测延迟…",
        SpeedPhase::Download => "下载测速中",
        SpeedPhase::Upload => "上传测速中",
        SpeedPhase::Done => "测速完成",
        SpeedPhase::Cancelled => "已取消",
        SpeedPhase::Error => "测速失败",
    };

    let ping_str = st.latency_ms.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into());
    let down_str = st.down_mbps.filter(|&v| v >= 0.5).map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into());
    let up_str = st.up_mbps.filter(|&v| v >= 0.1).map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into());

    // Live curve + Gauge share one unified scale ceiling so the arc and curve never disagree.
    let has_curve = !st.down_samples.is_empty() || !st.up_samples.is_empty();
    let max_sample = st
        .down_samples
        .iter()
        .chain(st.up_samples.iter())
        .copied()
        .fold(0.0_f32, f32::max) as f64;

    // Gauge displays current active metric: Upload (green) during Upload, else Download (metric_net blue).
    let is_up = st.phase == SpeedPhase::Upload;
    let gauge_val = if is_up {
        st.up_mbps.filter(|&v| v >= 0.1).unwrap_or(0.0)
    } else {
        st.down_mbps.filter(|&v| v >= 0.5).unwrap_or(0.0)
    };
    let gauge_color = if is_up { tok::green() } else { tok::metric_net() };
    let peak_val = gauge_val.max(max_sample);
    let gauge_scale_max = if peak_val > 500.0 {
        1000.0
    } else if peak_val > 200.0 {
        500.0
    } else if peak_val > 100.0 {
        200.0
    } else {
        100.0
    };
    let ymax = gauge_scale_max;
    let frac = (gauge_val / gauge_scale_max).clamp(0.0, 1.0) as f32;
    let gauge_big = if gauge_val >= 0.1 {
        format!("{gauge_val:.1}")
    } else if running {
        "…".to_string()
    } else {
        "—".to_string()
    };
    let gauge_sub = if is_up {
        "上传 Mbps"
    } else if st.phase == SpeedPhase::Latency {
        "探测 Ping"
    } else {
        "下载 Mbps"
    };

    // Build 3-slice ring for PieChart: filled arc + remaining track + bottom open gap (25%).
    let active_arc = 0.75_f32 * frac;
    let rem_arc = (0.75_f32 - active_arc).max(0.001);
    let mut ring_parts: Vec<(usize, f32, Hsla)> = Vec::new();
    if active_arc > 0.004 {
        ring_parts.push((0, active_arc, gauge_color));
    }
    ring_parts.push((1, rem_arc, tok::panel2()));
    ring_parts.push((2, 0.25, tok::panel().alpha(0.0)));

    // Selected node + local network metadata for Speedtest-style footer
    let sel_node = SPEED_NODES.get(st.node_idx).unwrap_or(&SPEED_NODES[0]);
    let node_meta = if !st.active_node.is_empty() {
        SPEED_NODES
            .iter()
            .find(|n| n.label == st.active_node)
            .map(|n| format!("{} · {}", n.label, n.city_isp))
            .unwrap_or_else(|| st.active_node.clone())
    } else {
        format!("{} · {}", sel_node.label, sel_node.city_isp)
    };
    let local_net = match (&topo.ssid, &topo.gw_ip) {
        (Some(ssid), Some(gw)) => format!("{ssid} ({gw})"),
        (Some(ssid), None) => ssid.clone(),
        (None, Some(gw)) => format!("有线 ({gw})"),
        (None, None) => "本机网络".to_string(),
    };

    let end_ms = charts::monotonic_ms();
    let down_series = charts::synthetic_series(&st.down_samples, end_ms, 200.0);
    let up_series = charts::synthetic_series(&st.up_samples, end_ms, 200.0);

    // Filter out any legacy 0.0 Mbps bogus records from history display
    let valid_history: Vec<_> = st
        .history
        .iter()
        .filter(|r| r.down_mbps.map(|d| d >= 0.05).unwrap_or(false))
        .take(3)
        .collect();

    panel()
        .p(px(space::LG))
        .gap(px(space::MD))
        // Header + node selector
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .child(
                    div()
                        .text_size(px(fs::SECTION))
                        .line_height(px(lh::SECTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tok::text())
                        .child("网络测速"),
                )
                .child(
                    div()
                        .font(mono_font())
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(match st.phase {
                            SpeedPhase::Done => tok::green(),
                            SpeedPhase::Error => tok::red(),
                            SpeedPhase::Download => tok::metric_net(),
                            SpeedPhase::Upload => tok::green(),
                            _ => tok::faint(),
                        })
                        .child(phase_label),
                )
                .child(div().flex_1())
                .child(if running {
                    btn(
                        "net-speed-cancel",
                        "取消",
                        false,
                        true,
                        cx.listener(move |_, _, _, cx| {
                            actions::cancel_speedtest(&slow_cancel);
                            cx.notify();
                        }),
                    )
                    .into_any_element()
                } else {
                    btn(
                        "net-speed-start",
                        if st.phase == SpeedPhase::Done { "再测一次" } else { "开始测速" },
                        true,
                        true,
                        cx.listener(move |_, _, _, cx| {
                            actions::start_speedtest(&slow_start);
                            cx.notify();
                        }),
                    )
                    .into_any_element()
                }),
        )
        // Top 3 KPI readings: Ping / Download / Upload (Speedtest layout)
        .child(
            div()
                .grid()
                .grid_cols(3)
                .gap(px(space::SM))
                .child(speed_kpi_box("Ping", &ping_str, "ms", tok::text(), st.phase == SpeedPhase::Latency))
                .child(speed_kpi_box("下载", &down_str, "Mbps", tok::metric_net(), st.phase == SpeedPhase::Download))
                .child(speed_kpi_box("上传", &up_str, "Mbps", tok::green(), st.phase == SpeedPhase::Upload)),
        )
        // Center Speedtest Arc Gauge
        .child(
            div()
                .w_full()
                .py(px(space::XS))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(space::XS))
                .child(
                    div()
                        .size(px(164.))
                        .relative()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(px(156.))
                                .child(
                                    PieChart::new(ring_parts)
                                        .id("net-speed-gauge")
                                        .value(|p| p.1)
                                        .color(|p| p.2)
                                        .inner_radius(58.)
                                        .outer_radius(74.)
                                        .pad_angle(0.01)
                                        .interactive(false)
                                        .appear(false),
                                ),
                        )
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .font(mono_font())
                                        .text_size(px(28.))
                                        .line_height(px(32.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(if gauge_val >= 0.05 { gauge_color } else { tok::text() })
                                        .child(gauge_big),
                                )
                                .child(
                                    div()
                                        .font(mono_font())
                                        .text_size(px(fs::META))
                                        .line_height(px(lh::META))
                                        .text_color(tok::muted())
                                        .child(gauge_sub),
                                )
                                .child(
                                    div()
                                        .font(mono_font())
                                        .text_size(px(10.))
                                        .line_height(px(14.))
                                        .text_color(tok::faint())
                                        .child(format!("0 — {gauge_scale_max:.0}")),
                                ),
                        ),
                ),
        )
        // Node selector pills
        .child(
            div()
                .flex()
                .items_center()
                .flex_wrap()
                .gap(px(space::XS))
                .children(SPEED_NODES.iter().enumerate().map(|(idx, node)| {
                    let sel = st.node_idx == idx;
                    let sl = slow_node.clone();
                    div()
                        .id(SharedString::from(format!("net-speed-node-{}", node.id)))
                        .h(px(24.))
                        .px(px(space::SM))
                        .rounded(px(radius::SM))
                        .flex()
                        .items_center()
                        .border_1()
                        .border_color(if sel { tok::accent() } else { tok::border() })
                        .bg(if sel { tok::wash_selected() } else { tok::inset() })
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(if sel { tok::text() } else { tok::muted() })
                        .when(!running, |d| {
                            d.cursor_pointer()
                                .hover(|s| s.bg(tok::wash_hover()))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    actions::select_speed_node(idx, &sl);
                                    cx.notify();
                                }))
                        })
                        .child(node.label)
                })),
        )
        // Live throughput curve
        .when(has_curve, |d| {
            let (primary, secondary, col, legend) = if is_up {
                (up_series, None, tok::green(), format!("上传曲线 · 上限 {ymax:.0} Mbps"))
            } else if !st.up_samples.is_empty() {
                (down_series, Some((up_series, tok::green())), tok::metric_net(), format!("蓝=下载 / 绿=上传 · {ymax:.0} Mbps"))
            } else {
                (down_series, None, tok::metric_net(), format!("下载曲线 · 上限 {ymax:.0} Mbps"))
            };
            d.child(charts::argus_detail_chart(
                primary,
                secondary,
                0.0,
                ymax,
                col,
                76.0,
                legend,
                "开始",
                "最新",
                false,
            ))
        })
        // Note / Error diagnostic
        .when_some(st.note.clone(), |d, note| {
            d.child(
                div()
                    .text_size(px(fs::META))
                    .line_height(px(lh::META))
                    .text_color(tok::muted())
                    .child(note),
            )
        })
        .when_some(st.error.clone(), |d, err| {
            d.child(
                div()
                    .rounded(px(radius::SM))
                    .bg(tok::red().alpha(0.10))
                    .border_1()
                    .border_color(tok::red().alpha(0.38))
                    .px(px(space::SM))
                    .py(px(space::XS))
                    .text_size(px(fs::META))
                    .line_height(px(lh::META))
                    .text_color(tok::red())
                    .child(err),
            )
        })
        // Speedtest-style footer: server node + local network
        .child(
            div()
                .border_t_1()
                .border_color(tok::border())
                .pt(px(space::SM))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(Icon::new(IconName::Globe).size(px(12.)).text_color(tok::faint()))
                        .child(
                            div()
                                .truncate()
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::muted())
                                .child(node_meta),
                        ),
                )
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(Icon::new(IconName::Wifi).size(px(12.)).text_color(tok::faint()))
                        .child(
                            div()
                                .truncate()
                                .font(mono_font())
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::faint())
                                .child(local_net),
                        ),
                ),
        )
        // Compact recent valid history (last 3 runs)
        .when(!valid_history.is_empty(), |d| {
            d.child(
                div()
                    .border_t_1()
                    .border_color(tok::border())
                    .pt(px(space::XS))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .children(valid_history.into_iter().map(|r| {
                        let d_s = r.down_mbps.map(|v| format!("↓{v:.1}")).unwrap_or_else(|| "↓—".into());
                        let u_s = r.up_mbps.filter(|&v| v >= 0.05).map(|v| format!("↑{v:.1}")).unwrap_or_else(|| "↑—".into());
                        let l_s = r.latency_ms.map(|v| format!("{v:.0}ms")).unwrap_or_else(|| "—".into());
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::SM))
                            .font(mono_font())
                            .text_size(px(fs::META))
                            .line_height(px(lh::META))
                            .child(div().text_color(tok::faint()).child(r.timestamp.clone()))
                            .child(div().flex_1().truncate().text_color(tok::muted()).child(r.node_label.clone()))
                            .child(div().text_color(tok::metric_net()).child(d_s))
                            .child(div().text_color(tok::green()).child(u_s))
                            .child(div().text_color(tok::faint()).child(l_s))
                    })),
            )
        })
}

fn speed_kpi_box(label: &str, value: &str, unit: &str, col: Hsla, active: bool) -> impl IntoElement {
    div()
        .rounded(px(radius::SM))
        .bg(if active { col.alpha(0.12) } else { tok::inset() })
        .px(px(space::SM))
        .py(px(space::XS))
        .flex()
        .flex_col()
        .gap(px(2.))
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
                .gap(px(3.))
                .child(
                    div()
                        .font(mono_font())
                        .text_size(px(fs::SECTION))
                        .line_height(px(lh::SECTION))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(col)
                        .child(value.to_string()),
                )
                .child(
                    div()
                        .font(mono_font())
                        .text_size(px(10.))
                        .line_height(px(14.))
                        .text_color(tok::faint())
                        .child(unit.to_string()),
                ),
        )
}

fn diagnostics_panel(
    diag: Option<Vec<(&'static str, String, bool)>>,
    diag_running: bool,
    busy: bool,
    slow_diag: Arc<Mutex<Slow>>,
    slow_repair: Arc<Mutex<Slow>>,
    slow_fix: Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    const ITEMS: [&str; 6] = [
        "网络硬件",
        "路由器",
        "IP地址",
        "本地配置安全",
        "网络代理",
        "上网流畅度",
    ];
    panel()
        .p(px(space::LG))
        .gap(px(space::MD))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            div()
                                .text_size(px(fs::SECTION))
                                .line_height(px(lh::SECTION))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(tok::text())
                                .child("网络诊断"),
                        )
                        .child(
                            div()
                                .text_size(px(fs::SUB))
                                .line_height(px(lh::SUB))
                                .text_color(tok::faint())
                                .child("六项连通性与安全检查"),
                        ),
                )
                .child(div().flex_1())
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
        .child(inset_rows().children(ITEMS.iter().enumerate().map(|(i, name)| {
            let result = diag.as_ref().and_then(|d| d.get(i)).cloned();
            let state = if diag_running {
                1u8
            } else if let Some((_, _, ok)) = &result {
                if *ok { 2 } else { 3 }
            } else {
                0
            };
            let detail = result.as_ref().map(|(_, d, _)| d.as_str()).unwrap_or("");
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
                    1 | 2 | 5 => Some(("修复 IP/DNS", 0)),
                    3 => Some(("打开 hosts", 1)),
                    4 => Some(("代理设置", 2)),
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
                        .gap(px(space::SM))
                        .px(px(space::XS))
                        .py(px(space::SM))
                        .min_h(px(44.))
                        .child(
                            div()
                                .size(px(28.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::new(icon).size(px(15.)).text_color(
                                    if is_err { tok::red() } else { tok::muted() },
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(fs::BODY))
                                .line_height(px(lh::BODY))
                                .text_color(tok::text())
                                .child(*name),
                        )
                        .when(!detail.is_empty(), |d| {
                            d.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(fs::META))
                                    .line_height(px(lh::META))
                                    .text_color(tok::muted())
                                    .child(detail.to_string()),
                            )
                        })
                        .when(detail.is_empty(), |d| d.child(div().flex_1()))
                        .when_some(fix, |d, (label, kind)| {
                            d.child(div().flex_shrink_0().child(ghost_btn(
                                format!("net-fix-{i}"),
                                label,
                                cx.listener(move |_, _, _, cx| {
                                    match kind {
                                        0 => {
                                            if need_admin(&slow_f)
                                                && claim_busy(&slow_f, "正在深度修复…")
                                            {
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
                            )))
                        })
                        .child(match state {
                            1 => div()
                                .font(mono_font())
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::muted())
                                .child("检测中…")
                                .into_any_element(),
                            2 => div()
                                .flex()
                                .items_center()
                                .gap(px(space::XS))
                                .font(mono_font())
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::green())
                                .child(Icon::new(IconName::Check).size(px(12.)).text_color(tok::green()))
                                .child("正常")
                                .into_any_element(),
                            3 => status_badge("异常", tok::red()).into_any_element(),
                            _ => div()
                                .font(mono_font())
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::faint())
                                .child("待检测")
                                .into_any_element(),
                        }),
                )
        })))
        .when(diag.is_some(), |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::SM))
                    .pt(px(space::XS))
                    .child(btn(
                        "net-deep-repair",
                        "深度修复网络栈",
                        false,
                        !busy,
                        cx.listener(move |_, _, _, cx| {
                            if need_admin(&slow_repair)
                                && claim_busy(&slow_repair, "正在深度修复…")
                            {
                                actions::start_deep_repair(&slow_repair);
                            }
                            cx.notify();
                        }),
                    ))
                    .child(help_icon("重置 Winsock / TCP-IP 栈，完成后建议重启系统。")),
            )
        })
}
