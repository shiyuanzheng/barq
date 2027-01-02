//! Overview page: A Paper surfaces + B density, one mode selector in the
//! overview band, 3×2/2×3 telemetry cards with fixed
//! low-saturation metric identity colors (zero-alloc canvas sparklines),
//! single-card 8×2 core matrix, and optimistic quick toggles.
//! All data from real sampler; unreadable sensors render "—".
use super::actions;
use super::charts;
use super::state::*;
use super::theme::{fs, lh, mono_font, radius, space, tok, ui_font};
use super::widgets::{
    barq_switch, btn, meta_pill, sect, status_badge,
};
use crate::{events, settings, tray};
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{
    Context, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled, div,
    prelude::*, px, relative,
};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

fn mode_idx(m: &str) -> usize {
    match m {
        "saving" => 0,
        "intelligent" => 1,
        "performance" | "geek" => 2,
        _ => 3,
    }
}

/// Public mode index for flyout.
pub fn mode_idx_pub(m: &str) -> usize {
    mode_idx(m)
}

pub fn charge_limit_label(charge: &str) -> Option<&'static str> {
    match charge {
        "conservation" => Some("75–80%"),
        "normal" | "rapid" => Some("100%"),
        _ => None,
    }
}

pub fn profile_cn(p: &str) -> &'static str {
    match p {
        "dynamic" => "动态",
        "movie" => "电影",
        "music" => "音乐",
        "game" => "游戏",
        "personalize" => "定制",
        "auto" => "自动",
        "voice" => "语音",
        "custom" => "定制",
        _ => "未知",
    }
}

fn mode_cn(m: &str) -> &'static str {
    match m {
        "saving" => "节能",
        "intelligent" => "均衡",
        "performance" => "野兽",
        "geek" => "极速",
        _ => "未知",
    }
}

/// Render the overview page content (called from shell main area).
pub fn page(
    snap: &Snapshot,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    content_width: f32,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let mem_pct = snap.mon.mem.last().copied().unwrap_or(f32::NAN);
    let mem_th = settings::get_u64("mem_threshold", 92) as f32;
    let mem_warn = mem_pct.is_finite() && mem_pct >= mem_th;
    let dismissed = slow
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .mem_alert_dismissed_at
        .map(|at| at.elapsed() < Duration::from_secs(30 * 60))
        .unwrap_or(false);
    let show_alert = mem_warn && !dismissed;
    let sensor_on = snap.mon.sensor_state == 1;
    let temp_th = settings::get_u64("temp_threshold", 95) as f32;
    let cpu_warn = sensor_on && snap.mon.temp_c >= temp_th;
    let eff_perf = effective_str(slow, "perf", snap.perf);
    let perf_pending = is_pending(slow, "perf");

    div()
        .flex()
        .flex_col()
        .gap(px(space::SM))
        .pb(px(space::XXL))
        .when(show_alert, |d| d.child(mem_alert_banner(mem_pct, slow, cx)))
        .child(overview_band(snap, &eff_perf, perf_pending, snap_arc, slow, cx))
        .when(snap.perf == "unknown", |d| {
            d.child(
                div()
                    .text_size(px(fs::SUB)).line_height(px(lh::SUB))
                    .text_color(tok::amber())
                    .child("模式读取失败（LITSSVC 注册表不可读）"),
            )
        })
        .child(sect("实时遥测", "近 60 秒", &live_label(snap)))
        .child(telemetry_grid(snap, slow, content_width, cx, sensor_on, cpu_warn, mem_warn, show_alert))
        .child(sect("快捷开关", "", ""))
        .child(quick_toggles(snap, snap_arc, slow, cx))
}

fn live_label(snap: &Snapshot) -> String {
    if snap.is_stale && snap.updated_at > 0 {
        format!("缓存 · {} · 刷新中", events::fmt_time(snap.updated_at))
    } else if snap.mon.sample_secs > 0.0 {
        format!("实时 · {}s", snap.mon.sample_secs)
    } else {
        "已暂停".into()
    }
}

