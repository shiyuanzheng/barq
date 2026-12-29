//! Settings page (Ctrl+,): 通用 / 外观 / 托盘与组件 / 采样与数据 / 通知 / 关于.
//! Every change applies immediately, persists to settings.ini and writes an
//! event line.
use crate::barq::state::*;
use crate::barq::theme::tok;
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::events::{self, Level};
use crate::settings;
use crate::tray::{self, pages::*};
use gpui_kit::{
    Context, FontWeight, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px,
};
use gpui_kit::component::switch::Switch;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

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
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(ghost_btn(
                    "set-back",
                    "‹",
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
                .gap(px(18.))
                // Left sub-nav
                .child(
                    div()
                        .w(px(156.))
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .children(GROUPS.iter().enumerate().map(|(i, g)| {
                            let selected = i == group;
                            let sl = slow_nav.clone();
                            div()
                                .id(SharedString::from(format!("set-nav-{i}")))
                                .px(px(12.))
                                .py(px(8.))
                                .rounded(px(8.))
                                .text_size(px(13.))
                                .cursor_pointer()
                                .when(selected, |d| {
                                    d.bg(tok::accent_dim())
                                        .text_color(tok::accent())
                                        .font_weight(FontWeight::SEMIBOLD)
                                })
                                .when(!selected, |d| {
                                    d.text_color(tok::muted())
                                        .hover(|s| s.bg(tok::panel2()).text_color(tok::text()))
                                })
                                .child(*g)
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    sl.lock().unwrap_or_else(|e| e.into_inner()).settings_group = i;
                                    cx.notify();
                                }))
                        })),
                )
                // Right content
                .child(
                    div()
                        .flex_1()
                        .min_w(px(300.))
                        .max_w(px(660.))
                        .flex()
                        .flex_col()
                        .gap(px(12.))
                        .child(match group {
                            0 => general(slow, cx).into_any_element(),
                            1 => appearance(cx).into_any_element(),
                            2 => tray_group(cx).into_any_element(),
                            3 => sampling(cx).into_any_element(),
                            4 => notify(cx).into_any_element(),
                            _ => about(snap).into_any_element(),
                        }),
                ),
        )
}

fn group_heading(title: &str) -> impl IntoElement {
    div()
        .text_size(px(15.5))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(tok::text())
        .child(title.to_string())
}

fn general(slow: &Arc<Mutex<Slow>>, cx: &mut Context<BarqApp>) -> impl IntoElement {
    let auto_on = autostart_enabled();
    let hide = settings::get("close_action").as_deref() != Some("exit");
    let slow_auto = slow.clone();
    let slow_elev = slow.clone();
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(group_heading("通用"))
        .child(
            rows()
                .child(row(
                    false,
                    "开机自启",
                    Some("登录后自动启动 daemon（托盘常驻），不打开主窗口。写入 HKCU Run。"),
                    Switch::new("set-autostart")
                        .checked(auto_on)
                        .color(tok::accent())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let next = !auto_on;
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
                        })),
                ))
                .child(row(
                    true,
                    "关闭窗口时",
                    Some("隐藏到托盘：窗口隐藏、daemon 继续；退出：全部停止，常驻功能失效。"),
                    seg("set-close-seg", &["隐藏到托盘", "退出"], if hide { 0 } else { 1 }, cx, |i, _| {
                        let v = if i == 0 { "hide" } else { "exit" };
                        settings::set("close_action", v);
                        log_setting("close_action", v);
                    }),
                ))
                .child(row(
                    true,
                    "管理员模式",
                    Some("提权后重启进程，全部驱动/UEFI 写操作可用。"),
                    if is_admin() {
                        row_val("已提权").into_any_element()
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

fn appearance(cx: &mut Context<BarqApp>) -> impl IntoElement {
    let cur_theme = settings::get("theme").unwrap_or_else(|| "dark".into());
    let theme_idx = match cur_theme.as_str() {
        "system" => 0,
        "light" => 1,
        _ => 2,
    };
    let anim_on = settings::get_bool("anim", true);
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(group_heading("外观"))
        .child(
            rows()
                .child(row(
                    false,
                    "主题",
                    Some("深色为默认与定稿基准；GPUI 版浅色主题将在后续迭代接入。"),
                    seg("set-theme-seg", &["跟随系统", "浅色", "深色"], theme_idx, cx, |i, _| {
                        let v = ["system", "light", "dark"][i];
                        settings::set("theme", v);
                        log_setting("theme", v);
                    }),
                ))
                .child(row(
                    true,
                    "界面动画",
                    Some("关闭后图表按采样间隔阶梯刷新。系统关闭动画效果时自动关闭。"),
                    Switch::new("set-anim-sw")
                        .checked(anim_on)
                        .color(tok::accent())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let next = !anim_on;
                            settings::set_bool("anim", next);
                            log_setting("anim", if next { "on" } else { "off" });
                            cx.notify();
                        })),
                )),
        )
}

