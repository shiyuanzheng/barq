// Copyright (C) 2026 Barq Contributors
// Visual hierarchy inspired by Ray-lea/Argus (https://github.com/Ray-lea/Argus)
// (AGPL-3.0-or-later); implemented from scratch for Barq's GPUI Kit runtime
// and Snapshot-driven sampler architecture.
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Argus-style master-detail telemetry view:
//! - Left frozen-order device list with mini sparklines and 3px identity bar
//! - Right detail pane with `← 返回概览`, `概览 / 详情` segmented control,
//!   right-aligned full hardware model name, and white/dark-grey detail cards.

use super::charts;
use super::state::{Slow, Snapshot};
use super::theme::{fs, lh, mono_font, radius, space, tok, ui_font};
use super::widgets::{seg, status_badge, status_dot};
use crate::telemetry::scale::{adaptive_rate_ymax, fmt_bytes, fmt_link_speed, fmt_rate, fmt_rate_ceiling};
use crate::telemetry::sensors::PawnIoStatus;
use crate::tray;
use gpui_kit::assets::IconName;
use gpui_kit::component::scroll::ScrollableElement as _;
use gpui_kit::component::Icon;
use gpui_kit::{
    Context, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px,
};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

struct DeviceItem {
    id: String,
    title: String,
    metric: String,
    sub: String,
    color: Hsla,
    series: Vec<f32>,
    ymax: f32,
}

fn card_box() -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .bg(tok::card())
        .border_1()
        .border_color(tok::border())
        .rounded(px(radius::CARD))
        .p(px(space::LG))
        .gap(px(space::MD))
        .min_w_0()
}

fn card_title_row(title: &str, right: impl IntoElement) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(space::SM))
        .min_w_0()
        .child(
            div()
                .min_w_0()
                .truncate()
                .text_size(px(fs::SECTION))
                .line_height(px(lh::SECTION))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tok::text())
                .child(title.to_string()),
        )
        .child(div().flex_1())
        .child(right)
}

fn stat_cell(label: &str, value: String, accent: Option<Hsla>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .min_w_0()
        .child(
            div()
                .text_size(px(fs::SUB))
                .line_height(px(lh::SUB))
                .text_color(tok::faint())
                .truncate()
                .child(label.to_string()),
        )
        .child(
            div()
                .font(ui_font())
                .text_size(px(16.))
                .line_height(px(22.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(accent.unwrap_or_else(tok::text))
                .truncate()
                .child(value),
        )
}

fn kv_row(label: &str, value: String) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(space::MD))
        .py(px(space::SM))
        .border_b_1()
        .border_color(tok::border())
        .min_w_0()
        .child(
            div()
                .w(px(116.))
                .flex_shrink_0()
                .text_size(px(fs::SUB))
                .line_height(px(lh::SUB))
                .text_color(tok::muted())
                .child(label.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(fs::BODY))
                .line_height(px(lh::BODY))
                .text_color(tok::text())
                .truncate()
                .child(value),
        )
}

fn pill_tag(text: &str) -> impl IntoElement {
    div()
        .h(px(20.))
        .px(px(space::SM))
        .flex()
        .items_center()
        .rounded(px(radius::XS))
        .bg(tok::pill_bg())
        .border_1()
        .border_color(tok::border())
        .font(mono_font())
        .text_size(px(fs::META))
        .line_height(px(16.))
        .text_color(tok::text())
        .child(text.to_string())
}

fn build_device_list(
    snap: &Snapshot,
    show_virtual_nics: bool,
    active_id: &str,
) -> (Vec<DeviceItem>, usize) {
    let m = &snap.mon;
    let c = &m.cards;
    let mut items = Vec::with_capacity(6 + m.disks.len() + m.nics.len());
    let mut virtual_nic_count = 0usize;

    // 1. CPU
    let cpu_metric = if c.cpu_big == "…" {
        "—".into()
    } else {
        format!("{}%", c.cpu_big)
    };
    let cpu_sub = if m.temp_c.is_finite() {
        format!("{:.2} GHz · {:.0}°C", m.cpu_freq_ghz.max(0.0), m.temp_c)
    } else if m.cpu_freq_ghz.is_finite() && m.cpu_freq_ghz > 0.0 {
        format!("{:.2} GHz · 温度 —", m.cpu_freq_ghz)
    } else {
        c.cpu_sub.clone()
    };
    items.push(DeviceItem {
        id: "cpu".into(),
        title: "CPU".into(),
        metric: cpu_metric,
        sub: cpu_sub,
        color: tok::metric_cpu(),
        series: m.cpu.clone(),
        ymax: 100.0,
    });

    // 2. Memory
    let mem_pct = m.mem.last().copied().filter(|v| v.is_finite());
    let mem_metric = mem_pct
        .map(|p| format!("{p:.0}%"))
        .unwrap_or_else(|| "—".into());
    let mem_sub = if m.mem_total_bytes > 0 {
        format!(
            "{:.1} / {:.1} GB",
            m.mem_used_bytes as f64 / 1_073_741_824.0,
            m.mem_total_bytes as f64 / 1_073_741_824.0
        )
    } else {
        c.mem_sub.clone()
    };
    items.push(DeviceItem {
        id: "mem".into(),
        title: "内存".into(),
        metric: mem_metric,
        sub: mem_sub,
        color: tok::metric_mem(),
        series: m.mem.clone(),
        ymax: 100.0,
    });

    // 3. Physical Disks (frozen order by physical index)
    if m.disks.is_empty() {
        items.push(DeviceItem {
            id: "disk:0".into(),
            title: "磁盘 0".into(),
            metric: if c.disk_big == "…" {
                "—".into()
            } else {
                format!("{} {}", c.disk_big, c.disk_unit)
            },
            sub: c.disk_sub.clone(),
            color: tok::metric_disk(),
            series: m.rw.clone(),
            ymax: c.disk_ymax.max(1.0),
        });
    } else {
        for d in &m.disks {
            let total_bps = d.read_bps.max(0.0) + d.write_bps.max(0.0);
            let ymax = adaptive_rate_ymax(&d.rw_hist, 1024.0 * 1024.0);
            let temp_str = d
                .temp_c
                .map(|t| format!(" · {:.0}°C", t))
                .unwrap_or_default();
            let sub = format!("{}{}", d.bus, temp_str);
            items.push(DeviceItem {
                id: format!("disk:{}", d.index),
                title: d.label.clone(),
                metric: fmt_rate(total_bps),
                sub,
                color: tok::metric_disk(),
                series: d.rw_hist.clone(),
                ymax,
            });
        }
    }

    // 4. Network adapters (WLAN / Ethernet / Tailscale / FlClash separated)
    if m.nics.is_empty() {
        items.push(DeviceItem {
            id: "net:0".into(),
            title: "网络".into(),
            metric: if c.net_big == "…" {
                "—".into()
            } else {
                format!("{} {}", c.net_big, c.net_unit)
            },
            sub: c.net_sub.clone(),
            color: tok::metric_net(),
            series: m.net.clone(),
            ymax: c.net_ymax.max(1.0),
        });
    } else {
        for n in &m.nics {
            let is_virtual = n.kind != "wifi" && n.kind != "ethernet";
            if is_virtual {
                virtual_nic_count += 1;
            }
            let id = format!("net:{}", n.luid);
            if is_virtual && !show_virtual_nics && active_id != id {
                continue;
            }
            let total_bps = n.rx_bps.max(0.0) + n.tx_bps.max(0.0);
            let ymax = adaptive_rate_ymax(&n.total_hist, 64.0 * 1024.0);
            let kind_lbl = match n.kind {
                "wifi" => "WLAN",
                "ethernet" => "以太网",
                _ => "虚拟网卡",
            };
            items.push(DeviceItem {
                id,
                title: n.alias.clone(),
                metric: fmt_rate(total_bps),
                sub: format!("{} · {}", kind_lbl, fmt_link_speed(n.link_speed_bps)),
                color: tok::metric_net(),
                series: n.total_hist.clone(),
                ymax,
            });
        }
    }

    // 5. GPU
    let gpu_metric = if c.gpu_big == "…" {
        "—".into()
    } else {
        format!("{}%", c.gpu_big)
    };
    let gpu_model = crate::hwinfo::hw().gpu;
    let gpu_sub = if !gpu_model.is_empty() {
        gpu_model
    } else if m.gpu_ded_mb.is_finite() && m.gpu_ded_mb > 0.0 {
        format!("显存 {:.0} MB", m.gpu_ded_mb)
    } else {
        "图形处理器".into()
    };
    items.push(DeviceItem {
        id: "gpu".into(),
        title: "GPU".into(),
        metric: gpu_metric,
        sub: gpu_sub,
        color: tok::metric_gpu(),
        series: m.gpu.clone(),
        ymax: 100.0,
    });

    // 6. Battery
    let batt_metric = snap
        .battery
        .map(|p| format!("{p}%"))
        .unwrap_or_else(|| "—".into());
    let batt_sub = match m.batt.watts().filter(|w| w.abs() >= 0.05) {
        Some(w) => format!("{} · {:.1} W", if snap.on_battery { "放电" } else { "电源" }, w.abs()),
        None => if snap.on_battery { "电池供电".into() } else { "交流电源".into() },
    };
    items.push(DeviceItem {
        id: "batt".into(),
        title: "电池".into(),
        metric: batt_metric,
        sub: batt_sub,
        color: if snap.on_battery { tok::amber() } else { tok::metric_batt() },
        series: m.batt_hist.clone(),
        ymax: 100.0,
    });

    (items, virtual_nic_count)
}

