//! Hardware hub page: unified 3-segment view:
//! - 0: 实时遥测 (Argus-style master-detail telemetry, dual-pane independent scroll)
//! - 1: 本机配置 (read-only real hardware inventory; serial mask button scoped strictly to serial number)
//! - 2: 驱动更新 (Lenovo public catalog direct scan + integrity/signature verified install)
use crate::barq::actions;
use crate::barq::state::*;
use crate::barq::telemetry_detail;
use crate::barq::theme::{fs, lh, mono_font, radius, space, tok};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::driver_catalog::RuleStatus;
use crate::hwinfo;
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px};
use std::sync::{Arc, Mutex};

struct Item {
    cat: &'static str,
    model: String,
    spec: String,
    icon: IconName,
    is_machine: bool,
}

fn items(mask_serial: bool) -> Vec<Item> {
    let hw = hwinfo::hw();
    let batt = hwinfo::battery();
    let dash = || "—".to_string();
    let mut v = vec![
        Item {
            cat: "处理器",
            model: if hw.cpu.is_empty() { dash() } else { hw.cpu.clone() },
            spec: if hw.cpu_spec.is_empty() { dash() } else { hw.cpu_spec.clone() },
            icon: IconName::Cpu,
            is_machine: false,
        },
        Item {
            cat: "内存",
            model: if hw.mem_model.is_empty() { dash() } else { hw.mem_model.clone() },
            spec: if hw.mem_spec.is_empty() { dash() } else { hw.mem_spec.clone() },
            icon: IconName::MemoryStick,
            is_machine: false,
        },
    ];
    if hw.disks.is_empty() {
        v.push(Item {
            cat: "存储",
            model: dash(),
            spec: dash(),
            icon: IconName::HardDrive,
            is_machine: false,
        });
    }
    for (model, spec) in &hw.disks {
        v.push(Item {
            cat: "存储",
            model: model.clone(),
            spec: spec.clone(),
            icon: IconName::HardDrive,
            is_machine: false,
        });
    }
    v.push(Item {
        cat: "显卡",
        model: if hw.gpu.is_empty() { dash() } else { hw.gpu.clone() },
        spec: if hw.gpu_spec.is_empty() { dash() } else { hw.gpu_spec.clone() },
        icon: IconName::Monitor,
        is_machine: false,
    });
    v.push(Item {
        cat: "显示器",
        model: if hw.display.is_empty() { dash() } else { hw.display.clone() },
        spec: if hw.display_spec.is_empty() { dash() } else { hw.display_spec.clone() },
        icon: IconName::Monitor,
        is_machine: false,
    });
    v.push(Item {
        cat: "主板",
        model: if hw.board.is_empty() { dash() } else { hw.board.clone() },
        spec: if hw.board_spec.is_empty() {
            dash()
        } else if mask_serial {
            "***".into()
        } else {
            hw.board_spec.clone()
        },
        icon: IconName::Cpu,
        is_machine: false,
    });
    v.push(Item {
        cat: "声卡",
        model: if hw.audio.is_empty() { dash() } else { hw.audio.clone() },
        spec: if hw.audio_spec.is_empty() { dash() } else { hw.audio_spec.clone() },
        icon: IconName::Volume2,
        is_machine: false,
    });
    v.push(Item {
        cat: "Wi-Fi",
        model: if hw.wifi.is_empty() { dash() } else { hw.wifi.clone() },
        spec: if hw.wifi_spec.is_empty() { dash() } else { hw.wifi_spec.clone() },
        icon: IconName::Wifi,
        is_machine: false,
    });
    if !hw.eth.is_empty() {
        v.push(Item {
            cat: "有线网卡",
            model: hw.eth.clone(),
            spec: if hw.eth_spec.is_empty() {
                "Ethernet".into()
            } else {
                hw.eth_spec.clone()
            },
            icon: IconName::Globe,
            is_machine: false,
        });
    }
    let full = batt
        .full_mwh
        .map(|m| format!("满充 {:.1} Wh", m as f64 / 1000.0))
        .unwrap_or_else(|| "满充 —".into());
    let cycles = batt
        .cycles
        .map(|c| format!("循环 {c} 次"))
        .unwrap_or_else(|| "循环 —".into());
    v.push(Item {
        cat: "电池",
        model: if batt.model.is_empty() { dash() } else { batt.model.clone() },
        spec: format!("{full} · {cycles}"),
        icon: IconName::BatteryCharging,
        is_machine: false,
    });
    let machine_spec = match (hw.serial.is_empty(), hw.bios.is_empty()) {
        (true, true) => "BIOS —".into(),
        (true, false) => format!("BIOS {}", hw.bios),
        (false, true) => {
            let sn = if mask_serial { "***" } else { hw.serial.as_str() };
            format!("序列号 {sn}")
        }
        (false, false) => {
            let sn = if mask_serial { "***" } else { hw.serial.as_str() };
            format!("序列号 {sn} · BIOS {}", hw.bios)
        }
    };
    v.push(Item {
        cat: "整机",
        model: if hw.machine.is_empty() { dash() } else { hw.machine.clone() },
        spec: machine_spec,
        icon: IconName::Laptop,
        is_machine: true,
    });
    v
}

