//! Cleanup page sub-views: Regular / Social / Large tabs and unified action bar.
//! Redesigned per Item #11: no top disk strip, no redundant left donut,
//! left-aligned checkboxes, explicit expand chevrons with smooth motion,
//! inline delete confirmation, and post-delete feedback.
use super::*;
use crate::barq::theme::{self, fs, lh, mono_font, radius, space};
use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::Icon;
use gpui_kit::{ease_out_quint, Animation, AnimationExt, SharedString};

fn reveal_btn(id: String, path: PathBuf) -> impl IntoElement {
    let tip = path.to_string_lossy().into_owned();
    div()
        .id(SharedString::from(id))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(8.))
        .py(px(2.))
        .rounded(px(4.))
        .border_1()
        .border_color(tok::border())
        .bg(tok::panel())
        .text_size(px(fs::META))
        .line_height(px(lh::META))
        .text_color(tok::muted())
        .cursor_pointer()
        .hover(|s| s.bg(tok::wash_hover()).border_color(tok::border2()).text_color(tok::text()))
        .active(|s| s.bg(tok::wash_pressed()))
        .focus_visible(|s| s.border_color(tok::focus_ring()))
        .child(Icon::new(IconName::ExternalLink).size(px(11.)).text_color(tok::muted()))
        .child("定位")
        .tooltip(move |w, cx| Tooltip::new(format!("在资源管理器中定位：{tip}")).build(w, cx))
        .on_click(move |_, _, _| {
            ffi::reveal_in_explorer(&path);
        })
}

fn path_label(id: String, display: String, full: String, color: Hsla, size_px: f32) -> impl IntoElement {
    div()
        .id(SharedString::from(id))
        .min_w_0()
        .truncate()
        .text_size(px(size_px))
        .line_height(px(size_px + 5.))
        .text_color(color)
        .child(display)
        .tooltip(move |w, cx| Tooltip::new(full.clone()).build(w, cx))
}