pub fn view(
    snap: &Snapshot,
    slow: &Arc<Mutex<Slow>>,
    content_width: f32,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let (active_id, tab, from_overview, virtual_nics_expanded) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (
            g.detail_device.clone().unwrap_or_else(|| "cpu".to_string()),
            g.detail_tab.min(1),
            g.detail_from_overview,
            g.virtual_nics_expanded,
        )
    };

    let (devices, virtual_nic_count) = build_device_list(snap, virtual_nics_expanded, &active_id);
    // Argus rail_view.rs::SIDE_DEFAULT = 248px (tightens to 216px on narrow windows)
    let left_w = if content_width < 880.0 { 216.0 } else { 248.0 };

    let slow_back = slow.clone();
    let slow_list = slow.clone();
    let slow_seg = slow.clone();
    let slow_vnic = slow.clone();

    let (header_title, header_model) = resolve_header(snap, &active_id);

    let left_pane = div()
        .id("telemetry-left-scroll")
        .w(px(left_w))
        .h_full()
        .min_h_0()
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(space::SM))
        .pr(px(4.))
        .overflow_y_scrollbar()
        .when(from_overview, |d| {
            d.child(
                div()
                    .id("detail-back-btn")
                    .h(px(32.))
                    .px(px(space::MD))
                    .rounded(px(radius::SM))
                    .flex()
                    .items_center()
                    .gap(px(space::XS))
                    .bg(tok::card())
                    .border_1()
                    .border_color(tok::border())
                    .text_size(px(fs::SUB))
                    .line_height(px(lh::SUB))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(tok::text())
                    .cursor_pointer()
                    .hover(|s| s.bg(tok::card_hover()).border_color(tok::border2()))
                    .active(|s| s.bg(tok::wash_pressed()))
                    .focus_visible(|s| s.border_color(tok::focus_ring()))
                    .tooltip(|w, cx| gpui_kit::component::tooltip::Tooltip::new("返回概览 (Esc)").build(w, cx))
                    .child(Icon::new(IconName::ChevronLeft).size(px(14.)).text_color(tok::muted()))
                    .child("返回概览")
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let mut g = slow_back.lock().unwrap_or_else(|e| e.into_inner());
                        g.detail_from_overview = false;
                        drop(g);
                        tray::PAGE.store(tray::pages::OVERVIEW, Ordering::Relaxed);
                        cx.notify();
                    })),
            )
        })
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .children(devices.into_iter().map(|item| {
                    let selected = item.id == active_id
                        || (active_id.starts_with("disk:")
                            && item.id.starts_with("disk:")
                            && !snap.mon.disks.iter().any(|d| format!("disk:{}", d.index) == active_id)
                            && item.id == "disk:0")
                        || (active_id.starts_with("net:")
                            && item.id.starts_with("net:")
                            && !snap.mon.nics.iter().any(|n| format!("net:{}", n.luid) == active_id)
                            && item.id == "net:0");
                    let target = item.id.clone();
                    let slow_item = slow_list.clone();
                    div()
                        .id(SharedString::from(format!("dev-item-{}", item.id)))
                        .relative()
                        .h(px(58.))
                        .px(px(10.))
                        .rounded(px(radius::CARD))
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .overflow_hidden()
                        .cursor_pointer()
                        .when(selected, |d| {
                            d.bg(tok::card())
                                .border_1()
                                .border_color(tok::border2())
                        })
                        .when(!selected, |d| {
                            d.border_1()
                                .border_color(tok::paper().alpha(0.0))
                                .hover(|s| s.bg(tok::wash_hover()))
                        })
                        .active(|s| s.bg(tok::wash_pressed()))
                        .focus_visible(|s| s.border_color(tok::focus_ring()))
                        .when(selected, |d| {
                            d.child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top(px(10.))
                                    .bottom(px(10.))
                                    .w(px(3.))
                                    .rounded_full()
                                    .bg(item.color),
                            )
                        })
                        .child({
                            let is_batt = item.id == "batt";
                            let ts_series = if is_batt {
                                let end_ms = snap
                                    .mon
                                    .sample_ts
                                    .last()
                                    .copied()
                                    .unwrap_or_else(charts::monotonic_ms);
                                charts::synthetic_series(&item.series, end_ms, 60_000.0)
                            } else {
                                crate::monitor::zip_series(&snap.mon.sample_ts, &item.series)
                            };
                            charts::argus_mini_sparkline(
                                ts_series,
                                item.ymax as f64,
                                item.color,
                                !is_batt,
                            )
                        })
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(6.))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .flex_1()
                                                .min_w_0()
                                                .text_size(px(fs::BODY))
                                                .line_height(px(lh::BODY))
                                                .font_weight(if selected { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                                                .text_color(tok::text())
                                                .truncate()
                                                .child(item.title),
                                        )
                                        .child(
                                            div()
                                                .flex_shrink_0()
                                                .font(ui_font())
                                                .text_size(px(fs::SUB))
                                                .line_height(px(lh::SUB))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(if selected { tok::text() } else { tok::muted() })
                                                .child(item.metric),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(fs::META))
                                        .line_height(px(15.))
                                        .text_color(tok::faint())
                                        .truncate()
                                        .child(item.sub),
                                ),
                        )
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let mut g = slow_item.lock().unwrap_or_else(|e| e.into_inner());
                            g.detail_device = Some(target.clone());
                            cx.notify();
                        }))
                })),
        )
        .when(virtual_nic_count > 0, |d| {
            d.child(
                div()
                    .id("telemetry-toggle-virtual-nics")
                    .h(px(30.))
                    .px(px(space::SM))
                    .rounded(px(radius::SM))
                    .flex()
                    .items_center()
                    .gap(px(space::XS))
                    .text_size(px(fs::META))
                    .line_height(px(lh::META))
                    .text_color(tok::muted())
                    .cursor_pointer()
                    .hover(|s| s.bg(tok::wash_hover()).text_color(tok::text()))
                    .active(|s| s.bg(tok::wash_pressed()))
                    .child(
                        Icon::new(if virtual_nics_expanded {
                            IconName::ChevronUp
                        } else {
                            IconName::ChevronDown
                        })
                        .size(px(12.))
                        .text_color(tok::faint()),
                    )
                    .child(if virtual_nics_expanded {
                        format!("收起虚拟网卡 ({virtual_nic_count})")
                    } else {
                        format!("展开虚拟网卡 ({virtual_nic_count})")
                    })
                    .on_click(cx.listener(move |_, _, _, cx| {
                        let mut g = slow_vnic.lock().unwrap_or_else(|e| e.into_inner());
                        g.virtual_nics_expanded = !virtual_nics_expanded;
                        cx.notify();
                    })),
            )
        })
        .pb(px(space::XXL));

    let detail_body: gpui_kit::AnyElement = if active_id == "cpu" {
        cpu_detail(snap, slow, tab, content_width - left_w, cx).into_any_element()
    } else if active_id == "mem" {
        mem_detail(snap, tab).into_any_element()
    } else if let Some(idx_s) = active_id.strip_prefix("disk:") {
        let idx = idx_s.parse::<u32>().unwrap_or(0);
        disk_detail(snap, idx, tab).into_any_element()
    } else if let Some(luid_s) = active_id.strip_prefix("net:") {
        let luid = luid_s.parse::<u64>().unwrap_or(0);
        net_detail(snap, luid, tab).into_any_element()
    } else if active_id == "gpu" {
        gpu_detail(snap, tab).into_any_element()
    } else {
        batt_detail(snap, tab, cx).into_any_element()
    };

    let right_pane = div()
        .id("telemetry-right-scroll")
        .flex_1()
        .h_full()
        .min_h_0()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .pr(px(4.))
        .pb(px(space::XXL))
        .overflow_y_scrollbar()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::MD))
                .flex_shrink_0()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(fs::PAGE_TITLE))
                        .line_height(px(lh::PAGE_TITLE))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(tok::text())
                        .flex_shrink_0()
                        .child(header_title),
                )
                .child(seg("detail-view-tab", &["概览", "详情"], tab, cx, move |idx, _| {
                    slow_seg.lock().unwrap_or_else(|e| e.into_inner()).detail_tab = idx;
                }))
                .child(div().flex_1())
                .when(!header_model.is_empty(), |d| {
                    d.child(
                        div()
                            .min_w_0()
                            .text_size(px(fs::SUB))
                            .line_height(px(lh::SUB))
                            .text_color(tok::muted())
                            .truncate()
                            .child(header_model),
                    )
                }),
        )
        .child(detail_body);

    div()
        .w_full()
        .flex_1()
        .h_full()
        .min_h_0()
        .flex()
        .items_stretch()
        .gap(px(space::LG))
        .min_w_0()
        .overflow_hidden()
        .child(left_pane)
        .child(right_pane)
}

