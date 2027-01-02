//! Cleanup page: disk usage strip + 3 sub-tabs (Regular / WeChat · QQ / Large Files).
//! All deletions go strictly to the Recycle Bin (`SHFileOperationW` + `FOF_ALLOWUNDO`).
#[path = "cleanup_views.rs"]
mod views;

use crate::barq::state::*;
use crate::barq::theme::{space, tok};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::clean;
use crate::clean::large::{LargeSort, LargeType};
use crate::clean::social::{AgeFilter, SocialKind};
use crate::events::{self, Level};
use crate::ffi;
use crate::tray;
use gpui_kit::{Context, Hsla, IntoElement, ParentElement, Styled, div, prelude::*, px};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(super) const LIST_LIMIT: usize = 200;
pub(super) const CUSTOM_SOCIAL_KEY: &str = "clean_custom_social";
pub(super) const CUSTOM_LARGE_KEY: &str = "clean_custom_large";

pub(super) fn norm_key(p: &Path) -> String {
    let s = p.to_string_lossy();
    let s = s.strip_prefix(r"\\?\").unwrap_or(&s);
    s.replace('/', "\\").trim_end_matches('\\').to_ascii_lowercase()
}

pub(super) fn file_name_of(p: &Path) -> String {
    p.file_name()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_else(|| p.to_string_lossy().into_owned())
}

pub(super) fn parent_dir_of(p: &Path) -> String {
    p.parent()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub(super) fn cat_color(i: usize) -> Hsla {
    match i % 4 {
        0 => tok::metric_net(),
        1 => tok::metric_mem(),
        2 => tok::metric_disk(),
        _ => tok::metric_cpu(),
    }
}

pub(super) fn social_kind_color(k: SocialKind) -> Hsla {
    match k {
        SocialKind::Cache => tok::accent(),
        SocialKind::Image => tok::violet(),
        SocialKind::Video => tok::amber(),
        SocialKind::FileRecv => tok::green(),
    }
}

pub(super) fn social_filtered_indices(
    items: &[clean::social::SocialItem],
    age: AgeFilter,
    kind: Option<SocialKind>,
    query: &str,
    now: u64,
) -> Vec<usize> {
    let q = query.trim().to_ascii_lowercase();
    items
        .iter()
        .enumerate()
        .filter(|(_, it)| {
            if !age.matches(it.modified, now) {
                return false;
            }
            if let Some(k) = kind {
                if it.kind != k {
                    return false;
                }
            }
            if !q.is_empty() {
                let name = file_name_of(&it.path).to_ascii_lowercase();
                let path = it.path.to_string_lossy().to_ascii_lowercase();
                if !name.contains(&q) && !path.contains(&q) {
                    return false;
                }
            }
            true
        })
        .map(|(i, _)| i)
        .collect()
}

pub(super) fn large_filtered_indices(
    items: &[clean::FileEntry],
    ltype: LargeType,
    lsort: LargeSort,
) -> Vec<usize> {
    let mut idxs: Vec<usize> = items
        .iter()
        .enumerate()
        .filter(|(_, e)| ltype.matches(&e.ext))
        .map(|(i, _)| i)
        .collect();
    match lsort {
        LargeSort::SizeDesc => idxs.sort_by(|&a, &b| {
            items[b]
                .bytes
                .cmp(&items[a].bytes)
                .then_with(|| items[a].path.cmp(&items[b].path))
        }),
        LargeSort::TimeDesc => idxs.sort_by(|&a, &b| {
            items[b]
                .modified
                .cmp(&items[a].modified)
                .then_with(|| items[b].bytes.cmp(&items[a].bytes))
        }),
        LargeSort::PathAsc => idxs.sort_by(|&a, &b| items[a].path.cmp(&items[b].path)),
    }
    idxs
}

pub fn start_scan(slow: &Arc<Mutex<Slow>>) {
    let (tab, include_dev, social_roots, large_roots, large_min_bytes, progress) = {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        if g.clean.scanning {
            return;
        }
        let tab = g.clean.tab;
        g.clean.scanning = true;
        g.clean.social_query_active = false;
        let phase = match tab {
            CleanTab::Regular => "常规清理",
            CleanTab::Social => "微信 · QQ",
            CleanTab::Large => "大文件",
        };
        if let Ok(mut p) = g.clean.progress.lock() {
            *p = clean::ScanProgress {
                phase,
                ..Default::default()
            };
        }
        let progress = g.clean.progress.clone();
        match tab {
            CleanTab::Regular => {
                g.clean.regular_scan = None;
                g.clean.regular_selected.clear();
                g.clean.regular_expanded.clear();
            }
            CleanTab::Social => {
                g.clean.social_scan = None;
                g.clean.social_selected.clear();
            }
            CleanTab::Large => {
                g.clean.large_scan = None;
                g.clean.large_selected.clear();
            }
        }
        let mut lroots: Vec<PathBuf> = g
            .clean
            .large_drives
            .iter()
            .map(|d| PathBuf::from(format!("{d}:\\")))
            .collect();
        lroots.sort();
        lroots.extend(g.clean.large_custom_dirs.iter().cloned());
        (
            tab,
            g.clean.regular_include_dev,
            g.clean.social_roots.clone(),
            lroots,
            g.clean.large_min_mb.saturating_mul(1024 * 1024),
            progress,
        )
    };
    clean::reset_scan_cancel();
    events::log(Level::Info, "ui", "cleanup scan started");

    let s2 = slow.clone();
    std::thread::spawn(move || {
        match tab {
            CleanTab::Regular => {
                let res = clean::scan_regular(1, include_dev, progress);
                let fresh_disks = clean::disks();
                let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                g.clean.disks = fresh_disks;
                g.clean.scanning = false;
                match res {
                    None => {
                        events::log(Level::Info, "ui", "cleanup regular scan cancelled");
                    }
                    Some(cats) => {
                        let total: u64 = cats.iter().map(|c| c.bytes).sum();
                        g.clean.regular_selected.clear();
                        g.clean.regular_expanded.clear();
                        g.clean.regular_scan = Some(cats);
                        events::log(
                            Level::Ok,
                            "ui",
                            format!("cleanup regular scan: {} found", clean::fmt_size(total)),
                        );
                    }
                }
            }
            CleanTab::Social => {
                let res = clean::social::scan(&social_roots, progress);
                let fresh_disks = clean::disks();
                let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                g.clean.disks = fresh_disks;
                g.clean.scanning = false;
                match res {
                    None => {
                        events::log(Level::Info, "ui", "cleanup social scan cancelled");
                    }
                    Some(items) => {
                        let total: u64 = items.iter().map(|i| i.bytes).sum();
                        let count = items.len();
                        g.clean.social_selected.clear();
                        g.clean.social_scan = Some(items);
                        events::log(
                            Level::Ok,
                            "ui",
                            format!("cleanup social scan: {count} items ({})", clean::fmt_size(total)),
                        );
                    }
                }
            }
            CleanTab::Large => {
                let res = clean::large::scan(&large_roots, large_min_bytes, progress);
                let fresh_disks = clean::disks();
                let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                g.clean.disks = fresh_disks;
                g.clean.scanning = false;
                match res {
                    None => {
                        events::log(Level::Info, "ui", "cleanup large scan cancelled");
                    }
                    Some(items) => {
                        let total: u64 = items.iter().map(|i| i.bytes).sum();
                        let count = items.len();
                        g.clean.large_selected.clear();
                        g.clean.large_scan = Some(items);
                        events::log(
                            Level::Ok,
                            "ui",
                            format!("cleanup large scan: {count} items ({})", clean::fmt_size(total)),
                        );
                    }
                }
            }
        }
        tray::wake_ui();
    });
    tray::wake_ui();
}

pub(super) fn start_recycle(slow: &Arc<Mutex<Slow>>) {
    let (tab, paths, n_label, _bytes) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        let tab = g.clean.tab;
        match tab {
            CleanTab::Regular => {
                let Some(cats) = &g.clean.regular_scan else {
                    return;
                };
                let mut paths = Vec::new();
                let mut n = 0usize;
                let mut bytes = 0u64;
                for c in cats {
                    if g.clean.regular_selected.contains(c.id) && !c.paths.is_empty() {
                        paths.extend(c.paths.iter().cloned());
                        n += 1;
                        bytes += c.bytes;
                    }
                }
                (tab, paths, format!("{n} 类"), bytes)
            }
            CleanTab::Social => {
                let Some(items) = &g.clean.social_scan else {
                    return;
                };
                let now = clean::now_secs();
                let idxs = social_filtered_indices(
                    items,
                    g.clean.social_age,
                    g.clean.social_kind,
                    &g.clean.social_query,
                    now,
                );
                let mut paths = Vec::new();
                let mut bytes = 0u64;
                for i in idxs {
                    let it = &items[i];
                    if g.clean.social_selected.contains(&it.path) {
                        paths.push(it.path.clone());
                        bytes += it.bytes;
                    }
                }
                let n = paths.len();
                (tab, paths, format!("{n} 项"), bytes)
            }
            CleanTab::Large => {
                let Some(items) = &g.clean.large_scan else {
                    return;
                };
                let idxs =
                    large_filtered_indices(items, g.clean.large_type, g.clean.large_sort);
                let mut paths = Vec::new();
                let mut bytes = 0u64;
                for i in idxs {
                    let it = &items[i];
                    if g.clean.large_selected.contains(&it.path) {
                        paths.push(it.path.clone());
                        bytes += it.bytes;
                    }
                }
                let n = paths.len();
                (tab, paths, format!("{n} 项"), bytes)
            }
        }
    };
    if paths.is_empty() {
        return;
    }
    {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        g.clean_confirm_delete = false;
        g.clean_last_result = None;
    }
    if !claim_busy(slow, "正在移至回收站…") {
        return;
    }
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let rep = clean::recycle_detailed(&paths);
        let fresh_disks = clean::disks();
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        g.busy_at = None;
        g.clean_confirm_delete = false;
        g.clean.disks = fresh_disks;
        match tab {
            CleanTab::Regular => {
                let clean = &mut g.clean;
                if let Some(cats) = clean.regular_scan.as_mut() {
                    for c in cats.iter_mut() {
                        if !clean.regular_selected.contains(c.id) {
                            continue;
                        }
                        c.paths.retain(|p| p.exists());
                        c.preview.retain(|e| e.path.exists());
                        if c.paths.is_empty() {
                            c.bytes = 0;
                            c.count = 0;
                        } else {
                            c.bytes = c.paths.iter().map(|p| clean::path_size(p)).sum();
                            c.count = c.paths.len() as u64;
                        }
                    }
                }
                clean.regular_selected.clear();
            }
            CleanTab::Social => {
                if let Some(items) = g.clean.social_scan.as_mut() {
                    items.retain(|it| it.path.exists());
                }
                g.clean.social_selected.clear();
            }
            CleanTab::Large => {
                if let Some(items) = g.clean.large_scan.as_mut() {
                    items.retain(|it| it.path.exists());
                }
                g.clean.large_selected.clear();
            }
        }
        let hard_fail = rep.failed_access + rep.failed_other;
        let sample_note = if rep.failed_samples.is_empty() {
            String::new()
        } else {
            format!(" · 示例: {}", rep.failed_samples.join(", "))
        };
        events::log(
            if hard_fail == 0 { Level::Ok } else { Level::Warn },
            "ui",
            format!(
                "cleanup: {n_label}, {} ok ({}) / {} in_use / {} access / {} other → recycle bin{sample_note}",
                rep.ok_count,
                clean::fmt_size(rep.ok_bytes),
                rep.skipped_in_use,
                rep.failed_access,
                rep.failed_other,
            ),
        );
        let msg = if rep.total_failed() == 0 {
            format!(
                "已移至回收站 {} 项（释放 {}），可从回收站恢复",
                rep.ok_count,
                clean::fmt_size(rep.ok_bytes)
            )
        } else if hard_fail == 0 {
            if rep.ok_count > 0 {
                format!(
                    "已移至回收站 {} 项（释放 {}），另有 {} 项正被程序占用已跳过",
                    rep.ok_count,
                    clean::fmt_size(rep.ok_bytes),
                    rep.skipped_in_use
                )
            } else {
                format!(
                    "所选 {} 项均正被程序占用已跳过（关闭对应程序后可清理）",
                    rep.skipped_in_use
                )
            }
        } else {
            let mut parts = Vec::new();
            if rep.skipped_in_use > 0 {
                parts.push(format!("{} 项占用跳过", rep.skipped_in_use));
            }
            if rep.failed_access > 0 {
                parts.push(format!("{} 项权限不足", rep.failed_access));
            }
            if rep.failed_other > 0 {
                parts.push(format!("{} 项移入失败", rep.failed_other));
            }
            format!(
                "已移至回收站 {} 项（释放 {}），{}",
                rep.ok_count,
                clean::fmt_size(rep.ok_bytes),
                parts.join("，")
            )
        };
        g.clean_last_result = Some(msg.clone());
        toast(&mut g, msg, hard_fail > 0 || rep.ok_count == 0);
        drop(g);
        tray::wake_ui();
    });
    tray::wake_ui();
}