fn tray_group(cx: &mut Context<BarqApp>) -> impl IntoElement {
    let flyout_on = settings::get_bool("flyout", true);
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(group_heading("托盘与组件"))
        .child(
            rows()
                .child(row(
                    false,
                    "托盘飞出面板",
                    Some("左键托盘图标弹出快捷面板；失焦自动收起。"),
                    Switch::new("set-flyout-sw")
                        .checked(flyout_on)
                        .color(tok::accent())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let next = !flyout_on;
                            settings::set_bool("flyout", next);
                            log_setting("flyout", if next { "on" } else { "off" });
                            cx.notify();
                        })),
                ))
                .child(row(
                    true,
                    "托盘图标样式",
                    Some("走势 / 占比 / 数字样式后续版本提供；当前为静态图标。"),
                    row_val("静态图标"),
                )),
        )
}

fn sampling(cx: &mut Context<BarqApp>) -> impl IntoElement {
    let cur = sample_interval();
    let opts = [0.5f32, 1.0, 2.0, 5.0];
    let idx = opts.iter().position(|&o| (o - cur).abs() < 0.01).unwrap_or(1);
    let span = crate::history::span_minutes();
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(group_heading("采样与数据"))
        .child(
            rows()
                .child(row(
                    false,
                    "刷新间隔",
                    Some("窗口可见时的采样间隔；隐藏时自动降为 5s / 事件驱动。"),
                    seg("set-sample-seg", &["0.5s", "1s", "2s", "5s"], idx, cx, |i, _| {
                        let v = ["0.5", "1", "2", "5"][i];
                        settings::set("sample_secs", v);
                        log_setting("sample_secs", v);
                        notify_visible();
                    }),
                ))
                .child(row(
                    true,
                    "电池历史",
                    Some("每分钟记录一点电量，保留 24h，仅存本机。"),
                    row_val(&format!("已记录 {span} 分钟")),
                ))
                .child(row(
                    true,
                    "事件日志",
                    None,
                    btn("set-open-log", "打开日志文件", false, true, |_, _, _| {
                        crate::ffi::open_in_explorer(&events::log_path());
                    }),
                )),
        )
}

