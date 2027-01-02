//! A/V page: cohesive single-panel Dolby Audio card (header with status,
//! Dolby Access trigger, and power switch + 5-column horizontal mode strip)
//! followed by display & speaker rows. Zero nested card borders.
use crate::barq::actions;
use crate::barq::overview::profile_cn;
use crate::barq::state::*;
use crate::barq::theme::{fs, lh, radius, space, tok};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::media;
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{Context, FontWeight, IntoElement, ParentElement, Styled, div, prelude::*, px};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

type CachedAudio = (
    Instant,
    Option<media::AudioEndpointState>,
    Option<media::AudioEndpointState>,
);

static AUDIO_CACHE: Mutex<Option<CachedAudio>> = Mutex::new(None);

fn cached_audio_endpoints() -> (Option<media::AudioEndpointState>, Option<media::AudioEndpointState>) {
    const TTL: Duration = Duration::from_secs(1);
    if let Some((at, ref out_ep, ref in_ep)) = *AUDIO_CACHE.lock().unwrap_or_else(|e| e.into_inner()) {
        if at.elapsed() < TTL {
            return (out_ep.clone(), in_ep.clone());
        }
    }
    let out_ep = media::default_output_state();
    let in_ep = media::default_input_state();
    *AUDIO_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), out_ep.clone(), in_ep.clone()));
    (out_ep, in_ep)
}

fn cached_elevoc_running() -> bool {
    static CACHE: Mutex<Option<(Instant, bool)>> = Mutex::new(None);
    const TTL: Duration = Duration::from_secs(10);
    if let Some((at, running)) = *CACHE.lock().unwrap_or_else(|e| e.into_inner()) {
        if at.elapsed() < TTL {
            return running;
        }
    }
    let running = media::elevoc_service_running();
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), running));
    running
}

fn invalidate_audio_cache() {
    *AUDIO_CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn profile_desc(p: &str) -> &'static str {
    match p {
        "movie" => "为电影优化声场与对白清晰度，低频更饱满。",
        "music" => "保留录音动态与乐器分离度，声场更开阔。",
        "game" => "强化脚步与方向定位，爆炸低频更克制。",
        "voice" => "突出人声频段，会议与播客更清晰。",
        "personalize" | "custom" => "使用你在 Dolby Access 中的自定义配置 · 具体均衡器与细节请点击右侧「Dolby Access」调整。",
        "dynamic" => "按内容自动切换合适的声场。",

        _ => "杜比音效处理当前不可用。",
    }
}

fn profile_icon(profile: &str) -> (IconName, &'static str) {
    match profile {
        "dynamic" => (IconName::Activity, "activity"),
        "game" => (IconName::Gamepad2, "gamepad"),
        "movie" => (IconName::Clapperboard, "clapperboard"),
        "music" => (IconName::Music, "music"),
        "voice" => (IconName::Mic, "mic"),
        "personalize" | "custom" => (IconName::SlidersHorizontal, "sliders"),
        _ => (IconName::Volume2, "volume"),
    }
}