fn resolve_header(snap: &Snapshot, id: &str) -> (String, String) {
    let m = &snap.mon;
    if id == "cpu" {
        let cid = crate::telemetry::cpu::cpu_identity();
        let model = if !cid.name.is_empty() {
            cid.name.clone()
        } else {
            crate::hwinfo::hw().cpu
        };
        return ("CPU".into(), model);
    }
    if id == "mem" {
        let spec = crate::telemetry::memory::memory_spec();
        let model = spec.spec_line();
        let fallback = if model.is_empty() && m.mem_total_bytes > 0 {
            format!("{:.1} GB 物理内存", m.mem_total_bytes as f64 / 1_073_741_824.0)
        } else {
            model
        };
        return ("内存".into(), fallback);
    }
    if let Some(idx_s) = id.strip_prefix("disk:") {
        let idx = idx_s.parse::<u32>().unwrap_or(0);
        if let Some(d) = m.disks.iter().find(|d| d.index == idx).or_else(|| m.disks.first()) {
            return (d.label.clone(), d.model.clone());
        }
        return ("磁盘".into(), String::new());
    }
    if let Some(luid_s) = id.strip_prefix("net:") {
        let luid = luid_s.parse::<u64>().unwrap_or(0);
        if let Some(n) = m.nics.iter().find(|n| n.luid == luid).or_else(|| m.nics.first()) {
            return (n.alias.clone(), n.description.clone());
        }
        return ("网络".into(), String::new());
    }
    if id == "gpu" {
        return ("GPU".into(), crate::hwinfo::hw().gpu);
    }
    let model = if !m.batt.name.is_empty() {
        if !m.batt.manufacturer.is_empty() {
            format!("{} · {}", m.batt.manufacturer, m.batt.name)
        } else {
            m.batt.name.clone()
        }
    } else {
        "ThinkBook 电池".into()
    };
    ("电池".into(), model)
}

