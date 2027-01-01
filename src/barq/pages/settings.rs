//! Settings page (Ctrl+,): 通用 / 外观 / 托盘与组件 / 采样与数据 / 通知 / 关于.
//! Instant group switching (no margin/opacity slide), balanced sub-nav + form
//! + live preview layout, Windows DWM system accent swatch (idx 4),
//! and non-blocking autostart refresh.
use crate::barq::state::*;
use crate::barq::theme::{ACCENTS, ACCENT_SWATCH_ORDER, accent_hex_for, accent_idx, apply_theme, fs, h, is_dark, lh, mono_font, radius, space, tok, ui_font};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::events::{self, Level};
use crate::settings;
use crate::tray::{self, pages::*};
use gpui_kit::assets::IconName;
use gpui_kit::{Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const GROUPS: [&str; 6] = ["通用", "外观", "托盘与组件", "采样与数据", "通知", "关于"];

fn log_setting(name: &str, val: &str) {
    events::log(Level::Info, "ui", format!("setting: {name} = {val}"));
}

pub fn page(
    snap: &Snapshot,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let group = slow.lock().unwrap_or_else(|e| e.into_inner()).settings_group;
    let slow_nav = slow.clone();

    div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .child(ghost_icon_btn_tip(
                    "set-back",
                    IconName::ChevronLeft,
                    "",
                    "返回概览 (Esc)",
                    cx.listener(|_, _, _, cx| {
                        tray::PAGE.store(OVERVIEW, Ordering::Relaxed);
                        cx.notify();
                    }),
                ))
                .child(page_title("设置", "")),
        )
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(space::XXL))
                // Left sub-nav 142px (wash_selected + 3px left accent bar)
                .child(
                    div()
                        .w(px(142.))
                        .flex_shrink_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children(GROUPS.iter().enumerate().map(|(i, g)| {
                            let selected = i == group;
                            let sl = slow_nav.clone();
                            div()
                                .id(SharedString::from(format!("set-nav-{i}")))
                                .relative()
                                .overflow_hidden()
                                .h(px(h::NAV))
                                .px(px(space::MD))
                                .rounded(px(radius::SM))
                                .flex()
                                .items_center()
                                .text_size(px(fs::BODY)).line_height(px(lh::BODY))
                                .cursor_pointer()
                                .when(selected, |d| {
                                    d.bg(tok::wash_selected())
                                        .text_color(tok::text())
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(
                                            div()
                                                .absolute()
                                                .left(px(0.))
                                                .top(px(8.))
                                                .bottom(px(8.))
                                                .w(px(3.))
                                                .rounded_r(px(2.))
                                                .bg(tok::accent()),
                                        )
                                })
                                .when(!selected, |d| {
                                    d.text_color(tok::muted())
                                        .hover(|s| s.bg(tok::wash_hover()).text_color(tok::text()))
                                        .active(|s| s.bg(tok::wash_pressed()))
                                })
                                .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
                                .child(*g)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    sl.lock().unwrap_or_else(|e| e.into_inner()).settings_group = i;
                                    cx.notify();
                                }))
                        })),
                )
                // Right content (instant switch)
                .child(
                    div()
                        .flex_1()
                        .min_w(px(300.))
                        .flex()
                        .flex_col()
                        .gap(px(space::MD))
                        .child(match group {
                            0 => general(slow, cx).into_any_element(),
                            1 => appearance(snap, cx).into_any_element(),
                            2 => tray_group(cx).into_any_element(),
                            3 => sampling(cx).into_any_element(),
                            4 => notify(cx).into_any_element(),
                            _ => about(snap).into_any_element(),
                        }),
                ),
        )
}

fn setting_row(
    _border_top: bool,
    label: &str,
    tip: Option<&str>,
    right: impl IntoElement,
) -> impl IntoElement {
    let label_owned = label.to_string();
    let tip_owned = tip.map(|t| t.to_string());
    div()
        .min_w_0()
        .flex()
        .items_center()
        .min_h(px(h::ROW))
        .gap(px(space::MD))
        .px(px(space::LG))
        .py(px(space::SM))
        .border_b_1()
        .border_color(tok::border())
        .child(
            div()
                .id(SharedString::from(format!("set-lbl-{label_owned}")))
                .min_w_0()
                .text_size(px(fs::BODY))
                .line_height(px(lh::BODY))
                .text_color(tok::text())
                .when_some(tip_owned, |d, t| {
                    d.tooltip(move |w, cx| {
                        gpui_kit::component::tooltip::Tooltip::new(t.clone()).build(w, cx)
                    })
                })
                .child(label_owned),
        )
        .child(div().flex_1())
        .child(control_col(right))
}

