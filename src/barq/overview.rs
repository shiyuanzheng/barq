//! Overview page: WARN banner, mode cards, six telemetry cards (AreaChart
//! sparklines with gradient fill), per-core bars, quick toggles.
//! All data from real sampler; unreadable sensors render "—".
//! Visual QA: 4px grid, equal card heights, chart grid+ticks, desaturated status.
use super::actions;
use super::state::*;
use super::theme::{mono_font, tok};
use super::widgets::{chart_x_label, help_icon, keycap, status_badge};
use crate::{events, settings, tray};
use gpui_kit::{
    ClickEvent, Context, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled,
    Window, div, linear_color_stop, linear_gradient, prelude::*, px, relative,
};
use gpui_kit::component::{
    Icon,
    chart::AreaChart,
    switch::Switch,
};
use gpui_kit::assets::IconName;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Per-mode measured PL1 cache (watts). Filled from real MSR reads.
static PL1_CACHE: Mutex<[f32; 4]> = Mutex::new([f32::NAN; 4]);

fn mode_idx(m: &str) -> usize {
    match m {
        "saving" => 0,
        "intelligent" => 1,
        "performance" | "geek" => 2,
        _ => 3,
    }
}

/// Public mode index for flyout.
pub fn mode_idx_pub(m: &str) -> usize { mode_idx(m) }

pub fn record_pl1(mode: &str, watts: f32) {
    if !watts.is_finite() { return; }
    let i = mode_idx(mode);
    if i < 3 {
        PL1_CACHE.lock().unwrap_or_else(|e| e.into_inner())[i] = watts;
    }
}

fn cached_pl1(mode: &str) -> f32 {
    let i = mode_idx(mode);
    if i < 3 { PL1_CACHE.lock().unwrap_or_else(|e| e.into_inner())[i] } else { f32::NAN }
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
        "movie" => "电影", "music" => "音乐", "game" => "游戏",
        "personalize" => "个性化", "auto" => "自动", "voice" => "语音",
        "custom" => "定制", _ => "未知",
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
    let dismissed = slow.lock().unwrap_or_else(|e| e.into_inner())
        .mem_alert_dismissed_at
        .map(|at| at.elapsed() < Duration::from_secs(30 * 60))
        .unwrap_or(false);
    let show_alert = mem_warn && !dismissed;
    let busy = is_busy(slow);
    let sensor_on = snap.mon.sensor_state == 1;
    let temp_th = settings::get_u64("temp_threshold", 95) as f32;
    let cpu_warn = sensor_on && snap.mon.temp_c >= temp_th;

    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .when(show_alert, |d| d.child(mem_alert_banner(mem_pct, slow, cx)))
        .child(section_header("性能模式", "与 Fn+Q 双向同步", "快捷键 1 / 2 / 3"))
        .child(mode_cards(snap, snap_arc, slow, cx))
        .child(section_header("遥测", "", &live_label(snap)))
        .child(telemetry_grid(snap, slow, content_width, cx, sensor_on, cpu_warn, mem_warn))
        .child(per_core_bars(&snap.mon.cores, &snap.mon.core_kinds))
        .child(section_header("快捷开关", "即时生效 · 写入事件日志", ""))
        .child(quick_toggles(snap, snap_arc, slow, busy, cx))
}

fn live_label(snap: &Snapshot) -> String {
    if snap.mon.sample_secs > 0.0 { format!("实时 · {}s", snap.mon.sample_secs) } else { "已暂停".into() }
}

fn section_header(title: &str, sub: &str, right: &str) -> impl IntoElement {
    div()
        .flex()
        .items_baseline()
        .gap(px(8.))
        .pt(px(4.))
        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
        .when(!sub.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(tok::faint()).child(sub.to_string())))
        .child(div().flex_1())
        .when(!right.is_empty(), |d| d.child(
            div().font(mono_font()).text_size(px(11.)).text_color(tok::faint()).child(right.to_string())
        ))
}