/// refined-v2 page head: 「概览」 title + mode subtitle line, mode segmented
/// on the right. No 3px bar, no duplicated telemetry summary.
fn overview_band(
    snap: &Snapshot,
    eff_perf: &str,
    _perf_pending: bool,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let active = mode_idx(eff_perf);
    let mode_desc = match eff_perf {
        "saving" => "续航优先",
        "intelligent" => "性能与静音平衡",
        "geek" => "野兽 + 全速散热",
        _ => "全功率性能释放",
    };
    let mode_pill_label = format!("{} · {}", mode_cn(eff_perf), mode_desc);

    div()
        .flex()
        .items_center()
        .gap(px(space::LG))
        .pb(px(space::XS))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .min_w_0()
                .child(
                    div()
                        .text_size(px(fs::PAGE_TITLE))
                        .font_weight(FontWeight::MEDIUM)
                        .line_height(px(lh::PAGE_TITLE))
                        .text_color(tok::text())
                        .child("概览"),
                )
                .child(meta_pill(
                    "ov-mode-pill",
                    mode_pill_label,
                    Some("当前性能模式已与键盘 Fn+Q 双向同步"),
                ))
                .when(snap.is_stale, |d| {
                    d.child(
                        div()
                            .text_size(px(fs::META))
                            .line_height(px(lh::META))
                            .text_color(tok::faint())
                            .child("缓存"),
                    )
                }),
        )
        .child(div().flex_1())
        // Quick 1/2/3 segmented control, right-aligned; shared widget so the
        // indicator/geometry match every other segmented control in the app.
        .child({
            let s2 = snap_arc.clone();
            let sl2 = slow.clone();
            super::widgets::seg("band-mode-seg", &["节能", "均衡", "野兽"], active.min(2), cx, move |i, cx| {
                let m = ["saving", "intelligent", "performance"][i];
                actions::switch_mode(m, "ui", &s2, &sl2);
                cx.notify();
            })
        })
}


fn mem_alert_banner(
    pct: f32,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let top = crate::procs::latest().mem.first().cloned();
    let top_txt = top
        .map(|p| format!("{}（{:.0} MB）", p.name, p.ws_mb))
        .unwrap_or_else(|| "—".into());
    let slow2 = slow.clone();
    let slow3 = slow.clone();
    div()
        .flex()
        .items_center()
        .gap(px(space::MD))
        .bg(tok::amber().alpha(0.08))
        .border_1()
        .border_color(tok::amber().alpha(0.35))
        .rounded(px(radius::MD))
        .px(px(space::LG))
        .py(px(space::MD))
        .child(status_badge("告警", tok::amber()))
        .child(
            div()
                .flex_1()
                .text_size(px(fs::BODY))
                .text_color(tok::muted())
                .line_height(px(20.))
                .child(format!("内存 {:.0}%，占用最高：{top_txt}", pct)),
        )
        .child(btn(
            "mem-dismiss",
            "忽略",
            false,
            true,
            cx.listener(move |_, _, _, cx| {
                slow2.lock().unwrap_or_else(|e| e.into_inner()).mem_alert_dismissed_at =
                    Some(Instant::now());
                events::log(events::Level::Info, "ui", "mem alert dismissed (30 min)");
                cx.notify();
            }),
        ))
        .child(btn(
            "mem-view",
            "查看进程",
            true,
            true,
            cx.listener(move |_, _, _, cx| {
                slow3.lock().unwrap_or_else(|e| e.into_inner()).drawer = Some("mem");
                cx.notify();
            }),
        ))
}