pub(super) fn regular_tab(slow: &Arc<Mutex<Slow>>, cx: &mut Context<BarqApp>) -> impl IntoElement {
    let (include_dev, scan, selected, expanded, scanning) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (
            g.clean.regular_include_dev,
            g.clean.regular_scan.clone(),
            g.clean.regular_selected.clone(),
            g.clean.regular_expanded.clone(),
            g.clean.scanning,
        )
    };
    let total: u64 = scan
        .as_ref()
        .map(|cats| cats.iter().map(|c| c.bytes).sum())
        .unwrap_or(0);

    let slow_dev = slow.clone();
    let slow_all = slow.clone();
    let selectable_ids: Vec<&'static str> = scan
        .as_ref()
        .map(|cats| {
            cats.iter()
                .filter(|c| !c.paths.is_empty())
                .map(|c| c.id)
                .collect()
        })
        .unwrap_or_default();
    let all_checked = !selectable_ids.is_empty()
        && selectable_ids.iter().all(|id| selected.contains(id));

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(space::SM))
        // Scan scope option (separated from checklist selection controls)
        .child(
            div()
                .w_full()
                .min_w_0()
                .px(px(space::MD))
                .py(px(space::SM))
                .rounded(px(radius::SM))
                .bg(tok::inset())
                .flex()
                .flex_wrap()
                .items_center()
                .justify_between()
                .gap(px(space::SM))
                .child(
                    div()
                        .min_w_0()
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(tok::text())
                        .child("包含开发缓存（npm / pip / Cargo / NuGet，修改后重新扫描生效）"),
                )
                .child(barq_switch(
                    "clean-dev-sw",
                    include_dev,
                    false,
                    tok::accent_fill(),
                    cx.listener(move |_, _, _, cx| {
                        let mut g = slow_dev.lock().unwrap_or_else(|e| e.into_inner());
                        g.clean.regular_include_dev = !g.clean.regular_include_dev;
                        g.clean_confirm_delete = false;
                        cx.notify();
                    }),
                )),
        )
        // Checklist selection toolbar
        .when(scan.is_some() && !scanning, |d| {
            d.child(
                div()
                    .w_full()
                    .min_w_0()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .justify_between()
                    .gap(px(space::SM))
                    .child(
                        div()
                            .font(mono_font())
                            .text_size(px(fs::META))
                            .line_height(px(lh::META))
                            .text_color(tok::muted())
                            .child(format!("本次扫出可清理 {}", clean::fmt_size(total))),
                    )
                    .when(!selectable_ids.is_empty(), |d2| {
                        d2.child(btn(
                            "clean-reg-all",
                            if all_checked { "清空选择" } else { "全选可清理" },
                            false,
                            true,
                            cx.listener(move |_, _, _, cx| {
                                let mut g = slow_all.lock().unwrap_or_else(|e| e.into_inner());
                                g.clean_confirm_delete = false;
                                if all_checked {
                                    g.clean.regular_selected.clear();
                                } else {
                                    g.clean.regular_selected.clear();
                                    for id in &selectable_ids {
                                        g.clean.regular_selected.insert(*id);
                                    }
                                }
                                cx.notify();
                            }),
                        ))
                    }),
            )
        })
        // Full-width checklist (checkbox on far left, explicit expand chevron)
        .child(match &scan {
            None => empty_state(
                IconName::Trash,
                if scanning { "扫描中…" } else { "尚未扫描常规可清理项" },
                if scanning {
                    "正在检测临时文件与缓存目录，请稍候。"
                } else {
                    "点击右上角「开始扫描」，所有清理仅移至回收站。"
                },
                None,
            )
            .into_any_element(),
            Some(cats) => inset_rows()
                .children(cats.iter().enumerate().map(|(i, c)| {
                    let cid = c.id;
                    let checked = selected.contains(cid);
                    let is_exp = expanded.contains(cid);
                    let has_paths = !c.paths.is_empty();
                    let has_preview = !c.preview.is_empty();
                    let is_default_off = c.id == "old_installers" || c.opt_in;
                    let skipped = if c.skipped > 0 {
                        format!(" · 跳过 {}", c.skipped)
                    } else {
                        String::new()
                    };
                    let slow_row = slow.clone();
                    let slow_chk = slow.clone();
                    let slow_exp = slow.clone();
                    div()
                        .w_full()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .when(i > 0, |d| d.border_t_1().border_color(tok::border()))
                        .child(
                            div()
                                .id(SharedString::from(format!("clean-row-{cid}")))
                                .w_full()
                                .min_w_0()
                                .flex()
                                .items_center()
                                .gap(px(space::SM))
                                .px(px(space::SM))
                                .py(px(space::SM))
                                .rounded(px(radius::SM))
                                .when(!has_paths, |d| d.opacity(0.55))
                                .when(has_paths, |d| {
                                    d.cursor_pointer()
                                        .hover(|s| s.bg(tok::wash_hover()))
                                        .active(|s| s.bg(tok::wash_pressed()))
                                        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
                                })
                                // 1. Left-aligned checkbox (disabled placeholder on 0 B rows for crisp column alignment)
                                .child(if has_paths {
                                    checkbox(
                                        format!("clean-chk-{cid}"),
                                        checked,
                                        cx.listener(move |_, _, _, cx| {
                                            let mut g = slow_chk.lock().unwrap_or_else(|e| e.into_inner());
                                            g.clean_confirm_delete = false;
                                            if !g.clean.regular_selected.remove(cid) {
                                                g.clean.regular_selected.insert(cid);
                                            }
                                            cx.notify();
                                        }),
                                    )
                                    .into_any_element()
                                } else {
                                    div()
                                        .size(px(16.))
                                        .flex_shrink_0()
                                        .rounded(px(4.))
                                        .border_1()
                                        .border_color(tok::border())
                                        .bg(tok::disabled_fill().alpha(0.5))
                                        .into_any_element()
                                })
                                // 2. Explicit expand/collapse chevron
                                .child(if has_preview {
                                    div()
                                        .id(SharedString::from(format!("clean-exp-{cid}")))
                                        .size(px(22.))
                                        .rounded(px(4.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .flex_shrink_0()
                                        .cursor_pointer()
                                        .hover(|s| s.bg(tok::wash_hover()))
                                        .tooltip(move |w, cx| {
                                            Tooltip::new(if is_exp { "收起文件明细" } else { "展开文件明细" }).build(w, cx)
                                        })
                                        .child(
                                            Icon::new(if is_exp {
                                                IconName::ChevronDown
                                            } else {
                                                IconName::ChevronRight
                                            })
                                            .size(px(13.))
                                            .text_color(if is_exp { tok::text() } else { tok::muted() }),
                                        )
                                        .on_click(cx.listener(move |_, _, _, cx| {
                                            let mut g = slow_exp.lock().unwrap_or_else(|e| e.into_inner());
                                            if !g.clean.regular_expanded.remove(cid) {
                                                g.clean.regular_expanded.insert(cid);
                                            }
                                            cx.notify();
                                        }))
                                        .into_any_element()
                                } else {
                                    div().size(px(22.)).flex_shrink_0().into_any_element()
                                })
                                // 3. Linear category icon + title + group + badges
                                .child({
                                    let icon = match c.group {
                                        "浏览器" => IconName::Globe,
                                        "系统" => IconName::Shield,
                                        "回收站" => IconName::Trash,
                                        _ => IconName::HardDrive,
                                    };
                                    Icon::new(icon)
                                        .size(px(14.))
                                        .text_color(if has_paths { cat_color(i) } else { tok::faint() })
                                })
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .text_size(px(fs::BODY))
                                        .line_height(px(lh::BODY))
                                        .text_color(tok::text())
                                        .child(c.name),
                                )
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .font(mono_font())
                                        .text_size(px(fs::META))
                                        .line_height(px(lh::META))
                                        .text_color(tok::faint())
                                        .child(c.group),
                                )
                                .when(c.needs_admin, |d| {
                                    d.child(status_badge("需提权", tok::amber()))
                                })
                                .when(is_default_off, |d| {
                                    d.child(status_badge("默认不勾", tok::muted()))
                                })
                                .child(div().flex_1())
                                // 4. Right-aligned tabular size
                                .child(
                                    div()
                                        .flex_shrink_0()
                                        .font(mono_font())
                                        .text_size(px(fs::SUB))
                                        .line_height(px(lh::SUB))
                                        .text_color(if checked { tok::text() } else { tok::muted() })
                                        .child(format!("{}{skipped}", clean::fmt_size(c.bytes))),
                                )
                                .when(has_paths, |d| {
                                    d.on_click(cx.listener(move |_, _, _, cx| {
                                        let mut g = slow_row.lock().unwrap_or_else(|e| e.into_inner());
                                        g.clean_confirm_delete = false;
                                        if !g.clean.regular_selected.remove(cid) {
                                            g.clean.regular_selected.insert(cid);
                                        }
                                        cx.notify();
                                    }))
                                }),
                        )
                        .when(is_exp && has_preview, |d| {
                            d.child(
                                div()
                                    .w_full()
                                    .min_w_0()
                                    .border_t_1()
                                    .border_color(tok::border())
                                    .bg(tok::bg().alpha(0.35))
                                    .pl(px(46.))
                                    .pr(px(space::MD))
                                    .py(px(space::SM))
                                    .flex()
                                    .flex_col()
                                    .gap(px(4.))
                                    .children(
                                        c.preview.iter().take(LIST_LIMIT).enumerate().map(
                                            |(pi, e)| {
                                                let name = file_name_of(&e.path);
                                                let full = e.path.to_string_lossy().into_owned();
                                                div()
                                                    .w_full()
                                                    .min_w_0()
                                                    .flex()
                                                    .items_center()
                                                    .gap(px(space::SM))
                                                    .py(px(2.))
                                                    .child(
                                                        Icon::new(if e.is_dir {
                                                            IconName::Folder
                                                        } else {
                                                            IconName::File
                                                        })
                                                        .size(px(12.))
                                                        .text_color(tok::faint()),
                                                    )
                                                    .child(path_label(
                                                        format!("clean-prev-p-{cid}-{pi}"),
                                                        name,
                                                        full,
                                                        tok::muted(),
                                                        fs::SUB,
                                                    ))
                                                    .child(div().flex_1())
                                                    .child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .font(mono_font())
                                                            .text_size(px(fs::META))
                                                            .line_height(px(lh::META))
                                                            .text_color(tok::faint())
                                                            .child(clean::fmt_date(e.modified)),
                                                    )
                                                    .child(
                                                        div()
                                                            .flex_shrink_0()
                                                            .w(px(72.))
                                                            .flex()
                                                            .justify_end()
                                                            .font(mono_font())
                                                            .text_size(px(fs::META))
                                                            .line_height(px(lh::META))
                                                            .text_color(tok::muted())
                                                            .child(clean::fmt_size(e.bytes)),
                                                    )
                                                    .child(reveal_btn(
                                                        format!("clean-prev-rev-{cid}-{pi}"),
                                                        e.path.clone(),
                                                    ))
                                            },
                                        ),
                                    )
                                    .with_animation(
                                        SharedString::from(format!("clean-exp-anim-{cid}")),
                                        Animation::new(theme::motion::dur(theme::motion::FAST_MS))
                                            .with_easing(ease_out_quint()),
                                        |el, d| el.opacity(d),
                                    ),
                            )
                        })
                }))
                .into_any_element(),
        })
}

