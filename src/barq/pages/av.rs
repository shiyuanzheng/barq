//! A/V page: Dolby concentric rings + real ProfileList pills + switch,
//! super-resolution guidance row, speaker denoise switch.
use crate::barq::actions;
use crate::barq::overview::profile_cn;
use crate::barq::state::*;
use crate::barq::theme::tok;
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::media;
use gpui_kit::{
    Context, IntoElement, ParentElement, Styled, div, prelude::*, px, rgb,
};
use gpui_kit::component::switch::Switch;
use std::sync::{Arc, Mutex};

pub fn page(
    snap: &Snapshot,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let busy = is_busy(slow);
    let dolby_avail = snap.dolby_avail;
    let dolby_on = snap.dolby_on;
    let denoise_on = snap.denoise_on;
    let slow_dolby = slow.clone();
    let slow_dn = slow.clone();

    // Canonical order first, real ProfileList only.
    let order = ["movie", "music", "game", "voice", "personalize"];
    let mut shown: Vec<String> = order
        .iter()
        .filter(|k| snap.dolby_profiles.iter().any(|p| p == *k))
        .map(|k| (*k).to_string())
        .collect();
    for p in &snap.dolby_profiles {
        if !shown.contains(p) && shown.len() < 6 {
            shown.push(p.clone());
        }
    }

    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            panel()
                .gap(px(14.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(page_title(
                            "杜比音效",
                            if dolby_avail { "多种模式，提升听觉体验" } else { "本机未检测到 Dolby DAX 组件" },
                        ))
                        .child(div().flex_1())
                        .child(
                            div().when(!dolby_avail || busy, |d| d.opacity(0.45)).child(
                                Switch::new("av-dolby-sw")
                                    .checked(dolby_on)
                                    .color(tok::accent())
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        if dolby_avail && !busy {
                                            actions::set_dolby(!dolby_on, &slow_dolby);
                                            cx.notify();
                                        }
                                    })),
                            ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(24.))
                        // Concentric rings
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(220.))
                                .h(px(220.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(rings(dolby_on)),
                        )
                        // Profile pills
                        .child(
                            div()
                                .w(px(200.))
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .when(dolby_avail, |d| {
                                    d.children(shown.iter().map(|k| {
                                        let key = k.clone();
                                        let sl = slow.clone();
                                        let selected = snap.dolby_profile == *k;
                                        let enabled = dolby_on && !busy;
                                        pill(
                                            format!("av-prof-{k}"),
                                            profile_cn(k),
                                            selected,
                                            enabled,
                                            cx.listener(move |_, _, _, cx| {
                                                actions::set_dolby_profile(key.clone(), &sl);
                                                cx.notify();
                                            }),
                                        )
                                    }))
                                })
                                .when(!dolby_avail, |d| {
                                    d.child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(tok::faint())
                                            .child("安装 Dolby DAX 组件后可用"),
                                    )
                                }),
                        ),
                )
                .when(dolby_avail, |d| {
                    d.child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .child(btn(
                                "av-open-dolby",
                                "打开 Dolby Access（个性化调音）",
                                false,
                                true,
                                |_, _, _| {
                                    media::open_dolby_access();
                                },
                            ))
                            .child(
                                div()
                                    .text_size(px(11.5))
                                    .text_color(tok::faint())
                                    .child("开关/切换会重启 Dolby 服务，声音中断约 2–4 秒"),
                            ),
                    )
                }),
        )
        .child(
            rows()
                .child(row(
                    false,
                    "超级分辨率",
                    Some("由 Intel 显卡驱动提供（Video Super Resolution），无公开开关接口；在 Intel 控制中心「视频」页开启。"),
                    if snap.vsr_avail {
                        btn(
                            "av-open-intel",
                            "打开 Intel 显卡控制中心",
                            false,
                            true,
                            |_, _, _| {
                                media::open_intel_graphics();
                            },
                        )
                        .into_any_element()
                    } else {
                        row_val("本机不支持").into_any_element()
                    },
                ))
                .child(row(
                    true,
                    "扬声器降噪",
                    Some("关闭系统音频增强，纯净人声播放，适合线上会议；切换会重启音频服务，声音中断约 1 秒。"),
                    div().when(busy, |d| d.opacity(0.45)).child(
                        Switch::new("av-denoise-sw")
                            .checked(denoise_on)
                            .color(tok::accent())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                if !busy {
                                    actions::set_denoise(!denoise_on, &slow_dn);
                                    cx.notify();
                                }
                            })),
                    ),
                )),
        )
}

fn rings(on: bool) -> impl IntoElement {
    let a = tok::accent();
    div()
        .size(px(200.))
        .rounded_full()
        .bg(if on { a.alpha(0.08) } else { tok::panel2().alpha(0.25) })
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(px(148.))
                .rounded_full()
                .bg(if on { a.alpha(0.14) } else { tok::panel2().alpha(0.4) })
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(96.))
                        .rounded_full()
                        .bg(if on { a } else { tok::panel2() })
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(32.))
                        .text_color(if on { rgb(0x06202f).into() } else { tok::muted() })
                        .child("♪"),
                ),
        )
}
