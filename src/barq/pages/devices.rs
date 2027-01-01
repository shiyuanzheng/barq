//! Independent Device Control page (top-level sidebar entry under 控制):
//! - Display refresh rate (Win32 EnumDisplaySettings / ChangeDisplaySettingsEx) + Fn+R cycle pool
//! - Eye-care color temperature (Win32 GDI SetDeviceGammaRamp, Kelvin presets + custom + night schedule)
//! - ThinkBook hardware controls (Flip-to-Boot, FnLock, Keyboard Backlight, Smart Saver)
use crate::barq::actions;
use crate::barq::state::*;
use crate::barq::theme::{apply_theme, apply_window_backdrop, fs, lh, mono_font, radius, space, tok};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::display::{self, EyeCareMode};
use crate::events::{self, Level};
use crate::light_switch::{self as ls, CITY_PRESETS, HotkeyPreset, ScheduleMode, TargetScope};
use crate::tray;
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px};
use std::sync::{Arc, Mutex};

pub fn page(
    snap: &Snapshot,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let disp_opt = slow
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .display_info
        .clone();
    let disp = match disp_opt {
        Some(d) => d,
        None => {
            actions::refresh_display_info(slow);
            display::probe_display()
        }
    };

    let hz_pending = is_pending(slow, "display_hz");
    let eye_pending = is_pending(slow, "eyecare");
    let flip_state = snap.flip.map(|v| effective_bool(slow, "flip", v));
    let fnlock_state = snap.fn_lock.map(|v| effective_bool(slow, "fn_lock", v));
    let eff_kbd_bl = effective_str(slow, "kbd_bl", &snap.kbd_bl);
    let saver_on = effective_bool(slow, "saver", snap.saver_on);

    let eye_mode = display::saved_eyecare();
    let custom_k = display::custom_kelvin();
    let night_only = display::night_only();
    let cycle_pool = display::fnr_cycle_rates(&disp.supported_hz);

    // 1. Refresh rate selector (unified borderless segmented control)
    let hz_labels_owned: Vec<String> = disp.supported_hz.iter().map(|h| format!("{h} Hz")).collect();
    let hz_labels: Vec<&str> = hz_labels_owned.iter().map(String::as_str).collect();
    let hz_idx = disp
        .supported_hz
        .iter()
        .position(|&h| h == disp.current_hz)
        .unwrap_or(0);
    let hz_rates = disp.supported_hz.clone();
    let sl_hz = slow.clone();
    let hz_row = if !hz_labels.is_empty() {
        seg_enabled("dev-hz-seg", &hz_labels, hz_idx, !hz_pending, cx, move |i, _| {
            if let Some(&hz) = hz_rates.get(i) {
                actions::set_display_hz(hz, &sl_hz);
            }
        })
        .into_any_element()
    } else {
        row_val("未检测到刷新率").into_any_element()
    };

    let mut pool_row = div().flex().items_center().gap(px(space::XS)).flex_wrap();
    for &hz in &disp.supported_hz {
        let in_pool = cycle_pool.contains(&hz);
        let supported = disp.supported_hz.clone();
        let cur_pool = cycle_pool.clone();
        pool_row = pool_row.child(choice_chip(
            format!("dev-fnr-pool-{hz}"),
            format!("{hz} Hz"),
            in_pool,
            true,
            cx,
            move |_| {
                let mut next = cur_pool.clone();
                if let Some(pos) = next.iter().position(|&v| v == hz) {
                    if next.len() > 1 {
                        next.remove(pos);
                    }
                } else {
                    next.push(hz);
                }
                next.sort_unstable();
                next.dedup();
                if next.is_empty() {
                    next = supported.clone();
                }
                display::set_fnr_cycle_rates(&next);
            },
        ));
    }

    let sl_cycle = slow.clone();
    let refresh_panel = panel()
        .p(px(space::LG))
        .gap(px(space::MD))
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
                        .child(Icon::new(IconName::Monitor).size(px(15.)).text_color(tok::accent()))
                        .child(
                            div()
                                .text_size(px(fs::SECTION))
                                .line_height(px(lh::SECTION))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(tok::text())
                                .child("屏幕刷新率"),
                        ),
                )
                .child(
                    div()
                        .font(mono_font())
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::muted())
                        .child(format!("{}×{} @ {} Hz", disp.width, disp.height, disp.current_hz)),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::MD))
                .flex_wrap()
                .child(hz_row)
                .child(btn(
                    "dev-fnr-test",
                    "轮换刷新率 (Alt+Shift+R)",
                    false,
                    disp.supported_hz.len() >= 2 && !hz_pending,
                    cx.listener(move |_, _, _, cx| {
                        actions::cycle_display_hz(&sl_cycle);
                        cx.notify();
                    }),
                )),
        )
        .child(
            div()
                .pt(px(space::SM))
                .border_t_1()
                .border_color(tok::border())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .flex_wrap()
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(tok::muted())
                        .child("轮换档位 · 全局热键 Alt+Shift+R（不改分辨率/DPI）"),
                )
                .child(div().flex_shrink_0().child(pool_row)),
        );

    // 2. Eye-care color temperature
    let eye_idx = EyeCareMode::ALL
        .iter()
        .position(|&m| m == eye_mode)
        .unwrap_or(0);
    let sl_eye = slow.clone();

    let sl_k_dec = slow.clone();
    let sl_k_inc = slow.clone();
    let k_clamped = custom_k.clamp(2700, 6000);
    let mut slider_bar = div()
        .flex_1()
        .min_w(px(180.))
        .h(px(24.))
        .flex()
        .items_center()
        .gap(px(3.));
    let active_step = ((k_clamped.saturating_sub(2700) + 150) / 300).min(11);
    for step_idx in 0..=11u32 {
        let k = 2700 + step_idx * 300;
        let filled = step_idx <= active_step;
        let is_thumb = step_idx == active_step;
        let sl = slow.clone();
        slider_bar = slider_bar.child(
            div()
                .id(format!("dev-eyek-seg-{k}"))
                .flex_1()
                .h(px(22.))
                .flex()
                .items_center()
                .cursor_pointer()
                .child(
                    div()
                        .w_full()
                        .h(px(if is_thumb { 10. } else if filled { 6. } else { 5. }))
                        .rounded_full()
                        .bg(if filled { tok::amber() } else { tok::border2().alpha(0.65) }),
                )
                .on_click(cx.listener(move |_, _, _, cx| {
                    if !eye_pending {
                        actions::set_eyecare(EyeCareMode::Custom, Some(k), &sl);
                        cx.notify();
                    }
                })),
        );
    }
    let custom_row = div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .child(btn(
                    "dev-eyek-dec",
                    "−100K",
                    false,
                    !eye_pending && k_clamped > 2700,
                    cx.listener(move |_, _, _, cx| {
                        let next = k_clamped.saturating_sub(100).max(2700);
                        actions::set_eyecare(EyeCareMode::Custom, Some(next), &sl_k_dec);
                        cx.notify();
                    }),
                ))
                .child(slider_bar)
                .child(btn(
                    "dev-eyek-inc",
                    "+100K",
                    false,
                    !eye_pending && k_clamped < 6000,
                    cx.listener(move |_, _, _, cx| {
                        let next = (k_clamped + 100).min(6000);
                        actions::set_eyecare(EyeCareMode::Custom, Some(next), &sl_k_inc);
                        cx.notify();
                    }),
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .font(mono_font())
                .text_size(px(fs::META))
                .line_height(px(lh::META))
                .text_color(tok::faint())
                .child("2700K（暖黄）")
                .child(format!("当前 {k_clamped}K（点击刻度条或 ±100K 微调）"))
                .child("6000K（自然白）"),
        );

    let sl_sched = slow.clone();
    let cur_k_label = match eye_mode {
        EyeCareMode::Off => "6500K · 原始 Gamma".into(),
        EyeCareMode::EyeCare => "5200K · 柔和护眼".into(),
        EyeCareMode::Warm => "4000K · 深度暖屏".into(),
        EyeCareMode::Custom => format!("{custom_k}K · 自定义"),
    };

    let eyecare_panel = panel()
        .p(px(space::LG))
        .gap(px(space::MD))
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
                        .child(Icon::new(IconName::Sun).size(px(15.)).text_color(tok::amber()))
                        .child(
                            div()
                                .text_size(px(fs::SECTION))
                                .line_height(px(lh::SECTION))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(tok::text())
                                .child("护眼色温"),
                        ),
                )
                .child(
                    div()
                        .font(mono_font())
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::muted())
                        .child(cur_k_label),
                ),
        )
        .child(seg(
            "dev-eye-seg",
            &["标准 (6500K)", "护眼 (5200K)", "泛黄 (4000K)", "自定义"],
            eye_idx,
            cx,
            move |i, _| {
                if let Some(&m) = EyeCareMode::ALL.get(i) {
                    actions::set_eyecare(m, None, &sl_eye);
                }
            },
        ))
        .when(eye_mode == EyeCareMode::Custom, |el| {
            el.child(custom_row)
        })
        .child(
            div()
                .pt(px(space::SM))
                .border_t_1()
                .border_color(tok::border())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .flex_wrap()
                .child(
                    div()
                        .flex_1()
                        .min_w(px(220.))
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(tok::muted())
                        .child("生效时段（原生 Win32 Gamma 表，切回标准即恢复出厂值）"),
                )
                .child(
                    div().flex_shrink_0().child(seg(
                        "dev-eye-sched",
                        &["始终生效", "夜间 (21–07点)"],
                        if night_only { 1 } else { 0 },
                        cx,
                        move |i, _| {
                            display::set_night_only(i == 1);
                            actions::set_eyecare(display::saved_eyecare(), None, &sl_sched);
                        },
                    )),
                ),
        )
        .child(
            div()
                .text_size(px(fs::META))
                .line_height(px(lh::META))
                .text_color(tok::faint())
                .child("通过系统 Gamma 调节色温，不改动色彩空间。"),
        );

    // 3. ThinkBook Hardware Controls (moved from Hardware Info -> 设备控制)
    let snap_flip = snap_arc.clone();
    let slow_flip = slow.clone();
    let snap_fn = snap_arc.clone();
    let slow_fn = slow.clone();
    let snap_kbd = snap_arc.clone();
    let slow_kbd = slow.clone();
    let snap_sv = snap_arc.clone();
    let slow_sv = slow.clone();
    let snap_svm = snap_arc.clone();
    let slow_svm = slow.clone();

    let kbd_idx = match eff_kbd_bl.as_str() {
        "low" => 1,
        "high" => 2,
        _ => 0,
    };

    let hw_controls = rows()
        .child(row_desc(
            "开盖开机",
            Some("UEFI 固件设置，翻开屏幕自动启动；读写需管理员权限。"),
            match flip_state {
                Some(on) => barq_switch(
                    "dev-flip-sw",
                    on,
                    is_pending(slow, "flip"),
                    tok::accent_fill(),
                    cx.listener(move |_, _, _, cx| {
                        if !is_pending(&slow_flip, "flip") {
                            actions::set_flip(!on, &snap_flip, &slow_flip);
                            cx.notify();
                        }
                    }),
                )
                .into_any_element(),
                None => div()
                    .text_size(px(fs::SUB))
                    .line_height(px(lh::SUB))
                    .text_color(tok::faint())
                    .child("需管理员权限")
                    .into_any_element(),
            },
        ))
        .child(row_desc(
            "FnLock 快捷键锁定",
            Some("开启后顶排按键直接触发 F1–F12 功能键。"),
            match fnlock_state {
                Some(on) => barq_switch(
                    "dev-fnlock-sw",
                    on,
                    is_pending(slow, "fn_lock"),
                    tok::accent_fill(),
                    cx.listener(move |_, _, _, cx| {
                        if !is_pending(&slow_fn, "fn_lock") {
                            actions::set_fn_lock(!on, &snap_fn, &slow_fn);
                            cx.notify();
                        }
                    }),
                )
                .into_any_element(),
                None => div()
                    .text_size(px(fs::SUB))
                    .line_height(px(lh::SUB))
                    .text_color(tok::faint())
                    .child("驱动未就绪")
                    .into_any_element(),
            },
        ))
        .child(row_desc(
            "键盘背光",
            Some("ThinkBook EnergyDrv 键盘背光控制（三档直写回读）。"),
            seg(
                "dev-kbd-seg",
                &["关", "低", "高"],
                kbd_idx,
                cx,
                move |i, _| {
                    let mode = match i {
                        1 => "low",
                        2 => "high",
                        _ => "off",
                    };
                    actions::set_kbd_bl(mode, &snap_kbd, &slow_kbd);
                },
            )
            .into_any_element(),
        ))
        .child(row_desc(
            "智能续航",
            Some("拔掉电源后自动切换节能模式并降低后台采样频率。"),
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .child(seg(
                    "dev-saver-mode",
                    &["平衡", "极省"],
                    if snap.saver_mode == "aggressive" { 1 } else { 0 },
                    cx,
                    move |i, _| {
                        let m = if i == 1 { "aggressive" } else { "balanced" };
                        actions::set_saver(true, Some(m), &snap_svm, &slow_svm);
                    },
                ))
                .child(barq_switch(
                    "dev-saver-sw",
                    saver_on,
                    is_pending(slow, "saver"),
                    tok::accent_fill(),
                    cx.listener(move |_, _, _, cx| {
                        actions::set_saver(!saver_on, None, &snap_sv, &slow_sv);
                        cx.notify();
                    }),
                ))
                .into_any_element(),
        ));

    div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(page_title("设备控制", ""))
        .child(sect("显示与护眼", "原生 Win32 刷新率与 Gamma 色温", ""))
        .child(refresh_panel)
        .child(eyecare_panel)
        .child(sect("系统主题自动切换", "系统级全局浅/深色调度（独立于 Barq 外观，主窗口关闭依然生效）", ""))
        .child(light_switch_panel(cx))
        .child(sect("机身硬件开关", "UEFI 与 EnergyDrv 硬件写入", ""))
        .child(hw_controls)
}