fn backend_profile(profile: &'static str, available: &[String]) -> Option<&'static str> {
    if profile == "personalize" {
        if available.iter().any(|p| p == "personalize") {
            Some("personalize")
        } else if available.iter().any(|p| p == "custom") {
            Some("custom")
        } else {
            None
        }
    } else if available.iter().any(|p| p == profile) {
        Some(profile)
    } else {
        None
    }
}

const DISPLAY_PROFILES: [&str; 6] = ["dynamic", "game", "movie", "music", "voice", "personalize"];

pub fn page(
    snap: &Snapshot,
    snap_arc: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let dolby_avail = snap.dolby_avail;
    let dolby_on = effective_bool(slow, "dolby", snap.dolby_on);
    let dolby_pending = is_pending(slow, "dolby");
    let eff_profile = effective_str(slow, "dolby_profile", &snap.dolby_profile);
    let profile_pending = is_pending(slow, "dolby_profile");
    let denoise_on = effective_bool(slow, "denoise", snap.denoise_on);
    let _denoise_pending = is_pending(slow, "denoise");
    let mic_muted = snap.mic_muted.map(|v| effective_bool(slow, "mic_muted", v));
    let _mic_pending = is_pending(slow, "mic_muted");
    let snap_dolby = snap_arc.clone();
    let slow_dolby = slow.clone();
    let snap_dn = snap_arc.clone();
    let slow_dn = slow.clone();
    let snap_mic = snap_arc.clone();
    let slow_mic = slow.clone();

    let desc_line = if !dolby_avail {
        "本机未检测到 Dolby DAX 组件".to_string()
    } else if dolby_on {
        profile_desc(&eff_profile).to_string()
    } else {
        "杜比音效已关闭，开启后可选择声音模式".to_string()
    };

    div()
        .flex()
        .flex_col()
        .gap(px(space::SM))
        .child(
            div()
                .flex()
                .items_center()
                .pb(px(space::XS))
                .child(page_title("音视频", "")),
        )
        // Cohesive single-panel Dolby Audio control: header + 5-mode strip.
        .child(
            panel()
                .overflow_hidden()
                .flex()
                .flex_col()
                .child(
                    div()
                        .px(px(space::LG))
                        .py(px(space::MD))
                        .flex()
                        .items_center()
                        .gap(px(space::MD))
                        .child(
                            div()
                                .size(px(36.))
                                .flex_shrink_0()
                                .rounded(px(radius::MD))
                                .bg(if dolby_avail && dolby_on { tok::wash_selected() } else { tok::inset() })
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    Icon::new(profile_icon(&eff_profile).0)
                                        .size(px(18.))
                                        .text_color(if dolby_avail && dolby_on { tok::accent() } else { tok::muted() }),
                                ),
                        )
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
                                                .text_size(px(fs::SECTION))
                                                .line_height(px(lh::SECTION))
                                                .font_weight(FontWeight::MEDIUM)
                                                .text_color(tok::text())
                                                .child("杜比音效"),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(fs::SUB))
                                                .line_height(px(lh::SUB))
                                                .text_color(if dolby_avail && dolby_on { tok::accent() } else { tok::faint() })
                                                .child(if !dolby_avail {
                                                    "未检测到组件".to_string()
                                                } else if dolby_on {
                                                    format!("{} · 已启用", profile_cn(&eff_profile))
                                                } else {
                                                    "已关闭".to_string()
                                                }),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(fs::SUB))
                                        .line_height(px(lh::SUB))
                                        .text_color(tok::muted())
                                        .truncate()
                                        .child(desc_line),
                                ),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(space::MD))
                                .flex_shrink_0()
                                .when(dolby_avail, |d| {
                                    d.child(btn(
                                        "av-open-dolby",
                                        "打开 Dolby Access",
                                        false,
                                        true,
                                        |_, _, _| {
                                            media::open_dolby_access();
                                        },
                                    ))
                                })
                                .child(barq_switch(
                                    "av-dolby-sw",
                                    dolby_on,
                                    !dolby_avail || dolby_pending,
                                    tok::accent_fill(),
                                    cx.listener(move |_, _, _, cx| {
                                        if dolby_avail && !is_pending(&slow_dolby, "dolby") {
                                            let cur = effective_bool(
                                                &slow_dolby,
                                                "dolby",
                                                snap_dolby.lock().unwrap_or_else(|e| e.into_inner()).dolby_on,
                                            );
                                            actions::set_dolby(!cur, &snap_dolby, &slow_dolby);
                                            cx.notify();
                                        }
                                    }),
                                )),
                        ),
                )
                .child(
                    div()
                        .border_t_1()
                        .border_color(tok::border())
                        .p(px(space::MD))
                        .grid()
                        .grid_cols(6)
                        .gap(px(space::SM))
                        .children(DISPLAY_PROFILES.iter().map(|&profile| {
                            let backend = backend_profile(profile, &snap.dolby_profiles);
                            let supported = backend.is_some();
                            let selected = eff_profile == profile || (profile == "personalize" && eff_profile == "custom");
                            let enabled = dolby_avail && supported && dolby_on && !profile_pending && !dolby_pending;
                            let hint = if dolby_avail && !supported { Some("未提供") } else { None };
                            let key = backend.unwrap_or(profile).to_string();
                            let sn = snap_arc.clone();
                            let sl = slow.clone();
                            av_profile_tile(
                                format!("av-prof-{profile}"),
                                profile_cn(profile),
                                profile_icon(profile).0,
                                selected,
                                enabled,
                                hint,
                                cx.listener(move |_, _, _, cx| {
                                    if enabled
                                        && !is_pending(&sl, "dolby_profile")
                                        && !is_pending(&sl, "dolby")
                                        && sn.lock().unwrap_or_else(|e| e.into_inner()).dolby_on
                                    {
                                        actions::set_dolby_profile(key.clone(), &sn, &sl);
                                        cx.notify();
                                    }
                                }),
                            )
                        })),
                ),
        )
        .child(sect("系统音频设备", "系统音量与静音实时同步", ""))
        .child({
            let (out_ep, in_ep) = cached_audio_endpoints();
            let out_desc = out_ep
                .as_ref()
                .map(|e| format!("当前设备：{}", e.name))
                .unwrap_or_else(|| "未检测到默认音频输出设备".into());
            let in_desc = in_ep
                .as_ref()
                .map(|e| format!("当前设备：{}", e.name))
                .unwrap_or_else(|| "未检测到默认音频输入设备".into());
            let out_muted = out_ep.as_ref().map(|e| e.muted);
            let in_muted_eff = mic_muted.or_else(|| in_ep.as_ref().map(|e| e.muted));

            rows()
                .child(row_desc(
                    "默认输出设备",
                    Some(out_desc.as_str()),
                    match (out_ep, out_muted) {
                        (Some(ep), Some(muted)) => div()
                            .flex()
                            .items_center()
                            .gap(px(space::MD))
                            .child(range_slider(
                                "av-out-vol-sl",
                                0,
                                100,
                                5,
                                ep.volume_pct as u64,
                                "%",
                                true,
                                cx,
                                move |v, cx| {
                                    let _ = media::set_default_output_volume(v as u8);
                                    invalidate_audio_cache();
                                    cx.notify();
                                },
                            ))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(space::XS))
                                    .child(status_dot(if muted { tok::amber() } else { tok::green() }))
                                    .child(row_val(if muted { "已静音" } else { "未静音" }))
                                    .child(barq_switch(
                                        "av-out-mute-sw",
                                        !muted,
                                        false,
                                        tok::accent_fill(),
                                        cx.listener(move |_, _, _, cx| {
                                            let cur = media::default_output_state().map(|s| s.muted).unwrap_or(false);
                                            let _ = media::set_default_output_muted(!cur);
                                            invalidate_audio_cache();
                                            cx.notify();
                                        }),
                                    )),
                            )
                            .into_any_element(),
                        _ => row_val("未检测到设备").into_any_element(),
                    },
                ))
                .child(row_desc(
                    "默认输入设备（麦克风）",
                    Some(in_desc.as_str()),
                    match (in_ep, in_muted_eff) {
                        (Some(ep), Some(muted)) => div()
                            .flex()
                            .items_center()
                            .gap(px(space::MD))
                            .child(range_slider(
                                "av-in-vol-sl",
                                0,
                                100,
                                5,
                                ep.volume_pct as u64,
                                "%",
                                true,
                                cx,
                                move |v, cx| {
                                    let _ = media::set_default_input_volume(v as u8);
                                    invalidate_audio_cache();
                                    cx.notify();
                                },
                            ))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(space::XS))
                                    .child(status_dot(if muted { tok::amber() } else { tok::green() }))
                                    .child(row_val(if muted { "已静音" } else { "未静音" }))
                                    .child(barq_switch(
                                        "av-mic-mute-sw",
                                        !muted,
                                        false,
                                        tok::accent_fill(),
                                        cx.listener(move |_, _, _, cx| {
                                            if !is_pending(&slow_mic, "mic_muted") {
                                                let cur = effective_bool(
                                                    &slow_mic,
                                                    "mic_muted",
                                                    snap_mic
                                                        .lock()
                                                        .unwrap_or_else(|e| e.into_inner())
                                                        .mic_muted
                                                        .unwrap_or(false),
                                                );
                                                actions::set_mic_muted(!cur, &snap_mic, &slow_mic);
                                                invalidate_audio_cache();
                                                cx.notify();
                                            }
                                        }),
                                    )),
                            )
                            .into_any_element(),
                        _ => row_val("未检测到默认麦克风").into_any_element(),
                    },
                ))
        })
        .child(sect("显示与音频增强", "", ""))
        .child(
            rows()
                .child({
                    let elevoc_on = cached_elevoc_running();
                    row_desc(
                        "麦克风降噪（Elevoc）",
                        Some(if elevoc_on {
                            "检测到 Elevoc 降噪服务运行中；该服务未公开单人/多人/会议增强切换接口，当前由驱动默认策略管理，暂不支持切换"
                        } else {
                            "未检测到 Elevoc 麦克风降噪服务，当前由系统默认录音链路处理"
                        }),
                        status_badge(
                            if elevoc_on { "驱动策略托管" } else { "未运行" },
                            if elevoc_on { tok::accent() } else { tok::muted() },
                        ),
                    )
                })
                .child(row_desc(
                    "扬声器降噪",
                    Some("开启后关闭系统音频增强效果（保留人声原始输出），切换会重启音频服务约 1 秒"),
                    barq_switch(
                        "av-denoise-sw",
                        denoise_on,
                        false,
                        tok::accent_fill(),
                        cx.listener(move |_, _, _, cx| {
                            if !is_pending(&slow_dn, "denoise") {
                                let cur = effective_bool(
                                    &slow_dn,
                                    "denoise",
                                    snap_dn.lock().unwrap_or_else(|e| e.into_inner()).denoise_on,
                                );
                                actions::set_denoise(!cur, &snap_dn, &slow_dn);
                                cx.notify();
                            }
                        }),
                    ),
                ))
                .child(row_desc(
                    "超级分辨率",
                    Some("当前开关状态未向第三方公开 · 请在 Intel 显卡控制中心视频页查看或开启"),
                    if snap.vsr_avail {
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::SM))
                            .child(status_badge("状态未知", tok::muted()))
                            .child(btn(
                                "av-open-intel",
                                "打开 Intel 显卡控制中心",
                                false,
                                true,
                                |_, _, _| {
                                    media::open_intel_graphics();
                                },
                            ))
                            .into_any_element()
                    } else {
                        row_val("本机不支持").into_any_element()
                    },
                )),
        )
}

