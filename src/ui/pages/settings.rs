//! Settings page (Ctrl+,): 通用 / 外观 / 托盘与组件 / 采样与数据 / 通知 / 关于.
//! Every change applies immediately, persists to settings.ini and writes an
//! event line. Explanations are ? tooltips, never prose paragraphs.
use super::super::state::*;
use super::super::theme::{self, t};
use super::super::widgets::*;
use crate::events::{self, Level};
use crate::settings;
use crate::tray::{self, pages::*};
use eframe::egui::{self, Sense, Stroke, Vec2};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

const GROUPS: [&str; 6] = ["通用", "外观", "托盘与组件", "采样与数据", "通知", "关于"];

pub fn page(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let tk = t();
    let group = slow.lock().unwrap_or_else(|e| e.into_inner()).settings_group;
    ui.horizontal(|ui| {
        if ghost_btn(ui, "‹").on_hover_text("返回概览").clicked() {
            tray::PAGE.store(OVERVIEW, Ordering::Relaxed);
        }
        ui.label(egui::RichText::new("设置").size(19.0).strong().color(tk.text));
    });
    ui.add_space(12.0);
    let nav_w = 170.0;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.set_width(nav_w);
            ui.spacing_mut().item_spacing.y = 2.0;
            for (i, g) in GROUPS.iter().enumerate() {
                let (rect, _) = ui.allocate_exact_size(Vec2::new(nav_w, 34.0), Sense::hover());
                let resp = ui.interact(rect, egui::Id::new(("setnav", i)), Sense::click());
                let p = ui.painter();
                if i == group {
                    p.rect_filled(rect, 8, tk.accent_soft);
                } else if resp.hovered() {
                    p.rect_filled(rect, 8, tk.hover);
                }
                p.text(
                    pos2(rect.left() + 12.0, rect.center().y),
                    egui::Align2::LEFT_CENTER,
                    *g,
                    egui::TextStyle::Body.resolve(ui.style()),
                    if i == group { tk.accent_ink } else { tk.text2 },
                );
                if resp.clicked() {
                    slow.lock().unwrap_or_else(|e| e.into_inner()).settings_group = i;
                }
            }
        });
        ui.add_space(20.0);
        ui.vertical(|ui| {
            let w = ui.available_width().min(640.0);
            ui.set_width(w);
            match group {
                0 => general(ui, slow, ctx),
                1 => appearance(ui, ctx),
                2 => tray_group(ui),
                3 => sampling(ui, ctx),
                4 => notify(ui),
                _ => about(ui, snap),
            }
        });
    });
}

fn log_setting(name: &str, val: &str) {
    events::log(Level::Info, "ui", format!("setting: {name} = {val}"));
}

fn general(ui: &mut egui::Ui, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let tk = t();
    ui.label(egui::RichText::new("通用").size(16.0).strong().color(tk.text));
    ui.add_space(12.0);
    rows(ui, |ui| {
        row(ui, false, "开机自启", Some("登录后自动启动 daemon（托盘常驻），不打开主窗口。写入 HKCU Run。"), |ui| {
            let on = autostart_enabled();
            if switch(ui, on, true).clicked() {
                match autostart_set(!on) {
                    Ok(()) => {
                        settings::set_bool("autostart", !on);
                        log_setting("autostart", if !on { "on" } else { "off" });
                    }
                    Err(e) => {
                        toast(&mut slow.lock().unwrap_or_else(|e| e.into_inner()), format!("开机自启设置失败：{e}"), true);
                    }
                }
            }
        });
        row(ui, true, "关闭窗口时", Some("隐藏到托盘：窗口隐藏、daemon 继续；退出：全部停止，常驻功能失效。"), |ui| {
            let hide = settings::get("close_action").as_deref() != Some("exit");
            if let Some(i) = seg(ui, &["隐藏到托盘", "退出"], if hide { 0 } else { 1 }, true) {
                settings::set("close_action", if i == 0 { "hide" } else { "exit" });
                log_setting("close_action", if i == 0 { "hide" } else { "exit" });
            }
        });
        row(ui, true, "管理员模式", Some("提权后重启进程，全部驱动/UEFI 写操作可用。"), |ui| {
            if is_admin() {
                row_val(ui, "已提权");
            } else if btn(ui, "提权", false, true).clicked() {
                elevate(slow, ctx);
            }
        });
    });
}