pub fn page(
    snap: &Snapshot,
    _snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    content_width: f32,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let tab = slow.lock().unwrap_or_else(|e| e.into_inner()).hw_tab.min(2);
    let slow_seg = slow.clone();

    let mut root = div()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        .min_h_0();
    // Tab 0 (实时遥测) fills the viewport height so left & right panes scroll independently.
    if tab == 0 {
        root = root.flex_1().h_full().overflow_hidden();
    }

    root.child(
        div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .pb(px(space::XS))
            .child(page_title("硬件信息", ""))
            .child(div().flex_1())
            .child(seg(
                "hw-top-seg",
                &["实时遥测", "本机配置", "驱动更新"],
                tab,
                cx,
                move |i, _| {
                    slow_seg.lock().unwrap_or_else(|e| e.into_inner()).hw_tab = i;
                },
            )),
    )
    .child(match tab {
        0 => telemetry_detail::view(snap, slow, content_width, cx).into_any_element(),
        1 => inventory_view(slow, cx).into_any_element(),
        _ => driver_updates_view(slow, cx).into_any_element(),
    })
}

fn inventory_view(slow: &Arc<Mutex<Slow>>, cx: &mut Context<BarqApp>) -> impl IntoElement {
    let hidden = slow.lock().unwrap_or_else(|e| e.into_inner()).hw_hidden;
    let list = items(hidden);
    // Copy respects current serial mask state while keeping all other hardware fields intact.
    let copy_text: String = list
        .iter()
        .map(|it| format!("{}: {} · {}", it.cat, it.model, it.spec))
        .collect::<Vec<_>>()
        .join("\n");
    let slow_copy = slow.clone();
    let has_serial = !hwinfo::hw().serial.is_empty();
    let ready = hwinfo::hw().ready;

    div()
        .flex()
        .flex_col()
        .gap(px(space::SM))
        .pb(px(space::XXL))
        .child(
            div()
                .flex()
                .items_center()
                .child(
                    div()
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::muted())
                        .child("只读真实硬件信息（整机序列号与主板编号默认隐藏，复制内容同步遵循当前隐藏状态）"),
                )
                .child(div().flex_1())
                .child(ghost_icon_btn(
                    "hw-copy",
                    IconName::Copy,
                    "复制",
                    cx.listener(move |_, _, _, cx| {
                        let mut g = slow_copy.lock().unwrap_or_else(|e| e.into_inner());
                        match hwinfo::copy_text(&copy_text) {
                            Ok(()) => toast(&mut g, "配置已复制", false),
                            Err(e) => toast(&mut g, e, true),
                        }
                        cx.notify();
                    }),
                )),
        )
        .child(
            panel()
                .px(px(space::LG))
                .py(px(space::SM))
                .gap(px(space::NONE))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .children(list.into_iter().enumerate().map(|(i, it)| {
                            let sl_hide = slow.clone();
                            div()
                                .flex()
                                .items_center()
                                .gap(px(space::MD))
                                .py(px(space::SM))
                                .min_h(px(48.))
                                .when(i > 0, |d| d.border_t_1().border_color(tok::border()))
                                .child(
                                    div()
                                        .size(px(32.))
                                        .flex_shrink_0()
                                        .rounded(px(radius::SM))
                                        .bg(tok::inset())
                                        .border_1()
                                        .border_color(tok::border())
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .child(
                                            Icon::new(it.icon).size(px(16.)).text_color(tok::muted()),
                                        ),
                                )
                                .child(
                                    div()
                                        .w(px(68.))
                                        .flex_shrink_0()
                                        .text_size(px(fs::SUB))
                                        .line_height(px(lh::SUB))
                                        .text_color(tok::muted())
                                        .child(it.cat),
                                )
                                .child(
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(fs::BODY))
                                        .line_height(px(lh::BODY))
                                        .font_weight(FontWeight::MEDIUM)
                                        .text_color(tok::text())
                                        .child(it.model),
                                )
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(space::SM))
                                        .min_w_0()
                                        .child(
                                            div()
                                                .min_w_0()
                                                .truncate()
                                                .font(mono_font())
                                                .text_size(px(fs::SUB))
                                                .line_height(px(lh::SUB))
                                                .text_color(tok::muted())
                                                .child(it.spec),
                                        )
                                        .when(it.is_machine && has_serial, |d| {
                                            d.child(ghost_icon_btn(
                                                "hw-sn-hide",
                                                if hidden {
                                                    IconName::Eye
                                                } else {
                                                    IconName::EyeOff
                                                },
                                                if hidden { "显示序列号" } else { "隐藏" },
                                                cx.listener(move |_, _, _, cx| {
                                                    let mut g = sl_hide
                                                        .lock()
                                                        .unwrap_or_else(|e| e.into_inner());
                                                    g.hw_hidden = !hidden;
                                                    cx.notify();
                                                }),
                                            ))
                                        }),
                                )
                        })),
                )
                .when(!ready, |d| {
                    d.child(
                        div()
                            .pt(px(space::SM))
                            .text_size(px(fs::META))
                            .line_height(px(lh::META))
                            .text_color(tok::faint())
                            .child("硬件信息后台读取中…"),
                    )
                }),
        )
}