fn notify(cx: &mut Context<BarqApp>) -> impl IntoElement {
    let osd_on = settings::get_bool("osd", true);
    let alerts_on = settings::get_bool("alerts", true);
    let mem_cur = settings::get_u64("mem_threshold", 92);
    let mem_opts = [85u64, 90, 92, 95];
    let mem_idx = mem_opts.iter().position(|&o| o == mem_cur).unwrap_or(2);
    let temp_cur = settings::get_u64("temp_threshold", 95);
    let temp_opts = [80u64, 85, 90, 95, 100];
    let temp_idx = temp_opts.iter().position(|&o| o == temp_cur).unwrap_or(3);
    let batt_cur = settings::get_u64("batt_threshold", 20);
    let batt_opts = [10u64, 15, 20, 30];
    let batt_idx = batt_opts.iter().position(|&o| o == batt_cur).unwrap_or(2);
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(group_heading("通知"))
        .child(
            rows()
                .child(row(
                    false,
                    "模式切换 OSD",
                    Some("Fn+Q / 托盘 / UI 切换模式时短暂显示约 1.5s。"),
                    Switch::new("set-osd-sw")
                        .checked(osd_on)
                        .color(tok::accent())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let next = !osd_on;
                            settings::set_bool("osd", next);
                            log_setting("osd", if next { "on" } else { "off" });
                            cx.notify();
                        })),
                ))
                .child(row(
                    true,
                    "阈值告警",
                    Some("仅持续超限时提醒（OSD + 日志），单次尖峰不打扰。"),
                    Switch::new("set-alerts-sw")
                        .checked(alerts_on)
                        .color(tok::accent())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let next = !alerts_on;
                            settings::set_bool("alerts", next);
                            log_setting("alerts", if next { "on" } else { "off" });
                            cx.notify();
                        })),
                ))
                .child(row(
                    true,
                    "内存阈值",
                    None,
                    seg("set-mem-th", &["85%", "90%", "92%", "95%"], mem_idx, cx, move |i, _| {
                        let v = mem_opts[i];
                        settings::set_u64("mem_threshold", v);
                        log_setting("mem_threshold", &format!("{v}%"));
                    }),
                ))
                .child(row(
                    true,
                    "温度阈值",
                    Some("需启用传感器。"),
                    seg("set-temp-th", &["80°", "85°", "90°", "95°", "100°"], temp_idx, cx, move |i, _| {
                        let v = temp_opts[i];
                        settings::set_u64("temp_threshold", v);
                        log_setting("temp_threshold", &format!("{v}°C"));
                    }),
                ))
                .child(row(
                    true,
                    "电量阈值",
                    Some("使用电池且低于阈值时提醒一次。"),
                    seg("set-batt-th", &["10%", "15%", "20%", "30%"], batt_idx, cx, move |i, _| {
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
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(group_heading("关于"))
        .child(
            rows()
                .child(row(false, "版本", None, row_val(concat!("v", env!("CARGO_PKG_VERSION"), " · rust · gpui"))))
                .child(row(
                    true,
                    "daemon",
                    Some("当前为单进程形态：daemon 线程与 UI 同进程；状态栏显示真实 PID。"),
                    row_val(&format!("running · pid {}", std::process::id())),
                ))
                .child(row(true, "传感器", None, row_val(sensor_state)))
                .child(row(
                    true,
                    "配置文件",
                    None,
                    btn("set-open-dir", "打开目录", false, true, |_, _, _| {
                        let p = events::log_path();
                        if let Some(dir) = p.parent() {
                            crate::ffi::open_in_explorer(dir);
                        }
                    }),
                ))
                .child(row(
                    true,
                    "开源许可",
                    Some("gpui-kit: Apache-2.0 · pawnio-rs: MIT/Apache-2.0 · IntelMSR.bin: LGPL-2.1"),
                    row_val("MIT / Apache-2.0 / LGPL-2.1"),
                )),
        )
}

// ---- autostart via HKCU Run (real effect, verifiable) ----

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VAL: &str = "ThinkBookLite";

fn autostart_enabled() -> bool {
    use crate::ffi::*;
    unsafe {
        let mut key: HANDLE = std::ptr::null_mut();
        let hkcu = 0x8000_0001isize as HANDLE;
        if RegOpenKeyExW(hkcu, wide(RUN_KEY).as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return false;
        }
        let mut ty = 0u32;
        let mut size = 0u32;
        let r = RegQueryValueExW(key, wide(RUN_VAL).as_ptr(), std::ptr::null_mut(), &mut ty, std::ptr::null_mut(), &mut size);
        RegCloseKey(key);
        r == 0 && size > 0
    }
}

fn autostart_set(on: bool) -> Result<(), String> {
    use crate::ffi::*;
    #[link(name = "advapi32")]
    extern "system" {
        fn RegDeleteValueW(key: HANDLE, name: *const u16) -> i32;
    }
    const KEY_SET_VALUE: u32 = 0x0002;
    unsafe {
        let mut key: HANDLE = std::ptr::null_mut();
        let hkcu = 0x8000_0001isize as HANDLE;
        if RegOpenKeyExW(hkcu, wide(RUN_KEY).as_ptr(), 0, KEY_READ | KEY_SET_VALUE, &mut key) != 0 {
            return Err(format!("打开 Run 键失败 err={}", last_err()));
        }
        let r = if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let cmd = format!("\"{}\" tray", exe.to_string_lossy());
            let w = wide(&cmd);
            RegSetValueExW(key, wide(RUN_VAL).as_ptr(), 0, 1 /*REG_SZ*/, w.as_ptr() as *const u8, (w.len() * 2) as u32)
        } else {
            let r = RegDeleteValueW(key, wide(RUN_VAL).as_ptr());
            if r == 2 { 0 } else { r }
        };
        RegCloseKey(key);
        if r == 0 { Ok(()) } else { Err(format!("写入失败 err={r}")) }
    }
}