fn mem_alert_banner(pct: f32, slow: &Arc<Mutex<Slow>>, cx: &mut Context<super::BarqApp>) -> impl IntoElement {
    let top = crate::procs::latest().mem.first().cloned();
    let top_txt = top.map(|p| format!("{}（{:.0} MB）", p.name, p.ws_mb)).unwrap_or_else(|| "—".into());
    let slow2 = slow.clone();
    let slow3 = slow.clone();
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .bg(tok::amber().alpha(0.08))
        .border_1()
        .border_color(tok::amber().alpha(0.4))
        .rounded(px(12.))
        .px(px(16.))
        .py(px(12.))
        .child(
            div().bg(tok::amber()).rounded(px(4.)).px(px(6.)).py(px(2.))
                .font(mono_font()).text_size(px(10.)).font_weight(FontWeight::SEMIBOLD)
                .text_color(tok::on_amber()).child("告警")
        )
        .child(
            div().flex_1().text_size(px(13.)).text_color(tok::muted()).line_height(px(20.))
                .child(format!("内存 {:.0}%，占用最高：{top_txt}", pct))
        )
        .child(
            div().id("mem-dismiss").px(px(12.)).py(px(6.)).rounded(px(8.))
                .bg(tok::panel2()).border_1().border_color(tok::border2())
                .text_size(px(12.)).cursor_pointer()
                .hover(|s| s.bg(tok::panel()))
                .child("忽略")
                .on_click(cx.listener(move |_, _, _, cx| {
                    slow2.lock().unwrap_or_else(|e| e.into_inner()).mem_alert_dismissed_at = Some(Instant::now());
                    events::log(events::Level::Info, "ui", "mem alert dismissed (30 min)");
                    cx.notify();
                }))
        )
        .child(
            div().id("mem-view").px(px(12.)).py(px(6.)).rounded(px(8.))
                .bg(tok::text()).text_size(px(12.)).font_weight(FontWeight::MEDIUM)
                .text_color(tok::window()).cursor_pointer()
                .child("查看")
                .on_click(cx.listener(move |_, _, _, cx| {
                    slow3.lock().unwrap_or_else(|e| e.into_inner()).drawer = Some("mem");
                    cx.notify();
                }))
        )
}

fn mode_cards(
    snap: &Snapshot,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let active = mode_idx(snap.perf);
    let modes: [(&'static str, &str, &str, &str); 3] = [
        ("saving", "节能", "1", "续航优先 · 低噪"),
        ("intelligent", "均衡", "2", "性能与静音平衡"),
        ("performance", "野兽", "3", "全功率性能释放"),
    ];
    let snap2 = snap_arc.clone();
    let slow2 = slow.clone();
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .grid()
                .grid_cols(3)
                .gap(px(12.))
                .children(modes.iter().enumerate().map(|(i, (m, name, key, desc))| {
                    let selected = i == active;
                    let pl1 = cached_pl1(m);
                    let m = *m;
                    let desc = *desc;
                    let snap3 = snap2.clone();
                    let slow3 = slow2.clone();
                    div()
                        .id(SharedString::from(format!("mode-{i}")))
                        .flex().flex_col()
                        .bg(if selected { tok::accent().alpha(0.08) } else { tok::panel() })
                        .border_1()
                        .border_color(if selected { tok::accent() } else { tok::border() })
                        .rounded(px(12.))
                        .px(px(16.)).py(px(12.))
                        .cursor_pointer()
                        .hover(|s| s.border_color(if selected { tok::accent() } else { tok::border2() }))
                        .active(|s| s.opacity(0.84))
                        .child(
                            div().flex().items_center()
                                .child(div().text_size(px(14.)).font_weight(FontWeight::SEMIBOLD)
                                    .text_color(if selected { tok::accent() } else { tok::text() }).child(*name))
                                .child(div().flex_1())
                                .child(keycap(key))
                        )
                        .child(
                            if pl1.is_finite() {
                                div().flex().items_baseline().gap(px(4.)).pt(px(8.))
                                    .child(div().font(mono_font()).text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(format!("{:.0}", pl1)))
                                    .child(div().text_size(px(11.)).text_color(tok::muted()).child("W 实测"))
                                    .into_any_element()
                            } else {
                                div().pt(px(8.)).text_size(px(12.)).text_color(tok::muted()).child(desc)
                                    .into_any_element()
                            }
                        )
                        .on_click(cx.listener(move |_, _, _, cx| {
                            actions::switch_mode(m, "ui", &snap3, &slow3);
                            cx.notify();
                        }))
                }))
        )
        .when(snap.perf == "geek", |d| d.child(
            div().text_size(px(12.)).text_color(tok::amber()).child("极速叠加运行中（野兽 + 全速散热）")
        ))
        .when(snap.perf == "unknown", |d| d.child(
            div().text_size(px(12.)).text_color(tok::amber()).child("模式读取失败（LITSSVC 注册表不可读）")
        ))
}