fn appearance(ui: &mut egui::Ui, ctx: &egui::Context) {
    let tk = t();
    ui.label(egui::RichText::new("外观").size(16.0).strong().color(tk.text));
    ui.add_space(12.0);
    rows(ui, |ui| {
        row(ui, false, "主题", Some("深色为默认与定稿基准；浅色为压暗灰蓝调。"), |ui| {
            let cur = settings::get("theme").unwrap_or_else(|| "dark".into());
            let idx = match cur.as_str() {
                "system" => 0,
                "light" => 1,
                _ => 2,
            };
            if let Some(i) = seg(ui, &["跟随系统", "浅色", "深色"], idx, true) {
                let v = ["system", "light", "dark"][i];
                settings::set("theme", v);
                theme::rebuild();
                theme::apply_style(ctx);
                log_setting("theme", v);
                ctx.request_repaint();
            }
        });
        row(ui, true, "强调色", None, |ui| {
            let cur = theme::accent_index();
            for (i, (label, dark_c, light_c, _)) in theme::ACCENTS.iter().enumerate() {
                let c = if theme::is_dark() { *dark_c } else { *light_c };
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::click());
                let resp = ui.interact(rect, ui.id().with(("accent", i)), Sense::click());
                let resp = resp.on_hover_text(*label);
                let p = ui.painter();
                p.circle_filled(rect.center(), 10.0, c);
                if i == cur {
                    p.circle_stroke(rect.center(), 12.0, Stroke::new(2.0_f32, tk.text));
                }
                if resp.clicked() {
                    settings::set_u64("accent", i as u64);
                    theme::rebuild();
                    theme::apply_style(ctx);
                    log_setting("accent", label);
                    ctx.request_repaint();
                }
            }
        });
        row(ui, true, "界面动画", Some("关闭后图表按采样间隔阶梯刷新。系统关闭动画效果时自动关闭。"), |ui| {
            let on = settings::get_bool("anim", true);
            if switch(ui, on, true).clicked() {
                settings::set_bool("anim", !on);
                theme::rebuild();
                log_setting("anim", if !on { "on" } else { "off" });
                ctx.request_repaint();
            }
        });
    });
}

fn tray_group(ui: &mut egui::Ui) {
    let tk = t();
    ui.label(egui::RichText::new("托盘与组件").size(16.0).strong().color(tk.text));
    ui.add_space(12.0);
    rows(ui, |ui| {
        row(ui, false, "托盘飞出面板", Some("左键托盘图标弹出快捷面板；失焦自动收起。"), |ui| {
            let on = settings::get_bool("flyout", true);
            if switch(ui, on, true).clicked() {
                settings::set_bool("flyout", !on);
                log_setting("flyout", if !on { "on" } else { "off" });
            }
        });
        row(ui, true, "托盘图标样式", Some("走势 / 占比 / 数字样式后续版本提供；当前为静态图标。"), |ui| {
            row_val(ui, "静态图标");
        });
    });
}

fn sampling(ui: &mut egui::Ui, ctx: &egui::Context) {
    let tk = t();
    ui.label(egui::RichText::new("采样与数据").size(16.0).strong().color(tk.text));
    ui.add_space(12.0);
    rows(ui, |ui| {
        row(ui, false, "刷新间隔", Some("窗口可见时的采样间隔；隐藏时自动降为 5s / 事件驱动。"), |ui| {
            let cur = sample_interval();
            let opts = [0.5f32, 1.0, 2.0, 5.0];
            let idx = opts.iter().position(|&o| (o - cur).abs() < 0.01).unwrap_or(1);
            if let Some(i) = seg(ui, &["0.5s", "1s", "2s", "5s"], idx, true) {
                let v = ["0.5", "1", "2", "5"][i];
                settings::set("sample_secs", v);
                log_setting("sample_secs", v);
                notify_visible();
                ctx.request_repaint();
            }
        });
        row(ui, true, "电池历史", Some("每分钟记录一点电量，保留 24h，仅存本机。"), |ui| {
            let span = crate::history::span_minutes();
            row_val(ui, &format!("已记录 {} 分钟", span));
        });
        row(ui, true, "事件日志", None, |ui| {
            if btn(ui, "打开日志文件", false, true).clicked() {
                crate::ffi::open_in_explorer(&events::log_path());
            }
        });
    });
}