/// Compact horizontal tile for each canonical Dolby mode.
/// Single-layer selection aligned with segmented/chip language: low-opacity accent wash + accent ink.
fn av_profile_tile(
    id: String,
    label: &'static str,
    icon: IconName,
    selected: bool,
    enabled: bool,
    hint: Option<&'static str>,
    on_click: impl Fn(&gpui_kit::ClickEvent, &mut gpui_kit::Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let active = selected && enabled;
    let tile = div()
        .id(id)
        .relative()
        .overflow_hidden()
        .min_w_0()
        .h(px(64.))
        .px(px(space::SM))
        .rounded(px(radius::SM))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::XS))
        .bg(if active {
            tok::wash_selected()
        } else if enabled {
            tok::inset()
        } else {
            tok::disabled_fill()
        })
        .when(active, |d| d.shadow_xs())
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(if active { tok::accent().alpha(0.20) } else { tok::wash_hover() }))
                .active(|s| s.bg(tok::wash_pressed()))
        })
        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
        .child(
            Icon::new(icon)
                .size(px(18.))
                .text_color(if active {
                    tok::accent()
                } else if enabled {
                    tok::muted()
                } else {
                    tok::disabled_text()
                }),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .line_height(px(lh::BODY))
                .when(active, |d| d.font_weight(FontWeight::SEMIBOLD))
                .text_color(if active {
                    tok::accent()
                } else if enabled {
                    tok::text()
                } else {
                    tok::disabled_text()
                })
                .truncate()
                .child(label),
        )
        .when_some(hint, |d, text| {
            d.child(
                div()
                    .text_size(px(fs::META))
                    .line_height(px(12.))
                    .text_color(if active { tok::accent().alpha(0.8) } else { tok::faint() })
                    .child(text),
            )
        });
    if enabled { tile.on_click(on_click).into_any_element() } else { tile.into_any_element() }
}


#[cfg(test)]
mod dolby_icon_tests {
    use super::{backend_profile, profile_icon};

    #[test]
    fn five_canonical_profiles_have_distinct_icons() {
        let profiles = ["movie", "music", "game", "voice", "personalize"];
        let names: Vec<_> = profiles.iter().map(|p| profile_icon(p).1).collect();
        for i in 0..names.len() {
            for j in (i + 1)..names.len() {
                assert_ne!(names[i], names[j]);
            }
        }
    }

    #[test]
    fn unsupported_voice_stays_visible_but_disabled() {
        let profiles = ["movie", "music", "game", "personalize"].map(str::to_string);
        assert_eq!(backend_profile("voice", &profiles), None);
        assert_eq!(backend_profile("personalize", &profiles), Some("personalize"));
        let custom = ["custom".to_string()];
        assert_eq!(backend_profile("personalize", &custom), Some("custom"));
    }
}