/// Sparkline data: Vec<(SharedString, value)> using cached labels (zero String allocs/frame).
fn spark_data(series: &[f32]) -> Vec<(SharedString, f32)> {
    series.iter().enumerate().map(|(i, &v)| (chart_x_label(i), v)).collect()
}

fn sparkline(series: &[f32], ymax: f32, color: Hsla, id: &str) -> impl IntoElement {
    let data = spark_data(series);
    let fill = linear_gradient(
        180.0,
        linear_color_stop(color.alpha(0.20), 0.0),
        linear_color_stop(color.alpha(0.02), 1.0),
    );
    div().w_full().h(px(40.)).child(
        AreaChart::new(data)
            .id(SharedString::from(id.to_string()))
            .x(|d| d.0.clone())
            .y(|d| d.1)
            .stroke(color)
            .fill(fill)
            .natural()
            .grid(false)
            .x_axis(false)
            .y_axis(false)
            .y_domain(0.0, ymax)
            .y_padding(0.0, 0.0)
            .interactive(false)
            .appear(false)
    )
}

fn telemetry_grid(
    snap: &Snapshot,
    slow: &Arc<Mutex<Slow>>,
    content_width: f32,
    cx: &mut Context<super::BarqApp>,
    sensor_on: bool,
    cpu_warn: bool,
    mem_warn: bool,
) -> impl IntoElement {
    let m = &snap.mon;
    let c = &m.cards;
    let cpu_ctx = if sensor_on { c.cpu_sub.clone() } else { format!("{} · 温度 —", c.cpu_sub) };
    let batt_info = crate::hwinfo::battery();
    let health_txt = match (batt_info.full_mwh, batt_info.design_mwh) {
        (Some(f), Some(d)) if d > 0 => format!("{:.1}%", f as f64 / d as f64 * 100.0),
        _ => "—".to_string(),
    };
    let batt = snap.battery.map(|p| p.to_string()).unwrap_or_else(|| "—".into());
    let limit_lbl = charge_limit_label(&snap.charge);
    let batt_ctx = format!(
        "{} · 上限 {} · 健康 {}",
        if snap.on_battery { "电池" } else { "电源" },
        limit_lbl.unwrap_or("—"),
        health_txt,
    );
    let gpu_ctx = if m.gpu_ded_mb.is_finite() {
        format!("{} · 显存 {:.0}M", c.gpu_sub, m.gpu_ded_mb)
    } else { c.gpu_sub.clone() };
    let gpu_big_is_pending = c.gpu_big == "…";
    let gpu_big = if gpu_big_is_pending { "—".to_string() } else { c.gpu_big.clone() };
    let gpu_unit = if gpu_big_is_pending { "" } else { "%" };

    // P2-5: Honest disk status from real active % and byte rate.
    let disk_bps = m.rw.last().copied().unwrap_or(f32::NAN);
    let (disk_st, disk_col) = if !m.disk_act.is_finite() {
        ("—", tok::faint())
    } else if m.disk_act >= 80.0 {
        ("繁忙", tok::amber())
    } else if m.disk_act >= 5.0 || (disk_bps.is_finite() && disk_bps >= 1_048_576.0) {
        ("读写", tok::green())
    } else {
        ("空闲", tok::faint())
    };

    // P2-1: Switch to 2 columns on narrower viewports so card values never clip.
    let cols = if content_width < 680.0 { 2 } else { 3 };

    // De-noised chart colors: primary CPU/MEM carry accent (amber on warn), others muted.
    let cards: Vec<(&str, &str, String, &str, String, &str, Hsla, Hsla, Vec<f32>, f32, bool)> = vec![
        ("cpu", "CPU", c.cpu_big.clone(), "%", cpu_ctx, if cpu_warn { "告警" } else { "正常" },
            if cpu_warn { tok::amber() } else { tok::green() }, if cpu_warn { tok::amber() } else { tok::accent() }, m.cpu.clone(), 100.0, cpu_warn),
        ("mem", "内存", c.mem_big.clone(), "GB", c.mem_sub.clone(), if mem_warn { "告警" } else { "正常" },
            if mem_warn { tok::amber() } else { tok::green() }, if mem_warn { tok::amber() } else { tok::accent() }, m.mem.clone(), 100.0, mem_warn),
        ("gpu", "GPU", gpu_big, gpu_unit, gpu_ctx, "正常", tok::green(), tok::muted(), m.gpu.clone(), 100.0, false),
        ("disk", "磁盘", c.disk_big.clone(), &c.disk_unit, c.disk_sub.clone(), disk_st, disk_col, tok::muted(), m.rw.clone(), c.disk_ymax.max(1.0), false),
        ("net", "网络", c.net_big.clone(), &c.net_unit, c.net_sub.clone(), "在线", tok::green(), tok::muted(), m.net.clone(), c.net_ymax.max(1.0), false),
        ("batt", "电池", batt, "%", batt_ctx, if snap.on_battery { "电池" } else { "交流" },
            if snap.on_battery { tok::amber() } else { tok::green() }, tok::muted(), m.batt_hist.clone(), 100.0, false),
    ];

    let slow2 = slow.clone();
    div()
        .grid()
        .grid_cols(cols)
        .gap(px(12.))
        .children(cards.into_iter().map(|(key, label, big, unit, ctx, status, st_color, ch_color, series, ymax, warn)| {
            let key_static: &'static str = match key {
                "cpu" => "cpu", "mem" => "mem", "gpu" => "gpu",
                "disk" => "disk", "net" => "net", _ => "batt",
            };
            let slow3 = slow2.clone();
            let border = if warn { tok::amber().alpha(0.55) } else { tok::border() };
            div()
                .id(SharedString::from(format!("tele-{key}")))
                .min_w_0()
                .overflow_hidden()
                .flex().flex_col()
                .bg(tok::panel())
                .border_1().border_color(border)
                .rounded(px(12.))
                .px(px(14.)).py(px(12.))
                .gap(px(4.))
                .cursor_pointer()
                .hover(|s| s.border_color(tok::border2()))
                .active(|s| s.opacity(0.84))
                .child(
                    div().flex().items_center().gap(px(8.))
                        .child(div().text_size(px(12.)).font_weight(FontWeight::MEDIUM)
                            .text_color(tok::muted()).child(label))
                        .child(div().flex_1())
                        .child(status_badge(status, st_color))
                )
                .child(
                    div().flex().items_baseline().gap(px(4.)).min_w_0()
                        .child(div().font(mono_font()).text_size(px(22.)).font_weight(FontWeight::SEMIBOLD).truncate().child(big))
                        .when(!unit.is_empty(), |d| {
                            d.child(div().text_size(px(11.)).text_color(tok::muted()).child(unit.to_string()))
                        })
                )
                .child(
                    div()
                        .font(mono_font())
                        .text_size(px(11.))
                        .text_color(tok::muted())
                        .truncate()
                        .child(ctx),
                )
                .when(key_static == "mem" && warn, |d| {
                    let pct = m.mem.last().copied().unwrap_or(0.0).clamp(0.0, 100.0);
                    d.child(
                        div().w_full().h(px(4.)).rounded_full().bg(tok::inset()).overflow_hidden()
                            .child(div().h_full().w(relative(pct / 100.0)).rounded_full().bg(tok::amber()))
                    )
                })
                .child(sparkline(&series, ymax, ch_color, key))
                .on_click(cx.listener(move |_, _, _, cx| {
                    if key_static == "batt" {
                        tray::PAGE.store(tray::pages::POWER, Ordering::Relaxed);
                    } else {
                        slow3.lock().unwrap_or_else(|e| e.into_inner()).drawer = Some(key_static);
                    }
                    cx.notify();
                }))
        }))
}