fn telemetry_grid(
    snap: &Snapshot,
    slow: &Arc<Mutex<Slow>>,
    content_width: f32,
    cx: &mut Context<super::BarqApp>,
    sensor_on: bool,
    cpu_warn: bool,
    mem_warn: bool,
    banner_shown: bool,
) -> impl IntoElement {
    let m = &snap.mon;
    let c = &m.cards;
    let cpu_ctx = if sensor_on {
        c.cpu_sub.clone()
    } else {
        format!("{} · 温度 —", c.cpu_sub)
    };
    let health_txt = m
        .batt
        .health_pct()
        .map(|h| format!("{h:.1}%"))
        .or_else(|| {
            let bi = crate::hwinfo::battery();
            match (bi.full_mwh, bi.design_mwh) {
                (Some(f), Some(d)) if d > 0 => Some(format!("{:.1}%", f as f64 / d as f64 * 100.0)),
                _ => None,
            }
        })
        .unwrap_or_else(|| "—".to_string());
    let batt = snap.battery.map(|p| p.to_string()).unwrap_or_else(|| "—".into());
    let limit_lbl = charge_limit_label(&snap.charge);
    let batt_rate_txt = match m.batt.watts() {
        Some(w) if w >= 0.05 => format!(" · 充电 +{:.1} W", w),
        Some(w) if w <= -0.05 => format!(" · 放电 −{:.1} W", w.abs()),
        Some(_) => " · 待机 0.0 W".to_string(),
        None => String::new(),
    };
    let batt_ctx = format!(
        "{}{} · 上限 {} · 健康 {}",
        if snap.on_battery { "电池" } else { "交流电" },
        batt_rate_txt,
        limit_lbl.unwrap_or("—"),
        health_txt,
    );
    let gpu_big_is_pending = c.gpu_big == "…" || c.gpu_big == "—" || c.gpu_big.is_empty();
    let gpu_big = if gpu_big_is_pending {
        "—".to_string()
    } else {
        c.gpu_big.clone()
    };
    let gpu_unit = if gpu_big_is_pending { "" } else { "%" };
    let gpu_sub_clean = if c.gpu_sub == "…" || c.gpu_sub.is_empty() || c.gpu_sub == "—" {
        if gpu_big_is_pending { "采样中" } else { "空闲" }
    } else {
        c.gpu_sub.as_str()
    };
    let mut gpu_parts: Vec<String> = vec![gpu_sub_clean.to_string()];
    if let Some((ref proc_name, proc_pct)) = m.gpu_top_proc {
        if proc_pct >= 1.0 {
            gpu_parts.push(format!("{proc_name} {proc_pct:.0}%"));
        }
    }
    if m.gpu_ded_mb.is_finite() && m.gpu_ded_mb > 0.0 {
        gpu_parts.push(format!("显存 {:.0} MB", m.gpu_ded_mb));
    }
    let gpu_ctx = gpu_parts.join(" · ");

    let disk_badge: Option<(&'static str, Hsla)> = if !m.disk_act.is_finite() {
        None
    } else if m.disk_act >= 80.0 {
        Some(("繁忙", tok::amber()))
    } else {
        None
    };

    let cols = if content_width < 720.0 { 2 } else { 3 };

    // Default target device id when clicking each overview card.
    let first_disk_id = m
        .disks
        .first()
        .map(|d| format!("disk:{}", d.index))
        .unwrap_or_else(|| "disk:0".to_string());
    let first_net_id = m
        .nics
        .iter()
        .find(|n| n.kind != "virtual")
        .or_else(|| m.nics.first())
        .map(|n| format!("net:{}", n.luid))
        .unwrap_or_else(|| "net:0".to_string());

    // Fixed low-saturation metric identity colors (Argus discipline: invariant across accent changes).
    struct CardSpec<'a> {
        key: &'static str,
        slot: &'static str,
        secondary_slot: Option<&'static str>,
        target_id: String,
        label: &'static str,
        big: String,
        unit: String,
        ctx: String,
        // Dual-series legend (solid label, dashed label) replacing ctx text.
        legend: Option<(String, String)>,
        ctx_color: Option<Hsla>,
        note: &'static str,
        scale: String,
        badge: Option<(&'static str, Hsla)>,
        color: Hsla,
        series: &'a [f32],
        secondary_series: Option<&'a [f32]>,
        ymax: f32,
        warn: bool,
    }

    let mem_total_gb = if m.mem_total_bytes > 0 {
        format!("{:.1} GB", m.mem_total_bytes as f64 / 1_073_741_824.0)
    } else {
        format!("{} GB", c.mem_big.split('/').nth(1).unwrap_or("15.7"))
    };

    let cpu_temp_color = if m.temp_c.is_finite() {
        if m.temp_c >= 90.0 {
            Some(tok::red())
        } else if m.temp_c >= 80.0 {
            Some(tok::amber())
        } else {
            Some(tok::green())
        }
    } else {
        None
    };

    let cards = vec![
        CardSpec {
            key: "cpu",
            slot: "ov_cpu",
            secondary_slot: None,
            target_id: "cpu".into(),
            label: "CPU",
            big: if c.cpu_big == "…" { "—".into() } else { c.cpu_big.clone() },
            unit: if c.cpu_big == "…" { "".into() } else { "%".into() },
            ctx: cpu_ctx,
            legend: None,
            ctx_color: cpu_temp_color,
            note: "",
            scale: "100%".into(),
            badge: if cpu_warn { Some(("告警", tok::amber())) } else { None },
            color: if cpu_warn { tok::amber() } else { tok::metric_cpu() },
            series: &m.cpu,
            secondary_series: None,
            ymax: 100.0,
            warn: cpu_warn,
        },
        CardSpec {
            key: "mem",
            slot: "ov_mem",
            secondary_slot: None,
            target_id: "mem".into(),
            label: "内存",
            big: if c.mem_big == "…" { "—".into() } else { c.mem_big.clone() },
            unit: if c.mem_big == "…" { "".into() } else { "GB".into() },
            ctx: c.mem_sub.clone(),
            legend: None,
            ctx_color: None,
            note: "",
            scale: mem_total_gb,
            badge: if mem_warn && !banner_shown { Some(("告警", tok::amber())) } else { None },
            color: if mem_warn { tok::amber() } else { tok::metric_mem() },
            series: &m.mem,
            secondary_series: None,
            ymax: 100.0,
            warn: mem_warn,
        },
        CardSpec {
            key: "disk",
            slot: "ov_disk",
            secondary_slot: None,
            target_id: first_disk_id,
            label: "磁盘",
            big: if c.disk_big == "…" { "—".into() } else { c.disk_big.clone() },
            unit: if c.disk_big == "…" { "".into() } else { c.disk_unit.clone() },
            ctx: c.disk_sub.clone(),
            legend: None,
            ctx_color: None,
            note: "",
            scale: format!("量程 {}", crate::telemetry::scale::fmt_rate_ceiling(c.disk_ymax)),
            badge: disk_badge,
            color: tok::metric_disk(),
            series: &m.rw,
            secondary_series: None,
            ymax: c.disk_ymax.max(1.0),
            warn: false,
        },
        CardSpec {
            key: "net",
            slot: "ov_net_rx",
            secondary_slot: Some("ov_net_tx"),
            target_id: first_net_id,
            label: "网络",
            big: if c.net_big == "…" { "—".into() } else { c.net_big.clone() },
            unit: if c.net_big == "…" { "".into() } else { c.net_unit.clone() },
            ctx: c.net_sub.clone(),
            legend: match (m.net_rx.last().copied(), m.net_tx.last().copied()) {
                (Some(rx), Some(tx)) if rx.is_finite() && tx.is_finite() => Some((
                    format!("收 {}", crate::telemetry::scale::fmt_rate(rx)),
                    format!("发 {}", crate::telemetry::scale::fmt_rate(tx)),
                )),
                _ => None,
            },
            ctx_color: None,
            note: "",
            scale: format!("量程 {}", crate::telemetry::scale::fmt_rate_ceiling(c.net_ymax)),
            badge: None,
            color: tok::metric_net(),
            series: &m.net_rx,
            secondary_series: Some(&m.net_tx),
            ymax: c.net_ymax.max(1.0),
            warn: false,
        },
        CardSpec {
            key: "gpu",
            slot: "ov_gpu",
            secondary_slot: None,
            target_id: "gpu".into(),
            label: "GPU",
            big: gpu_big,
            unit: gpu_unit.into(),
            ctx: gpu_ctx,
            legend: None,
            ctx_color: None,
            note: "",
            scale: "100%".into(),
            badge: None,
            color: tok::metric_gpu(),
            series: &m.gpu,
            secondary_series: None,
            ymax: 100.0,
            warn: false,
        },
        CardSpec {
            key: "batt",
            slot: "ov_batt",
            secondary_slot: None,
            target_id: "batt".into(),
            label: "电池",
            big: batt,
            unit: if snap.battery.is_some() { "%".into() } else { "".into() },
            ctx: batt_ctx,
            legend: None,
            ctx_color: None,
            note: "",
            scale: "100%".into(),
            badge: if snap.on_battery { Some(("电池", tok::amber())) } else { None },
            color: if snap.on_battery { tok::amber() } else { tok::metric_batt() },
            series: &m.batt_hist,
            secondary_series: None,
            ymax: 100.0,
            warn: false,
        },
    ];

    let slow2 = slow.clone();
    let snap_rev = SNAP_REV.load(std::sync::atomic::Ordering::Relaxed);
    // Argus-calibrated 6-card telemetry grid: 8px card radius, 16px horizontal padding,
    // 13px Regular title + top-right scale/action, 34px Light (330) hero number with
    // baseline-aligned unit (+3px), 12px muted context line, subtle fading scale hairline,
    // and Argus monotone cubic curve occupying the bottom half of the card.
    div()
        .w_full()
        .min_w_0()
        .grid()
        .grid_cols(cols)
        .gap(px(space::MD))
        .children(cards.into_iter().map(|card| {
            let slow3 = slow2.clone();
            let slow_pawn = slow2.clone();
            let key_static = card.key;
            let target_id = card.target_id.clone();
            let use_live = card.key != "batt";
            let show_pawnio_pill = key_static == "cpu" && !sensor_on;
            div()
                .id(SharedString::from(format!("tele-{}", card.key)))
                .w_full()
                .min_w_0()
                .h(px(164.))
                .overflow_hidden()
                .flex()
                .flex_col()
                .bg(tok::card())
                .border_1()
                .border_color(tok::border())
                .rounded(px(radius::CARD))
                .relative()
                .cursor_pointer()
                .hover(|s| s.bg(tok::card_hover()).border_color(tok::border2()))
                .active(|s| s.bg(tok::wash_pressed()))
                .focus_visible(|s| s.border_color(tok::focus_ring()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .px(px(space::LG))
                        .pt(px(space::MD))
                        .pb(px(space::XS))
                        .flex_shrink_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(space::SM))
                                .min_w_0()
                                .child(
                                    Icon::new(match card.key {
                                        "cpu" => IconName::Cpu,
                                        "mem" => IconName::Activity,
                                        "disk" => IconName::HardDrive,
                                        "net" => IconName::Wifi,
                                        "gpu" => IconName::Monitor,
                                        _ => IconName::BatteryCharging,
                                    })
                                    .size(px(15.))
                                    .text_color(card.color),
                                )
                                .child(
                                    div()
                                        .text_size(px(fs::BODY))
                                        .line_height(px(lh::BODY))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(tok::text())
                                        .child(card.label),
                                )
                                .child(div().flex_1())
                                .when_some(card.badge, |d, (lbl, col)| d.child(status_badge(lbl, col)))
                                .when(card.badge.is_none() && show_pawnio_pill, |d| {
                                    d.child(
                                        div()
                                            .id("cpu-card-enable-sensor")
                                            .h(px(20.))
                                            .px(px(space::SM))
                                            .rounded(px(radius::XS))
                                            .bg(tok::accent_dim())
                                            .border_1()
                                            .border_color(tok::accent().alpha(0.32))
                                            .text_size(px(fs::META))
                                            .line_height(px(18.))
                                            .text_color(tok::accent())
                                            .flex()
                                            .items_center()
                                            .cursor_pointer()
                                            .hover(|s| s.bg(tok::accent().alpha(0.18)))
                                            .active(|s| s.bg(tok::accent().alpha(0.24)))
                                            .focus_visible(|s| s.border_color(tok::focus_ring()))
                                            .tooltip(|w, cx| gpui_kit::component::tooltip::Tooltip::new("启用 PawnIO 只读传感器以读取 CPU 温度与功耗").build(w, cx))
                                            .child("开启温控")
                                            .on_click(cx.listener(move |_, _, _, cx| {
                                                cx.stop_propagation();
                                                slow_pawn.lock().unwrap_or_else(|e| e.into_inner()).sensor_modal = true;
                                                cx.notify();
                                            })),
                                    )
                                })
                                .when(card.badge.is_none() && !show_pawnio_pill, |d| {
                                    d.child(
                                        div()
                                            .font(ui_font())
                                            .text_size(px(fs::META))
                                            .line_height(px(lh::META))
                                            .text_color(tok::faint())
                                            .child(if card.note.is_empty() {
                                                card.scale.clone()
                                            } else {
                                                format!("{} · {}", card.note, card.scale)
                                            }),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .mt(px(4.))
                                .min_w_0()
                                .child(
                                    div()
                                        .font(ui_font())
                                        .text_size(px(34.))
                                        .line_height(relative(1.05))
                                        .font_weight(FontWeight(330.))
                                        .text_color(tok::text())
                                        .truncate()
                                        .child(card.big),
                                )
                                .when(!card.unit.is_empty(), |d| {
                                    d.child(
                                        div()
                                            .ml(px(3.))
                                            .font(ui_font())
                                            .text_size(px(14.))
                                            .line_height(relative(1.1))
                                            .text_color(tok::muted())
                                            .child(card.unit),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(space::SM))
                                .mt(px(space::XS))
                                .min_w_0()
                                .child(if let Some((solid_label, dashed_label)) = card.legend.clone() {
                                    // Legend swatches mirroring the dual chart:
                                    // solid line = receive, dashed = send.
                                    let legend_text = |label: String| {
                                        div()
                                            .font(ui_font())
                                            .text_size(px(fs::SUB))
                                            .line_height(px(lh::SUB))
                                            .text_color(tok::muted())
                                            .child(label)
                                    };
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(space::MD))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(space::SM))
                                                .child(
                                                    div()
                                                        .w(px(18.))
                                                        .h(px(2.))
                                                        .rounded(px(1.))
                                                        .bg(card.color),
                                                )
                                                .child(legend_text(solid_label)),
                                        )
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(space::SM))
                                                .child(
                                                    div()
                                                        .flex()
                                                        .items_center()
                                                        .gap(px(3.))
                                                        .children((0..3).map(|_| {
                                                            div()
                                                                .w(px(4.))
                                                                .h(px(2.))
                                                                .rounded(px(1.))
                                                                .bg(card.color.alpha(0.75))
                                                        })),
                                                )
                                                .child(legend_text(dashed_label)),
                                        )
                                        .into_any_element()
                                } else {
                                    div()
                                        .font(ui_font())
                                        .text_size(px(fs::SUB))
                                        .line_height(px(lh::SUB))
                                        .text_color(card.ctx_color.unwrap_or_else(|| {
                                            if card.warn { tok::amber() } else { tok::muted() }
                                        }))
                                        .truncate()
                                        .child(card.ctx)
                                        .into_any_element()
                                }),
                        ),
                )
                // Curve occupying the bottom region of the card (no colored top hairline)
                .child(
                    div()
                        .flex_1()
                        .min_h(px(54.))
                        .pt(px(2.))
                        .w_full()
                        .child(if let (Some(sec), Some(sec_slot)) = (card.secondary_series, card.secondary_slot) {
                            charts::argus_dual_sparkline_cached(
                                card.slot,
                                sec_slot,
                                snap_rev,
                                || crate::monitor::zip_series(&m.sample_ts, card.series),
                                || crate::monitor::zip_series(&m.sample_ts, sec),
                                0.0,
                                card.ymax as f64,
                                card.color,
                                card.color.alpha(0.75),
                                54.0,
                                use_live,
                            )
                            .into_any_element()
                        } else {
                            let is_batt = card.key == "batt";
                            charts::argus_sparkline_cached(
                                card.slot,
                                snap_rev,
                                || {
                                    if is_batt {
                                        let end_ms = m.sample_ts.last().copied().unwrap_or_else(charts::monotonic_ms);
                                        charts::synthetic_series(card.series, end_ms, 60_000.0)
                                    } else {
                                        crate::monitor::zip_series(&m.sample_ts, card.series)
                                    }
                                },
                                0.0,
                                card.ymax as f64,
                                card.color,
                                54.0,
                                use_live,
                            )
                            .into_any_element()
                        }),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    let mut g = slow3.lock().unwrap_or_else(|e| e.into_inner());
                    g.hw_tab = 0;
                    g.detail_device = Some(target_id.clone());
                    g.detail_tab = 0;
                    g.detail_from_overview = true;
                    g.drawer = None;
                    drop(g);
                    crate::tray::PAGE.store(crate::tray::pages::HARDWARE, std::sync::atomic::Ordering::Relaxed);
                    cx.notify();
                }))
        }))
}

