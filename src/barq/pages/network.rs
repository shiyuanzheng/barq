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
use gpui_kit::component::Icon;
use gpui_kit::{
    Animation, AnimationExt, Bounds, Context, FontWeight, Hsla, IntoElement, ParentElement,
    PathBuilder, SharedString, Styled, canvas, div, point, prelude::*, px,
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
    let (diag, diag_running, diag_active_step, st, busy) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (
            g.diag.clone(),
            g.diag_running,
            g.diag_active_step,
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
        .pb(px(space::XXL))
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
                            diag_active_step,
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
                        let cur = crate::settings::get_bool("net_monitor", true);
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
    // Robust peak: instantaneous samples can spike far past the sustained
    // rate (a single >500 Mbps burst pinned the gauge to 0-1000 while the
    // result was 1.0 Mbps). Use the 95th percentile of all samples.
    let max_sample = {
        let mut all: Vec<f32> = st
            .down_samples
            .iter()
            .chain(st.up_samples.iter())
            .copied()
            .filter(|v| v.is_finite() && *v > 0.0)
            .collect();
        if all.is_empty() {
            0.0
        } else {
            all.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
            let idx = ((all.len() as f64 * 0.95) as usize).min(all.len() - 1);
            all[idx] as f64
        }
    };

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
    } else if peak_val > 50.0 {
        100.0
    } else if peak_val > 25.0 {
        50.0
    } else if peak_val > 10.0 {
        25.0
    } else {
        10.0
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

    let gauge_has_val = gauge_val >= 0.05;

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
                                        .child("节点下载速度"),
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
                                ),
                        )
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::faint())
                                .child("测量当前节点下载/上传速率（受镜像限速与代理路由影响，非宽带签约测速）"),
                        ),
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
        // Top 3 KPI readings: single-layer borderless 3-column aligned strip with hairline dividers
        .child(
            div()
                .w_full()
                .rounded(px(radius::SM))
                .bg(tok::inset())
                .flex()
                .items_stretch()
                .child(speed_kpi_col("Ping", &ping_str, "ms", tok::accent(), st.phase == SpeedPhase::Latency))
                .child(div().w(px(1.)).my(px(space::SM)).bg(tok::border()))
                .child(speed_kpi_col("下载", &down_str, "Mbps", tok::metric_net(), st.phase == SpeedPhase::Download))
                .child(div().w(px(1.)).my(px(space::SM)).bg(tok::border()))
                .child(speed_kpi_col("上传", &up_str, "Mbps", tok::green(), st.phase == SpeedPhase::Upload)),
        )
        // Center Speedtest Graduated Tick Arc Gauge (PathBuilder)
        .child(
            div()
                .w_full()
                .py(px(space::XS))
                .flex()
                .flex_col()
                .items_center()
                .child(speed_arc_gauge(
                    frac,
                    gauge_color,
                    gauge_big,
                    gauge_sub,
                    gauge_scale_max,
                    gauge_has_val,
                )),
        )
        // Uniform 3-column node selector grid (no ragged wrapping)
        .child(
            div()
                .w_full()
                .grid()
                .grid_cols(3)
                .gap(px(space::XS))
                .children(SPEED_NODES.iter().enumerate().map(|(idx, node)| {
                    let sel = st.node_idx == idx;
                    let sl = slow_node.clone();
                    div()
                        .id(SharedString::from(format!("net-speed-node-{}", node.id)))
                        .h(px(26.))
                        .px(px(space::SM))
                        .rounded(px(radius::SM))
                        .flex()
                        .items_center()
                        .justify_center()
                        .truncate()
                        .bg(if sel { tok::wash_selected() } else { tok::inset() })
                        .when(sel, |d| d.shadow_xs())
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .font_weight(if sel { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                        .text_color(if sel { tok::accent() } else { tok::muted() })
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
        // Single-line aligned footer: server node + local Wi-Fi + latest speedtest summary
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
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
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
                .when_some(valid_history.first().copied(), |d, r| {
                    let d_s = r.down_mbps.map(|v| format!("{} · ↓{v:.1}", r.timestamp)).unwrap_or_else(|| format!("{} · ↓—", r.timestamp));
                    let u_s = r.up_mbps.filter(|&v| v >= 0.05).map(|v| format!("↑{v:.1}")).unwrap_or_else(|| "↑—".into());
                    let l_s = r.latency_ms.map(|v| format!("{v:.0}ms")).unwrap_or_else(|| "—".into());
                    d.child(
                        div()
                            .flex_shrink_0()
                            .flex()
                            .items_center()
                            .gap(px(6.))
                            .font(mono_font())
                            .text_size(px(fs::META))
                            .line_height(px(lh::META))
                            .child(div().text_color(tok::faint()).child("上次"))
                            .child(div().text_color(tok::metric_net()).child(d_s))
                            .child(div().text_color(tok::green()).child(u_s))
                            .child(div().text_color(tok::faint()).child(l_s)),
                    )
                }),
        )
}

fn speed_kpi_col(label: &str, value: &str, unit: &str, col: Hsla, active: bool) -> impl IntoElement {
    let has_val = value != "—";
    div()
        .flex_1()
        .min_w_0()
        .px(px(space::MD))
        .py(px(space::SM))
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(5.))
                .child(
                    div()
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(if active { col } else { tok::faint() })
                        .child(label.to_string()),
                )
                .when(active, |d| {
                    d.child(div().size(px(6.)).rounded_full().bg(col))
                }),
        )
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(4.))
                .child(
                    div()
                        .font(mono_font())
                        .text_size(px(fs::SECTION))
                        .line_height(px(lh::SECTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if has_val || active { col } else { tok::text() })
                        .child(value.to_string()),
                )
                .child(
                    div()
                        .font(mono_font())
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(tok::faint())
                        .child(unit.to_string()),
                ),
        )
}

fn paint_arc_cap(window: &mut gpui_kit::Window, cx: f32, cy: f32, r: f32, col: Hsla) {
    let mut cap = PathBuilder::fill();
    for i in 0..=14 {
        let a = (i as f32 / 14.0) * std::f32::consts::TAU;
        let p = point(px(cx + r * a.cos()), px(cy + r * a.sin()));
        if i == 0 {
            cap.move_to(p);
        } else {
            cap.line_to(p);
        }
    }
    cap.close();
    if let Ok(path) = cap.build() {
        window.paint_path(path, col);
    }
}

fn speed_arc_gauge(
    frac: f32,
    gauge_color: Hsla,
    gauge_big: String,
    gauge_sub: &'static str,
    scale_max: f64,
    has_val: bool,
) -> impl IntoElement {
    let track_col = tok::gauge_track();
    let tick_idle = tok::border2().alpha(0.85);
    let tip_col = tok::panel();
    div()
        .w(px(192.))
        .h(px(156.))
        .relative()
        .flex()
        .items_center()
        .justify_center()
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds: Bounds<_>, _, window, _| {
                    let cx = bounds.origin.x.as_f32() + bounds.size.width.as_f32() * 0.5;
                    let cy = bounds.origin.y.as_f32() + bounds.size.height.as_f32() * 0.56;
                    let r_arc = 60.0_f32;
                    let stroke_w = 8.0_f32;
                    let start_rad = 150.0_f32.to_radians();
                    let sweep_rad = 240.0_f32.to_radians();
                    let clamped = frac.clamp(0.0, 1.0);

                    // 25 graduated outer ticks (major at 0/25/50/75/100%)
                    for i in 0..=24usize {
                        let tf = i as f32 / 24.0;
                        let a = start_rad + sweep_rad * tf;
                        let major = i % 6 == 0;
                        let r0 = r_arc + 8.0;
                        let r1 = r0 + if major { 6.0 } else { 3.5 };
                        let mut tb = PathBuilder::stroke(px(if major { 1.5 } else { 1.0 }));
                        tb.move_to(point(px(cx + r0 * a.cos()), px(cy + r0 * a.sin())));
                        tb.line_to(point(px(cx + r1 * a.cos()), px(cy + r1 * a.sin())));
                        if let Ok(tp) = tb.build() {
                            let tc = if clamped > 0.002 && tf <= clamped {
                                gauge_color.alpha(if major { 0.85 } else { 0.55 })
                            } else {
                                tick_idle
                            };
                            window.paint_path(tp, tc);
                        }
                    }

                    // Background arc track + rounded end caps
                    let mut bg = PathBuilder::stroke(px(stroke_w));
                    for i in 0..=64usize {
                        let a = start_rad + sweep_rad * (i as f32 / 64.0);
                        let p = point(px(cx + r_arc * a.cos()), px(cy + r_arc * a.sin()));
                        if i == 0 {
                            bg.move_to(p);
                        } else {
                            bg.line_to(p);
                        }
                    }
                    if let Ok(bp) = bg.build() {
                        window.paint_path(bp, track_col);
                    }
                    let end_rad = start_rad + sweep_rad;
                    paint_arc_cap(window, cx + r_arc * start_rad.cos(), cy + r_arc * start_rad.sin(), stroke_w * 0.5, track_col);
                    paint_arc_cap(window, cx + r_arc * end_rad.cos(), cy + r_arc * end_rad.sin(), stroke_w * 0.5, track_col);

                    // Active progress arc + rounded end caps
                    if clamped > 0.002 {
                        let steps = ((clamped * 64.0).ceil() as usize).max(2);
                        let cur_end = start_rad + sweep_rad * clamped;
                        let mut fg = PathBuilder::stroke(px(stroke_w));
                        for i in 0..=steps {
                            let a = start_rad + (cur_end - start_rad) * (i as f32 / steps as f32);
                            let p = point(px(cx + r_arc * a.cos()), px(cy + r_arc * a.sin()));
                            if i == 0 {
                                fg.move_to(p);
                            } else {
                                fg.line_to(p);
                            }
                        }
                        if let Ok(fp) = fg.build() {
                            window.paint_path(fp, gauge_color);
                        }
                        paint_arc_cap(window, cx + r_arc * start_rad.cos(), cy + r_arc * start_rad.sin(), stroke_w * 0.5, gauge_color);
                        let ex = cx + r_arc * cur_end.cos();
                        let ey = cy + r_arc * cur_end.sin();
                        paint_arc_cap(window, ex, ey, stroke_w * 0.5, gauge_color);
                        paint_arc_cap(window, ex, ey, 2.0, tip_col);
                    }
                },
            )
            .size_full(),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .pt(px(14.))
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
                        .text_color(if has_val { gauge_color } else { tok::text() })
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
                        .pt(px(4.))
                        .font(mono_font())
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(tok::faint())
                        .child(format!("0 — {scale_max:.0} Mbps")),
                ),
        )
}