fn general(slow: &Arc<Mutex<Slow>>, cx: &mut Context<BarqApp>) -> impl IntoElement {
    let auto_on = autostart_enabled();
    let default_admin = settings::get_bool("default_admin", true);
    let hide = settings::get("close_action").as_deref() != Some("exit");
    let slow_auto = slow.clone();
    let slow_elev = slow.clone();
    div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(
            rows()
                .child(setting_row(
                    false,
                    "开机自启",
                    Some("通过计划任务（/RL HIGHEST）登录后静默以管理员启动 daemon，无 UAC 弹窗。"),
                    barq_switch(
                        "set-autostart",
                        auto_on,
                        false,
                        tok::accent_fill(),
                        cx.listener(move |_, _, _, cx| {
                            let next = !autostart_enabled();
                            match autostart_set(next) {
                                Ok(()) => {
                                    settings::set_bool("autostart", next);
                                    log_setting("autostart", if next { "on" } else { "off" });
                                }
                                Err(e) => {
                                    toast(
                                        &mut slow_auto.lock().unwrap_or_else(|e| e.into_inner()),
                                        format!("开机自启设置失败：{e}"),
                                        true,
                                    );
                                }
                            }
                            cx.notify();
                        }),
                    ),
                ))
                .child(setting_row(
                    true,
                    "默认以管理员启动",
                    Some("下次启动主程序时自动请求管理员权限；取消 UAC 将降级为标准用户运行。"),
                    barq_switch(
                        "set-default-admin",
                        default_admin,
                        false,
                        tok::accent_fill(),
                        cx.listener(move |_, _, _, cx| {
                            let next = !settings::get_bool("default_admin", true);
                            settings::set_bool("default_admin", next);
                            log_setting("default_admin", if next { "on" } else { "off" });
                            cx.notify();
                        }),
                    ),
                ))
                .child(setting_row(
                    true,
                    "关闭窗口时",
                    Some("隐藏到托盘：窗口隐藏、daemon 继续；退出：全部停止，常驻功能失效。"),
                    seg("set-close-seg", &["隐藏到托盘", "退出"], if hide { 0 } else { 1 }, cx, |i, _| {
                        let v = if i == 0 { "hide" } else { "exit" };
                        settings::set("close_action", v);
                        log_setting("close_action", v);
                    }),
                ))
                .child(setting_row(
                    true,
                    "快捷键",
                    Some("窗口内快捷键直接生效；暂不注册全局钩子以免与其它工具冲突。"),
                    row_val("1/2/3 模式 · Ctrl+K 命令 · Ctrl+, 设置"),
                ))
                .child(setting_row(
                    true,
                    "语言",
                    Some("当前构建仅内置简体中文。"),
                    row_val("简体中文"),
                ))
                .child(setting_row(
                    true,
                    "管理员模式",
                    Some("提权后重启进程，全部驱动/UEFI 写操作可用。"),
                    if is_admin() {
                        div()
                            .font(mono_font())
                            .text_size(px(fs::SUB)).line_height(px(lh::SUB))
                            .text_color(tok::muted())
                            .child("已提权")
                            .into_any_element()
                    } else {
                        btn(
                            "set-elevate",
                            "提权",
                            false,
                            true,
                            cx.listener(move |_, _, _, cx| {
                                elevate(&slow_elev);
                                cx.notify();
                            }),
                        )
                        .into_any_element()
                    },
                )),
        )
}

fn control_col(right: impl IntoElement) -> impl IntoElement {
    div()
        .w(px(248.))
        .flex_shrink_0()
        .flex()
        .items_center()
        .justify_end()
        .child(right)
}

fn appearance(snap: &Snapshot, cx: &mut Context<BarqApp>) -> impl IntoElement {
    let cur_theme = settings::get("theme").unwrap_or_else(|| "dark".into());
    let theme_idx = match cur_theme.as_str() {
        "system" => 0,
        "light" => 1,
        _ => 2,
    };
    let cur_accent = accent_idx();
    let dark = is_dark();
    let mica_on = settings::get_bool("mica", false);
    let anim_on = settings::get_bool("anim", true);
    let density_idx = match settings::get("density").as_deref() {
        Some("compact") => 0,
        Some("loose") => 2,
        _ => 1,
    };
    div()
        .flex()
        .flex_wrap()
        .items_start()
        .gap(px(16.))
        .child(
            div()
                .flex_1()
                .min_w(px(380.))
                .flex()
                .flex_col()
                .gap(px(space::MD))
                .child(
                    rows()
                .child(setting_row(
                    false,
                    "主题",
                    Some("深色为默认与定稿基准；浅色采用灰蓝压暗调。跟随系统随 Windows 应用模式自动切换。"),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(2.))
                        .p(px(3.))
                        .rounded(px(radius::SM))
                        .bg(tok::inset())
                        .children(["跟随系统", "浅色", "深色"].into_iter().enumerate().map(|(i, label)| {
                            let active = i == theme_idx;
                            div()
                                .id(SharedString::from(format!("set-theme-seg-{i}")))
                                .h(px(24.))
                                .px(px(space::MD))
                                .rounded(px(radius::XS))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(px(fs::SUB))
                                .line_height(px(lh::SUB))
                                .cursor_pointer()
                                .when(active, |d| d.bg(tok::panel()).shadow_xs().text_color(tok::accent()).font_weight(FontWeight::MEDIUM))
                                .when(!active, |d| d.text_color(tok::muted()).hover(|s| s.text_color(tok::text())))
                                .child(label)
                                .on_click(cx.listener(move |_, _, window, cx| {
                                    let v = ["system", "light", "dark"][i];
                                    settings::set("theme", v);
                                    log_setting("theme", v);
                                    apply_theme(cx);
                                    crate::barq::theme::apply_window_backdrop(window);
                                    cx.notify();
                                }))
                        })),
                ))
                .child(setting_row(
                    true,
                    "强调色",
                    Some("强调色只用于选中态、焦点环和主按钮；遥测颜色保持固定。"),
                    div()
                        .flex()
                        .items_center()
                        .justify_end()
                        .gap(px(space::SM))
                        .children(ACCENT_SWATCH_ORDER.iter().map(|&i| {
                            let (name, _, _, _) = ACCENTS[i];
                            let hex = accent_hex_for(i, dark);
                            let selected = i == cur_accent;
                            div()
                                .id(SharedString::from(format!("accent-{i}")))
                                .size(px(28.))
                                .rounded_full()
                                .border_2()
                                .border_color(if selected { tok::accent() } else { tok::panel().alpha(0.0) })
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(tok::wash_hover()))
                                .active(|s| s.bg(tok::wash_pressed()))
                                .focus_visible(|s| s.border_color(tok::focus_ring()))
                                .tooltip(move |window, cx| {
                                    gpui_kit::component::tooltip::Tooltip::new(name).build(window, cx)
                                })
                                .child(
                                    div()
                                        .size(px(18.))
                                        .rounded_full()
                                        .bg(gpui_kit::rgb(hex)),
                                )
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    settings::set_u64("accent", i as u64);
                                    log_setting("accent", name);
                                    apply_theme(cx);
                                    cx.notify();
                                }))
                        }))
                        .child(
                            div()
                                .id("accent-system")
                                .h(px(24.))
                                .px(px(space::SM))
                                .rounded(px(radius::SM))
                                .flex()
                                .items_center()
                                .border_1()
                                .border_color(if cur_accent == 4 { tok::accent() } else { tok::border() })
                                .bg(if cur_accent == 4 { tok::wash_selected() } else { tok::inset() })
                                .text_size(px(fs::META)).line_height(px(lh::META))
                                .text_color(if cur_accent == 4 { tok::text() } else { tok::muted() })
                                .cursor_pointer()
                                .hover(|s| s.bg(tok::wash_hover()).text_color(tok::text()))
                                .active(|s| s.bg(tok::wash_pressed()))
                                .focus_visible(|s| s.border_color(tok::focus_ring()))
                                .child("系统")
                                .on_click(cx.listener(|_, _, _, cx| {
                                    settings::set_u64("accent", 4);
                                    log_setting("accent", "系统");
                                    apply_theme(cx);
                                    cx.notify();
                                })),
                        ),
                ))
                .child(setting_row(
                    true,
                    "Mica 材质",
                    Some("Windows 11 窗口背景材质，开启后背景层自动半透明以透出桌面色调，浅/深色即时切换。"),
                    barq_switch(
                        "set-mica-sw",
                        mica_on,
                        false,
                        tok::accent_fill(),
                        cx.listener(move |_, _, window, cx| {
                            let next = !settings::get_bool("mica", false);
                            settings::set_bool("mica", next);
                            log_setting("mica", if next { "on" } else { "off" });
                            apply_theme(cx);
                            crate::barq::theme::apply_window_backdrop(window);
                            cx.notify();
                        }),
                    ),
                ))
                .child(setting_row(
                    true,
                    "界面动画",
                    Some("关闭后弹层与图表直接切换。系统关闭动画效果时自动关闭。"),
                    barq_switch(
                        "set-anim-sw",
                        anim_on,
                        false,
                        tok::accent_fill(),
                        cx.listener(move |_, _, _, cx| {
                            let next = !settings::get_bool("anim", true);
                            settings::set_bool("anim", next);
                            log_setting("anim", if next { "on" } else { "off" });
                            cx.set_reduce_motion(!next);
                            cx.notify();
                        }),
                    ),
                ))
                .child(setting_row(
                    true,
                    "界面密度",
                    Some("调整内容区边距。"),
                    seg("set-density-seg", &["紧凑", "标准", "宽松"], density_idx, cx, |i, cx| {
                        let v = ["compact", "standard", "loose"][i];
                        settings::set("density", v);
                        log_setting("density", v);
                        cx.notify();
                    }),
                )),
                )
                .child(light_switch_card(theme_idx, cx))
        )
        .child(appearance_preview(snap))
}