fn light_switch_panel(cx: &mut Context<BarqApp>) -> impl IntoElement {
    let enabled = ls::is_enabled();
    let mode = ls::schedule_mode();
    let scope = ls::target_scope();
    let hk = ls::hotkey_preset();
    let hk_err = ls::hotkey_status();
    let sys_dark = ls::is_scope_dark(scope);
    let pt = ls::detect_powertoys_light_switch();
    let nl_avail = ls::probe_night_light_active().is_some();
    let summary = ls::schedule_summary();
    let barq_follows_system = crate::settings::get("theme").as_deref() == Some("system");

    const LIGHT_STEPS: [&str; 11] = [
        "05:00", "05:30", "06:00", "06:30", "07:00", "07:30", "08:00", "08:30", "09:00", "09:30", "10:00",
    ];
    const DARK_STEPS: [&str; 15] = [
        "16:00", "16:30", "17:00", "17:30", "18:00", "18:30", "19:00", "19:30", "20:00", "20:30", "21:00", "21:30", "22:00", "22:30", "23:00",
    ];
    const OFF_STEPS: [&str; 9] = ["-60m", "-45m", "-30m", "-15m", "0m", "+15m", "+30m", "+45m", "+60m"];

    let light_idx = (((ls::light_start_min() - 300) / 30).clamp(0, 10)) as usize;
    let dark_idx = (((ls::dark_start_min() - 960) / 30).clamp(0, 14)) as usize;
    let sr_off_idx = (((ls::sunrise_offset_min() + 60) / 15).clamp(0, 8)) as usize;
    let ss_off_idx = (((ls::sunset_offset_min() + 60) / 15).clamp(0, 8)) as usize;
    let cur_city = ls::city_idx();

    let mut body = panel();

    if pt.light_switch_enabled {
        body = body.child(
            div()
                .mx(px(space::LG))
                .mt(px(space::MD))
                .px(px(space::MD))
                .py(px(space::SM))
                .rounded(px(radius::SM))
                .bg(tok::amber().alpha(0.12))
                .text_size(px(fs::META))
                .line_height(px(lh::META))
                .text_color(tok::amber())
                .child("检测到 PowerToys Light Switch 处于开启状态。同时启用可能导致系统主题互相覆盖，建议仅保留其一。"),
        );
    }

    if enabled && !barq_follows_system {
        body = body.child(
            div()
                .mx(px(space::LG))
                .mt(px(space::SM))
                .px(px(space::MD))
                .py(px(space::XS))
                .rounded(px(radius::SM))
                .bg(tok::inset())
                .text_size(px(fs::META))
                .line_height(px(lh::META))
                .text_color(tok::muted())
                .child("提示：Barq 自身主题当前固定在浅/深色；如需 Barq 同步跟随系统变化，请在「设置 → 外观」选择「跟随系统」。"),
        );
    }

    body = body.child(row_desc(
        "系统浅深色自动切换",
        Some("由后台守护进程定时执行，开机/唤醒自动校准，写入 Personalize 并广播回读验证。"),
        div()
            .flex()
            .items_center()
            .gap(px(space::SM))
            .child(
                div()
                    .id("ls-manual-toggle")
                    .h(px(28.))
                    .px(px(10.))
                    .rounded(px(radius::SM))
                    .bg(tok::inset())
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(tok::wash_hover()))
                    .active(|s| s.bg(tok::wash_pressed()))
                    .child(
                        Icon::new(if sys_dark { IconName::Moon } else { IconName::Sun })
                            .size(px(13.))
                            .text_color(if sys_dark { tok::accent() } else { tok::amber() }),
                    )
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .line_height(px(lh::META))
                            .text_color(tok::text())
                            .child(if sys_dark { "切至浅色" } else { "切至深色" }),
                    )
                    .on_click(cx.listener(|_, _, window, cx| {
                        let _ = ls::toggle_manual("devices");
                        apply_theme(cx);
                        apply_window_backdrop(window);
                        cx.notify();
                    })),
            )
            .child(barq_switch(
                "ls-enable-sw",
                enabled,
                false,
                tok::accent_fill(),
                cx.listener(|_, _, _, cx| {
                    let next = !ls::is_enabled();
                    ls::set_enabled(next);
                    events::log(Level::Info, "ui", format!("light_switch: enabled = {next}"));
                    tray::sync_light_switch_daemon();
                    cx.notify();
                }),
            )),
    ));

    body = body.child(row_desc(
        "切换范围",
        Some("控制写入 AppsUseLightTheme（应用）与 SystemUsesLightTheme（任务栏/系统）。"),
        seg("ls-scope-seg", &["应用与系统", "仅应用", "仅系统"], scope.idx(), cx, |i, cx| {
            let sc = TargetScope::from_idx(i);
            ls::set_target_scope(sc);
            events::log(Level::Info, "ui", format!("light_switch: scope = {}", sc.as_str()));
            tray::sync_light_switch_daemon();
            cx.notify();
        }),
    ));

    body = body.child(row_desc(
        "切换方式",
        Some(summary.as_str()),
        seg(
            "ls-mode-seg",
            &["固定时间", "日出日落", "跟随夜间模式"],
            mode.idx(),
            cx,
            |i, cx| {
                let m = ScheduleMode::from_idx(i);
                ls::set_schedule_mode(m);
                events::log(Level::Info, "ui", format!("light_switch: mode = {}", m.as_str()));
                tray::sync_light_switch_daemon();
                cx.notify();
            },
        ),
    ));

    match mode {
        ScheduleMode::Fixed => {
            body = body
                .child(row_desc(
                    "浅色开始时间",
                    Some("每日切换到浅色主题的时刻（30 分钟步进）。"),
                    step_slider("ls-light-time", &LIGHT_STEPS, light_idx, true, cx, |i, cx| {
                        ls::set_light_start_min(300 + (i as i32) * 30);
                        tray::sync_light_switch_daemon();
                        cx.notify();
                    }),
                ))
                .child(row_desc(
                    "深色开始时间",
                    Some("每日切换到深色主题的时刻（支持跨午夜，手动切换保持至下一边界）。"),
                    step_slider("ls-dark-time", &DARK_STEPS, dark_idx, true, cx, |i, cx| {
                        ls::set_dark_start_min(960 + (i as i32) * 30);
                        tray::sync_light_switch_daemon();
                        cx.notify();
                    }),
                ));
        }
        ScheduleMode::Sun => {
            body = body
                .child(
                    div()
                        .border_b_1()
                        .border_color(tok::border())
                        .px(px(space::LG))
                        .py(px(space::MD))
                        .flex()
                        .flex_col()
                        .gap(px(space::SM))
                        .child(
                            div()
                                .text_size(px(fs::BODY))
                                .line_height(px(lh::BODY))
                                .text_color(tok::text())
                                .child("日出日落参考位置（纯离线 NOAA 算法）"),
                        )
                        .child(
                            div()
                                .flex()
                                .flex_wrap()
                                .gap(px(6.))
                                .children(CITY_PRESETS.iter().enumerate().map(|(i, (_, label, _, _))| {
                                    choice_chip(
                                        SharedString::from(format!("ls-city-{i}")),
                                        *label,
                                        i == cur_city,
                                        true,
                                        cx,
                                        move |cx| {
                                            ls::set_city_idx(i);
                                            tray::sync_light_switch_daemon();
                                            cx.notify();
                                        },
                                    )
                                })),
                        ),
                )
                .child(row_desc(
                    "日出偏移",
                    Some("相对当地日出时刻提前或延后切换浅色。"),
                    step_slider("ls-sr-off", &OFF_STEPS, sr_off_idx, true, cx, |i, cx| {
                        ls::set_sunrise_offset_min(-60 + (i as i32) * 15);
                        tray::sync_light_switch_daemon();
                        cx.notify();
                    }),
                ))
                .child(row_desc(
                    "日落偏移",
                    Some("相对当地日落时刻提前或延后切换深色。"),
                    step_slider("ls-ss-off", &OFF_STEPS, ss_off_idx, true, cx, |i, cx| {
                        ls::set_sunset_offset_min(-60 + (i as i32) * 15);
                        tray::sync_light_switch_daemon();
                        cx.notify();
                    }),
                ));
        }
        ScheduleMode::NightLight => {
            if !nl_avail {
                body = body.child(
                    div()
                        .mx(px(space::LG))
                        .my(px(space::SM))
                        .px(px(space::MD))
                        .py(px(space::SM))
                        .rounded(px(radius::SM))
                        .bg(tok::amber().alpha(0.10))
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(tok::amber())
                        .child("未在当前用户注册表中读到 Windows 夜间模式状态，建议改用「固定时间」或「日出日落」。"),
                );
            }
        }
    }

    body = body.child(row_desc(
        "全局切换热键",
        Some("任意界面手动切换系统浅/深色；冲突时将直接提示占用情况。"),
        seg(
            "ls-hk-seg",
            &["关闭", "Alt+Shift+D", "Ctrl+Alt+Shift+D", "Win+Ctrl+Shift+D"],
            hk.idx(),
            cx,
            |i, cx| {
                let p = HotkeyPreset::from_idx(i);
                ls::set_hotkey_preset(p);
                events::log(Level::Info, "ui", format!("light_switch: hotkey = {}", p.as_str()));
                tray::sync_light_switch_daemon();
                cx.notify();
            },
        ),
    ));

    if let Some(err) = hk_err {
        body = body.child(
            div()
                .mx(px(space::LG))
                .my(px(space::SM))
                .px(px(space::MD))
                .py(px(space::SM))
                .rounded(px(radius::SM))
                .bg(tok::red().alpha(0.12))
                .text_size(px(fs::META))
                .line_height(px(lh::META))
                .text_color(tok::red())
                .child(format!("热键冲突：{err}")),
        );
    }

    body
}