pub(super) fn social_tab(slow: &Arc<Mutex<Slow>>, cx: &mut Context<BarqApp>) -> impl IntoElement {
    let (roots, age, kind, query, query_active, scan, selected, scanning) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (
            g.clean.social_roots.clone(),
            g.clean.social_age,
            g.clean.social_kind,
            g.clean.social_query.clone(),
            g.clean.social_query_active,
            g.clean.social_scan.clone(),
            g.clean.social_selected.clone(),
            g.clean.scanning,
        )
    };
    let now = clean::now_secs();
    let filtered_idxs: Vec<usize> = scan
        .as_ref()
        .map(|items| social_filtered_indices(items, age, kind, &query, now))
        .unwrap_or_default();

    let total_bytes: u64 = scan
        .as_ref()
        .map(|items| filtered_idxs.iter().map(|&i| items[i].bytes).sum())
        .unwrap_or(0);

    let age_idx = match age {
        AgeFilter::All => 0,
        AgeFilter::Days90 => 1,
        AgeFilter::Days180 => 2,
        AgeFilter::Days365 => 3,
    };
    let kind_idx = match kind {
        None => 0,
        Some(SocialKind::Cache) => 1,
        Some(SocialKind::Image) => 2,
        Some(SocialKind::Video) => 3,
        Some(SocialKind::FileRecv) => 4,
    };

    let visible_paths: Vec<PathBuf> = scan
        .as_ref()
        .map(|items| {
            filtered_idxs
                .iter()
                .take(LIST_LIMIT)
                .map(|&i| items[i].path.clone())
                .collect()
        })
        .unwrap_or_default();
    let all_visible_checked = !visible_paths.is_empty()
        && visible_paths.iter().all(|p| selected.contains(p));

    let slow_add = slow.clone();
    let slow_age = slow.clone();
    let slow_kind = slow.clone();
    let slow_search = slow.clone();
    let slow_clear_q = slow.clone();
    let slow_sel_toggle = slow.clone();

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(space::SM))
        // Root chips toolbar
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(space::SM))
                .children(roots.iter().enumerate().map(|(ri, r)| {
                    let full = r.path.to_string_lossy().into_owned();
                    let rm_path = r.path.clone();
                    let slow_rm = slow.clone();
                    div()
                        .min_w_0()
                        .max_w(px(300.))
                        .flex()
                        .items_center()
                        .gap(px(space::SM))
                        .px(px(space::SM))
                        .py(px(4.))
                        .rounded(px(radius::SM))
                        .bg(tok::inset())
                        .border_1()
                        .border_color(tok::border())
                        .child(status_badge(r.app.label(), tok::accent()))
                        .child(path_label(
                            format!("soc-root-{ri}"),
                            full.clone(),
                            full,
                            tok::muted(),
                            fs::META,
                        ))
                        .when(r.custom, |d| {
                            d.child(
                                div()
                                    .id(SharedString::from(format!("soc-root-rm-{ri}")))
                                    .size(px(20.))
                                    .rounded(px(4.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(tok::wash_hover()))
                                    .active(|s| s.bg(tok::wash_pressed()))
                                    .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
                                    .tooltip(|w, cx| Tooltip::new("移除此目录").build(w, cx))
                                    .child(Icon::new(IconName::X).size(px(12.)).text_color(tok::muted()))
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        let key = norm_key(&rm_path);
                                        let mut g = slow_rm.lock().unwrap_or_else(|e| e.into_inner());
                                        g.clean.social_custom_dirs.retain(|p| norm_key(p) != key);
                                        clean::save_custom_dirs(CUSTOM_SOCIAL_KEY, &g.clean.social_custom_dirs);
                                        g.clean.social_roots = clean::social::discover_roots(&g.clean.social_custom_dirs);
                                        cx.notify();
                                    })),
                            )
                        })
                }))
                .child(ghost_icon_btn(
                    "soc-add-dir",
                    IconName::Plus,
                    "添加目录",
                    cx.listener(move |_, _, _, _| {
                        pick_social_dir(&slow_add);
                    }),
                ))
                .child(div().flex_1())
                .child(status_badge("已保护聊天记录库", tok::green())),
        )
        // Filter toolbar
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(space::SM))
                .child(seg(
                    "clean-social-age",
                    &["全部", "90 天前", "180 天前", "1 年前"],
                    age_idx,
                    cx,
                    move |ix, _cx| {
                        let mut g = slow_age.lock().unwrap_or_else(|e| e.into_inner());
                        g.clean.social_age = match ix {
                            1 => AgeFilter::Days90,
                            2 => AgeFilter::Days180,
                            3 => AgeFilter::Days365,
                            _ => AgeFilter::All,
                        };
                        g.clean.social_selected.clear();
                        g.clean_confirm_delete = false;
                    },
                ))
                .child(seg(
                    "clean-social-kind",
                    &["全部", "缓存", "图片", "视频", "文件"],
                    kind_idx,
                    cx,
                    move |ix, _cx| {
                        let mut g = slow_kind.lock().unwrap_or_else(|e| e.into_inner());
                        g.clean.social_kind = match ix {
                            1 => Some(SocialKind::Cache),
                            2 => Some(SocialKind::Image),
                            3 => Some(SocialKind::Video),
                            4 => Some(SocialKind::FileRecv),
                            _ => None,
                        };
                        g.clean.social_selected.clear();
                        g.clean_confirm_delete = false;
                    },
                ))
                .child(
                    div()
                        .id("clean-social-search")
                        .min_w(px(180.))
                        .flex_1()
                        .max_w(px(280.))
                        .h(px(30.))
                        .flex()
                        .items_center()
                        .gap(px(space::SM))
                        .px(px(space::SM))
                        .rounded(px(radius::SM))
                        .bg(tok::inset())
                        .border_1()
                        .border_color(if query_active { tok::accent() } else { tok::border() })
                        .cursor_pointer()
                        .hover(|s| s.border_color(tok::border2()))
                        .focus_visible(|s| s.border_color(tok::focus_ring()))
                        .child(Icon::new(IconName::Search).size(px(12.)).text_color(tok::faint()))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(fs::SUB))
                                .line_height(px(lh::SUB))
                                .text_color(if query.is_empty() { tok::faint() } else { tok::text() })
                                .child(if query.is_empty() {
                                    "筛选文件名/后缀（如 .mp4）".to_string()
                                } else {
                                    query.clone()
                                }),
                        )
                        .when(!query.is_empty(), |d| {
                            d.child(
                                div()
                                    .id("clean-social-search-clear")
                                    .size(px(20.))
                                    .rounded(px(4.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .flex_shrink_0()
                                    .cursor_pointer()
                                    .hover(|s| s.bg(tok::wash_hover()))
                                    .active(|s| s.bg(tok::wash_pressed()))
                                    .tooltip(|w, cx| Tooltip::new("清除筛选").build(w, cx))
                                    .child(Icon::new(IconName::X).size(px(12.)).text_color(tok::muted()))
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        let mut g = slow_clear_q.lock().unwrap_or_else(|e| e.into_inner());
                                        g.clean.social_query.clear();
                                        g.clean.social_query_active = false;
                                        g.clean.social_selected.clear();
                                        g.clean_confirm_delete = false;
                                        cx.notify();
                                    })),
                            )
                        })
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let mut g = slow_search.lock().unwrap_or_else(|e| e.into_inner());
                            g.clean.social_query_active = !g.clean.social_query_active;
                            cx.notify();
                        })),
                ),
        )
        // Selection summary bar
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .pt(px(space::XS))
                .child(
                    div()
                        .font(mono_font())
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(tok::muted())
                        .child(if filtered_idxs.len() > LIST_LIMIT {
                            format!(
                                "共 {} 项（{}），显示最大的 {} 项",
                                filtered_idxs.len(),
                                clean::fmt_size(total_bytes),
                                LIST_LIMIT
                            )
                        } else {
                            format!("共 {} 项 · {}", filtered_idxs.len(), clean::fmt_size(total_bytes))
                        }),
                )
                .child(div().flex_1())
                .when(!visible_paths.is_empty() && !scanning, |d| {
                    let paths_all = visible_paths.clone();
                    d.child(ghost_btn(
                        "soc-sel-toggle",
                        if all_visible_checked { "清空选择" } else { "全选可清理" },
                        cx.listener(move |_, _, _, cx| {
                            let mut g = slow_sel_toggle.lock().unwrap_or_else(|e| e.into_inner());
                            g.clean_confirm_delete = false;
                            if all_visible_checked {
                                g.clean.social_selected.clear();
                            } else {
                                for p in &paths_all {
                                    g.clean.social_selected.insert(p.clone());
                                }
                            }
                            cx.notify();
                        }),
                    ))
                }),
        )
        // Full-width list (checkbox on far left)
        .child(match &scan {
            None => inset_rows()
                .child(row(
                    false,
                    if scanning { "扫描中…" } else { "点击「开始扫描」检查微信 / QQ 缓存与附件" },
                    None,
                    row_val("—"),
                ))
                .into_any_element(),
            Some(_) if filtered_idxs.is_empty() => inset_rows()
                .child(row(false, "当前筛选条件下无匹配项", None, row_val("0 B")))
                .into_any_element(),
            Some(items) => inset_rows()
                .children(filtered_idxs.iter().take(LIST_LIMIT).enumerate().map(|(pos, &idx)| {
                    let it = &items[idx];
                    let checked = selected.contains(&it.path);
                    let name = file_name_of(&it.path);
                    let full = it.path.to_string_lossy().into_owned();
                    let acc = {
                        let chars: Vec<char> = it.account.chars().collect();
                        if chars.len() > 14 {
                            let head: String = chars[..6].iter().collect();
                            let tail: String = chars[chars.len() - 4..].iter().collect();
                            format!("{head}…{tail}")
                        } else {
                            it.account.clone()
                        }
                    };
                    let p_row = it.path.clone();
                    let p_chk = it.path.clone();
                    let slow_row = slow.clone();
                    let slow_chk = slow.clone();
                    div()
                        .id(SharedString::from(format!("soc-row-{pos}")))
                        .w_full()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(space::SM))
                        .px(px(space::SM))
                        .py(px(space::SM))
                        .when(pos > 0, |d| d.border_t_1().border_color(tok::border()))
                        .rounded(px(radius::SM))
                        .cursor_pointer()
                        .hover(|s| s.bg(tok::wash_hover()))
                        .active(|s| s.bg(tok::wash_pressed()))
                        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
                        // Left-aligned checkbox
                        .child(checkbox(
                            format!("soc-chk-{pos}"),
                            checked,
                            cx.listener(move |_, _, _, cx| {
                                let mut g = slow_chk.lock().unwrap_or_else(|e| e.into_inner());
                                g.clean_confirm_delete = false;
                                if !g.clean.social_selected.remove(&p_chk) {
                                    g.clean.social_selected.insert(p_chk.clone());
                                }
                                cx.notify();
                            }),
                        ))
                        .child(status_badge(
                            it.app,
                            if it.app == "微信" { tok::green() } else { tok::accent() },
                        ))
                        .child(status_badge(it.kind.label(), social_kind_color(it.kind)))
                        .child(
                            div()
                                .flex_shrink_0()
                                .font(mono_font())
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::faint())
                                .child(acc),
                        )
                        .child(
                            Icon::new(if it.is_dir { IconName::Folder } else { IconName::File })
                                .size(px(12.))
                                .text_color(tok::faint()),
                        )
                        .child(path_label(format!("soc-name-{pos}"), name, full, tok::text(), fs::SUB))
                        .child(div().flex_1())
                        .child(
                            div()
                                .flex_shrink_0()
                                .font(mono_font())
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::faint())
                                .child(clean::fmt_date(it.modified)),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .w(px(72.))
                                .flex()
                                .justify_end()
                                .font(mono_font())
                                .text_size(px(fs::SUB))
                                .line_height(px(lh::SUB))
                                .text_color(if checked { tok::text() } else { tok::muted() })
                                .child(clean::fmt_size(it.bytes)),
                        )
                        .child(reveal_btn(format!("soc-rev-{pos}"), it.path.clone()))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let mut g = slow_row.lock().unwrap_or_else(|e| e.into_inner());
                            g.clean_confirm_delete = false;
                            if !g.clean.social_selected.remove(&p_row) {
                                g.clean.social_selected.insert(p_row.clone());
                            }
                            cx.notify();
                        }))
                }))
                .into_any_element(),
        })
}