pub fn per_core_bars_pub(cores: &[f32], kinds: &[u8]) -> impl IntoElement {
    per_core_bars(cores, kinds)
}


/// P/E grouped vertical core matrix (A Paper panel, B density).
fn per_core_bars(cores: &[f32], kinds: &[u8]) -> impl IntoElement {
    let p_idx: Vec<usize> = cores
        .iter()
        .enumerate()
        .filter(|(i, _)| kinds.get(*i).copied() == Some(b'P'))
        .map(|(i, _)| i)
        .collect();
    let e_idx: Vec<usize> = cores
        .iter()
        .enumerate()
        .filter(|(i, _)| kinds.get(*i).copied() == Some(b'E'))
        .map(|(i, _)| i)
        .collect();
    let (p_idx, e_idx) = if p_idx.is_empty() && e_idx.is_empty() {
        let half = cores.len() / 2;
        ((0..half).collect::<Vec<_>>(), (half..cores.len()).collect::<Vec<_>>())
    } else {
        (p_idx, e_idx)
    };
    let avg = |idx: &[usize]| {
        let vals: Vec<f32> = idx.iter().filter_map(|&i| cores.get(i).copied()).filter(|v| v.is_finite()).collect();
        if vals.is_empty() { 0.0 } else { vals.iter().sum::<f32>() / vals.len() as f32 }
    };
    let p_avg = avg(&p_idx);
    let e_avg = avg(&e_idx);
    let cores_vec: Vec<f32> = cores.to_vec();

    let group = |label: &'static str, range: String, idx: Vec<usize>, e_core: bool| {
        let cores_inner = cores_vec.clone();
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(space::SM))
            .child(
                div()
                    .flex()
                    .items_center()
                    .font(ui_font())
                    .text_size(px(fs::META))
                    .line_height(px(lh::META))
                    .text_color(tok::muted())
                    .child(label)
                    .child(div().flex_1())
                    .child(div().text_color(tok::faint()).child(range)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .children(idx.into_iter().map(move |i| {
                        let v = cores_inner.get(i).copied().unwrap_or(f32::NAN);
                        let fill = core_track_fill_fraction(v);
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::SM))
                            .h(px(16.))
                            .child(
                                div()
                                    .w(px(20.))
                                    .flex_shrink_0()
                                    .font(ui_font())
                                    .text_size(px(fs::META)).line_height(px(lh::META))
                                    .text_color(tok::faint())
                                    .child(i.to_string()),
                            )
                            .child(
                                div()
                                    .flex_1()
                                    .h(px(6.))
                                    .rounded_full()
                                    .bg(tok::inset())
                                    .overflow_hidden()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(fill))
                                            .rounded_full()
                                            .bg(if e_core {
                                                tok::muted().alpha(0.62)
                                            } else {
                                                tok::metric_cpu().alpha(0.76)
                                            }),
                                    ),
                            )
                            .child(
                                div()
                                    .w(px(34.))
                                    .flex_shrink_0()
                                    .flex()
                                    .justify_end()
                                    .font(ui_font())
                                    .text_size(px(fs::META)).line_height(px(lh::META))
                                    .text_color(if v.is_finite() { tok::muted() } else { tok::faint() })
                                    .child(if v.is_finite() { format!("{:.0}%", v.clamp(0.0, 100.0)) } else { "—".into() }),
                            )
                    })),
            )
    };

    // refined-v2: section head outside, ONE panel with two core groups inside.
    div()
        .flex()
        .flex_col()
        .child(sect("逻辑核心", &format!("{} 线程", cores.len()), &format!("P 核平均 {:.0}% · E 核平均 {:.0}%", p_avg, e_avg)))
        .child(
            super::widgets::panel()
                .px(px(space::LG))
                .py(px(space::MD))
                .child(
                    div()
                        .flex()
                        .gap(px(space::XXL))
                        .child(group("P 核", "0–7".into(), p_idx, false))
                        .child(group("E 核", "8–15".into(), e_idx, true)),
                ),
        )
}