fn notify(ui: &mut egui::Ui) {
    let tk = t();
    ui.label(egui::RichText::new("通知").size(16.0).strong().color(tk.text));
    ui.add_space(12.0);
    rows(ui, |ui| {
        row(ui, false, "模式切换 OSD", Some("Fn+Q / 托盘 / UI 切换模式时短暂显示约 1.5s。"), |ui| {
            let on = settings::get_bool("osd", true);
            if switch(ui, on, true).clicked() {
                settings::set_bool("osd", !on);
                log_setting("osd", if !on { "on" } else { "off" });
            }
        });
        row(ui, true, "阈值告警", Some("仅持续超限时提醒（OSD + 日志），单次尖峰不打扰。"), |ui| {
            let on = settings::get_bool("alerts", true);
            if switch(ui, on, true).clicked() {
                settings::set_bool("alerts", !on);
                log_setting("alerts", if !on { "on" } else { "off" });
            }
        });
        row(ui, true, "内存阈值", None, |ui| {
            let cur = settings::get_u64("mem_threshold", 92);
            let opts = [85u64, 90, 92, 95];
            let idx = opts.iter().position(|&o| o == cur).unwrap_or(2);
            if let Some(i) = seg(ui, &["85%", "90%", "92%", "95%"], idx, true) {
                settings::set_u64("mem_threshold", opts[i]);
                log_setting("mem_threshold", &format!("{}%", opts[i]));
            }
        });
        row(ui, true, "温度阈值", Some("需启用传感器。"), |ui| {
            let cur = settings::get_u64("temp_threshold", 95);
            let opts = [80u64, 85, 90, 95, 100];
            let idx = opts.iter().position(|&o| o == cur).unwrap_or(3);
            if let Some(i) = seg(ui, &["80°", "85°", "90°", "95°", "100°"], idx, true) {
                settings::set_u64("temp_threshold", opts[i]);
                log_setting("temp_threshold", &format!("{}°C", opts[i]));
            }
        });
        row(ui, true, "电量阈值", Some("使用电池且低于阈值时提醒一次。"), |ui| {
            let cur = settings::get_u64("batt_threshold", 20);
            let opts = [10u64, 15, 20, 30];
            let idx = opts.iter().position(|&o| o == cur).unwrap_or(2);
            if let Some(i) = seg(ui, &["10%", "15%", "20%", "30%"], idx, true) {
                settings::set_u64("batt_threshold", opts[i]);
                log_setting("batt_threshold", &format!("{}%", opts[i]));
            }
        });
    });
}

fn about(ui: &mut egui::Ui, snap: &Snapshot) {
    let tk = t();
    ui.label(egui::RichText::new("关于").size(16.0).strong().color(tk.text));
    ui.add_space(12.0);
    rows(ui, |ui| {
        row(ui, false, "版本", None, |ui| {
            row_val(ui, concat!("v", env!("CARGO_PKG_VERSION"), " · rust · egui"));
        });
        row(ui, true, "daemon", Some("当前为单进程形态：daemon 线程与 UI 同进程；状态栏显示真实 PID。"), |ui| {
            row_val(ui, &format!("running · pid {}", std::process::id()));
        });
        row(ui, true, "传感器", None, |ui| {
            let state = match snap.mon.sensor_state {
                1 => "运行中（PawnIO IntelMSR）",
                2 => "读取失败已停用",
                _ => "未启用",
            };
            row_val(ui, state);
        });
        row(ui, true, "配置文件", None, |ui| {
            if btn(ui, "打开目录", false, true).clicked() {
                let p = events::log_path();
                if let Some(dir) = p.parent() {
                    crate::ffi::open_in_explorer(dir);
                }
            }
        });
        row(ui, true, "开源许可", Some("eframe/egui: MIT/Apache-2.0 · pawnio-rs: MIT/Apache-2.0 · IntelMSR.bin: LGPL-2.1（官方模块，SHA256 校验后缓存）"), |ui| {
            row_val(ui, "MIT / Apache-2.0 / LGPL-2.1");
        });
    });
}

// ---- autostart via HKCU Run (real effect, verifiable) ----

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const RUN_VAL: &str = "ThinkBookLite";

fn autostart_enabled() -> bool {
    // source of truth is the registry, not the settings mirror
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
            if r == 2 { 0 } else { r } // absent = already off
        };
        RegCloseKey(key);
        if r == 0 { Ok(()) } else { Err(format!("写入失败 err={r}")) }
    }
}