pub(super) fn large_tab(slow: &Arc<Mutex<Slow>>, cx: &mut Context<BarqApp>) -> impl IntoElement {
    let (disks, drives, custom_dirs, min_mb, ltype, lsort, scan, selected, scanning) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (
            g.clean.disks.clone(),
            g.clean.large_drives.clone(),
            g.clean.large_custom_dirs.clone(),
            g.clean.large_min_mb,
            g.clean.large_type,
            g.clean.large_sort,
            g.clean.large_scan.clone(),
            g.clean.large_selected.clone(),
            g.clean.scanning,
        )
    };
    let filtered_idxs = scan
        .as_ref()
        .map(|items| large_filtered_indices(items, ltype, lsort))
        .unwrap_or_default();

    let total_bytes: u64 = scan
        .as_ref()
        .map(|items| filtered_idxs.iter().map(|&i| items[i].bytes).sum())
        .unwrap_or(0);

    let min_idx = match min_mb {
        100 => 0,
        1024 => 2,
        _ => 1,
    };
    let type_idx = match ltype {
        LargeType::All => 0,
        LargeType::Video => 1,
        LargeType::Archive => 2,
        LargeType::ImageIso => 3,
        LargeType::Other => 4,
    };
    let sort_idx = match lsort {
        LargeSort::SizeDesc => 0,
        LargeSort::TimeDesc => 1,
        LargeSort::PathAsc => 2,
    };

    let visible_paths: Vec<PathBuf> = scan
        .as_ref()
        .map(|items| {
            filtered_idxs
                .iter()
                .take(LIST_LIMIT)
                .map(|&i| items[i].path.clone())
                .collect()
        })
        .unwrap_or_default();
    let all_visible_checked = !visible_paths.is_empty()
        && visible_paths.iter().all(|p| selected.contains(p));

    let slow_add = slow.clone();
    let slow_min = slow.clone();
    let slow_type = slow.clone();
    let slow_sort = slow.clone();
    let slow_sel_toggle = slow.clone();

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(space::SM))
        // Range bar: drives + custom dirs + threshold
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(space::SM))
                .children(disks.iter().map(|d| {
                    let letter = d.letter;
                    let on = drives.contains(&letter);
                    let slow_drv = slow.clone();
                    div()
                        .id(SharedString::from(format!("large-drv-{letter}")))
                        .px(px(10.))
                        .py(px(4.))
                        .rounded(px(radius::SM))
                        .border_1()
                        .border_color(if on { tok::accent() } else { tok::border() })
                        .bg(if on { tok::accent_dim() } else { tok::inset() })
                        .font(mono_font())
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .text_color(if on { tok::accent() } else { tok::muted() })
                        .cursor_pointer()
                        .hover(|s| s.bg(if on { tok::accent_dim() } else { tok::wash_hover() }))
                        .active(|s| s.bg(tok::wash_pressed()))
                        .focus_visible(|s| s.border_color(tok::focus_ring()))
                        .child(format!("{letter}:"))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let mut g = slow_drv.lock().unwrap_or_else(|e| e.into_inner());
                            if !g.clean.large_drives.remove(&letter) {
                                g.clean.large_drives.insert(letter);
                            }
                            cx.notify();
                        }))
                }))
                .children(custom_dirs.iter().enumerate().map(|(ci, p)| {
                    let full = p.to_string_lossy().into_owned();
                    let rm_path = p.clone();
                    let slow_rm = slow.clone();
                    div()
                        .min_w_0()
                        .max_w(px(260.))
                        .flex()
                        .items_center()
                        .gap(px(space::SM))
                        .px(px(space::SM))
                        .py(px(4.))
                        .rounded(px(radius::SM))
                        .bg(tok::inset())
                        .border_1()
                        .border_color(tok::border())
                        .child(Icon::new(IconName::FolderOpen).size(px(12.)).text_color(tok::muted()))
                        .child(path_label(format!("large-dir-{ci}"), full.clone(), full, tok::muted(), fs::META))
                        .child(
                            div()
                                .id(SharedString::from(format!("large-dir-rm-{ci}")))
                                .size(px(20.))
                                .rounded(px(4.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .flex_shrink_0()
                                .cursor_pointer()
                                .hover(|s| s.bg(tok::wash_hover()))
                                .active(|s| s.bg(tok::wash_pressed()))
                                .tooltip(|w, cx| Tooltip::new("移除此目录").build(w, cx))
                                .child(Icon::new(IconName::X).size(px(12.)).text_color(tok::muted()))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    let key = norm_key(&rm_path);
                                    let mut g = slow_rm.lock().unwrap_or_else(|e| e.into_inner());
                                    g.clean.large_custom_dirs.retain(|x| norm_key(x) != key);
                                    clean::save_custom_dirs(CUSTOM_LARGE_KEY, &g.clean.large_custom_dirs);
                                    cx.notify();
                                })),
                        )
                }))
                .child(ghost_icon_btn(
                    "large-add-dir",
                    IconName::Plus,
                    "添加目录",
                    cx.listener(move |_, _, _, _| {
                        pick_large_dir(&slow_add);
                    }),
                ))
                .child(div().flex_1())
                .child(seg(
                    "clean-large-min",
                    &["100 MB", "500 MB", "1 GB"],
                    min_idx,
                    cx,
                    move |ix, _cx| {
                        slow_min.lock().unwrap_or_else(|e| e.into_inner()).clean.large_min_mb = match ix {
                            0 => 100,
                            2 => 1024,
                            _ => 500,
                        };
                    },
                )),
        )
        // Filter/sort bar
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(space::SM))
                .child(seg(
                    "clean-large-type",
                    &[
                        LargeType::All.label(),
                        LargeType::Video.label(),
                        LargeType::Archive.label(),
                        LargeType::ImageIso.label(),
                        LargeType::Other.label(),
                    ],
                    type_idx,
                    cx,
                    move |ix, _cx| {
                        let mut g = slow_type.lock().unwrap_or_else(|e| e.into_inner());
                        g.clean.large_type = match ix {
                            1 => LargeType::Video,
                            2 => LargeType::Archive,
                            3 => LargeType::ImageIso,
                            4 => LargeType::Other,
                            _ => LargeType::All,
                        };
                        g.clean.large_selected.clear();
                        g.clean_confirm_delete = false;
                    },
                ))
                .child(seg(
                    "clean-large-sort",
                    &[
                        LargeSort::SizeDesc.label(),
                        LargeSort::TimeDesc.label(),
                        LargeSort::PathAsc.label(),
                    ],
                    sort_idx,
                    cx,
                    move |ix, _cx| {
                        slow_sort.lock().unwrap_or_else(|e| e.into_inner()).clean.large_sort = match ix {
                            1 => LargeSort::TimeDesc,
                            2 => LargeSort::PathAsc,
                            _ => LargeSort::SizeDesc,
                        };
                    },
                )),
        )
        // Selection summary bar
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::SM))
                .pt(px(space::XS))
                .child(
                    div()
                        .font(mono_font())
                        .text_size(px(fs::META))
                        .line_height(px(lh::META))
                        .text_color(tok::muted())
                        .child(format!("共 {} 项 · {}", filtered_idxs.len(), clean::fmt_size(total_bytes))),
                )
                .child(div().flex_1())
                .when(!visible_paths.is_empty() && !scanning, |d| {
                    let paths_all = visible_paths.clone();
                    d.child(ghost_btn(
                        "large-sel-toggle",
                        if all_visible_checked { "清空选择" } else { "全选可清理" },
                        cx.listener(move |_, _, _, cx| {
                            let mut g = slow_sel_toggle.lock().unwrap_or_else(|e| e.into_inner());
                            g.clean_confirm_delete = false;
                            if all_visible_checked {
                                g.clean.large_selected.clear();
                            } else {
                                for p in &paths_all {
                                    g.clean.large_selected.insert(p.clone());
                                }
                            }
                            cx.notify();
                        }),
                    ))
                }),
        )
        // Full-width list (checkbox on far left)
        .child(match &scan {
            None => inset_rows()
                .child(row(
                    false,
                    if scanning { "扫描中…" } else { "选择盘符或目录后点击「开始扫描」" },
                    None,
                    row_val("—"),
                ))
                .into_any_element(),
            Some(_) if filtered_idxs.is_empty() => inset_rows()
                .child(row(false, "当前筛选条件下无大文件", None, row_val("0 B")))
                .into_any_element(),
            Some(items) => inset_rows()
                .children(filtered_idxs.iter().take(LIST_LIMIT).enumerate().map(|(pos, &idx)| {
                    let it = &items[idx];
                    let checked = selected.contains(&it.path);
                    let name = file_name_of(&it.path);
                    let parent = parent_dir_of(&it.path);
                    let full = it.path.to_string_lossy().into_owned();
                    let p_row = it.path.clone();
                    let p_chk = it.path.clone();
                    let slow_row = slow.clone();
                    let slow_chk = slow.clone();
                    div()
                        .id(SharedString::from(format!("large-row-{pos}")))
                        .w_full()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(space::SM))
                        .px(px(space::SM))
                        .py(px(space::SM))
                        .when(pos > 0, |d| d.border_t_1().border_color(tok::border()))
                        .rounded(px(radius::SM))
                        .cursor_pointer()
                        .hover(|s| s.bg(tok::wash_hover()))
                        .active(|s| s.bg(tok::wash_pressed()))
                        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
                        // Left-aligned checkbox
                        .child(checkbox(
                            format!("large-chk-{pos}"),
                            checked,
                            cx.listener(move |_, _, _, cx| {
                                let mut g = slow_chk.lock().unwrap_or_else(|e| e.into_inner());
                                g.clean_confirm_delete = false;
                                if !g.clean.large_selected.remove(&p_chk) {
                                    g.clean.large_selected.insert(p_chk.clone());
                                }
                                cx.notify();
                            }),
                        ))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .flex()
                                .flex_col()
                                .gap(px(1.))
                                .child(path_label(format!("large-name-{pos}"), name, full.clone(), tok::text(), fs::SUB))
                                .child(path_label(format!("large-dir-lbl-{pos}"), parent, full, tok::faint(), fs::META)),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .font(mono_font())
                                .text_size(px(fs::META))
                                .line_height(px(lh::META))
                                .text_color(tok::faint())
                                .child(clean::fmt_date(it.modified)),
                        )
                        .child(
                            div()
                                .flex_shrink_0()
                                .w(px(72.))
                                .flex()
                                .justify_end()
                                .font(mono_font())
                                .text_size(px(fs::SUB))
                                .line_height(px(lh::SUB))
                                .text_color(if checked { tok::text() } else { tok::muted() })
                                .child(clean::fmt_size(it.bytes)),
                        )
                        .child(reveal_btn(format!("large-rev-{pos}"), it.path.clone()))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            let mut g = slow_row.lock().unwrap_or_else(|e| e.into_inner());
                            g.clean_confirm_delete = false;
                            if !g.clean.large_selected.remove(&p_row) {
                                g.clean.large_selected.insert(p_row.clone());
                            }
                            cx.notify();
                        }))
                }))
                .into_any_element(),
        })
}

