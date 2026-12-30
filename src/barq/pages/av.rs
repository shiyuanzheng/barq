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
    Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px,
};
use gpui_kit::component::{Icon, switch::Switch};
use gpui_kit::assets::IconName;
use std::sync::{Arc, Mutex};

pub fn page(
    snap: &Snapshot,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let busy = is_busy(slow);
    let dolby_avail = snap.dolby_avail;
    let dolby_on = snap.dolby_on;
    let denoise_on = snap.denoise_on;
    let snap_dolby = snap_arc.clone();
    let slow_dolby = slow.clone();
    let snap_dn = snap_arc.clone();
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
                .p(px(20.))
                .gap(px(16.))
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
                                    .color(tok::accent_fill())
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        if dolby_avail && !is_busy(&slow_dolby) {
                                            let cur = snap_dolby.lock().unwrap_or_else(|e| e.into_inner()).dolby_on;
                                            actions::set_dolby(!cur, &snap_dolby, &slow_dolby);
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
                        // Concentric acoustic rings Dolby panel
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(220.))
                                .child(dolby_status_panel(dolby_avail, dolby_on, &snap.dolby_profile)),
                        )
                        // Profile pills
                        .child(
                            div()
                                .w(px(220.))
                                .flex()
                                .flex_col()
                                .gap(px(8.))
                                .when(dolby_avail, |d| {
                                    d.children(shown.iter().map(|k| {
                                        let key = k.clone();
                                        let sn = snap_arc.clone();
                                        let sl = slow.clone();
                                        let selected = snap.dolby_profile == *k;
                                        let enabled = dolby_on && !busy;
                                        pill(
                                            format!("av-prof-{k}"),
                                            profile_cn(k),
                                            selected,
                                            enabled,
                                            cx.listener(move |_, _, _, cx| {
                                                if !is_busy(&sl) && sn.lock().unwrap_or_else(|e| e.into_inner()).dolby_on {
                                                    actions::set_dolby_profile(key.clone(), &sn, &sl);
                                                    cx.notify();
                                                }
                                            }),
                                        )
                                    }))
                                })
                                .when(!dolby_avail, |d| {
                                    d.child(
                                        div()
                                            .text_size(px(12.))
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
                            .gap(px(8.))
                            .child(btn(
                                "av-open-dolby",
                                "打开 Dolby Access（个性化调音）",
                                false,
                                true,
                                |_, _, _| {
                                    media::open_dolby_access();
                                },
                            ))
                            .child(help_icon("开关或切换模式会重启 Dolby 服务，声音中断约 2–4 秒。")),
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
                            .color(tok::accent_fill())
                            .on_click(cx.listener(move |_, _, _, cx| {
                                if !is_busy(&slow_dn) {
                                    let cur = snap_dn.lock().unwrap_or_else(|e| e.into_inner()).denoise_on;
                                    actions::set_denoise(!cur, &snap_dn, &slow_dn);
                                    cx.notify();
                                }
                            })),
                    ),
                )),
        )
}

fn dolby_status_panel(avail: bool, on: bool, profile: &str) -> impl IntoElement {
    let active = avail && on;
    let status_txt = if !avail {
        "未检测到组件"
    } else if on {
        "已启用"
    } else {
        "已关闭"
    };
    let title_txt = if avail {
        profile_cn(profile)
    } else {
        "不可用"
    };
    div()
        .w_full()
        .bg(tok::inset())
        .border_1()
        .border_color(tok::border())
        .rounded(px(12.))
        .p(px(20.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(12.))
        // Three restrained concentric acoustic rings
        .child(
            div()
                .size(px(144.))
                .rounded_full()
                .bg(if active { tok::accent().alpha(0.06) } else { tok::panel().alpha(0.5) })
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(104.))
                        .rounded_full()
                        .bg(if active { tok::accent().alpha(0.12) } else { tok::panel2().alpha(0.5) })
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .size(px(64.))
                                .rounded_full()
                                .bg(if active { tok::accent_dim() } else { tok::panel2() })
                                .border_1()
                                .border_color(if active { tok::accent() } else { tok::border() })
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(IconName::Volume2)
                                        .size(px(24.))
                                        .text_color(if active { tok::accent() } else { tok::muted() }),
                                ),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(tok::text())
                        .child(title_txt),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(if active { tok::accent() } else { tok::muted() })
                        .child(status_txt),
                ),
        )
}