fn cpu_detail(
    snap: &Snapshot,
    slow: &Arc<Mutex<Slow>>,
    tab: usize,
    right_w: f32,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let m = &snap.mon;
    let cid = crate::telemetry::cpu::cpu_identity();
    let tp = &m.thermal_power;

    if tab == 1 {
        let slow_auth = slow.clone();
        let vid_str = if tp.core_vid_v.is_finite() {
            format!("{:.3} V", tp.core_vid_v)
        } else {
            "—".into()
        };
        let tj_str = if tp.tjmax_c.is_finite() {
            format!("{:.0} °C", tp.tjmax_c)
        } else {
            "—".into()
        };
        let pl1_str = if tp.pl1_w.is_finite() && tp.pl1_w > 0.0 {
            format!("{:.1} W", tp.pl1_w)
        } else {
            "—".into()
        };
        let base_str = if cid.base_mhz > 0 {
            format!("{:.2} GHz", cid.base_mhz as f64 / 1000.0)
        } else {
            "—".into()
        };
        let cores_str = format!("{} 物理 / {} 逻辑", cid.physical_cores, cid.logical_cores);

        return div()
            .flex()
            .flex_col()
            .gap(px(space::MD))
            .child(
                card_box()
                    .child(card_title_row("处理器信息", div()))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(kv_row("型号", if cid.name.is_empty() { "—".into() } else { cid.name.clone() }))
                            .child(kv_row("厂商", if cid.vendor.is_empty() { "—".into() } else { cid.vendor.clone() }))
                            .child(kv_row("架构标识", cid.family_model_stepping()))
                            .child(kv_row("微码版本", cid.microcode_str()))
                            .child(kv_row("基础频率", base_str))
                            .child(kv_row("核心规模", cores_str))
                            .child(kv_row("缓存拓扑", cid.cache_summary()))
                            .child(kv_row("混合架构", if cid.hybrid { "支持 (P/E 核心)" } else { "标准对称" }.into()))
                            .child(kv_row("硬件虚拟化", if cid.virtualization { "支持" } else { "—" }.into())),
                    ),
            )
            .child(
                card_box()
                    .child(card_title_row(
                        "指令集扩展",
                        div()
                            .text_size(px(fs::SUB))
                            .line_height(px(lh::SUB))
                            .text_color(tok::faint())
                            .child(format!("{} 项", cid.instructions.len())),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_wrap()
                            .gap(px(6.))
                            .children(cid.instructions.iter().map(|&inst| pill_tag(inst))),
                    ),
            )
            .child(
                card_box()
                    .child(card_title_row(
                        "内部传感器 (PawnIO)",
                        status_badge(
                            m.pawnio_status.label(),
                            if m.pawnio_status == PawnIoStatus::Active {
                                tok::green()
                            } else {
                                tok::amber()
                            },
                        ),
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(kv_row("核心电压 (VID)", vid_str))
                            .child(kv_row("TjMax 阈值", tj_str))
                            .child(kv_row("PL1 功耗墙", pl1_str))
                            .child(kv_row("传感器状态", m.pawnio_status.label().into())),
                    )
                    .when(m.pawnio_status != PawnIoStatus::Active, |d| {
                        d.child(pawnio_enable_banner(m.pawnio_status, slow_auth, cx))
                    }),
            );
    }

    let cur_cpu = m
        .cpu
        .last()
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| format!("{v:.0}%"))
        .unwrap_or_else(|| "—".into());
    let freq_str = if m.cpu_freq_ghz.is_finite() && m.cpu_freq_ghz > 0.0 {
        format!("{:.2} GHz", m.cpu_freq_ghz)
    } else {
        "—".into()
    };
    let temp_str = if m.temp_c.is_finite() {
        format!("{:.0} °C", m.temp_c)
    } else {
        "—".into()
    };
    let power_str = if m.cpu_power_w.is_finite() {
        format!("{:.1} W", m.cpu_power_w)
    } else {
        "—".into()
    };

    let temp_range = if tp.temp_min.is_finite() && tp.temp_max.is_finite() {
        format!("60s 范围 {:.0}–{:.0} °C", tp.temp_min, tp.temp_max)
    } else {
        "60s 范围 —".into()
    };
    let power_range = if tp.power_min.is_finite() && tp.power_max.is_finite() {
        format!("60s 范围 {:.1}–{:.1} W", tp.power_min, tp.power_max)
    } else {
        "60s 范围 —".into()
    };
    let power_ymax = if tp.pl1_w.is_finite() && tp.pl1_w > 15.0 {
        (tp.pl1_w * 1.15).ceil()
    } else {
        tp.power_max
            .is_finite()
            .then_some((tp.power_max * 1.25).max(30.0))
            .unwrap_or(65.0)
    };
    let temp_ymax = if tp.tjmax_c.is_finite() && tp.tjmax_c >= 85.0 {
        tp.tjmax_c
    } else {
        100.0
    };
    let dual_cols = if right_w < 640.0 { 1 } else { 2 };
    let slow_auth = slow.clone();

    div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(
            card_box()
                .child(card_title_row(
                    "总利用率",
                    div()
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::faint())
                        .child("0–100% · 60s"),
                ))
                .child(charts::argus_detail_chart(
                    crate::monitor::zip_series(&m.sample_ts, &m.cpu),
                    None,
                    0.0,
                    100.0,
                    tok::metric_cpu(),
                    136.0,
                    "100%".into(),
                    "60 秒前",
                    "现在",
                    true,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(space::SM))
                        .child(
                            div()
                                .grid()
                                .grid_cols(4)
                                .gap(px(space::MD))
                                .pt(px(4.))
                                .child(stat_cell("利用率", cur_cpu, Some(tok::metric_cpu())))
                                .child(stat_cell("实时频率", freq_str, None))
                                .child(stat_cell("封装温度", temp_str, None))
                                .child(stat_cell("封装功耗", power_str, None)),
                        )
                        .when(m.p_core_avg_ghz.is_some() || m.e_core_avg_ghz.is_some(), |d| {
                            let p_str = m
                                .p_core_avg_ghz
                                .map(|g| format!("{g:.2} GHz"))
                                .unwrap_or_else(|| "—".into());
                            let e_str = m
                                .e_core_avg_ghz
                                .map(|g| format!("{g:.2} GHz"))
                                .unwrap_or_else(|| "—".into());
                            d.child(
                                div()
                                    .grid()
                                    .grid_cols(2)
                                    .gap(px(space::MD))
                                    .pt(px(6.))
                                    .border_t_1()
                                    .border_color(tok::border())
                                    .child(stat_cell("性能核均频 (P-Core)", p_str, None))
                                    .child(stat_cell("能效核均频 (E-Core)", e_str, None)),
                            )
                        }),
                ),
        )
        .child(
            card_box()
                .child(card_title_row(
                    "温度与功耗",
                    status_badge(
                        m.pawnio_status.label(),
                        if m.pawnio_status == PawnIoStatus::Active {
                            tok::green()
                        } else {
                            tok::amber()
                        },
                    ),
                ))
                .when(m.pawnio_status != PawnIoStatus::Active, |d| {
                    d.child(pawnio_enable_banner(m.pawnio_status, slow_auth, cx))
                })
                .when(m.pawnio_status == PawnIoStatus::Active, |d| {
                    d.child(
                        div()
                            .grid()
                            .grid_cols(dual_cols)
                            .gap(px(space::MD))
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .p(px(space::MD))
                                    .rounded(px(radius::SM))
                                    .bg(tok::panel2())
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(status_dot(tok::amber()))
                                            .child(
                                                div()
                                                    .text_size(px(fs::SUB))
                                                    .line_height(px(lh::SUB))
                                                    .text_color(tok::text())
                                                    .child("封装温度"),
                                            )
                                            .child(div().flex_1())
                                            .child(
                                                div()
                                                    .text_size(px(fs::META))
                                                    .line_height(px(lh::META))
                                                    .text_color(tok::faint())
                                                    .child(temp_range),
                                            ),
                                    )
                                    .child(charts::argus_detail_chart(
                                        crate::monitor::zip_series(&m.sample_ts, &tp.temp_hist),
                                        None,
                                        25.0,
                                        temp_ymax as f64,
                                        tok::amber(),
                                        84.0,
                                        format!("{:.0} °C", temp_ymax),
                                        "60 秒前",
                                        "现在",
                                        true,
                                    )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .p(px(space::MD))
                                    .rounded(px(radius::SM))
                                    .bg(tok::panel2())
                                    .child(
                                        div()
                                            .flex()
                                            .items_center()
                                            .gap(px(6.))
                                            .child(status_dot(tok::metric_cpu()))
                                            .child(
                                                div()
                                                    .text_size(px(fs::SUB))
                                                    .line_height(px(lh::SUB))
                                                    .text_color(tok::text())
                                                    .child("封装功耗"),
                                            )
                                            .child(div().flex_1())
                                            .child(
                                                div()
                                                    .text_size(px(fs::META))
                                                    .line_height(px(lh::META))
                                                    .text_color(tok::faint())
                                                    .child(power_range),
                                            ),
                                    )
                                    .child(charts::argus_detail_chart(
                                        crate::monitor::zip_series(&m.sample_ts, &tp.power_hist),
                                        None,
                                        0.0,
                                        power_ymax as f64,
                                        tok::metric_cpu(),
                                        84.0,
                                        format!("{:.0} W", power_ymax),
                                        "60 秒前",
                                        "现在",
                                        true,
                                    )),
                            ),
                    )
                }),
        )
        .when(!m.cores.is_empty(), |d| {
            d.child(
                card_box()
                    .child(card_title_row(
                        "核心负载分布",
                        div()
                            .text_size(px(fs::SUB))
                            .line_height(px(lh::SUB))
                            .text_color(tok::faint())
                            .child(format!("{} 逻辑线程", m.cores.len())),
                    ))
                    .child(super::overview::per_core_bars_pub(&m.cores, m.core_kinds)),
            )
        })
        .child(sensor_history_curve_card(slow, cx))
}

