//! Cleanup page: category share bars + total, scan → check → recycle.
//! Delete button disabled until something is checked; everything goes to the
//! Recycle Bin (recoverable).
use crate::barq::state::*;
use crate::barq::theme::{mono_font, tok};
use crate::barq::widgets::*;
use crate::barq::BarqApp;
use crate::clean;
use crate::events::{self, Level};
use crate::tray;
use gpui_kit::{
    Context, FontWeight, Hsla, IntoElement, ParentElement, Styled, div, prelude::*, px, relative,
};
use std::sync::{Arc, Mutex};

pub fn start_scan(slow: &Arc<Mutex<Slow>>) {
    {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        if g.clean_scanning {
            return;
        }
        g.clean_scanning = true;
        g.clean_scan = None;
        g.clean_selected.clear();
    }
    events::log(Level::Info, "ui", "cleanup scan started");
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let cats = clean::scan(1);
        let total: u64 = cats.iter().map(|c| c.bytes).sum();
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.clean_selected = vec![false; cats.len()];
        g.clean_scan = Some(cats);
        g.clean_scanning = false;
        events::log(Level::Ok, "ui", format!("cleanup scan: {} found", clean::fmt_size(total)));
        drop(g);
        tray::wake_ui();
    });
    tray::wake_ui();
}

fn start_recycle(slow: &Arc<Mutex<Slow>>) {
    let (paths, n_cats, bytes) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        let Some(cats) = &g.clean_scan else { return };
        let mut paths = Vec::new();
        let mut n = 0;
        let mut bytes = 0u64;
        for (i, c) in cats.iter().enumerate() {
            if g.clean_selected.get(i).copied().unwrap_or(false) {
                paths.extend(c.paths.iter().cloned());
                n += 1;
                bytes += c.bytes;
            }
        }
        (paths, n, bytes)
    };
    if paths.is_empty() {
        return;
    }
    if !claim_busy(slow, "正在删除到回收站…") {
        return;
    }
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let (ok, fail) = clean::recycle(&paths);
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        g.busy_at = None;
        if let Some(cats) = g.clean_scan.as_mut() {
            for c in cats.iter_mut() {
                c.paths.retain(|p| p.exists());
                if c.paths.is_empty() {
                    c.bytes = 0;
                    c.count = 0;
                }
            }
        }
        g.clean_selected = vec![false; g.clean_scan.as_ref().map(|c| c.len()).unwrap_or(0)];
        events::log(
            if fail == 0 { Level::Ok } else { Level::Warn },
            "ui",
            format!("cleanup: {n_cats} categories, {ok} items → recycle bin ({})", clean::fmt_size(bytes)),
        );
        let msg = if fail == 0 {
            format!("已删除 {ok} 项到回收站（约 {}），可恢复", clean::fmt_size(bytes))
        } else {
            format!("已删除 {ok} 项，{fail} 项失败（占用中或权限不足）")
        };
        toast(&mut g, msg, fail > 0);
        drop(g);
        tray::wake_ui();
    });
    tray::wake_ui();
}

fn cat_color(i: usize) -> Hsla {
    match i % 4 {
        0 => tok::accent(),
        1 => tok::violet(),
        2 => tok::amber(),
        _ => tok::green(),
    }
}

pub fn page(
    slow: &Arc<Mutex<Slow>>,
    cx: &mut Context<BarqApp>,
) -> impl IntoElement {
    let (scan, selected, scanning, busy, busy_msg) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (
            g.clean_scan.clone(),
            g.clean_selected.clone(),
            g.clean_scanning,
            g.busy.is_some(),
            g.busy.clone().unwrap_or_default(),
        )
    };
    let total: u64 = scan
        .as_ref()
        .map(|cats| cats.iter().map(|c| c.bytes).sum())
        .unwrap_or(0);
    let n_checked = selected.iter().filter(|&&s| s).count();
    let del_label = if n_checked > 0 {
        format!("删除所选 {n_checked} 类到回收站")
    } else {
        "删除所选到回收站".to_string()
    };
    let slow_scan = slow.clone();
    let slow_del = slow.clone();

    panel()
        .gap(px(16.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(page_title("清理", "扫描后勾选，删除到回收站"))
                .child(help_icon("不会静默删除；回收站中的文件可恢复。跳过 1 天内与占用中的文件；不触碰个人文档。"))
                .child(div().flex_1())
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
        // Summary + stacked bar
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .bg(tok::inset())
                .border_1()
                .border_color(tok::border())
                .rounded(px(11.))
                .p(px(16.))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(10.))
                        .child(
                            div()
                                .font(mono_font())
                                .text_size(px(28.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(tok::text())
                                .child(if scanning {
                                    "扫描中…".to_string()
                                } else {
                                    clean::fmt_size(total)
                                }),
                        )
                        .child(div().text_size(px(12.5)).text_color(tok::muted()).child("可回收空间")),
                )
                .child(
                    div()
                        .w_full()
                        .h(px(10.))
                        .rounded_full()
                        .bg(tok::panel2())
                        .overflow_hidden()
                        .flex()
                        .when(total > 0, |d| {
                            if let Some(cats) = &scan {
                                d.children(cats.iter().enumerate().filter(|(_, c)| c.bytes > 0).map(|(i, c)| {
                                    let frac = c.bytes as f32 / total as f32;
                                    div().h_full().w(relative(frac)).bg(cat_color(i))
                                }))
                            } else {
                                d
                            }
                        }),
                ),
        )
        // Category rows
        .child(
            match &scan {
                None => rows()
                    .child(row(false, if scanning { "扫描中…" } else { "尚未扫描" }, None, row_val("—")))
                    .into_any_element(),
                Some(cats) => rows()
                    .children(cats.iter().enumerate().map(|(i, c)| {
                        let checked = selected.get(i).copied().unwrap_or(false);
                        let skipped = if c.skipped > 0 {
                            format!(" · 跳过 {}", c.skipped)
                        } else {
                            String::new()
                        };
                        let slow_tog = slow.clone();
                        row(
                            i > 0,
                            c.name,
                            None,
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .child(div().size(px(8.)).rounded_full().bg(cat_color(i)))
                                .child(row_val(&format!("{}{skipped}", clean::fmt_size(c.bytes))))
                                .child(checkbox(
                                    format!("clean-chk-{i}"),
                                    checked,
                                    cx.listener(move |_, _, _, cx| {
                                        let mut g = slow_tog.lock().unwrap_or_else(|e| e.into_inner());
                                        if let Some(s) = g.clean_selected.get_mut(i) {
                                            *s = !*s;
                                        }
                                        cx.notify();
                                    }),
                                )),
                        )
                    }))
                    .into_any_element(),
            },
        )
        // Action footer
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(btn(
                    "clean-del-btn",
                    &del_label,
                    true,
                    n_checked > 0 && !busy && !scanning,
                    cx.listener(move |_, _, _, cx| {
                        start_recycle(&slow_del);
                        cx.notify();
                    }),
                ))
                .when(busy && !busy_msg.is_empty(), |d| {
                    d.child(div().text_size(px(12.5)).text_color(tok::accent()).child(busy_msg))
                }),
        )
}