fn light_switch_card(theme_idx: usize, cx: &mut Context<BarqApp>) -> impl IntoElement {
    use crate::light_switch::{self as ls, CITY_PRESETS, HotkeyPreset, ScheduleMode, TargetScope};
    use gpui_kit::component::Icon;

    let enabled = ls::is_enabled();
    let mode = ls::schedule_mode();
    let scope = ls::target_scope();
    let hk = ls::hotkey_preset();
    let hk_err = ls::hotkey_status();
    let sys_dark = ls::is_scope_dark(scope);
    let pt = ls::detect_powertoys_light_switch();
    let nl_avail = ls::probe_night_light_active().is_some();
    let summary = ls::schedule_summary();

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

    let mut body = div().flex().flex_col();

    // PowerToys coexistence warning banner (read-only detection)
    if pt.light_switch_enabled {
        body = body.child(
            div()
                .mb(px(space::SM))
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

    // Reminder if Barq itself is pinned to Light/Dark instead of following system
    if enabled && theme_idx != 0 {
        body = body.child(
            div()
                .mb(px(space::SM))
                .px(px(space::MD))
                .py(px(space::XS))
                .rounded(px(radius::SM))
                .bg(tok::inset())
                .text_size(px(fs::META))
                .line_height(px(lh::META))
                .text_color(tok::muted())
                .child("提示：上方 Barq 主题当前为固定模式；设为「跟随系统」后 Barq 窗口也会同步切换。"),
        );
    }

    // Master enable + immediate Sun/Moon toggle
    body = body.child(setting_row(
        false,
        "系统浅深色自动切换",
        Some("由后台托盘守护进程定时执行（主窗口关闭也生效），开机/唤醒自动校准，写入 Personalize 并广播回读验证。"),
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
                        let _ = ls::toggle_manual("settings");
                        apply_theme(cx);
                        crate::barq::theme::apply_window_backdrop(window);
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
                    log_setting("ls_enabled", if next { "on" } else { "off" });
                    tray::sync_light_switch_daemon();
                    cx.notify();
                }),
            )),
    ));

    // Scope row (Apps + System / Apps only / System only)
    body = body.child(setting_row(
        true,
        "切换范围",
        Some("控制写入 AppsUseLightTheme（应用）与 SystemUsesLightTheme（任务栏/系统）。"),
        seg("ls-scope-seg", &["应用与系统", "仅应用", "仅系统"], scope.idx(), cx, |i, cx| {
            let sc = TargetScope::from_idx(i);
            ls::set_target_scope(sc);
            log_setting("ls_scope", sc.as_str());
            tray::sync_light_switch_daemon();
            cx.notify();
        }),
    ));

    // Schedule mode row
    body = body.child(setting_row(
        true,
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
                log_setting("ls_mode", m.as_str());
                tray::sync_light_switch_daemon();
                cx.notify();
            },
        ),
    ));

    // Mode-specific configuration
    match mode {
        ScheduleMode::Fixed => {
            body = body
                .child(setting_row(
                    true,
                    "浅色开始时间",
                    Some("每日切换到浅色主题的时刻（30 分钟步进）。"),
                    step_slider("ls-light-time", &LIGHT_STEPS, light_idx, true, cx, |i, cx| {
                        ls::set_light_start_min(300 + (i as i32) * 30);
                        tray::sync_light_switch_daemon();
                        cx.notify();
                    }),
                ))
                .child(setting_row(
                    true,
                    "深色开始时间",
                    Some("每日切换到深色主题的时刻（支持跨午夜，手动切换会保持至下一边界）。"),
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
                        .border_t_1()
                        .border_color(tok::border())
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
                .child(setting_row(
                    true,
                    "日出偏移",
                    Some("相对当地日出时刻提前或延后切换浅色。"),
                    step_slider("ls-sr-off", &OFF_STEPS, sr_off_idx, true, cx, |i, cx| {
                        ls::set_sunrise_offset_min(-60 + (i as i32) * 15);
                        tray::sync_light_switch_daemon();
                        cx.notify();
                    }),
                ))
                .child(setting_row(
                    true,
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
                        .mt(px(space::XS))
                        .mb(px(space::XS))
                        .px(px(space::MD))
                        .py(px(space::SM))
                        .rounded(px(radius::SM))
                        .bg(tok::amber().alpha(0.10))
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(tok::amber())
                        .child("未在当前用户注册表中读到 Windows 夜间模式状态（可能尚未启用过夜间模式或系统版本格式不同）。建议改用「固定时间」或「日出日落」。"),
                );
            }
        }
    }

    // Global hotkey row + explicit conflict reporting
    body = body.child(setting_row(
        true,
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
                log_setting("ls_hotkey", p.as_str());
                tray::sync_light_switch_daemon();
                cx.notify();
            },
        ),
    ));

    if let Some(err) = hk_err {
        body = body.child(
            div()
                .mt(px(space::XS))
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

    rows().child(body)
}

fn preview_metric(label: &str, value: &str, unit: &str, series: &[f32], color: gpui_kit::Hsla) -> impl IntoElement {
    div()
        .min_w_0()
        .flex_1()
        .rounded(px(radius::SM))
        .bg(tok::panel())
        .border_1()
        .border_color(tok::border())
        .px(px(space::SM))
        .pt(px(space::XS))
        .pb(px(2.))
        .child(div().text_size(px(fs::META)).line_height(px(lh::META)).text_color(tok::muted()).child(label.to_string()))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(3.))
                .child(div().font(ui_font()).text_size(px(16.)).line_height(px(20.)).font_weight(FontWeight::NORMAL).text_color(tok::text()).truncate().child(value.to_string()))
                .child(div().text_size(px(9.)).line_height(px(12.)).text_color(tok::muted()).child(unit.to_string())),
        )
        .child(sparkline_canvas(series, 100.0, color, 34.0, true))
}