pub(super) fn footer(slow: &Arc<Mutex<Slow>>, cx: &mut Context<BarqApp>) -> impl IntoElement {
    let (scanning, progress, busy, busy_msg, confirm_del, last_result, unit, sel_count, sel_bytes, total_bytes) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        let progress = g
            .clean
            .progress
            .lock()
            .map(|p| p.clone())
            .unwrap_or_default();
        let (sel_count, sel_bytes, total_bytes, unit) = match g.clean.tab {
            CleanTab::Regular => {
                let total: u64 = g
                    .clean
                    .regular_scan
                    .as_ref()
                    .map(|c| c.iter().map(|x| x.bytes).sum())
                    .unwrap_or(0);
                let (cnt, b) = g
                    .clean
                    .regular_scan
                    .as_ref()
                    .map(|cats| {
                        let mut cnt = 0usize;
                        let mut b = 0u64;
                        for c in cats {
                            if g.clean.regular_selected.contains(c.id) && !c.paths.is_empty() {
                                cnt += 1;
                                b += c.bytes;
                            }
                        }
                        (cnt, b)
                    })
                    .unwrap_or((0, 0));
                (cnt, b, total, "类")
            }
            CleanTab::Social => {
                let now = clean::now_secs();
                let (cnt, b, total) = g
                    .clean
                    .social_scan
                    .as_ref()
                    .map(|items| {
                        let idxs = social_filtered_indices(
                            items,
                            g.clean.social_age,
                            g.clean.social_kind,
                            &g.clean.social_query,
                            now,
                        );
                        let mut cnt = 0usize;
                        let mut b = 0u64;
                        let mut total = 0u64;
                        for i in idxs {
                            let it = &items[i];
                            total += it.bytes;
                            if g.clean.social_selected.contains(&it.path) {
                                cnt += 1;
                                b += it.bytes;
                            }
                        }
                        (cnt, b, total)
                    })
                    .unwrap_or((0, 0, 0));
                (cnt, b, total, "项")
            }
            CleanTab::Large => {
                let (cnt, b, total) = g
                    .clean
                    .large_scan
                    .as_ref()
                    .map(|items| {
                        let idxs = large_filtered_indices(items, g.clean.large_type, g.clean.large_sort);
                        let mut cnt = 0usize;
                        let mut b = 0u64;
                        let mut total = 0u64;
                        for i in idxs {
                            let it = &items[i];
                            total += it.bytes;
                            if g.clean.large_selected.contains(&it.path) {
                                cnt += 1;
                                b += it.bytes;
                            }
                        }
                        (cnt, b, total)
                    })
                    .unwrap_or((0, 0, 0));
                (cnt, b, total, "项")
            }
        };
        (
            g.clean.scanning,
            progress,
            g.busy.is_some(),
            g.busy.clone().unwrap_or_default(),
            g.clean_confirm_delete,
            g.clean_last_result.clone(),
            unit,
            sel_count,
            sel_bytes,
            total_bytes,
        )
    };

    let slow_ask = slow.clone();
    let slow_yes = slow.clone();
    let slow_no = slow.clone();
    let slow_cancel = slow.clone();

    if scanning {
        return div()
            .w_full()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(space::MD))
            .pt(px(space::SM))
            .border_t_1()
            .border_color(tok::border())
            .child(
                div()
                    .flex_shrink_0()
                    .font(mono_font())
                    .text_size(px(fs::SUB))
                    .line_height(px(lh::SUB))
                    .text_color(tok::accent())
                    .child(format!(
                        "{} · 已扫 {} 文件 · {}",
                        progress.phase,
                        progress.scanned_files,
                        clean::fmt_size(progress.scanned_bytes)
                    )),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .font(mono_font())
                    .text_size(px(fs::META))
                    .line_height(px(lh::META))
                    .text_color(tok::faint())
                    .child(if progress.current_dir.is_empty() {
                        "准备中…".to_string()
                    } else {
                        progress.current_dir
                    }),
            )
            .child(btn(
                "clean-footer-cancel",
                "取消扫描",
                false,
                true,
                cx.listener(move |_, _, _, cx| {
                    clean::cancel_scan();
                    slow_cancel.lock().unwrap_or_else(|e| e.into_inner()).clean.scanning = false;
                    cx.notify();
                }),
            ))
            .into_any_element();
    }

    let del_label = if sel_count > 0 {
        format!("移至回收站（{sel_count} {unit} · {}）", clean::fmt_size(sel_bytes))
    } else {
        "移至回收站".to_string()
    };

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(space::SM))
        .pt(px(space::SM))
        .border_t_1()
        .border_color(tok::border())
        .child(
            div()
                .w_full()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(space::MD))
                .child(if confirm_del && sel_count > 0 && !busy {
                    div()
                        .flex()
                        .flex_wrap()
                        .items_center()
                        .gap(px(space::SM))
                        .px(px(space::MD))
                        .py(px(space::XS))
                        .rounded(px(radius::SM))
                        .bg(tok::amber().alpha(0.10))
                        .border_1()
                        .border_color(tok::amber().alpha(0.45))
                        .child(
                            div()
                                .text_size(px(fs::SUB))
                                .line_height(px(lh::SUB))
                                .text_color(tok::text())
                                .child(format!(
                                    "确认将所选 {sel_count} {unit}（约 {}）移至回收站？可从回收站恢复",
                                    clean::fmt_size(sel_bytes)
                                )),
                        )
                        .child(btn(
                            "clean-del-confirm-yes",
                            "确认移入",
                            true,
                            true,
                            cx.listener(move |_, _, _, cx| {
                                start_recycle(&slow_yes);
                                cx.notify();
                            }),
                        ))
                        .child(ghost_btn(
                            "clean-del-confirm-no",
                            "取消",
                            cx.listener(move |_, _, _, cx| {
                                slow_no.lock().unwrap_or_else(|e| e.into_inner()).clean_confirm_delete = false;
                                cx.notify();
                            }),
                        ))
                        .into_any_element()
                } else {
                    btn(
                        "clean-del-btn",
                        &del_label,
                        true,
                        sel_count > 0 && !busy,
                        cx.listener(move |_, _, _, cx| {
                            slow_ask.lock().unwrap_or_else(|e| e.into_inner()).clean_confirm_delete = true;
                            cx.notify();
                        }),
                    )
                    .into_any_element()
                })
                .when(!busy && !confirm_del, |d| {
                    d.child(
                        div()
                            .font(mono_font())
                            .text_size(px(fs::SUB))
                            .line_height(px(lh::SUB))
                            .text_color(if sel_count > 0 { tok::muted() } else { tok::faint() })
                            .child(if sel_count > 0 {
                                format!(
                                    "已选 {} / 当前视图共 {}",
                                    clean::fmt_size(sel_bytes),
                                    clean::fmt_size(total_bytes)
                                )
                            } else {
                                format!("已选 0 B / 当前视图共 {}（勾选后可移至回收站）", clean::fmt_size(total_bytes))
                            }),
                    )
                })
                .when(busy && !busy_msg.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(fs::SUB))
                            .line_height(px(lh::SUB))
                            .text_color(tok::accent())
                            .child(busy_msg),
                    )
                }),
        )
        .when_some(last_result, |d, res| {
            let color = if res.contains("权限不足") || res.contains("移入失败") || res.contains("均正被程序占用") {
                tok::amber()
            } else {
                tok::green()
            };
            d.child(
                div()
                    .text_size(px(fs::META))
                    .line_height(px(lh::META))
                    .text_color(color)
                    .child(res),
            )
        })
        .into_any_element()
}
