//! Hardware inventory page: colored icon tiles + category + model + mono
//! spec line. Copy config / hide-show privacy mask. Only real reads; missing
//! values render "—".
use crate::barq::state::*;
use crate::barq::theme::{mono_font, tok};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::hwinfo;
use gpui_kit::{
    Context, FontWeight, Hsla, IntoElement, ParentElement, Styled, div, prelude::*, px,
};
use gpui_kit::component::Icon;
use gpui_kit::assets::IconName;
use std::sync::{Arc, Mutex};

struct Item {
    cat: &'static str,
    model: String,
    spec: String,
    icon: IconName,
    tint: Hsla,
}

fn items() -> Vec<Item> {
    let hw = hwinfo::hw();
    let batt = hwinfo::battery();
    let dash = || "—".to_string();
    let mut v = vec![
        Item {
            cat: "处理器",
            model: if hw.cpu.is_empty() { dash() } else { hw.cpu.clone() },
            spec: if hw.cpu_spec.is_empty() { dash() } else { hw.cpu_spec.clone() },
            icon: IconName::Cpu,
            tint: tok::accent(),
        },
        Item {
            cat: "内存",
            model: if hw.mem_model.is_empty() { dash() } else { hw.mem_model.clone() },
            spec: if hw.mem_spec.is_empty() { dash() } else { hw.mem_spec.clone() },
            icon: IconName::MemoryStick,
            tint: tok::violet(),
        },
    ];
    if hw.disks.is_empty() {
        v.push(Item { cat: "存储", model: dash(), spec: dash(), icon: IconName::HardDrive, tint: tok::amber() });
    }
    for (model, spec) in &hw.disks {
        v.push(Item { cat: "存储", model: model.clone(), spec: spec.clone(), icon: IconName::HardDrive, tint: tok::amber() });
    }
    v.push(Item {
        cat: "显卡",
        model: if hw.gpu.is_empty() { dash() } else { hw.gpu.clone() },
        spec: if hw.gpu_spec.is_empty() { dash() } else { hw.gpu_spec.clone() },
        icon: IconName::Monitor,
        tint: tok::red(),
    });
    v.push(Item {
        cat: "Wi-Fi",
        model: if hw.wifi.is_empty() { dash() } else { hw.wifi.clone() },
        spec: if hw.wifi_spec.is_empty() { dash() } else { hw.wifi_spec.clone() },
        icon: IconName::Wifi,
        tint: tok::green(),
    });
    if !hw.eth.is_empty() {
        v.push(Item {
            cat: "有线网卡",
            model: hw.eth.clone(),
            spec: if hw.eth_spec.is_empty() { "Ethernet".into() } else { hw.eth_spec.clone() },
            icon: IconName::Globe,
            tint: tok::accent(),
        });
    }
    let full = batt.full_mwh.map(|m| format!("满充 {:.1} Wh", m as f64 / 1000.0)).unwrap_or_else(|| "满充 —".into());
    let cycles = batt.cycles.map(|c| format!("循环 {c} 次")).unwrap_or_else(|| "循环 —".into());
    v.push(Item {
        cat: "电池",
        model: if batt.model.is_empty() { dash() } else { batt.model.clone() },
        spec: format!("{full} · {cycles}"),
        icon: IconName::BatteryCharging,
        tint: tok::green(),
    });
    v.push(Item {
        cat: "整机",
        model: if hw.machine.is_empty() { dash() } else { hw.machine.clone() },
        spec: if hw.bios.is_empty() { "BIOS —".into() } else { format!("BIOS {}", hw.bios) },
        icon: IconName::Laptop,
        tint: tok::muted(),
    });
    v
}

pub fn page(
    _snap: &Snapshot,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let hidden = slow.lock().unwrap_or_else(|e| e.into_inner()).hw_hidden;
    let list = items();
    let copy_text: String = list
        .iter()
        .map(|it| format!("{}: {} · {}", it.cat, it.model, it.spec))
        .collect::<Vec<_>>()
        .join("\n");
    let slow_copy = slow.clone();
    let slow_hide = slow.clone();
    let ready = hwinfo::hw().ready;

    panel()
        .p(px(20.))
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .child(page_title("本机配置", "只读真实硬件信息"))
                .child(div().flex_1())
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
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
                        ))
                        .child(ghost_icon_btn(
                            "hw-hide",
                            if hidden { IconName::Eye } else { IconName::EyeOff },
                            if hidden { "显示" } else { "隐藏" },
                            cx.listener(move |_, _, _, cx| {
                                slow_hide.lock().unwrap_or_else(|e| e.into_inner()).hw_hidden = !hidden;
                                cx.notify();
                            }),
                        )),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .children(list.into_iter().enumerate().map(|(i, it)| {
                    div()
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .py(px(12.))
                        .when(i > 0, |d| d.border_t_1().border_color(tok::border()))
                        .child(
                            div()
                                .size(px(36.))
                                .rounded(px(8.))
                                .bg(it.tint.alpha(0.14))
                                .border_1()
                                .border_color(it.tint.alpha(0.32))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(Icon::new(it.icon).size(px(16.)).text_color(it.tint)),
                        )
                        .child(
                            div()
                                .w(px(64.))
                                .text_size(px(12.))
                                .text_color(tok::muted())
                                .child(it.cat),
                        )
                        .when(hidden, |d| {
                            d.child(div().flex_1().child(div().w(px(220.)).h(px(14.)).rounded(px(4.)).bg(tok::panel2())))
                                .child(div().w(px(160.)).h(px(12.)).rounded(px(4.)).bg(tok::inset()))
                        })
                        .when(!hidden, |d| {
                            d.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .text_color(tok::text())
                                    .child(it.model),
                            )
                            .child(
                                div()
                                    .font(mono_font())
                                    .text_size(px(12.))
                                    .text_color(tok::muted())
                                    .child(it.spec),
                            )
                        })
                })),
        )
        .when(!ready, |d| {
            d.child(div().text_size(px(12.)).text_color(tok::faint()).child("硬件清单读取中…"))
        })
}