fn appearance_preview(snap: &Snapshot) -> impl IntoElement {
    let cpu_big = if snap.mon.cards.cpu_big == "…" { "—".to_string() } else { snap.mon.cards.cpu_big.clone() };
    let mem_big = if snap.mon.cards.mem_big == "…" { "—".to_string() } else { snap.mon.cards.mem_big.clone() };
    let mode = match snap.perf { "saving" => "节能", "intelligent" => "均衡", "performance" | "geek" => "野兽", _ => "未知" };
    let cpu_series = snap.mon.cpu.clone();
    let mem_series = snap.mon.mem.clone();
    div()
        .w(px(292.))
        .flex_shrink_0()
        .pl(px(space::LG))
        .border_l_1()
        .border_color(tok::border())
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(div().text_size(px(fs::SECTION)).line_height(px(lh::SECTION)).font_weight(FontWeight::MEDIUM).text_color(tok::text()).child("外观预览"))
        .child(div().text_size(px(fs::SUB)).line_height(px(lh::SUB)).text_color(tok::muted()).child("主题、强调色与材质即时应用到整个窗口。"))
        .child(
            div()
                .rounded(px(radius::MD))
                .border_1()
                .border_color(tok::border2())
                .bg(tok::frame())
                .overflow_hidden()
                .child(
                    div()
                        .h(px(30.))
                        .px(px(space::MD))
                        .flex()
                        .items_center()
                        .gap(px(space::SM))
                        .bg(tok::sidebar())
                        .child(status_dot(tok::green()))
                        .child(div().text_size(px(fs::META)).line_height(px(lh::META)).text_color(tok::muted()).child("Barq")),
                )
                .child(
                    div()
                        .flex()
                        .h(px(178.))
                        .child(
                            div()
                                .w(px(58.))
                                .p(px(space::SM))
                                .flex()
                                .flex_col()
                                .gap(px(space::SM))
                                .bg(tok::sidebar())
                                .child(div().h(px(8.)).rounded_full().bg(tok::wash_selected()).border_l_2().border_color(tok::accent()))
                                .child(div().h(px(8.)).rounded_full().bg(tok::panel2()))
                                .child(div().h(px(8.)).rounded_full().bg(tok::panel2()))
                                .child(div().h(px(8.)).rounded_full().bg(tok::panel2())),
                        )
                        .child(
                            div()
                                .flex_1()
                                .p(px(space::MD))
                                .bg(tok::paper())
                                .flex()
                                .flex_col()
                                .gap(px(space::SM))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .child(div().text_size(px(fs::SUB)).line_height(px(lh::SUB)).font_weight(FontWeight::MEDIUM).text_color(tok::text()).child("概览"))
                                        .child(div().flex_1())
                                        .child(
                                            div()
                                                .flex()
                                                .gap(px(2.))
                                                .p(px(2.))
                                                .rounded(px(radius::XS))
                                                .bg(tok::inset())
                                                .children(["节能", "均衡", "野兽"].into_iter().map(|name| {
                                                    div()
                                                        .px(px(5.))
                                                        .py(px(2.))
                                                        .rounded(px(radius::XS))
                                                        .bg(if name == mode { tok::accent_fill() } else { tok::inset() })
                                                        .text_size(px(9.)).line_height(px(12.))
                                                        .text_color(if name == mode { tok::on_accent() } else { tok::faint() })
                                                        .child(name)
                                                })),
                                        ),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(space::XS))
                                        .child(preview_metric("CPU", &cpu_big, "%", &cpu_series, tok::metric_cpu()))
                                        .child(preview_metric("内存", &mem_big, "GB", &mem_series, tok::metric_mem())),
                                )
                                .child(
                                    div()
                                        .h(px(26.))
                                        .flex()
                                        .items_center()
                                        .gap(px(space::SM))
                                        .px(px(space::SM))
                                        .rounded(px(radius::SM))
                                        .bg(tok::panel())
                                        .border_1()
                                        .border_color(tok::border())
                                        .text_size(px(fs::META)).line_height(px(lh::META))
                                        .text_color(tok::muted())
                                        .child("强调色开关示例")
                                        .child(div().flex_1())
                                        .child(div().text_color(tok::accent()).child("已开启"))
                                        .child(
                                            div()
                                                .relative()
                                                .w(px(32.))
                                                .h(px(18.))
                                                .rounded_full()
                                                .bg(tok::accent_fill())
                                                .border_1()
                                                .border_color(tok::accent_fill())
                                                .child(
                                                    div()
                                                        .absolute()
                                                        .top(px(2.))
                                                        .left(px(15.))
                                                        .size(px(12.))
                                                        .rounded_full()
                                                        .bg(tok::on_accent()),
                                                ),
                                        ),
                                ),
                        ),
                ),
        )
        .child(div().text_size(px(fs::META)).line_height(px(lh::META)).text_color(tok::faint()).child("当前 CPU 实时值 · 强调色不染色遥测指标"))
}

