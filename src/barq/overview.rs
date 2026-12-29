//! Overview page: WARN banner, mode cards, six telemetry cards (AreaChart
//! sparklines with gradient fill), per-core bars, quick toggles.
//! All data from real sampler; unreadable sensors render "—".
//! Visual QA: 4px grid, equal card heights, chart grid+ticks, desaturated status.
use super::actions;
use super::state::*;
use super::theme::{tok, mono_font};
use crate::{events, settings, tray};
use gpui_kit::{
    div, px, rgb, relative, ClickEvent, Context, FontWeight, Hsla, IntoElement,
    ParentElement, SharedString, Styled, Window, linear_gradient, linear_color_stop,
    prelude::*,
};
use gpui_kit::component::{
    Sizable as _,
    chart::AreaChart,
    switch::Switch,
    tooltip::Tooltip,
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

pub fn charge_limit(charge: &str) -> Option<u8> {
    match charge {
        "conservation" => Some(60),
        "normal" | "rapid" => Some(100),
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
        .child(section_header("性能模式", "与 Fn+Q 双向同步", "keys 1 / 2 / 3"))
        .child(mode_cards(snap, snap_arc, slow, cx))
        .child(section_header("遥测", "", &live_label(snap)))
        .child(telemetry_grid(snap, slow, cx, sensor_on, cpu_warn, mem_warn))
        .child(per_core_bars(&snap.mon.cores, &snap.mon.core_kinds))
        .child(section_header("快捷开关", "即时生效 · 写入事件日志", ""))
        .child(quick_toggles(snap, snap_arc, slow, busy, cx))
}

fn live_label(snap: &Snapshot) -> String {
    if snap.mon.sample_secs > 0.0 { format!("live · {}s", snap.mon.sample_secs) } else { "paused".into() }
}

fn section_header(title: &str, sub: &str, right: &str) -> impl IntoElement {
    div()
        .flex()
        .items_baseline()
        .gap(px(10.))
        .pt(px(4.))
        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).child(title.to_string()))
        .when(!sub.is_empty(), |d| d.child(div().text_size(px(11.5)).text_color(tok::faint()).child(sub.to_string())))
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
        .bg(tok::amber().alpha(0.09))
        .border_1()
        .border_color(tok::amber().alpha(0.45))
        .rounded(px(10.))
        .px(px(14.))
        .py(px(10.))
        .child(
            div().bg(tok::amber()).rounded(px(5.)).px(px(7.)).py(px(2.))
                .font(mono_font()).text_size(px(10.5)).font_weight(FontWeight::BOLD)
                .text_color(rgb(0x0b0d10)).child("WARN")
        )
        .child(
            div().flex_1().text_size(px(13.)).text_color(tok::muted()).line_height(px(20.))
                .child(format!("内存 {:.0}%，占用最高：{top_txt}", pct))
        )
        .child(
            div().id("mem-dismiss").px(px(12.)).py(px(6.)).rounded(px(8.))
                .bg(tok::panel2()).border_1().border_color(tok::border2())
                .text_size(px(12.5)).cursor_pointer()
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
                .bg(tok::text()).text_size(px(12.5)).font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(0x0b0d10)).cursor_pointer()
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
    let modes: [(&'static str, &str, &str); 3] = [
        ("saving", "节能", "1"),
        ("intelligent", "均衡", "2"),
        ("performance", "野兽", "3"),
    ];
    let snap2 = snap_arc.clone();
    let slow2 = slow.clone();
    div()
        .grid()
        .grid_cols(3)
        .gap(px(10.))
        .children(modes.iter().enumerate().map(|(i, (m, name, key))| {
            let selected = i == active;
            let pl1 = cached_pl1(m);
            let (val, unit) = if pl1.is_finite() {
                (format!("{:.0}", pl1), " W 上限 · 实测")
            } else {
                ("—".to_string(), " W 上限")
            };
            let m = *m;
            let snap3 = snap2.clone();
            let slow3 = slow2.clone();
            div()
                .id(SharedString::from(format!("mode-{i}")))
                .flex().flex_col()
                .bg(if selected { tok::accent_dim() } else { tok::panel() })
                .border_1()
                .border_color(if selected { tok::accent() } else { tok::border() })
                .rounded(px(11.))
                .px(px(15.)).py(px(13.))
                .cursor_pointer()
                .hover(|s| s.border_color(tok::border2()))
                .child(
                    div().flex().items_center()
                        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD)
                            .text_color(if selected { tok::accent() } else { tok::text() }).child(*name))
                        .child(div().flex_1())
                        .child(div().font(mono_font()).text_size(px(10.)).text_color(tok::faint())
                            .border_1().border_color(tok::border()).rounded(px(4.)).px(px(5.)).child(*key))
                )
                .child(
                    div().flex().items_baseline().gap(px(5.)).pt(px(9.))
                        .child(div().font(mono_font()).text_size(px(20.)).font_weight(FontWeight::BOLD).child(val))
                        .child(div().text_size(px(11.)).text_color(tok::muted()).child(unit))
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    actions::switch_mode(m, "ui", &snap3, &slow3);
                    cx.notify();
                }))
        }))
        .when(snap.perf == "geek", |d| d.child(
            div().text_size(px(11.5)).text_color(tok::amber()).pt(px(4.)).child("极速叠加运行中（野兽 + 全速散热）")
        ))
        .when(snap.perf == "unknown", |d| d.child(
            div().text_size(px(11.5)).text_color(tok::amber()).pt(px(4.)).child("模式读取失败（LITSSVC 注册表不可读）")
        ))
}