pub fn per_core_bars_pub(cores: &[f32], kinds: &[u8]) -> impl IntoElement {
    per_core_bars(cores, kinds)
}

fn per_core_bars(cores: &[f32], kinds: &[u8]) -> impl IntoElement {
    div()
        .grid()
        .grid_cols(8)
        .gap(px(8.))
        .pt(px(4.))
        .children(cores.iter().enumerate().map(|(i, &v)| {
            let kind = kinds.get(i).copied().unwrap_or(b'?');
            let kind_label = match kind { b'P' => "P", b'E' => "E", _ => "" };
            let pct = if v.is_finite() { v.clamp(0.0, 100.0) } else { 0.0 };
            let val_txt = if v.is_finite() { format!("{:.0}", v) } else { "—".into() };
            div()
                .bg(tok::inset())
                .border_1().border_color(tok::border())
                .rounded(px(6.))
                .px(px(8.)).py(px(6.))
                .child(
                    div().flex().items_center().gap(px(4.))
                        .font(mono_font()).text_size(px(10.)).text_color(tok::faint())
                        .child(format!("{i}"))
                        .when(!kind_label.is_empty(), |d| d.child(div().text_color(tok::accent()).child(kind_label)))
                        .child(div().flex_1())
                        .child(div().text_color(tok::muted()).child(val_txt))
                )
                .child(
                    div().h(px(4.)).bg(tok::panel2()).rounded_full().mt(px(4.)).overflow_hidden()
                        .child(
                            div().h_full().bg(tok::accent()).rounded_full()
                                .w(relative(pct / 100.0)),
                        )
                )
        }))
}