fn tray_group(cx: &mut Context<BarqApp>) -> impl IntoElement {
    let flyout_on = settings::get_bool("flyout", true);
    div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(
            rows()
                .child(setting_row(
                    false,
                    "托盘飞出面板",
                    Some("左键托盘图标弹出快捷面板；失焦自动收起。"),
                    barq_switch(
                        "set-flyout-sw",
                        flyout_on,
                        false,
                        tok::accent_fill(),
                        cx.listener(move |_, _, _, cx| {
                            let next = !settings::get_bool("flyout", true);
                            settings::set_bool("flyout", next);
                            log_setting("flyout", if next { "on" } else { "off" });
                            cx.notify();
                        }),
                    ),
                ))
                .child(setting_row(
                    true,
                    "托盘图标样式",
                    Some("走势 / 占比 / 数字样式后续版本提供；当前为静态图标。"),
                    row_val("静态图标"),
                )),
        )
}

fn sampling(cx: &mut Context<BarqApp>) -> impl IntoElement {
    use crate::telemetry::recorder;
    let cur = sample_interval();
    let opts = [0.5f32, 1.0, 2.0, 5.0];
    let idx = opts.iter().position(|&o| (o - cur).abs() < 0.01).unwrap_or(1);
    let span = crate::history::span_minutes();
    let rec_on = recorder::is_enabled();
    let keep_days = recorder::retention_days();
    let keep_opts = [3u64, 7, 14, 30];
    let keep_idx = keep_opts.iter().position(|&d| d == keep_days).unwrap_or(1);
    let (rec_files, rec_bytes) = recorder::log_stats();
    let rec_stat = if rec_files == 0 {
        "暂无记录文件".to_string()
    } else {
        format!("{rec_files} 个 CSV · {:.1} KB", rec_bytes as f64 / 1024.0)
    };
    let curve_open = settings::get_bool("sensor_curve_preview", false);
    let metric_idx = (settings::get_u64("sensor_curve_metric", 0) as usize)
        .min(recorder::RecordMetric::ALL.len().saturating_sub(1));
    let active_metric = recorder::RecordMetric::ALL[metric_idx];

    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(
            rows()
                .child(setting_row(
                    false,
                    "刷新间隔",
                    Some("窗口可见时的采样间隔；隐藏时自动降为 5s / 事件驱动。"),
                    step_slider("set-sample-sl", &["0.5s", "1s", "2s", "5s"], idx, true, cx, |i, _| {
                        let v = ["0.5", "1", "2", "5"][i];
                        settings::set("sample_secs", v);
                        log_setting("sample_secs", v);
                        notify_visible();
                    }),
                ))
                .child(setting_row(
                    true,
                    "传感器 CSV 记录",
                    Some("复用既有采样循环，每 5 秒批量落盘，无额外轮询开销；可直接在本页查看历史记录曲线。"),
                    barq_switch(
                        "set-rec-sw",
                        rec_on,
                        false,
                        tok::accent_fill(),
                        cx.listener(move |_, _, _, cx| {
                            let next = !recorder::is_enabled();
                            recorder::set_enabled(next);
                            log_setting("sensor_record", if next { "on" } else { "off" });
                            cx.notify();
                        }),
                    ),
                ))
                .child(setting_row(
                    true,
                    "传感器记录保留天数",
                    Some("超出天数的旧 CSV 文件会在次日落盘时自动清理。"),
                    step_slider(
                        "set-rec-days",
                        &["3 天", "7 天", "14 天", "30 天"],
                        keep_idx,
                        true,
                        cx,
                        move |i, _| {
                            let d = keep_opts[i];
                            recorder::set_retention_days(d);
                            log_setting("sensor_record_retention_days", &format!("{d}d"));
                        },
                    ),
                ))
                .child(setting_row(
                    true,
                    "传感器记录文件",
                    Some(&rec_stat),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::SM))
                        .child(btn(
                            "set-rec-curve",
                            if curve_open { "收起记录曲线" } else { "查看记录曲线" },
                            curve_open,
                            true,
                            cx.listener(move |_, _, _, cx| {
                                settings::set_bool("sensor_curve_preview", !curve_open);
                                cx.notify();
                            }),
                        ))
                        .child(btn("set-rec-dir", "打开目录", false, true, |_, _, _| {
                            let dir = recorder::logs_dir();
                            let _ = std::fs::create_dir_all(&dir);
                            crate::ffi::open_in_explorer(&dir);
                        }))
                        .child(btn(
                            "set-rec-clear",
                            "清空",
                            false,
                            rec_files > 0,
                            cx.listener(|_, _, _, cx| {
                                let _ = recorder::clear_logs();
                                log_setting("sensor_record", "cleared");
                                cx.notify();
                            }),
                        )),
                ))
                .child(setting_row(
                    true,
                    "电池历史",
                    Some("每分钟记录一点电量，保留 24h，仅存本机。"),
                    row_val(&format!("已记录 {span} 分钟")),
                ))
                .child(setting_row(
                    true,
                    "事件日志",
                    None,
                    btn("set-open-log", "打开日志文件", false, true, |_, _, _| {
                        crate::ffi::open_in_explorer(&events::log_path());
                    }),
                )),
        );

    if curve_open {
        let series = recorder::read_recent_series(active_metric, 120);
        let unit = active_metric.unit();
        let stats_txt = if series.len() >= 2 {
            let min_v = series.iter().copied().fold(f32::INFINITY, f32::min);
            let max_v = series.iter().copied().fold(f32::NEG_INFINITY, f32::max);
            let avg_v = series.iter().sum::<f32>() / (series.len() as f32);
            let last_v = series.last().copied().unwrap_or(0.0);
            format!(
                "最近 {} 点 · 当前 {:.1}{unit} · 均值 {:.1}{unit} · 范围 {:.1}–{:.1}{unit}",
                series.len(),
                last_v,
                avg_v,
                min_v,
                max_v
            )
        } else {
            "当前尚未产生足够 CSV 采样点（请开启上方「传感器 CSV 记录」并等待 10 秒以上）。".into()
        };
        let ymax = match active_metric {
            recorder::RecordMetric::CpuPct
            | recorder::RecordMetric::MemPct
            | recorder::RecordMetric::GpuPct => 100.0,
            recorder::RecordMetric::CpuTemp => 105.0,
            _ => series
                .iter()
                .copied()
                .map(f32::abs)
                .fold(10.0_f32, f32::max)
                * 1.15,
        };
        let plot_vals: Vec<f32> = series.iter().map(|v| v.abs()).collect();
        root = root.child(
            panel()
                .p(px(space::LG))
                .gap(px(space::SM))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(space::SM))
                        .flex_wrap()
                        .child(
                            div()
                                .text_size(px(fs::BODY))
                                .line_height(px(lh::BODY))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(tok::text())
                                .child("传感器历史记录曲线（当日最新 CSV）"),
                        )
                        .child(
                            div()
                                .font(mono_font())
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::muted())
                                .child(stats_txt),
                        ),
                )
                .child({
                    let labels: Vec<&str> = recorder::RecordMetric::ALL.iter().map(|m| m.label()).collect();
                    seg("set-rec-metric-seg", &labels, metric_idx, cx, |i, _| {
                        settings::set_u64("sensor_curve_metric", i as u64);
                    })
                })
                .child(if plot_vals.len() >= 2 {
                    div()
                        .w_full()
                        .h(px(92.))
                        .rounded(px(radius::SM))
                        .bg(tok::inset())
                        .border_1()
                        .border_color(tok::border())
                        .p(px(4.))
                        .child(sparkline_canvas(&plot_vals, ymax, tok::accent(), 82.0, false))
                        .into_any_element()
                } else {
                    div()
                        .h(px(64.))
                        .rounded(px(radius::SM))
                        .bg(tok::inset())
                        .border_1()
                        .border_color(tok::border())
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::faint())
                        .child("暂无可绘制的 CSV 记录数据")
                        .into_any_element()
                }),
        );
    }

    root
}