fn sensor_history_curve_card(
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    use crate::telemetry::recorder::{self, RecordMetric};
    let rec_on = recorder::is_enabled();
    let (open, metric_idx) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (g.record_curve_open, g.record_curve_metric.min(RecordMetric::ALL.len() - 1))
    };
    let metric = RecordMetric::ALL[metric_idx];
    let sl_tog = slow.clone();
    let sl_seg = slow.clone();
    let series = if open {
        recorder::read_recent_series(metric, 120)
    } else {
        Vec::new()
    };
    let ymax = series
        .iter()
        .copied()
        .filter(|v| v.is_finite())
        .fold(10.0f32, f32::max)
        * 1.15;

    card_box()
        .child(card_title_row(
            "历史记录曲线（CSV）",
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .child(status_badge(
                    if rec_on { "记录中" } else { "未开启" },
                    if rec_on { tok::green() } else { tok::muted() },
                ))
                .child(
                    div()
                        .id("detail-curve-toggle")
                        .h(px(24.))
                        .px(px(space::SM))
                        .rounded(px(radius::XS))
                        .bg(tok::inset())
                        .border_1()
                        .border_color(tok::border())
                        .flex()
                        .items_center()
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(tok::text())
                        .cursor_pointer()
                        .child(if open { "收起曲线" } else { "查看曲线" })
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let mut g = sl_tog.lock().unwrap_or_else(|e| e.into_inner());
                            g.record_curve_open = !open;
                            cx.notify();
                        })),
                ),
        ))
        .when(open, |d| {
            let labels: [&str; 7] = [
                "CPU%", "温度", "功耗", "内存%", "GPU%", "电池W", "网络",
            ];
            let end_ms = charts::monotonic_ms();
            d.child(seg("detail-rec-metric", &labels, metric_idx, cx, move |i, _| {
                sl_seg.lock().unwrap_or_else(|e| e.into_inner()).record_curve_metric = i;
            }))
            .child(if series.len() >= 2 {
                charts::argus_detail_chart(
                    charts::synthetic_series(&series, end_ms, 1_000.0),
                    None,
                    0.0,
                    ymax as f64,
                    tok::accent(),
                    112.0,
                    format!("{:.1} {}", ymax, metric.unit()),
                    "较早",
                    "最新",
                    false,
                )
                .into_any_element()
            } else {
                div()
                    .text_size(px(fs::SUB))
                    .line_height(px(lh::SUB))
                    .text_color(tok::faint())
                    .child("暂无足够的 CSV 记录点，请在「设置 → 采样与数据」开启传感器记录后稍候。")
                    .into_any_element()
            })
        })
}

fn pawnio_enable_banner(
    status: PawnIoStatus,
    slow: Arc<Mutex<Slow>>,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let msg = match status {
        PawnIoStatus::NeedsAuth => {
            "PawnIO 驱动已安装但当前未授权，温度、封装功耗与核心电压显示为 —。"
        }
        PawnIoStatus::NotInstalled => {
            "未检测到 PawnIO 驱动，温度、封装功耗与核心电压显示为 —。"
        }
        PawnIoStatus::Error => {
            "传感器读取异常已自动停用，温度、功耗与电压显示为 —。"
        }
        PawnIoStatus::Active => "",
    };
    div()
        .flex()
        .items_center()
        .gap(px(space::MD))
        .p(px(space::MD))
        .rounded(px(radius::SM))
        .bg(tok::panel2())
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(fs::SUB))
                .line_height(px(lh::SUB))
                .text_color(tok::muted())
                .child(msg),
        )
        .child(
            div()
                .id("detail-enable-pawnio")
                .h(px(28.))
                .px(px(space::MD))
                .rounded(px(radius::SM))
                .bg(tok::accent_fill())
                .border_1()
                .border_color(tok::accent_fill())
                .text_size(px(fs::SUB))
                .line_height(px(lh::SUB))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tok::on_accent())
                .flex()
                .items_center()
                .flex_shrink_0()
                .cursor_pointer()
                .hover(|s| s.bg(tok::accent_fill().alpha(0.88)))
                .active(|s| s.bg(tok::accent_fill().alpha(0.78)))
                .focus_visible(|s| s.border_color(tok::focus_ring()))
                .child("启用传感器")
                .on_click(cx.listener(move |_, _, _, cx| {
                    slow.lock().unwrap_or_else(|e| e.into_inner()).sensor_modal = true;
                    cx.notify();
                })),
        )
}