fn quick_toggles(
    snap: &Snapshot,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    busy: bool,
    cx: &mut Context<super::BarqApp>,
) -> impl IntoElement {
    let saver_on = snap.saver_on;
    let net_mon = snap.net_monitor;
    let repair_count = snap.repair_count;
    let dolby_avail = snap.dolby_avail;
    let dolby_on = snap.dolby_on;
    let dolby_profile = snap.dolby_profile.clone();
    let denoise_on = snap.denoise_on;
    let flip = snap.flip;

    let snap2 = snap_arc.clone(); let slow2 = slow.clone();
    let snap_net = snap_arc.clone(); let slow_net = slow.clone();
    let slow3 = slow.clone();
    let snap_d = snap_arc.clone(); let slow4 = slow.clone();
    let snap_dn = snap_arc.clone(); let slow5 = slow.clone();
    let snap_fl = snap_arc.clone(); let slow6 = slow.clone();

    div()
        .bg(tok::panel())
        .border_1().border_color(tok::border())
        .rounded(px(12.))
        .overflow_hidden()
        .child(toggle_row(false, "智能续航", Some("切换 Windows 电源计划并限制后台处理器状态。"),
            Switch::new("saver-sw").checked(saver_on).color(tok::accent_fill())
                .on_click(cx.listener(move |_, _, _, cx| {
                    if !is_busy(&slow2) {
                        let cur = snap2.lock().unwrap_or_else(|e| e.into_inner()).saver_on;
                        actions::set_saver(!cur, None, &snap2, &slow2);
                        cx.notify();
                    }
                })), !busy))
        .child(toggle_row(true, "断网自动恢复", Some("每 30s 双探测点确认断网后自动刷新 DNS / 重新获取 IP。"),
            div().flex().items_center().gap(px(12.))
                .child(div().font(mono_font()).text_size(px(12.)).text_color(tok::muted()).child(format!("已恢复 {repair_count} 次")))
                .child(Switch::new("net-sw").checked(net_mon).color(tok::accent_fill())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        if !is_busy(&slow_net) {
                            let cur = crate::net::monitor_on();
                            actions::toggle_net_monitor(!cur, &snap_net);
                            cx.notify();
                        }
                    }))), !busy))
        .child(action_row(true, "网络诊断", Some("网络硬件 → 路由器 → IP → 本地配置 → 代理 → 外网。"),
            cx.listener(move |_, _, _, cx| { actions::start_diag(&slow3); cx.notify(); })))
        .child(if dolby_avail {
            toggle_row(true, "杜比音效", None,
                div().flex().items_center().gap(px(12.))
                    .child(div().font(mono_font()).text_size(px(12.)).text_color(tok::muted())
                        .child(if dolby_on { profile_cn(&dolby_profile) } else { "关" }))
                    .child(Switch::new("dolby-sw").checked(dolby_on).color(tok::accent_fill())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            if !is_busy(&slow4) {
                                let cur = snap_d.lock().unwrap_or_else(|e| e.into_inner()).dolby_on;
                                actions::set_dolby(!cur, &snap_d, &slow4);
                                cx.notify();
                            }
                        }))), !busy).into_any_element()
        } else {
            info_row(true, "杜比音效", "本机无杜比").into_any_element()
        })
        .child(toggle_row(true, "扬声器降噪", Some("关闭系统音频增强，纯净人声播放。"),
            Switch::new("denoise-sw").checked(denoise_on).color(tok::accent_fill())
                .on_click(cx.listener(move |_, _, _, cx| {
                    if !is_busy(&slow5) {
                        let cur = snap_dn.lock().unwrap_or_else(|e| e.into_inner()).denoise_on;
                        actions::set_denoise(!cur, &snap_dn, &slow5);
                        cx.notify();
                    }
                })), !busy))
        .child(match flip {
            Some(on) => toggle_row(true, "开盖开机", Some("打开盖子自动开机（UEFI 设置，重启后生效）。"),
                Switch::new("flip-sw").checked(on).color(tok::accent_fill())
                    .on_click(cx.listener(move |_, _, _, cx| {
                        if !is_busy(&slow6) {
                            let cur = snap_fl.lock().unwrap_or_else(|e| e.into_inner()).flip.unwrap_or(false);
                            actions::set_flip(!cur, &snap_fl, &slow6);
                            cx.notify();
                        }
                    })), !busy).into_any_element(),
            None => info_row(true, "开盖开机", "需提权").into_any_element(),
        })
}