fn notify(cx: &mut Context<BarqApp>) -> impl IntoElement {
    let osd_on = settings::get_bool("osd", true);
    let dur_cur = crate::barq::osd::osd_duration_ms();
    let dur_opts = [1000u64, 1500, 2500, 4000];
    let dur_idx = dur_opts.iter().position(|&o| o == dur_cur).unwrap_or(1);
    let opa_cur = settings::get_u64("osd_opacity_pct", 92);
    let opa_opts = [65u64, 80, 92, 100];
    let opa_idx = opa_opts.iter().position(|&o| o == opa_cur).unwrap_or(2);
    let pos_cur = crate::barq::osd::osd_position();

    let alerts_on = settings::get_bool("alerts", true);
    let mem_cur = settings::get_u64("mem_threshold", 92);
    let mem_opts = [85u64, 90, 92, 95];
    let mem_idx = mem_opts.iter().position(|&o| o == mem_cur).unwrap_or(2);
    let temp_cur = settings::get_u64("temp_threshold", 95);
    let batt_cur = settings::get_u64("batt_threshold", 20);
    let batt_opts = [10u64, 15, 20, 30];
    let batt_idx = batt_opts.iter().position(|&o| o == batt_cur).unwrap_or(2);
    div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(
            rows()
                .child(setting_row(
                    false,
                    "模式切换 OSD",
                    Some("Fn+Q / 托盘 / UI 切换模式时在屏幕显示无焦点浮层（点击穿透、不抢焦点）。"),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::SM))
                        .child(btn(
                            "set-osd-preview",
                            "预览",
                            false,
                            true,
                            cx.listener(|_, _, _, cx| {
                                crate::barq::osd::show_preview();
                                cx.notify();
                            }),
                        ))
                        .child(barq_switch(
                            "set-osd-sw",
                            osd_on,
                            false,
                            tok::accent_fill(),
                            cx.listener(move |_, _, _, cx| {
                                let next = !settings::get_bool("osd", true);
                                settings::set_bool("osd", next);
                                log_setting("osd", if next { "on" } else { "off" });
                                cx.notify();
                            }),
                        )),
                ))
                .child(setting_row(
                    true,
                    "OSD 展示时长",
                    Some("修改后立即弹出预览。"),
                    step_slider("set-osd-dur", &["1s", "1.5s", "2.5s", "4s"], dur_idx, true, cx, move |i, _| {
                        let v = dur_opts[i];
                        settings::set_u64("osd_duration_ms", v);
                        log_setting("osd_duration_ms", &format!("{v}ms"));
                        crate::barq::osd::show_preview();
                    }),
                ))
                .child(setting_row(
                    true,
                    "OSD 透明度",
                    Some("控制浮层背景不透明度，修改后立即弹出预览。"),
                    step_slider("set-osd-opa", &["65%", "80%", "92%", "100%"], opa_idx, true, cx, move |i, _| {
                        let v = opa_opts[i];
                        settings::set_u64("osd_opacity_pct", v);
                        log_setting("osd_opacity_pct", &format!("{v}%"));
                        crate::barq::osd::show_preview();
                    }),
                ))
                .child(setting_row(
                    true,
                    "OSD 显示位置",
                    Some("点击屏幕示意图六方位切换，立即弹出预览。"),
                    osd_position_picker("set-osd-pos", &pos_cur, cx, |k, _| {
                        settings::set("osd_position", k);
                        log_setting("osd_position", k);
                        crate::barq::osd::show_preview();
                    }),
                ))
                .child(setting_row(
                    true,
                    "传感器实时 OSD 条",
                    Some("在窗口顶部右侧悬浮展示所选实时传感器读数，不影响页面操作。"),
                    barq_switch(
                        "set-sosd-sw",
                        settings::get_bool("sensor_osd_on", false),
                        false,
                        tok::accent_fill(),
                        cx.listener(move |_, _, _, cx| {
                            let next = !settings::get_bool("sensor_osd_on", false);
                            settings::set_bool("sensor_osd_on", next);
                            log_setting("sensor_osd_on", if next { "on" } else { "off" });
                            cx.notify();
                        }),
                    ),
                ))
                .child(setting_row(
                    true,
                    "传感器 OSD 指标",
                    Some("勾选需要在传感器 OSD 条中显示的读数项。"),
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .flex_wrap()
                        .justify_end()
                        .children(
                            [
                                ("sensor_osd_cpu_load", "CPU%", true),
                                ("sensor_osd_cpu_temp", "温度", true),
                                ("sensor_osd_cpu_power", "功耗", true),
                                ("sensor_osd_gpu", "GPU", false),
                                ("sensor_osd_mem", "内存", true),
                                ("sensor_osd_batt", "电池", false),
                                ("sensor_osd_net", "网络", false),
                            ]
                            .into_iter()
                            .map(|(k, lbl, def)| {
                                let on = settings::get_bool(k, def);
                                choice_chip(format!("set-sosd-{k}"), lbl, on, true, cx, move |_| {
                                    settings::set_bool(k, !on);
                                })
                            }),
                        ),
                ))
                .child(setting_row(
                    true,
                    "阈值告警",
                    Some("仅持续超限时提醒（OSD + 日志），单次尖峰不打扰。"),
                    barq_switch(
                        "set-alerts-sw",
                        alerts_on,
                        false,
                        tok::accent_fill(),
                        cx.listener(move |_, _, _, cx| {
                            let next = !settings::get_bool("alerts", true);
                            settings::set_bool("alerts", next);
                            log_setting("alerts", if next { "on" } else { "off" });
                            cx.notify();
                        }),
                    ),
                ))
                .child(setting_row(
                    true,
                    "内存阈值",
                    None,
                    step_slider("set-mem-th", &["85%", "90%", "92%", "95%"], mem_idx, true, cx, move |i, _| {
                        let v = mem_opts[i];
                        settings::set_u64("mem_threshold", v);
                        log_setting("mem_threshold", &format!("{v}%"));
                    }),
                ))
                .child(setting_row(
                    true,
                    "温度阈值",
                    Some("需启用传感器，支持 1°C 精确步进。"),
                    range_slider("set-temp-th", 80, 100, 1, temp_cur, "°C", true, cx, move |v, _| {
                        settings::set_u64("temp_threshold", v);
                        log_setting("temp_threshold", &format!("{v}°C"));
                    }),
                ))
                .child(setting_row(
                    true,
                    "电量阈值",
                    Some("使用电池且低于阈值时提醒一次。"),
                    step_slider("set-batt-th", &["10%", "15%", "20%", "30%"], batt_idx, true, cx, move |i, _| {
                        let v = batt_opts[i];
                        settings::set_u64("batt_threshold", v);
                        log_setting("batt_threshold", &format!("{v}%"));
                    }),
                )),
        )
}