fn core_track_fill_fraction(v: f32) -> f32 {
    if v.is_finite() { v.clamp(0.0, 100.0) / 100.0 } else { 0.0 }
}

#[cfg(test)]
mod refined_v2_tests {
    use super::core_track_fill_fraction;

    #[test]
    fn core_track_fraction_clamps_usage_and_treats_unreadable_as_empty() {
        assert_eq!(core_track_fill_fraction(0.0), 0.0);
        assert_eq!(core_track_fill_fraction(50.0), 0.5);
        assert_eq!(core_track_fill_fraction(100.0), 1.0);
        assert_eq!(core_track_fill_fraction(-20.0), 0.0);
        assert_eq!(core_track_fill_fraction(120.0), 1.0);
        assert_eq!(core_track_fill_fraction(f32::NAN), 0.0);
    }
}

fn quick_toggles(
    snap: &Snapshot,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let saver_on = effective_bool(slow, "saver", snap.saver_on);
    let saver_pending = is_pending(slow, "saver");
    let net_mon = snap.net_monitor;
    let repair_count = snap.repair_count;
    let dolby_avail = snap.dolby_avail;
    let dolby_on = effective_bool(slow, "dolby", snap.dolby_on);
    let dolby_pending = is_pending(slow, "dolby");
    let dolby_profile = effective_str(slow, "dolby_profile", &snap.dolby_profile);
    let denoise_on = effective_bool(slow, "denoise", snap.denoise_on);
    let denoise_pending = is_pending(slow, "denoise");
    let flip = snap.flip.map(|v| effective_bool(slow, "flip", v));
    let flip_pending = is_pending(slow, "flip");

    let snap2 = snap_arc.clone();
    let slow2 = slow.clone();
    let snap_net = snap_arc.clone();
    let slow3 = slow.clone();
    let snap_d = snap_arc.clone();
    let slow4 = slow.clone();
    let snap_dn = snap_arc.clone();
    let slow5 = slow.clone();
    let snap_fl = snap_arc.clone();
    let slow6 = slow.clone();

    // refined-v2: ONE panel, compact 3-column quick rows (title + small line +
    // switch). All six functions kept: saver / net-recovery / dolby / denoise /
    // flip / diag (diag is a click-through cell to the network page workflow).
    let cell = |icon: IconName,
                title: &'static str,
                desc: String,
                _pending: bool,
                control: gpui_kit::AnyElement,
                sep_right: bool,
                sep_bottom: bool| {
        div()
            .flex()
            .items_center()
            .gap(px(space::MD))
            .h(px(56.))
            .px(px(space::LG))
            .when(sep_right, |d| d.border_r_1().border_color(tok::border()))
            .when(sep_bottom, |d| d.border_b_1().border_color(tok::border()))
            .child(
                div()
                    .size(px(30.))
                    .rounded(px(radius::SM))
                    .bg(tok::inset())
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(Icon::new(icon).size(px(15.)).text_color(tok::muted())),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::XS))
                            .child(div().text_size(px(fs::BODY)).line_height(px(lh::BODY)).text_color(tok::text()).child(title)),
                    )
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .line_height(px(14.))
                            .text_color(tok::faint())
                            .truncate()
                            .child(desc),
                    ),
            )
            .child(div().flex_1())
            .child(control)
    };

    super::widgets::panel().child(
        div()
            .grid()
            .grid_cols(3)
            .gap(px(0.))
            .child(cell(
                IconName::BatteryCharging,
                "智能续航",
                "按场景自动调节".into(),
                saver_pending,
                barq_switch(
                    "saver-sw",
                    saver_on,
                    saver_pending,
                    tok::accent_fill(),
                    cx.listener(move |_, _, _, cx| {
                        if !is_pending(&slow2, "saver") {
                            let cur = effective_bool(
                                &slow2,
                                "saver",
                                snap2.lock().unwrap_or_else(|e| e.into_inner()).saver_on,
                            );
                            actions::set_saver(!cur, None, &snap2, &slow2);
                            cx.notify();
                        }
                    }),
                )
                .into_any_element(),
                true,
                true,
            ))
            .child(cell(
                IconName::Wifi,
                "断网自动恢复",
                format!("已恢复 {repair_count} 次"),
                false,
                barq_switch(
                    "net-sw",
                    net_mon,
                    false,
                    tok::accent_fill(),
                    cx.listener(move |_, _, _, cx| {
                        let cur = crate::settings::get_bool("net_monitor", true);
                        actions::toggle_net_monitor(!cur, &snap_net);
                        cx.notify();
                    }),
                )
                .into_any_element(),
                true,
                true,
            ))
            .child(if dolby_avail {
                cell(
                    IconName::Volume2,
                    "杜比音效",
                    if dolby_on { format!("{}模式", profile_cn(&dolby_profile)) } else { "已关闭".into() },
                    dolby_pending,
                    barq_switch(
                        "dolby-sw",
                        dolby_on,
                        dolby_pending,
                        tok::accent_fill(),
                        cx.listener(move |_, _, _, cx| {
                            if !is_pending(&slow4, "dolby") {
                                let cur = effective_bool(
                                    &slow4,
                                    "dolby",
                                    snap_d.lock().unwrap_or_else(|e| e.into_inner()).dolby_on,
                                );
                                actions::set_dolby(!cur, &snap_d, &slow4);
                                cx.notify();
                            }
                        }),
                    )
                    .into_any_element(),
                    false,
                    true,
                )
                .into_any_element()
            } else {
                cell(IconName::Volume2, "杜比音效", "本机无杜比".into(), false,
                    div().font(mono_font()).text_size(px(fs::SUB)).line_height(px(lh::SUB)).text_color(tok::faint()).child("—").into_any_element(),
                    false, true)
                    .into_any_element()
            })
            .child(cell(
                IconName::Shield,
                "扬声器降噪",
                "通话时抑制环境噪声".into(),
                denoise_pending,
                barq_switch(
                    "denoise-sw",
                    denoise_on,
                    denoise_pending,
                    tok::accent_fill(),
                    cx.listener(move |_, _, _, cx| {
                        if !is_pending(&slow5, "denoise") {
                            let cur = effective_bool(
                                &slow5,
                                "denoise",
                                snap_dn.lock().unwrap_or_else(|e| e.into_inner()).denoise_on,
                            );
                            actions::set_denoise(!cur, &snap_dn, &slow5);
                            cx.notify();
                        }
                    }),
                )
                .into_any_element(),
                true,
                false,
            ))
            .child(match flip {
                Some(on) => cell(
                    IconName::Laptop,
                    "开盖开机",
                    "UEFI 设置 · 重启后生效".into(),
                    flip_pending,
                    barq_switch(
                        "flip-sw",
                        on,
                        flip_pending,
                        tok::accent_fill(),
                        cx.listener(move |_, _, _, cx| {
                            if !is_pending(&slow6, "flip") {
                                let cur = effective_bool(
                                    &slow6,
                                    "flip",
                                    snap_fl
                                        .lock()
                                        .unwrap_or_else(|e| e.into_inner())
                                        .flip
                                        .unwrap_or(false),
                                );
                                actions::set_flip(!cur, &snap_fl, &slow6);
                                cx.notify();
                            }
                        }),
                    )
                    .into_any_element(),
                    true,
                    false,
                )
                .into_any_element(),
                None => cell(IconName::Laptop, "开盖开机", "需提权".into(), false,
                    div().font(mono_font()).text_size(px(fs::SUB)).line_height(px(lh::SUB)).text_color(tok::faint()).child("—").into_any_element(),
                    true, false)
                    .into_any_element(),
            })
            .child(
                div()
                    .id("quick-diag")
                    .flex()
                    .items_center()
                    .gap(px(space::MD))
                    .h(px(56.))
                    .px(px(space::LG))
                    .bg(tok::inset().alpha(0.45))
                    .cursor_pointer()
                    .hover(|s| s.bg(tok::wash_hover()))
                    .active(|s| s.bg(tok::wash_pressed()))
                    .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
                    .child(
                        div()
                            .size(px(30.))
                            .rounded(px(radius::SM))
                            .bg(tok::accent_dim())
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_shrink_0()
                            .child(Icon::new(IconName::Activity).size(px(15.)).text_color(tok::accent())),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .min_w_0()
                            .child(div().text_size(px(fs::BODY)).line_height(px(lh::BODY)).text_color(tok::accent()).font_weight(FontWeight::MEDIUM).child("网络诊断"))
                            .child(div().text_size(px(fs::META)).line_height(px(lh::META)).text_color(tok::faint()).truncate().child("前往网络页 · 六步检测")),
                    )
                    .child(div().flex_1())
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(2.))
                            .text_size(px(fs::META))
                            .line_height(px(lh::META))
                            .text_color(tok::accent())
                            .child("进入")
                            .child(Icon::new(IconName::ChevronRight).size(px(14.)).text_color(tok::accent())),
                    )
                    .on_click(cx.listener(move |_, _, _, cx| {
                        actions::start_diag(&slow3);
                        tray::PAGE.store(tray::pages::NETWORK, Ordering::Relaxed);
                        cx.notify();
                    })),
            ),
    )
}