pub(super) fn pick_social_dir(slow: &Arc<Mutex<Slow>>) {
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let Some(dir) = ffi::pick_folder("选择微信或 QQ 数据目录") else {
            return;
        };
        let key = norm_key(&dir);
        if key.is_empty() {
            return;
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        let exists = g
            .clean
            .social_custom_dirs
            .iter()
            .any(|p| norm_key(p) == key);
        if !exists {
            g.clean.social_custom_dirs.push(dir);
            clean::save_custom_dirs(CUSTOM_SOCIAL_KEY, &g.clean.social_custom_dirs);
            g.clean.social_roots =
                clean::social::discover_roots(&g.clean.social_custom_dirs);
        }
        drop(g);
        tray::wake_ui();
    });
}

pub(super) fn pick_large_dir(slow: &Arc<Mutex<Slow>>) {
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let Some(dir) = ffi::pick_folder("选择要扫描大文件的目录") else {
            return;
        };
        let key = norm_key(&dir);
        if key.is_empty() {
            return;
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        let exists = g
            .clean
            .large_custom_dirs
            .iter()
            .any(|p| norm_key(p) == key);
        if !exists {
            g.clean.large_custom_dirs.push(dir);
            clean::save_custom_dirs(CUSTOM_LARGE_KEY, &g.clean.large_custom_dirs);
        }
        drop(g);
        tray::wake_ui();
    });
}