fn about(snap: &Snapshot) -> impl IntoElement {
    let sensor_state = match snap.mon.sensor_state {
        1 => "运行中（PawnIO IntelMSR）",
        2 => "读取失败已停用",
        _ => "未启用",
    };
    let machine = crate::hwinfo::hw().machine;
    let model_intro = if machine.is_empty() {
        "Barq 是专为 ThinkBook 14+ 打造的系统工具，提供性能模式切换、实时硬件遥测、电源与电池管理、网络诊断、音视频控制、硬件信息与系统清理。".to_string()
    } else if machine.to_ascii_lowercase().contains("thinkbook") {
        format!("Barq 是专为 {machine} 打造的系统工具，提供性能模式切换、实时硬件遥测、电源与电池管理、网络诊断、音视频控制、硬件信息与系统清理。")
    } else {
        format!("Barq 是专为 ThinkBook 14+（{machine}）打造的系统工具，提供性能模式切换、实时硬件遥测、电源与电池管理、网络诊断、音视频控制、硬件信息与系统清理。")
    };
    div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .child(
            panel()
                .p(px(space::LG))
                .flex()
                .flex_col()
                .gap(px(space::SM))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(space::SM))
                        .child(
                            div()
                                .text_size(px(fs::SECTION))
                                .line_height(px(lh::SECTION))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(tok::text())
                                .child("Barq"),
                        )
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::faint())
                                .child(concat!("v", env!("CARGO_PKG_VERSION"), " · Rust · GPUI")),
                        ),
                )
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .line_height(px(lh::BODY))
                        .text_color(tok::muted())
                        .child(model_intro),
                )
                .child(
                    div()
                        .pt(px(space::XS))
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::faint())
                        .child("开源协议：AGPL-3.0-or-later。遥测数据层与图表核心部分改编自 Argus（AGPL-3.0-or-later），完整对应源码随发布包同步提供，第三方许可详见 THIRD-PARTY-NOTICES。"),
                ),
        )
        .child(
            rows()
                .child(setting_row(false, "版本", None, row_val(concat!("v", env!("CARGO_PKG_VERSION")))))
                .child(setting_row(
                    true,
                    "后台进程",
                    Some("daemon 与 UI 分进程运行；关闭主窗口仅退出 UI，daemon 保持低内存常驻。"),
                    row_val(&format!("运行中 · PID {}", tray::daemon_pid())),
                ))
                .child(setting_row(true, "传感器", None, row_val(sensor_state)))
                .child(setting_row(
                    true,
                    "开源协议",
                    Some("AGPL-3.0-or-later · 完整对应源码随发布包同步提供"),
                    row_val("AGPL-3.0-or-later"),
                ))
                .child(setting_row(
                    true,
                    "配置文件",
                    None,
                    btn("set-open-dir", "打开目录", false, true, |_, _, _| {
                        let p = events::log_path();
                        if let Some(dir) = p.parent() {
                            crate::ffi::open_in_explorer(dir);
                        }
                    }),
                )),
        )
}