fn toggle_row(border_top: bool, label: &str, tip: Option<&str>, control: impl IntoElement, enabled: bool) -> impl IntoElement {
    div()
        .flex().items_center().gap(px(12.))
        .px(px(16.)).py(px(12.))
        .when(border_top, |d| d.border_t_1().border_color(tok::border()))
        .child(
            div().flex().items_center().gap(px(8.))
                .child(div().text_size(px(13.)).child(label.to_string()))
                .when_some(tip, |d, t| d.child(help_icon(t)))
        )
        .child(div().flex_1())
        .child(div().when(!enabled, |d| d.opacity(0.45)).child(control))
}

fn action_row(border_top: bool, label: &str, tip: Option<&str>, on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("row-{label}")))
        .flex().items_center().gap(px(12.))
        .px(px(16.)).py(px(12.))
        .when(border_top, |d| d.border_t_1().border_color(tok::border()))
        .cursor_pointer()
        .hover(|s| s.bg(tok::panel2()))
        .child(
            div().flex().items_center().gap(px(8.))
                .child(div().text_size(px(13.)).child(label.to_string()))
                .when_some(tip, |d, t| d.child(help_icon(t)))
        )
        .child(div().flex_1())
        .child(Icon::new(IconName::ChevronRight).size(px(14.)).text_color(tok::faint()))
        .on_click(on_click)
}

fn info_row(border_top: bool, label: &str, val: &str) -> impl IntoElement {
    div()
        .flex().items_center().gap(px(12.))
        .px(px(16.)).py(px(12.))
        .when(border_top, |d| d.border_t_1().border_color(tok::border()))
        .child(div().text_size(px(13.)).child(label.to_string()))
        .child(div().flex_1())
        .child(div().font(mono_font()).text_size(px(12.)).text_color(tok::muted()).child(val.to_string()))
}