fn mem_detail(snap: &Snapshot, tab: usize) -> impl IntoElement {
    let m = &snap.mon;
    let spec = crate::telemetry::memory::memory_spec();

    if tab == 1 {
        let slots_str = if spec.slots_total > 0 {
            format!("{} / {}", spec.slots_used, spec.slots_total)
        } else {
            "—".into()
        };
        return div()
            .flex()
            .flex_col()
            .gap(px(space::MD))
            .child(
                card_box()
                    .child(card_title_row("SMBIOS 内存规格", div()))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(kv_row(
                                "总安装容量",
                                if spec.installed_bytes > 0 {
                                    fmt_bytes(spec.installed_bytes)
                                } else if m.mem_total_bytes > 0 {
                                    fmt_bytes(m.mem_total_bytes)
                                } else {
                                    "—".into()
                                },
                            ))
                            .child(kv_row("内存类型", spec.kind.clone().unwrap_or_else(|| "—".into())))
                            .child(kv_row(
                                "运行速率",
                                spec.speed_mts
                                    .map(|s| format!("{s} MT/s"))
                                    .unwrap_or_else(|| "—".into()),
                            ))
                            .child(kv_row("封装形态", spec.form_factor.clone().unwrap_or_else(|| "—".into())))
                            .child(kv_row("已用插槽", slots_str)),
                    ),
            )
            .when(!spec.slots.is_empty(), |d| {
                d.child(
                    card_box()
                        .child(card_title_row("插槽明细", div()))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .children(spec.slots.iter().enumerate().map(|(i, s)| {
                                    let lbl = s
                                        .locator
                                        .clone()
                                        .unwrap_or_else(|| format!("插槽 {}", i + 1));
                                    let val = if s.populated {
                                        let cap = s.capacity_bytes.map(fmt_bytes).unwrap_or_else(|| "—".into());
                                        let spd = s
                                            .configured_speed_mts
                                            .or(s.speed_mts)
                                            .map(|v| format!(" · {v} MT/s"))
                                            .unwrap_or_default();
                                        let mfr = s
                                            .manufacturer
                                            .as_deref()
                                            .filter(|x| !x.is_empty())
                                            .map(|x| format!(" · {x}"))
                                            .unwrap_or_default();
                                        format!("{cap}{spd}{mfr}")
                                    } else {
                                        "空闲".into()
                                    };
                                    kv_row(&lbl, val)
                                })),
                        ),
                )
            });
    }

    let pct = m
        .mem
        .last()
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| format!("{v:.0}%"))
        .unwrap_or_else(|| "—".into());
    let used = if m.mem_used_bytes > 0 {
        fmt_bytes(m.mem_used_bytes)
    } else {
        "—".into()
    };
    let total = if m.mem_total_bytes > 0 {
        fmt_bytes(m.mem_total_bytes)
    } else {
        "—".into()
    };
    let avail = if m.mem_total_bytes >= m.mem_used_bytes && m.mem_total_bytes > 0 {
        fmt_bytes(m.mem_total_bytes - m.mem_used_bytes)
    } else {
        "—".into()
    };
    let procs = crate::procs::latest().mem;

    div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(
            card_box()
                .child(card_title_row(
                    "物理内存占用",
                    div()
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::faint())
                        .child("0–100% · 60s"),
                ))
                .child(charts::argus_detail_chart(
                    crate::monitor::zip_series(&m.sample_ts, &m.mem),
                    None,
                    0.0,
                    100.0,
                    tok::metric_mem(),
                    136.0,
                    "100%".into(),
                    "60 秒前",
                    "现在",
                    true,
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(space::SM))
                        .child(
                            div()
                                .grid()
                                .grid_cols(4)
                                .gap(px(space::MD))
                                .pt(px(4.))
                                .child(stat_cell("已用内存", used, Some(tok::metric_mem())))
                                .child(stat_cell("可用内存", avail, None))
                                .child(stat_cell("物理总计", total, None))
                                .child(stat_cell("占用率", pct, None)),
                        )
                        .when(m.mem_commit_limit_bytes > 0, |d| {
                            d.child(
                                div()
                                    .pt(px(6.))
                                    .border_t_1()
                                    .border_color(tok::border())
                                    .child(stat_cell(
                                        "已提交内存（含页面文件）",
                                        format!(
                                            "{} / {}",
                                            fmt_bytes(m.mem_commit_bytes),
                                            fmt_bytes(m.mem_commit_limit_bytes)
                                        ),
                                        None,
                                    )),
                            )
                        }),
                ),
        )
        .child(
            card_box()
                .child(card_title_row(
                    "高内存进程",
                    div()
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::faint())
                        .child("按工作集排序"),
                ))
                .when(procs.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(fs::SUB))
                            .line_height(px(lh::SUB))
                            .text_color(tok::faint())
                            .child("正在采样进程列表…"),
                    )
                })
                .when(!procs.is_empty(), |d| {
                    d.child(
                        div()
                            .flex()
                            .flex_col()
                            .children(procs.iter().take(8).map(|p| {
                                let mb = if p.ws_mb >= 1024.0 {
                                    format!("{:.2} GB", p.ws_mb / 1024.0)
                                } else {
                                    format!("{:.0} MB", p.ws_mb)
                                };
                                let label = if p.name.eq_ignore_ascii_case("Memory Compression") {
                                    "内存压缩（系统）"
                                } else {
                                    p.name.as_str()
                                };
                                kv_row(label, mb)
                            })),
                    )
                }),
        )
}

fn disk_detail(snap: &Snapshot, idx: u32, tab: usize) -> impl IntoElement {
    let m = &snap.mon;
    let disk = m
        .disks
        .iter()
        .find(|d| d.index == idx)
        .or_else(|| m.disks.first());

    let Some(d) = disk else {
        return div().flex().flex_col().gap(px(space::MD)).child(
            card_box()
                .child(card_title_row("磁盘", div()))
                .child(
                    div()
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::faint())
                        .child("正在等待物理磁盘采样…"),
                ),
        );
    };

    if tab == 1 {
        let media = match d.is_ssd {
            Some(true) => "固态硬盘 (SSD)",
            Some(false) => "机械硬盘 (HDD)",
            None => "—",
        };
        let letters = if d.letters.is_empty() {
            "—".into()
        } else {
            d.letters.join(", ")
        };
        let used_pct = if d.total_bytes > 0 {
            format!(
                "{} / {} ({:.0}%)",
                fmt_bytes(d.used_bytes),
                fmt_bytes(d.total_bytes),
                d.used_bytes as f64 / d.total_bytes as f64 * 100.0
            )
        } else {
            "—".into()
        };
        return div()
            .flex()
            .flex_col()
            .gap(px(space::MD))
            .child(
                card_box()
                    .child(card_title_row("磁盘硬件信息", div()))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(kv_row("物理设备", format!("PhysicalDrive{}", d.index)))
                            .child(kv_row("型号", if d.model.is_empty() { "—".into() } else { d.model.clone() }))
                            .child(kv_row("总线协议", d.bus.into()))
                            .child(kv_row("介质类型", media.into()))
                            .child(kv_row("挂载卷标", letters))
                            .child(kv_row("容量占用", used_pct)),
                    ),
            )
            .child(
                card_box()
                    .child(card_title_row("SMART / 健康信息", div()))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(kv_row("当前温度", d.temp_c.map(|t| format!("{t:.0} °C")).unwrap_or_else(|| "—".into())))
                            .child(kv_row("剩余寿命", d.remaining_life_pct.map(|p| format!("{p}%")).unwrap_or_else(|| "—".into())))
                            .child(kv_row("可用备用块", d.available_spare_pct.map(|p| format!("{p}%")).unwrap_or_else(|| "—".into())))
                            .child(kv_row("累计通电", d.power_on_hours.map(|h| format!("{h} 小时")).unwrap_or_else(|| "—".into()))),
                    ),
            );
    }

    let ymax = adaptive_rate_ymax(&d.rw_hist, 1024.0 * 1024.0);
    let active_str = if d.active_pct.is_finite() {
        format!("{:.0}%", d.active_pct)
    } else {
        "—".into()
    };
    let cap_str = if d.total_bytes > 0 {
        format!("{} / {}", fmt_bytes(d.used_bytes), fmt_bytes(d.total_bytes))
    } else {
        "—".into()
    };

    div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(
            card_box()
                .child(card_title_row(
                    "吞吐速率",
                    div()
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::faint())
                        .child(format!("上限 {} · 60s", fmt_rate_ceiling(ymax))),
                ))
                .child(charts::argus_detail_chart(
                    crate::monitor::zip_series(&m.sample_ts, &d.rw_hist),
                    Some((
                        crate::monitor::zip_series(&m.sample_ts, &d.write_hist),
                        tok::amber(),
                    )),
                    0.0,
                    ymax as f64,
                    tok::metric_disk(),
                    136.0,
                    fmt_rate_ceiling(ymax),
                    "60 秒前",
                    "现在",
                    true,
                ))
                .child(
                    div()
                        .grid()
                        .grid_cols(4)
                        .gap(px(space::MD))
                        .pt(px(4.))
                        .child(stat_cell("读取", fmt_rate(d.read_bps), Some(tok::metric_disk())))
                        .child(stat_cell("写入", fmt_rate(d.write_bps), None))
                        .child(stat_cell("活动时间", active_str, None))
                        .child(stat_cell("容量占用", cap_str, None)),
                ),
        )
        .child(
            card_box()
                .child(card_title_row("温度与健康", div()))
                .child(
                    div()
                        .grid()
                        .grid_cols(4)
                        .gap(px(space::MD))
                        .child(stat_cell(
                            "磁盘温度",
                            d.temp_c.map(|t| format!("{t:.0} °C")).unwrap_or_else(|| "—".into()),
                            None,
                        ))
                        .child(stat_cell(
                            "剩余寿命",
                            d.remaining_life_pct.map(|p| format!("{p}%")).unwrap_or_else(|| "—".into()),
                            None,
                        ))
                        .child(stat_cell(
                            "备用空间",
                            d.available_spare_pct.map(|p| format!("{p}%")).unwrap_or_else(|| "—".into()),
                            None,
                        ))
                        .child(stat_cell(
                            "通电时长",
                            d.power_on_hours.map(|h| format!("{h} h")).unwrap_or_else(|| "—".into()),
                            None,
                        )),
                ),
        )
}