// ---- autostart via Windows Scheduled Task (/RL HIGHEST) ----

const TASK_NAME: &str = "Barq";
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VAL: &str = "Barq";

static AUTOSTART_CACHE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
static AUTOSTART_REFRESHING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
const AUTOSTART_TTL: Duration = Duration::from_secs(5);

/// Non-blocking autostart check: returns last known value immediately and
/// refreshes `schtasks /Query` off the UI thread (Arke: "waiting is a bug").
fn autostart_enabled() -> bool {
    let cached = {
        let g = AUTOSTART_CACHE.lock().unwrap_or_else(|e| e.into_inner());
        *g
    };
    let needs_refresh = match cached {
        Some((at, _)) => at.elapsed() >= AUTOSTART_TTL,
        None => true,
    };
    if needs_refresh && !AUTOSTART_REFRESHING.swap(true, Ordering::Relaxed) {
        std::thread::spawn(|| {
            let val = query_autostart_enabled();
            *AUTOSTART_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), val));
            AUTOSTART_REFRESHING.store(false, Ordering::Relaxed);
            crate::tray::wake_ui();
        });
    }
    cached.map(|(_, v)| v).unwrap_or_else(|| settings::get_bool("autostart", false))
}

fn query_autostart_enabled() -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("schtasks")
        .args(["/Query", "/TN", TASK_NAME])
        .creation_flags(0x0800_0000)
        .output()
        .map(|out| out.status.success())
        .unwrap_or(false)
}

fn remove_legacy_run_key() {
    use crate::ffi::*;
    #[link(name = "advapi32")]
    extern "system" {
        fn RegDeleteValueW(key: HANDLE, name: *const u16) -> i32;
    }
    const KEY_SET_VALUE: u32 = 0x0002;
    unsafe {
        let mut key: HANDLE = std::ptr::null_mut();
        let hkcu = 0x8000_0001isize as HANDLE;
        if RegOpenKeyExW(hkcu, wide(RUN_KEY).as_ptr(), 0, KEY_READ | KEY_SET_VALUE, &mut key) == 0 {
            let _ = RegDeleteValueW(key, wide(RUN_VAL).as_ptr());
            RegCloseKey(key);
        }
    }
}

fn autostart_set(on: bool) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    if on {
        if !is_admin() {
            return Err("需要管理员权限，请先点击「提权」".into());
        }
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        let script = r#"
$ErrorActionPreference = 'Stop'
$exe = $env:BARQ_AUTOSTART_EXE
$user = [System.Security.Principal.WindowsIdentity]::GetCurrent().Name
$action = New-ScheduledTaskAction -Execute $exe -Argument 'tray'
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
$settings = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
Register-ScheduledTask -TaskName 'Barq' -Action $action -Trigger $trigger -Settings $settings -Principal $principal -Force | Out-Null
"#;
        let out = std::process::Command::new("powershell")
            .args(["-NoProfile", "-NonInteractive", "-Command", script])
            .env("BARQ_AUTOSTART_EXE", exe.as_os_str())
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| format!("启动 PowerShell 失败: {e}"))?;
        if !out.status.success() {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            return Err(if err.is_empty() {
                format!("注册计划任务失败 (exit={:?})", out.status.code())
            } else {
                err
            });
        }
        remove_legacy_run_key();
        *AUTOSTART_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), true));
        Ok(())
    } else {
        let out = std::process::Command::new("schtasks")
            .args(["/Delete", "/TN", TASK_NAME, "/F"])
            .creation_flags(0x0800_0000)
            .output()
            .map_err(|e| format!("执行 schtasks 失败: {e}"))?;
        remove_legacy_run_key();
        if out.status.success() || !query_autostart_enabled() {
            *AUTOSTART_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), false));
            Ok(())
        } else if !is_admin() {
            Err("需要管理员权限，请先点击「提权」".into())
        } else {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            Err(if err.is_empty() {
                format!("删除计划任务失败 (exit={:?})", out.status.code())
            } else {
                err
            })
        }
    }
}