pub fn page(slow: &Arc<Mutex<Slow>>, cx: &mut Context<BarqApp>) -> impl IntoElement {
    let (tab, scanning, busy) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (g.clean.tab, g.clean.scanning, g.busy.is_some())
    };
    let tab_idx = match tab {
        CleanTab::Regular => 0,
        CleanTab::Social => 1,
        CleanTab::Large => 2,
    };
    let slow_tab = slow.clone();
    let slow_scan = slow.clone();
    let slow_cancel = slow.clone();

    div()
        .w_full()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(space::MD))
        // Page head outside the panel (top C/D/E disk strip removed per Item #11)
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(12.))
                .child(page_title("清理", ""))
                .child(seg(
                    "clean-tabs",
                    &["常规清理", "微信 · QQ", "大文件"],
                    tab_idx,
                    cx,
                    move |ix, _cx| {
                        let mut g = slow_tab.lock().unwrap_or_else(|e| e.into_inner());
                        let next = match ix {
                            1 => CleanTab::Social,
                            2 => CleanTab::Large,
                            _ => CleanTab::Regular,
                        };
                        g.clean.tab = next;
                        g.clean_confirm_delete = false;
                        if next != CleanTab::Social {
                            g.clean.social_query_active = false;
                        }
                    },
                ))
                .child(meta_pill(
                    "clean-safe-pill",
                    "仅移至回收站",
                    Some("全程仅移入回收站，可恢复。硬性跳过微信/QQ 聊天记录库、系统关键目录与 .git/node_modules。"),
                ))
                .child(div().flex_1())
                .when(scanning, |d| {
                    d.child(btn(
                        "clean-cancel-btn",
                        "取消扫描",
                        false,
                        true,
                        cx.listener(move |_, _, _, cx| {
                            clean::cancel_scan();
                            slow_cancel
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .clean
                                .scanning = false;
                            cx.notify();
                        }),
                    ))
                })
                .child(btn(
                    "clean-scan-btn",
                    if scanning { "扫描中…" } else { "开始扫描" },
                    true,
                    !scanning && !busy,
                    cx.listener(move |_, _, _, cx| {
                        start_scan(&slow_scan);
                        cx.notify();
                    }),
                )),
        )
        // Main Cleanup Panel
        .child(
            panel()
                .w_full()
                .min_w_0()
                .p(px(space::LG))
                .gap(px(space::MD))
                // 3. Prominent Action Bar right above the checklist (shows live selected size + Move to Recycle Bin)
                .child(views::footer(slow, cx))
                // 4. Active Sub-tab Body
                .child(match tab {
                    CleanTab::Regular => views::regular_tab(slow, cx).into_any_element(),
                    CleanTab::Social => views::social_tab(slow, cx).into_any_element(),
                    CleanTab::Large => views::large_tab(slow, cx).into_any_element(),
                }),
        )
}