fn driver_updates_view(slow: &Arc<Mutex<Slow>>, cx: &mut Context<BarqApp>) -> impl IntoElement {
    let (scanning, scan_opt, err_opt, show_all, busy_id, confirm_bios) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (
            g.driver_scanning,
            g.driver_scan.clone(),
            g.driver_error.clone(),
            g.driver_show_up_to_date,
            g.driver_busy_id.clone(),
            g.driver_confirm_bios.clone(),
        )
    };
    let sl_scan = slow.clone();
    let sl_toggle = slow.clone();
    let sl_bios_cancel = slow.clone();
    let sl_bios_go = slow.clone();

    let mut root = div().flex().flex_col().gap(px(space::MD)).pb(px(space::XXL));

    // Header toolbar
    root = root.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(space::SM))
            .flex_wrap()
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(fs::BODY))
                            .line_height(px(lh::BODY))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(tok::text())
                            .child("Lenovo 公共驱动目录扫描（download.lenovo.com/catalog）"),
                    )
                    .child(
                        div()
                            .text_size(px(fs::META))
                            .line_height(px(lh::META))
                            .text_color(tok::muted())
                            .child("直连公开 XML 目录，不依赖联想电脑管家或 System Update；安装前强制校验 SHA-256 与 Authenticode 签名。"),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::SM))
                    .child(ghost_icon_btn(
                        "drv-toggle-all",
                        if show_all { IconName::Eye } else { IconName::EyeOff },
                        if show_all { "隐藏无需更新项" } else { "显示无需更新的内容" },
                        cx.listener(move |_, _, _, cx| {
                            let mut g = sl_toggle.lock().unwrap_or_else(|e| e.into_inner());
                            g.driver_show_up_to_date = !show_all;
                            cx.notify();
                        }),
                    ))
                    .child(btn(
                        "drv-scan-btn",
                        if scanning {
                            "扫描中…"
                        } else if scan_opt.is_some() {
                            "重新检查"
                        } else {
                            "检查驱动更新"
                        },
                        true,
                        !scanning,
                        cx.listener(move |_, _, _, cx| {
                            actions::scan_driver_catalog(&sl_scan);
                            cx.notify();
                        }),
                    )),
            ),
    );

    // BIOS strong confirmation banner when user clicks install on a BIOS/UEFI package
    if let Some(bios_pkg) = confirm_bios {
        let pkg_go = bios_pkg.clone();
        root = root.child(
            panel()
                .p(px(space::LG))
                .border_color(tok::amber())
                .gap(px(space::SM))
                .child(
                    div()
                        .text_size(px(fs::SECTION))
                        .line_height(px(lh::SECTION))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::amber())
                        .child(format!("BIOS / 固件更新强确认：{}", bios_pkg.title)),
                )
                .child(
                    div()
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::text())
                        .child("刷写 BIOS 期间严禁断电或强制关机，请确保已接入电源适配器且电池电量高于 30%。确认后将先下载并完成 SHA-256 与官方数字签名校验，再启动官方安装程序。"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::SM))
                        .pt(px(space::XS))
                        .child(btn(
                            "drv-bios-confirm",
                            "我已插电并了解风险，继续验证并启动",
                            true,
                            busy_id.is_none(),
                            cx.listener(move |_, _, _, cx| {
                                actions::install_driver_package(pkg_go.clone(), &sl_bios_go);
                                cx.notify();
                            }),
                        ))
                        .child(btn(
                            "drv-bios-cancel",
                            "取消",
                            false,
                            true,
                            cx.listener(move |_, _, _, cx| {
                                sl_bios_cancel
                                    .lock()
                                    .unwrap_or_else(|e| e.into_inner())
                                    .driver_confirm_bios = None;
                                cx.notify();
                            }),
                        )),
                ),
        );
    }

    let has_err = err_opt.is_some();
    if let Some(err) = err_opt {
        let sl_retry = slow.clone();
        root = root.child(
            panel()
                .p(px(space::LG))
                .gap(px(space::SM))
                .child(
                    div()
                        .text_size(px(fs::BODY))
                        .line_height(px(lh::BODY))
                        .text_color(tok::red())
                        .child(err),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(space::SM))
                        .child(
                            div()
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::muted())
                                .child("目录拉取失败时可稍后重试；仅做只读扫描，不会自动安装任何驱动。"),
                        )
                        .child(btn(
                            "drv-retry-err",
                            if scanning { "扫描中…" } else { "重新检查" },
                            false,
                            !scanning,
                            cx.listener(move |_, _, _, cx| {
                                crate::barq::actions::scan_driver_catalog(&sl_retry);
                                cx.notify();
                            }),
                        )),
                ),
        );
    }

    match scan_opt {
        None if !has_err => {
            root = root.child(
                panel()
                    .p(px(space::LG))
                    .gap(px(space::XS))
                    .child(
                        div()
                            .text_size(px(fs::BODY))
                            .line_height(px(lh::BODY))
                            .text_color(tok::muted())
                            .child(if scanning {
                                "正在读取本机 MTM 机型码并拉取 Lenovo 公共目录…"
                            } else {
                                "点击右上角「检查驱动更新」拉取本机 Lenovo 公共目录（只读扫描，不会自动安装）。"
                            }),
                    ),
            );
        }
        None => {}
        Some(scan) => {
            let n_upd = scan
                .entries
                .iter()
                .filter(|p| p.status == RuleStatus::UpdateAvailable)
                .count();
            let n_ok = scan
                .entries
                .iter()
                .filter(|p| p.status == RuleStatus::UpToDate)
                .count();
            let n_na = scan
                .entries
                .iter()
                .filter(|p| p.status == RuleStatus::NotApplicable)
                .count();
            let mut summary_parts = vec![
                format!("机型码 {}", scan.mtm),
                format!("系统 Build {}", scan.os_build),
                format!("目录 {} · 共 {} 项", scan.os_tag, scan.entries.len()),
                format!("可更新 {n_upd} · 已最新 {n_ok} · 不适用 {n_na}"),
            ];
            if scan.used_win11_fallback {
                summary_parts.push("Win10 目录缺失，已回退 Win11 目录（仅作参考，禁止一键全装）".into());
            }
            root = root.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(space::SM))
                    .child(
                        div()
                            .font(mono_font())
                            .text_size(px(fs::META))
                            .line_height(px(lh::META))
                            .text_color(if scan.used_win11_fallback {
                                tok::amber()
                            } else {
                                tok::muted()
                            })
                            .child(summary_parts.join(" · ")),
                    ),
            );

            let visible: Vec<_> = scan
                .entries
                .iter()
                .filter(|p| {
                    show_all
                        || matches!(
                            p.status,
                            RuleStatus::UpdateAvailable
                                | RuleStatus::PrereqMismatch
                                | RuleStatus::ReadOnlyUnknown
                        )
                })
                .collect();

            if visible.is_empty() {
                root = root.child(
                    panel().p(px(space::LG)).child(
                        div()
                            .text_size(px(fs::BODY))
                            .line_height(px(lh::BODY))
                            .text_color(tok::muted())
                            .child(format!(
                                "当前系统已安装全部适用驱动的最新或更高版本，无需更新（已最新 {n_ok} 项，不适用 {n_na} 项）。可点击「显示无需更新的内容」查看全部目录项。"
                            )),
                    ),
                );
            } else {
                let mut list_box = panel().px(px(space::LG)).py(px(space::SM)).gap(px(0.));
                for (i, pkg) in visible.into_iter().enumerate() {
                    let is_busy = busy_id.as_deref() == Some(pkg.id.as_str());
                    let read_only = !pkg.can_install_individually();
                    let status_color = match pkg.status {
                        RuleStatus::UpdateAvailable => {
                            if pkg.is_bios {
                                tok::amber()
                            } else {
                                tok::accent()
                            }
                        }
                        RuleStatus::PrereqMismatch => tok::amber(),
                        RuleStatus::UpToDate => tok::muted(),
                        RuleStatus::NotApplicable | RuleStatus::ReadOnlyUnknown => tok::faint(),
                    };
                    let pkg_cl = pkg.clone();
                    let sl_inst = slow.clone();
                    let size_txt = pkg
                        .installer_size_bytes
                        .map(|b| format!("{:.1} MB", b as f64 / (1024.0 * 1024.0)))
                        .unwrap_or_else(|| "—".into());
                    let fmt_ver = |v: &str| -> String {
                        if v.starts_with(|c: char| c.is_ascii_digit()) {
                            format!("v{v}")
                        } else {
                            v.to_string()
                        }
                    };
                    let ver_txt = match pkg.installed_version.as_deref() {
                        Some(cur) if !cur.is_empty() => {
                            let same = cur.eq_ignore_ascii_case(&pkg.version)
                                || crate::driver_catalog::cmp_versions(cur, &pkg.version)
                                    == Some(std::cmp::Ordering::Equal);
                            if same {
                                format!("{}（已安装）", fmt_ver(cur))
                            } else {
                                format!("当前 {} · 目录 {}", fmt_ver(cur), fmt_ver(&pkg.version))
                            }
                        }
                        _ => format!("目录 {}", fmt_ver(&pkg.version)),
                    };
                    let meta = format!(
                        "{} · {} · {} · {}",
                        pkg.category,
                        ver_txt,
                        if pkg.release_date.is_empty() { "—" } else { &pkg.release_date },
                        size_txt
                    );

                    list_box = list_box.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::MD))
                            .py(px(space::SM))
                            .when(i > 0, |d| d.border_t_1().border_color(tok::border()))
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
                                            .gap(px(space::SM))
                                            .child(
                                                div()
                                                    .min_w_0()
                                                    .truncate()
                                                    .text_size(px(fs::BODY))
                                                    .line_height(px(lh::BODY))
                                                    .font_weight(FontWeight::MEDIUM)
                                                    .text_color(tok::text())
                                                    .child(pkg.title.clone()),
                                            )
                                            .when(pkg.is_bios, |d| {
                                                d.child(status_badge("BIOS", tok::amber()))
                                            })
                                            .child(status_badge(pkg.status.label(), status_color)),
                                    )
                                    .child(
                                        div()
                                            .font(mono_font())
                                            .text_size(px(fs::META))
                                            .line_height(px(lh::META))
                                            .text_color(tok::muted())
                                            .truncate()
                                            .child(meta),
                                    )
                                    .when_some(pkg.notice.clone(), |d, notice| {
                                        d.child(
                                            div()
                                                .text_size(px(fs::META))
                                                .line_height(px(lh::META))
                                                .text_color(tok::faint())
                                                .truncate()
                                                .child(notice),
                                        )
                                    }),
                            )
                            .child(if read_only {
                                div()
                                    .text_size(px(fs::META))
                                    .line_height(px(lh::META))
                                    .text_color(tok::faint())
                                    .child("仅展示")
                                    .into_any_element()
                            } else {
                                btn(
                                    format!("drv-inst-{}", pkg.id),
                                    if is_busy {
                                        "校验中…"
                                    } else if pkg.is_bios {
                                        "BIOS 确认"
                                    } else {
                                        "下载并安装"
                                    },
                                    false,
                                    busy_id.is_none(),
                                    cx.listener(move |_, _, _, cx| {
                                        if pkg_cl.is_bios {
                                            sl_inst
                                                .lock()
                                                .unwrap_or_else(|e| e.into_inner())
                                                .driver_confirm_bios = Some(pkg_cl.clone());
                                        } else {
                                            actions::install_driver_package(
                                                pkg_cl.clone(),
                                                &sl_inst,
                                            );
                                        }
                                        cx.notify();
                                    }),
                                )
                                .into_any_element()
                            }),
                    );
                }
                root = root.child(list_box);
            }
        }
    }

    root
}