fn net_detail(snap: &Snapshot, luid: u64, tab: usize) -> impl IntoElement {
    let m = &snap.mon;
    let nic = m
        .nics
        .iter()
        .find(|n| n.luid == luid)
        .or_else(|| m.nics.first());

    let Some(n) = nic else {
        return div().flex().flex_col().gap(px(space::MD)).child(
            card_box()
                .child(card_title_row("网络接口", div()))
                .child(
                    div()
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::faint())
                        .child("正在等待网络接口采样…"),
                ),
        );
    };

    let kind_lbl = match n.kind {
        "wifi" => "无线局域网 (WLAN)",
        "ethernet" => "有线以太网",
        _ => "虚拟 / 隧道网卡",
    };

    if tab == 1 {
        return div().flex().flex_col().gap(px(space::MD)).child(
            card_box()
                .child(card_title_row("接口信息", div()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(kv_row("接口别名", n.alias.clone()))
                        .child(kv_row("适配器描述", n.description.clone()))
                        .child(kv_row("接口类型", kind_lbl.into()))
                        .child(kv_row("链路速率", fmt_link_speed(n.link_speed_bps)))
                        .child(kv_row("MAC 地址", if n.mac.is_empty() { "—".into() } else { n.mac.clone() })),
                ),
        );
    }

    let ymax = adaptive_rate_ymax(&n.total_hist, 64.0 * 1024.0);
    let rx_ymax = adaptive_rate_ymax(&n.rx_hist, 64.0 * 1024.0);
    let tx_ymax = adaptive_rate_ymax(&n.tx_hist, 64.0 * 1024.0);

    div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(
            card_box()
                .child(card_title_row(
                    "实时吞吐",
                    div()
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::faint())
                        .child(format!("上限 {} · 60s", fmt_rate_ceiling(ymax))),
                ))
                .child(charts::argus_detail_chart(
                    crate::monitor::zip_series(&m.sample_ts, &n.total_hist),
                    Some((
                        crate::monitor::zip_series(&m.sample_ts, &n.tx_hist),
                        tok::metric_cpu(),
                    )),
                    0.0,
                    ymax as f64,
                    tok::metric_net(),
                    136.0,
                    fmt_rate_ceiling(ymax),
                    "60 秒前",
                    "现在",
                    true,
                ))
                .child(
                    div()
                        .grid()
                        .grid_cols(4)
                        .gap(px(space::MD))
                        .pt(px(4.))
                        .child(stat_cell("接收 ↓", fmt_rate(n.rx_bps), Some(tok::metric_net())))
                        .child(stat_cell("发送 ↑", fmt_rate(n.tx_bps), None))
                        .child(stat_cell("链路速率", fmt_link_speed(n.link_speed_bps), None))
                        .child(stat_cell("类型", kind_lbl.into(), None)),
                ),
        )
        .child(
            div()
                .grid()
                .grid_cols(2)
                .gap(px(space::MD))
                .child(
                    card_box()
                        .child(card_title_row(
                            "下行接收",
                            div()
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::faint())
                                .child(fmt_rate_ceiling(rx_ymax)),
                        ))
                        .child(charts::argus_detail_chart(
                            crate::monitor::zip_series(&m.sample_ts, &n.rx_hist),
                            None,
                            0.0,
                            rx_ymax as f64,
                            tok::metric_net(),
                            76.0,
                            fmt_rate_ceiling(rx_ymax),
                            "60 秒前",
                            "现在",
                            true,
                        )),
                )
                .child(
                    card_box()
                        .child(card_title_row(
                            "上行发送",
                            div()
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::faint())
                                .child(fmt_rate_ceiling(tx_ymax)),
                        ))
                        .child(charts::argus_detail_chart(
                            crate::monitor::zip_series(&m.sample_ts, &n.tx_hist),
                            None,
                            0.0,
                            tx_ymax as f64,
                            tok::metric_cpu(),
                            76.0,
                            fmt_rate_ceiling(tx_ymax),
                            "60 秒前",
                            "现在",
                            true,
                        )),
                ),
        )
}

