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
    Context, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled, div, prelude::*, px,
};
use gpui_kit::component::chart::PieChart;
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
        let Some(cats) = clean::scan(1) else {
            let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
            g.clean_scanning = false;
            events::log(Level::Info, "ui", "cleanup scan cancelled");
            drop(g);
            tray::wake_ui();
            return;
        };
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
    let selected_bytes: u64 = scan
        .as_ref()
        .map(|cats| {
            cats.iter()
                .enumerate()
                .filter(|(i, _)| selected.get(*i).copied().unwrap_or(false))
                .map(|(_, c)| c.bytes)
                .sum()
        })
        .unwrap_or(0);
    let n_checked = selected.iter().filter(|&&s| s).count();
    let n_cats = scan.as_ref().map(|c| c.len()).unwrap_or(0);
    let all_checked = n_cats > 0 && n_checked == n_cats;
    let del_label = if n_checked > 0 {
        format!("删除所选 {n_checked} 类到回收站")
    } else {
        "删除所选到回收站".to_string()
    };
    let slow_scan = slow.clone();
    let slow_cancel = slow.clone();
    let slow_del = slow.clone();
    let slow_all = slow.clone();

    panel()
        .min_w_0()
        .overflow_hidden()
        .p(px(20.))
        .gap(px(20.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(page_title_tip(
                    "清理",
                    "扫描后勾选，删除到回收站",
                    Some("不会静默删除；回收站中的文件可恢复。跳过 1 天内与占用中的文件；不触碰个人文档。"),
                ))
                .child(div().flex_1())
                .when(n_cats > 0 && !scanning, |d| {
                    d.child(ghost_btn(
                        "clean-select-all",
                        if all_checked { "取消全选" } else { "全选" },
                        cx.listener(move |_, _, _, cx| {
                            let mut g = slow_all.lock().unwrap_or_else(|e| e.into_inner());
                            for s in g.clean_selected.iter_mut() {
                                *s = !all_checked;
                            }
                            cx.notify();
                        }),
                    ))
                })
                .when(scanning, |d| {
                    d.child(btn(
                        "clean-cancel-btn",
                        "取消扫描",
                        false,
                        true,
                        cx.listener(move |_, _, _, cx| {
                            clean::cancel_scan();
                            slow_cancel.lock().unwrap_or_else(|e| e.into_inner()).clean_scanning = false;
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
        // 2-column split: left donut chart, right category checklist
        .child(
            div()
                .w_full()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(24.))
                // Left: Donut ring chart well
                .child(
                    div()
                        .flex_shrink_0()
                        .w(px(220.))
                        .h(px(220.))
                        .bg(tok::inset())
                        .border_1()
                        .border_color(tok::border())
                        .rounded(px(12.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .relative()
                        .child(
                            if total > 0 {
                                let parts: Vec<(usize, f32)> = scan
                                    .as_ref()
                                    .map(|cats| {
                                        cats.iter()
                                            .enumerate()
                                            .filter(|(_, c)| c.bytes > 0)
                                            .map(|(i, c)| (i, c.bytes as f32))
                                            .collect()
                                    })
                                    .unwrap_or_default();
                                div()
                                    .size(px(180.))
                                    .child(
                                        PieChart::new(parts)
                                            .id("cleanup-donut")
                                            .value(|p| p.1)
                                            .color(|p| cat_color(p.0))
                                            .inner_radius(56.)
                                            .outer_radius(76.)
                                            .pad_angle(0.03)
                                            .interactive(false)
                                            .appear(false),
                                    )
                                    .into_any_element()
                            } else {
                                div()
                                    .size(px(152.))
                                    .rounded_full()
                                    .border(px(20.))
                                    .border_color(tok::panel2())
                                    .into_any_element()
                            },
                        )
                        .child(
                            div()
                                .absolute()
                                .inset_0()
                                .flex()
                                .flex_col()
                                .items_center()
                                .justify_center()
                                .gap(px(2.))
                                .child(
                                    div()
                                        .font(mono_font())
                                        .text_size(px(20.))
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(tok::text())
                                        .child(if scanning {
                                            "扫描中".to_string()
                                        } else if total > 0 {
                                            clean::fmt_size(total)
                                        } else {
                                            "—".to_string()
                                        }),
                                )
                                .child(div().text_size(px(12.)).text_color(tok::muted()).child("可清理")),
                        ),
                )
                // Right: category checklist
                .child(
                    div().flex_1().min_w_0().child(match &scan {
                        None => inset_rows()
                            .child(row(false, if scanning { "扫描中…" } else { "尚未扫描" }, None, row_val("—")))
                            .into_any_element(),
                        Some(cats) => inset_rows()
                            .children(cats.iter().enumerate().map(|(i, c)| {
                                let checked = selected.get(i).copied().unwrap_or(false);
                                let skipped = if c.skipped > 0 {
                                    format!(" · 跳过 {}", c.skipped)
                                } else {
                                    String::new()
                                };
                                let slow_row = slow.clone();
                                let slow_chk = slow.clone();
                                div()
                                    .id(SharedString::from(format!("clean-row-{i}")))
                                    .flex()
                                    .items_center()
                                    .gap(px(12.))
                                    .px(px(16.))
                                    .py(px(12.))
                                    .when(i > 0, |d| d.border_t_1().border_color(tok::border()))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(tok::panel2()))
                                    .child(div().size(px(8.)).flex_shrink_0().rounded_full().bg(cat_color(i)))
                                    .child(div().min_w_0().truncate().text_size(px(13.)).text_color(tok::text()).child(c.name))
                                    .child(div().flex_1())
                                    .child(row_val(&format!("{}{skipped}", clean::fmt_size(c.bytes))))
                                    .child(checkbox(
                                        format!("clean-chk-{i}"),
                                        checked,
                                        cx.listener(move |_, _, _, cx| {
                                            let mut g = slow_chk.lock().unwrap_or_else(|e| e.into_inner());
                                            if let Some(s) = g.clean_selected.get_mut(i) {
                                                *s = !*s;
                                            }
                                            cx.notify();
                                        }),
                                    ))
                                    .on_click(cx.listener(move |_, _, _, cx| {
                                        let mut g = slow_row.lock().unwrap_or_else(|e| e.into_inner());
                                        if let Some(s) = g.clean_selected.get_mut(i) {
                                            *s = !*s;
                                        }
                                        cx.notify();
                                    }))
                            }))
                            .into_any_element(),
                    }),
                ),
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
                .when(n_checked > 0 && !scanning && !busy, |d| {
                    d.child(
                        div()
                            .font(mono_font())
                            .text_size(px(12.))
                            .text_color(tok::accent())
                            .child(format!("已选 {} / 共 {}", clean::fmt_size(selected_bytes), clean::fmt_size(total))),
                    )
                })
                .when(busy && !busy_msg.is_empty(), |d| {
                    d.child(div().text_size(px(12.)).text_color(tok::accent()).child(busy_msg))
                }),
        )
}