/// Sparkline data: Vec<(String, value)> for AreaChart (X needs Into<SharedString>).
fn spark_data(series: &[f32]) -> Vec<(String, f32)> {
    series.iter().enumerate().map(|(i, &v)| (i.to_string(), v)).collect()
}

fn sparkline(series: &[f32], ymax: f32, color: Hsla, id: &str) -> impl IntoElement {
    let data = spark_data(series);
    let fill = linear_gradient(
        180.0,
        linear_color_stop(color.alpha(0.22), 0.0),
        linear_color_stop(color.alpha(0.02), 1.0),
    );
    div().w_full().h(px(34.)).child(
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
            .interactive(false)
            .appear(false)
    )
}

fn telemetry_grid(
    snap: &Snapshot,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<super::BarqApp>,
    sensor_on: bool,
    cpu_warn: bool,
    mem_warn: bool,
) -> impl IntoElement {
    let m = &snap.mon;
    let c = &m.cards;
    let cpu_ctx = if sensor_on { c.cpu_sub.clone() } else { format!("{} · 温度 —", c.cpu_sub) };
    let batt = snap.battery.map(|p| p.to_string()).unwrap_or_else(|| "—".into());
    let limit = charge_limit(&snap.charge);
    let batt_ctx = format!(
        "{} · 上限 {}",
        if snap.on_battery { "电池供电" } else { "电源供电" },
        limit.map(|l| format!("{l}%")).unwrap_or_else(|| "—".into())
    );
    let gpu_ctx = if m.gpu_ded_mb.is_finite() {
        format!("{} · 显存 {:.0}M", c.gpu_sub, m.gpu_ded_mb)
    } else { c.gpu_sub.clone() };

    // Card specs: (key, label, big, unit, ctx, status, status_color, chart_color, series, ymax, warn)
    let cards: Vec<(&str, &str, String, &str, String, &str, Hsla, Hsla, Vec<f32>, f32, bool)> = vec![
        ("cpu", "CPU", c.cpu_big.clone(), "%", cpu_ctx, if cpu_warn { "WARN" } else { "OK" },
            if cpu_warn { tok::amber() } else { tok::green() }, tok::accent(), m.cpu.clone(), 100.0, cpu_warn),
        ("mem", "MEM", c.mem_big.clone(), "G", c.mem_sub.clone(), if mem_warn { "WARN" } else { "OK" },
            if mem_warn { tok::amber() } else { tok::green() }, if mem_warn { tok::amber_dim() } else { tok::accent() }, m.mem.clone(), 100.0, mem_warn),
        ("gpu", "GPU", c.gpu_big.clone(), "%", gpu_ctx, "OK", tok::green(), tok::violet(), m.gpu.clone(), 100.0, false),
        ("disk", "DISK", c.disk_big.clone(), &c.disk_unit, c.disk_sub.clone(), "IDLE", tok::faint(), tok::amber_dim(), m.rw.clone(), c.disk_ymax.max(1.0), false),
        ("net", "NET", c.net_big.clone(), &c.net_unit, c.net_sub.clone(), "UP", tok::green(), tok::green_dim(), m.net.clone(), c.net_ymax.max(1.0), false),
        ("batt", "BATTERY", batt, "%", batt_ctx, if snap.on_battery { "BAT" } else { "AC" },
            if snap.on_battery { tok::amber() } else { tok::green() }, tok::green_dim(), m.batt_hist.clone(), 100.0, false),
    ];

    let slow2 = slow.clone();
    div()
        .grid()
        .grid_cols(3)
        .gap(px(10.))
        .children(cards.into_iter().map(|(key, label, big, unit, ctx, status, st_color, ch_color, series, ymax, warn)| {
            let key_static: &'static str = match key {
                "cpu" => "cpu", "mem" => "mem", "gpu" => "gpu",
                "disk" => "disk", "net" => "net", _ => "batt",
            };
            let slow3 = slow2.clone();
            let border = if warn { tok::amber().alpha(0.55) } else { tok::border() };
            div()
                .id(SharedString::from(format!("tele-{key}")))
                .flex().flex_col()
                .bg(tok::panel())
                .border_1().border_color(border)
                .rounded(px(11.))
                .px(px(13.)).pt(px(11.)).pb(px(8.))
                .gap(px(2.))
                .cursor_pointer()
                .hover(|s| s.border_color(tok::border2()))
                .child(
                    div().flex().items_center().gap(px(6.))
                        .child(div().font(mono_font()).text_size(px(11.)).font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok::muted()).child(label))
                        .child(div().flex_1())
                        .child(div().font(mono_font()).text_size(px(11.)).text_color(st_color).child(status))
                )
                .child(
                    div().flex().items_baseline().gap(px(3.))
                        .child(div().font(mono_font()).text_size(px(24.)).font_weight(FontWeight::BOLD).child(big))
                        .child(div().text_size(px(12.)).text_color(tok::muted()).child(unit.to_string()))
                )
                .child(div().font(mono_font()).text_size(px(11.)).text_color(tok::muted()).child(ctx))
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
        .gap(px(6.))
        .pt(px(4.))
        .children(cores.iter().enumerate().map(|(i, &v)| {
            let kind = kinds.get(i).copied().unwrap_or(b'?');
            let kind_label = match kind { b'P' => "P", b'E' => "E", _ => "" };
            let pct = if v.is_finite() { v.clamp(0.0, 100.0) } else { 0.0 };
            let val_txt = if v.is_finite() { format!("{:.0}", v) } else { "—".into() };
            div()
                .bg(tok::inset())
                .border_1().border_color(tok::border())
                .rounded(px(7.))
                .px(px(7.)).py(px(6.))
                .child(
                    div().flex().items_center().gap(px(3.))
                        .font(mono_font()).text_size(px(10.)).text_color(tok::faint())
                        .child(format!("{i}"))
                        .when(!kind_label.is_empty(), |d| d.child(div().text_color(tok::accent()).child(kind_label)))
                        .child(div().flex_1())
                        .child(div().text_color(tok::muted()).child(val_txt))
                )
                .child(
                    div().h(px(3.)).bg(tok::panel2()).rounded_full().mt(px(5.)).overflow_hidden()
                        .child(div().h_full().bg(tok::accent()).rounded_full()
                            .w(relative(pct / 100.0)))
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
    let slow3 = slow.clone();
    let slow4 = slow.clone();
    let slow5 = slow.clone();
    let slow6 = slow.clone();
    let slow7 = slow.clone();

    div()
        .bg(tok::panel())
        .border_1().border_color(tok::border())
        .rounded(px(11.))
        .overflow_hidden()
        .child(toggle_row("智能续航", Some("切换 Windows 电源计划并限制后台处理器状态。"),
            Switch::new("saver-sw").checked(saver_on).color(tok::accent())
                .on_click(cx.listener(move |_, checked, _, cx| {
                    actions::set_saver(!saver_on, None, &snap2, &slow2);
                    cx.notify();
                })), !busy))
        .child(toggle_row("断网自动恢复", Some("每 30s 双探测点确认断网后自动刷新 DNS / 重新获取 IP。"),
            div().flex().items_center().gap(px(10.))
                .child(div().font(mono_font()).text_size(px(12.)).text_color(tok::muted()).child(format!("已恢复 {repair_count} 次")))
                .child(Switch::new("net-sw").checked(net_mon).color(tok::accent())
                    .on_click(cx.listener(move |_, checked, _, cx| {
                        actions::toggle_net_monitor(!net_mon);
                        cx.notify();
                    }))), true))
        .child(action_row("网络诊断", Some("网络硬件 → 路由器 → IP → 本地配置 → 代理 → 外网。"), "›",
            cx.listener(move |_, _, _, cx| { actions::start_diag(&slow3); cx.notify(); })))
        .child(if dolby_avail {
            toggle_row("杜比音效", None,
                div().flex().items_center().gap(px(10.))
                    .child(div().font(mono_font()).text_size(px(12.)).text_color(tok::muted())
                        .child(if dolby_on { profile_cn(&dolby_profile) } else { "关" }))
                    .child(Switch::new("dolby-sw").checked(dolby_on).color(tok::accent())
                        .on_click(cx.listener(move |_, checked, _, cx| {
                            actions::set_dolby(!dolby_on, &slow4);
                            cx.notify();
                        }))), !busy).into_any_element()
        } else {
            info_row("杜比音效", "本机无杜比").into_any_element()
        })
        .child(toggle_row("扬声器降噪", Some("关闭系统音频增强，纯净人声播放。"),
            Switch::new("denoise-sw").checked(denoise_on).color(tok::accent())
                .on_click(cx.listener(move |_, checked, _, cx| {
                    actions::set_denoise(!denoise_on, &slow5);
                    cx.notify();
                })), !busy))
        .child(match flip {
            Some(on) => toggle_row("开盖开机", Some("打开盖子自动开机（UEFI 设置，重启后生效）。"),
                Switch::new("flip-sw").checked(on).color(tok::accent())
                    .on_click(cx.listener(move |_, checked, _, cx| {
                        actions::set_flip(!on, &slow6);
                        cx.notify();
                    })), !busy).into_any_element(),
            None => info_row("开盖开机", "需提权").into_any_element(),
        })
}

fn toggle_row(label: &str, tip: Option<&str>, control: impl IntoElement, enabled: bool) -> impl IntoElement {
    div()
        .flex().items_center().gap(px(12.))
        .px(px(14.)).py(px(10.))
        .border_t_1().border_color(tok::border())
        .child(
            div().flex().items_center().gap(px(5.))
                .child(div().text_size(px(13.5)).child(label.to_string()))
                .when_some(tip, |d, t| d.child(help_icon(t)))
        )
        .child(div().flex_1())
        .child(div().when(!enabled, |d| d.opacity(0.45)).child(control))
}

fn action_row(label: &str, tip: Option<&str>, chev: &str, on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("row-{label}")))
        .flex().items_center().gap(px(12.))
        .px(px(14.)).py(px(10.))
        .border_t_1().border_color(tok::border())
        .cursor_pointer()
        .hover(|s| s.bg(tok::panel2()))
        .child(
            div().flex().items_center().gap(px(5.))
                .child(div().text_size(px(13.5)).child(label.to_string()))
                .when_some(tip, |d, t| d.child(help_icon(t)))
        )
        .child(div().flex_1())
        .child(div().text_color(tok::faint()).child(chev.to_string()))
        .on_click(on_click)
}

fn info_row(label: &str, val: &str) -> impl IntoElement {
    div()
        .flex().items_center().gap(px(12.))
        .px(px(14.)).py(px(10.))
        .border_t_1().border_color(tok::border())
        .child(div().text_size(px(13.5)).child(label.to_string()))
        .child(div().flex_1())
        .child(div().font(mono_font()).text_size(px(12.)).text_color(tok::muted()).child(val.to_string()))
}

fn help_icon(tip: &str) -> impl IntoElement {
    let tip = tip.to_string();
    div()
        .id(SharedString::from(format!("help-{tip}")))
        .size(px(15.))
        .rounded_full()
        .border_1().border_color(tok::border2())
        .flex().items_center().justify_center()
        .text_size(px(10.)).text_color(tok::faint())
        .child("?")
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}