fn diagnostics_panel(
    diag: Option<Vec<(&'static str, String, bool)>>,
    diag_running: bool,
    diag_active_step: Option<usize>,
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
    let completed = diag.as_ref().map(|d| d.len().min(6)).unwrap_or(0);
    let fails = diag
        .as_ref()
        .map(|d| d.iter().take(6).filter(|(_, _, ok)| !ok).count())
        .unwrap_or(0);
    let subtitle = if diag_running {
        format!("六项连通性与安全检查 · 已完成 {completed}/6")
    } else if completed == 6 {
        if fails == 0 {
            "已完成 6/6 · 全部通过".to_string()
        } else {
            format!("已完成 6/6 · {fails} 项异常")
        }
    } else {
        "六项连通性与安全检查".to_string()
    };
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
                                .text_color(if diag_running { tok::accent() } else { tok::faint() })
                                .child(subtitle),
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
            let state = if let Some((_, _, ok)) = &result {
                if *ok { 2u8 } else { 3u8 }
            } else if diag_running && diag_active_step == Some(i) {
                1u8
            } else {
                0u8
            };
            let detail = result.as_ref().map(|(_, d, _)| d.as_str()).unwrap_or("");
            let is_err = state == 3;
            let is_active = state == 1;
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
                .when(is_active, |d| d.bg(tok::wash_selected()))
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
                                    if is_err {
                                        tok::red()
                                    } else if is_active {
                                        tok::accent()
                                    } else {
                                        tok::muted()
                                    },
                                )),
                        )
                        .child(
                            div()
                                .text_size(px(fs::BODY))
                                .line_height(px(lh::BODY))
                                .font_weight(if is_active { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                                .text_color(if is_active { tok::accent() } else { tok::text() })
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
                                .flex()
                                .items_center()
                                .gap(px(5.))
                                .font(mono_font())
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::accent())
                                .child(div().size(px(6.)).rounded_full().bg(tok::accent()))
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
                                .child("通过")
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
                    )),
            )
        })
}