fn gpu_detail(snap: &Snapshot, tab: usize) -> impl IntoElement {
    let m = &snap.mon;
    let model = crate::hwinfo::hw().gpu;
    let util_str = m
        .gpu
        .last()
        .copied()
        .filter(|v| v.is_finite())
        .map(|v| format!("{v:.0}%"))
        .unwrap_or_else(|| "—".into());
    let vram_str = if m.gpu_ded_mb.is_finite() {
        if m.gpu_ded_mb >= 1024.0 {
            format!("{:.2} GB", m.gpu_ded_mb / 1024.0)
        } else {
            format!("{:.0} MB", m.gpu_ded_mb)
        }
    } else {
        "—".into()
    };
    let temp_str = m
        .gpu_extra
        .temp_c
        .map(|t| format!("{t:.0} °C"))
        .unwrap_or_else(|| "—".into());
    let power_str = m
        .gpu_extra
        .power_w
        .map(|w| format!("{w:.1} W"))
        .unwrap_or_else(|| "—".into());
    let clk_str = m
        .gpu_extra
        .clock_mhz
        .map(|c| format!("{c} MHz"))
        .unwrap_or_else(|| "—".into());
    let top_proc_str = m
        .gpu_top_proc
        .as_ref()
        .map(|(name, pct)| format!("{name} ({pct:.0}%)"))
        .unwrap_or_else(|| "—".into());

    if tab == 1 {
        return div().flex().flex_col().gap(px(space::MD)).child(
            card_box()
                .child(card_title_row("图形处理器信息", div()))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(kv_row("型号", if model.is_empty() { "—".into() } else { model.to_string() }))
                        .child(kv_row("占用最高进程", top_proc_str))
                        .child(kv_row("专用显存占用", vram_str))
                        .child(kv_row("核心频率", clk_str))
                        .child(kv_row("GPU 温度", temp_str))
                        .child(kv_row("GPU 功耗", power_str)),
                ),
        );
    }

    div().flex().flex_col().gap(px(space::MD)).child(
        card_box()
            .child(card_title_row(
                "引擎利用率",
                div()
                    .text_size(px(fs::SUB))
                    .line_height(px(lh::SUB))
                    .text_color(tok::faint())
                    .child("0–100% · 60s"),
            ))
            .child(charts::argus_detail_chart(
                crate::monitor::zip_series(&m.sample_ts, &m.gpu),
                None,
                0.0,
                100.0,
                tok::metric_gpu(),
                136.0,
                "100%".into(),
                "60 秒前",
                "现在",
                true,
            ))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(space::SM))
                    .child(
                        div()
                            .grid()
                            .grid_cols(4)
                            .gap(px(space::MD))
                            .pt(px(4.))
                            .child(stat_cell("利用率", util_str, Some(tok::metric_gpu())))
                            .child(stat_cell("专用显存", vram_str, None))
                            .child(stat_cell("温度", temp_str, None))
                            .child(stat_cell("功耗", power_str, None)),
                    )
                    .when(m.gpu_top_proc.is_some(), |d| {
                        d.child(
                            div()
                                .pt(px(6.))
                                .border_t_1()
                                .border_color(tok::border())
                                .child(stat_cell("占用最高进程", top_proc_str, None)),
                        )
                    }),
            ),
    )
}

fn batt_detail(snap: &Snapshot, tab: usize, cx: &mut Context<super::BarqApp>) -> impl IntoElement {
    let m = &snap.mon;
    let b = &m.batt;
    let pct_str = snap
        .battery
        .map(|p| format!("{p}%"))
        .unwrap_or_else(|| "—".into());
    let state_str = if b.is_charging() {
        "充电中"
    } else if b.is_discharging() || snap.on_battery {
        "电池放电"
    } else if b.is_power_online() {
        "交流电源"
    } else {
        "—"
    };
    let rate_str = match b.watts() {
        Some(w) if w.abs() >= 0.05 => {
            if w > 0.0 {
                format!("+{w:.1} W")
            } else {
                format!("{w:.1} W")
            }
        }
        _ => "—".into(),
    };
    let limit_str = match snap.charge.as_str() {
        "conservation" => "80% 养护",
        "rapid" => "快充",
        "normal" => "100% 常规",
        _ => "—",
    };
    let health_str = b
        .health_pct()
        .map(|h| format!("{h:.1}%"))
        .unwrap_or_else(|| "—".into());
    let design_str = b
        .designed_mwh
        .map(|v| format!("{:.2} Wh", v as f64 / 1000.0))
        .unwrap_or_else(|| "—".into());
    let full_str = b
        .full_mwh
        .map(|v| format!("{:.2} Wh", v as f64 / 1000.0))
        .unwrap_or_else(|| "—".into());
    let rem_str = b
        .remaining_mwh
        .map(|v| format!("{:.2} Wh", v as f64 / 1000.0))
        .unwrap_or_else(|| "—".into());
    let cycles_str = b
        .cycle_count
        .map(|c| format!("{c} 次"))
        .unwrap_or_else(|| "—".into());
    let volt_str = b
        .voltage_mv
        .map(|v| format!("{:.2} V", v as f64 / 1000.0))
        .unwrap_or_else(|| "—".into());

    if tab == 1 {
        return div().flex().flex_col().gap(px(space::MD)).child(
            card_box()
                .child(card_title_row(
                    "电池硬件信息",
                    div()
                        .id("detail-goto-power")
                        .h(px(28.))
                        .px(px(space::MD))
                        .rounded(px(radius::SM))
                        .bg(tok::panel2())
                        .border_1()
                        .border_color(tok::border())
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::text())
                        .flex()
                        .items_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(tok::wash_hover()))
                        .active(|s| s.bg(tok::wash_pressed()))
                        .focus_visible(|s| s.border_color(tok::focus_ring()))
                        .child("前往电源设置 →")
                        .on_click(cx.listener(|_, _, _, cx| {
                            tray::PAGE.store(tray::pages::POWER, Ordering::Relaxed);
                            cx.notify();
                        })),
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .child(kv_row("电池名称", if b.name.is_empty() { "—".into() } else { b.name.clone() }))
                        .child(kv_row("制造商", if b.manufacturer.is_empty() { "—".into() } else { b.manufacturer.clone() }))
                        .child(kv_row("化学类型", if b.chemistry.is_empty() { "—".into() } else { b.chemistry.clone() }))
                        .child(kv_row("设计容量", design_str))
                        .child(kv_row("满充容量", full_str))
                        .child(kv_row("当前剩余", rem_str))
                        .child(kv_row("健康度", health_str))
                        .child(kv_row("循环次数", cycles_str))
                        .child(kv_row("当前电压", volt_str))
                        .child(kv_row("电池温度", b.temp_c.map(|c| format!("{c:.1} °C")).unwrap_or_else(|| "—".into())))
                        .child(kv_row("本次最小 / 最大功率", match (m.batt_min_w, m.batt_max_w) {
                            (Some(lo), Some(hi)) => format!("{lo:+.1} W / {hi:+.1} W"),
                            _ => "—".into(),
                        }))
                        .child(kv_row("出厂日期", b.manufacture_date.clone().unwrap_or_else(|| "—".into())))
                        .child(kv_row("充电模式", limit_str.into())),
                ),
        );
    }

    let line_col = if snap.on_battery {
        tok::amber()
    } else {
        tok::metric_batt()
    };

    div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(
            card_box()
                .child(card_title_row(
                    "电量趋势",
                    div()
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::faint())
                        .child("0–100% · 24h"),
                ))
                .child({
                    let end_ms = m.sample_ts.last().copied().unwrap_or_else(charts::monotonic_ms);
                    charts::argus_detail_chart(
                        charts::synthetic_series(&m.batt_hist, end_ms, 60_000.0),
                        None,
                        0.0,
                        100.0,
                        line_col,
                        136.0,
                        "100%".into(),
                        "24 小时前",
                        "现在",
                        false,
                    )
                })
                .child(
                    div()
                        .grid()
                        .grid_cols(4)
                        .gap(px(space::MD))
                        .pt(px(4.))
                        .child(stat_cell("当前电量", pct_str, Some(line_col)))
                        .child(stat_cell("供电状态", state_str.into(), None))
                        .child(stat_cell("充放电功率", rate_str, None))
                        .child(stat_cell("充电上限", limit_str.into(), None)),
                ),
        )
        .child(
            card_box()
                .child(card_title_row("健康与规格", div()))
                .child(
                    div()
                        .grid()
                        .grid_cols(4)
                        .gap(px(space::MD))
                        .child(stat_cell("健康度", health_str, None))
                        .child(stat_cell("满充 / 设计", format!("{full_str} / {design_str}"), None))
                        .child(stat_cell("循环次数", cycles_str, None))
                        .child(stat_cell("实时电压", volt_str, None)),
                ),
        )
}
