//! Shared GPUI page primitives enforcing DESIGN-system-barq.md tokens,
//! 4px spacing grid, nested radii, role-based colors, and zero-alloc canvas charts.
use super::theme::{fs, h, lh, mono_font, radius, space, tok};
use gpui_kit::{
    Bounds, ClickEvent, Context, FontWeight, Hsla, IntoElement, ParentElement, PathBuilder,
    SharedString, Styled, Window, canvas, div, point,
    prelude::*, px,
};
use gpui_kit::component::Icon;
use gpui_kit::{AnimationExt as _, SpringAnimation};
use std::rc::Rc;
use gpui_kit::assets::IconName;

pub fn page_title(title: &str, sub: &str) -> impl IntoElement {
    page_title_tip(title, sub, None)
}

/// refined-v2 page head: 18px Medium title + one 12px subtitle line.
/// No ? icons anywhere; `tip` is folded into the subtitle when no sub given.
pub fn page_title_tip(title: &str, sub: &str, tip: Option<&str>) -> impl IntoElement {
    let sub_line = if !sub.is_empty() {
        sub.to_string()
    } else {
        tip.unwrap_or("").to_string()
    };
    div()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(space::XS))
        .child(
            div()
                .text_size(px(fs::PAGE_TITLE))
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(lh::PAGE_TITLE))
                .text_color(tok::text())
                .child(title.to_string()),
        )
        .when(!sub_line.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(fs::SUB))
                    .line_height(px(lh::SUB))
                    .text_color(tok::faint())
                    .truncate()
                    .child(sub_line),
            )
        })
}

pub fn panel() -> gpui_kit::Div {
    // refined-v2: ONE raised panel per section — graphite fill + hairline +
    // radius 14. Rows inside are hairline-separated, never nested boxes.
    div()
        .flex()
        .flex_col()
        .bg(tok::panel())
        .border_1()
        .border_color(tok::border())
        .rounded(px(radius::MD))
        .overflow_hidden()
}

pub fn rows() -> gpui_kit::Div {
    panel()
}

pub fn inset_rows() -> gpui_kit::Div {
    div().flex().flex_col().overflow_hidden()
}

/// Subtle semantic dot (used instead of loud green badges for normal states).
pub fn status_dot(color: Hsla) -> impl IntoElement {
    div().size(px(6.)).rounded_full().bg(color).flex_shrink_0()
}

/// Small quiet inline metadata pill for header context (shortcut sync, safety note).
/// Optional hover tooltip keeps detailed explanation out of the title line.
pub fn meta_pill(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    tip: Option<&'static str>,
) -> impl IntoElement {
    let label = label.into();
    div()
        .id(id.into())
        .flex_shrink_0()
        .h(px(22.))
        .px(px(space::SM))
        .rounded(px(radius::XS))
        .bg(tok::inset())
        .border_1()
        .border_color(tok::border())
        .font(mono_font())
        .text_size(px(fs::META))
        .line_height(px(lh::META))
        .text_color(tok::muted())
        .flex()
        .items_center()
        .justify_center()
        .when_some(tip, |d, t| {
            d.hover(|s| s.border_color(tok::border2()).text_color(tok::text()))
                .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(t).build(w, cx))
        })
        .child(label)
}

/// Small inline status badge reserved for notable/abnormal states (WARN / ERR / BUSY).
pub fn status_badge(label: &str, color: Hsla) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .h(px(20.))
        .px(px(space::SM))
        .rounded(px(radius::XS))
        .bg(color.alpha(0.14))
        .border_1()
        .border_color(color.alpha(0.32))
        .font(mono_font())
        .text_size(px(fs::META))
        .line_height(px(lh::META))
        .text_color(color)
        .flex()
        .items_center()
        .justify_center()
        .child(label.to_string())
}

/// Inline pending indicator pill shown immediately on click during async hardware ops.
pub fn pending_tag(label: &str) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .h(px(20.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::XS))
        .px(px(space::SM))
        .rounded(px(radius::XS))
        .bg(tok::amber().alpha(0.12))
        .border_1()
        .border_color(tok::amber().alpha(0.32))
        .font(mono_font())
        .text_size(px(fs::META))
        .line_height(px(lh::META))
        .text_color(tok::amber())
        .child(status_dot(tok::amber()))
        .child(label.to_string())
}

pub fn row(
    border_top: bool,
    label: &str,
    tip: Option<&str>,
    right: impl IntoElement,
) -> impl IntoElement {
    let _ = border_top;
    row_desc(label, tip, right)
}

/// refined-v2 settings/feature row: 52px, title 13 + optional one-line 11.5px
/// description underneath (replaces ? tooltips). Right control column.
pub fn row_desc(
    label: &str,
    desc: Option<&str>,
    right: impl IntoElement,
) -> impl IntoElement {
    div()
        .min_w_0()
        .flex()
        .items_center()
        .min_h(px(52.))
        .gap(px(space::MD))
        .px(px(space::LG))
        .py(px(space::SM))
        .border_b_1()
        .border_color(tok::border())
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w_0()
                .child(div().text_size(px(fs::BODY)).line_height(px(lh::BODY)).text_color(tok::text()).child(label.to_string()))
                .when_some(desc, |d, t| {
                    d.child(
                        div()
                            .text_size(px(fs::META))
                            .line_height(px(lh::META))
                            .text_color(tok::faint())
                            .truncate()
                            .child(t.to_string()),
                    )
                }),
        )
        .child(div().flex_1())
        .child(right)
}

pub fn action_row(
    border_top: bool,
    label: &str,
    tip: Option<&str>,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(SharedString::from(format!("arow-{label}")))
        .min_w_0()
        .flex()
        .items_center()
        .min_h(px(52.))
        .gap(px(space::MD))
        .px(px(space::LG))
        .py(px(space::SM))
        .border_b_1()
        .border_color(tok::border())
        .when(border_top, |d| d)
        .cursor_pointer()
        .hover(|s| s.bg(tok::wash_hover()))
        .active(|s| s.bg(tok::wash_pressed()))
        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .min_w_0()
                .child(div().text_size(px(fs::BODY)).line_height(px(lh::BODY)).text_color(tok::text()).child(label.to_string()))
                .when_some(tip, |d, t| {
                    d.child(div().text_size(px(fs::META)).line_height(px(lh::META)).text_color(tok::faint()).truncate().child(t.to_string()))
                }),
        )
        .child(div().flex_1())
        .child(Icon::new(IconName::ChevronRight).size(px(16.)).text_color(tok::faint()))
        .on_click(on_click)
}

pub fn info_row(border_top: bool, label: &str, val: &str) -> impl IntoElement {
    row(border_top, label, None, row_val(val))
}

pub fn row_val(val: &str) -> impl IntoElement {
    div()
        .font(mono_font())
        .text_size(px(fs::SUB))
        .line_height(px(lh::SUB))
        .text_color(tok::muted())
        .child(val.to_string())
}

pub fn sect(title: &str, sub: &str, right: &str) -> impl IntoElement {
    div()
        .flex()
        .items_baseline()
        .gap(px(space::SM))
        .pt(px(space::MD))
        .pb(px(space::SM))
        .px(px(space::NONE))
        .child(
            div()
                .text_size(px(fs::SECTION))
                .font_weight(FontWeight::MEDIUM)
                .line_height(px(lh::SECTION))
                .text_color(tok::text())
                .child(title.to_string()),
        )
        .when(!sub.is_empty(), |d| {
            d.child(div().text_size(px(fs::SUB)).line_height(px(lh::SUB)).text_color(tok::faint()).child(sub.to_string()))
        })
        .child(div().flex_1())
        .when(!right.is_empty(), |d| {
            d.child(
                div()
                    .font(mono_font())
                    .text_size(px(fs::META)).line_height(px(lh::META))
                    .text_color(tok::faint())
                    .child(right.to_string()),
            )
        })
}

/// refined-v2: ? icons are banned. Kept as a no-op spacer so legacy call
/// sites compile; explanations belong in the row description line instead.
pub fn help_icon(_tip: &str) -> impl IntoElement {
    div().size(px(0.))
}

pub fn keycap(label: &str) -> impl IntoElement {
    div()
        .flex_shrink_0()
        .font(mono_font())
        .text_size(px(fs::META))
        .line_height(px(lh::META))
        .text_color(tok::faint())
        .bg(tok::inset())
        .border_1()
        .border_color(tok::border())
        .rounded(px(radius::XS))
        .h(px(20.))
        .px(px(space::XS))
        .flex()
        .items_center()
        .justify_center()
        .child(label.to_string())
}

pub fn btn(
    id: impl Into<SharedString>,
    label: &str,
    primary: bool,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let id = id.into();
    let d = div()
        .id(id)
        .flex_shrink_0()
        .h(px(h::CTRL))
        .px(px(space::MD))
        .rounded(px(radius::SM))
        .text_size(px(fs::BODY)).line_height(px(lh::BODY))
        .font_weight(if primary { FontWeight::MEDIUM } else { FontWeight::NORMAL })
        .flex()
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
        .when(primary && enabled, |d| {
            d.bg(tok::accent_fill())
                .text_color(tok::on_accent())
                .cursor_pointer()
                .hover(|s| s.bg(tok::accent_fill().alpha(0.88)))
                .active(|s| s.bg(tok::accent_fill().alpha(0.78)))
        })
        .when(!primary && enabled, |d| {
            d.bg(tok::panel2())
                .border_1()
                .border_color(tok::border2())
                .text_color(tok::text())
                .cursor_pointer()
                .hover(|s| s.bg(tok::wash_hover()).border_color(tok::border2()))
                .active(|s| s.bg(tok::wash_pressed()))
        })
        .when(!enabled, |d| {
            d.bg(tok::disabled_fill())
                .text_color(tok::disabled_text())
        })
        .child(
            div()
                .flex()
                .items_center()
                .h_full()
                .line_height(px(lh::BTN_TEXT))
                .child(label.to_string()),
        );
    if enabled {
        d.on_click(on_click).into_any_element()
    } else {
        d.into_any_element()
    }
}

/// Unified danger-level action button (e.g. move to recycle bin, destructive clear).
pub fn danger_btn(
    id: impl Into<SharedString>,
    label: &str,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let d = div()
        .id(id.into())
        .flex_shrink_0()
        .h(px(h::CTRL))
        .px(px(space::MD))
        .rounded(px(radius::SM))
        .text_size(px(fs::BODY))
        .line_height(px(lh::BODY))
        .font_weight(FontWeight::MEDIUM)
        .flex()
        .items_center()
        .justify_center()
        .whitespace_nowrap()
        .when(enabled, |d| {
            d.bg(tok::red())
                .text_color(tok::on_danger())
                .cursor_pointer()
                .hover(|s| s.bg(tok::red().alpha(0.88)))
                .active(|s| s.bg(tok::red().alpha(0.76)))
        })
        .when(!enabled, |d| {
            d.bg(tok::disabled_fill()).text_color(tok::disabled_text())
        })
        .child(label.to_string());
    if enabled {
        d.on_click(on_click).into_any_element()
    } else {
        d.into_any_element()
    }
}

/// Unified empty-state block: icon + single clear headline + subtitle + optional CTA.
pub fn empty_state(
    icon: IconName,
    title: &str,
    sub: &str,
    action: Option<gpui_kit::AnyElement>,
) -> impl IntoElement {
    div()
        .w_full()
        .py(px(space::XXL))
        .px(px(space::LG))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(space::SM))
        .child(
            div()
                .size(px(40.))
                .rounded_full()
                .bg(tok::inset())
                .flex()
                .items_center()
                .justify_center()
                .child(Icon::new(icon).size(px(20.)).text_color(tok::muted())),
        )
        .child(
            div()
                .text_size(px(fs::BODY))
                .line_height(px(lh::BODY))
                .font_weight(FontWeight::MEDIUM)
                .text_color(tok::text())
                .child(title.to_string()),
        )
        .when(!sub.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(fs::SUB))
                    .line_height(px(lh::SUB))
                    .text_color(tok::muted())
                    .child(sub.to_string()),
            )
        })
        .when_some(action, |d, a| d.child(div().pt(px(space::XS)).child(a)))
}

pub fn ghost_btn(
    id: impl Into<SharedString>,
    label: &str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .flex_shrink_0()
        .h(px(h::TOOLBAR))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::XS))
        .px(px(space::SM))
        .rounded(px(radius::SM))
        .text_size(px(fs::SUB))
        .line_height(px(lh::SUB))
        .text_color(tok::muted())
        .cursor_pointer()
        .hover(|s| s.bg(tok::wash_hover()).text_color(tok::text()))
        .active(|s| s.bg(tok::wash_pressed()))
        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
        .child(label.to_string())
        .on_click(on_click)
}

pub fn ghost_icon_btn(
    id: impl Into<SharedString>,
    icon: IconName,
    label: &str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .flex_shrink_0()
        .h(px(h::TOOLBAR))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::XS))
        .px(px(space::SM))
        .rounded(px(radius::SM))
        .text_size(px(fs::SUB))
        .line_height(px(lh::SUB))
        .text_color(tok::muted())
        .cursor_pointer()
        .hover(|s| s.bg(tok::wash_hover()).text_color(tok::text()))
        .active(|s| s.bg(tok::wash_pressed()))
        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
        .child(Icon::new(icon).size(px(16.)).text_color(tok::muted()))
        .when(!label.is_empty(), |d| d.child(label.to_string()))
        .on_click(on_click)
}

pub fn ghost_icon_btn_tip(
    id: impl Into<SharedString>,
    icon: IconName,
    label: &str,
    tip: &'static str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .flex_shrink_0()
        .h(px(h::TOOLBAR))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(space::XS))
        .px(px(space::SM))
        .rounded(px(radius::SM))
        .text_size(px(fs::SUB))
        .line_height(px(lh::SUB))
        .text_color(tok::muted())
        .cursor_pointer()
        .hover(|s| s.bg(tok::wash_hover()).text_color(tok::text()))
        .active(|s| s.bg(tok::wash_pressed()))
        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
        .tooltip(move |w, cx| gpui_kit::component::tooltip::Tooltip::new(tip).build(w, cx))
        .child(Icon::new(icon).size(px(16.)).text_color(tok::muted()))
        .when(!label.is_empty(), |d| d.child(label.to_string()))
        .on_click(on_click)
}

/// refined-v2 radio row: selected = accent @14% wash + accent ring + dot;
/// unselected = plain row with quiet ring. NEVER a saturated filled pill.
pub fn pill(
    id: impl Into<SharedString>,
    label: &str,
    selected: bool,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    pill_desc(id, label, None, selected, enabled, on_click)
}

/// Radio row with an optional right-aligned one-line description.
/// Single-layer selection: solid accent radio dot + accent tint wash, zero nested borders.
pub fn pill_desc(
    id: impl Into<SharedString>,
    label: &str,
    desc: Option<&str>,
    selected: bool,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let radio = div()
        .size(px(16.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .flex_shrink_0()
        .when(selected && enabled, |d| {
            d.bg(tok::accent_fill())
                .child(div().size(px(6.)).rounded_full().bg(tok::on_accent()))
        })
        .when(!selected || !enabled, |d| {
            d.border_1().border_color(if enabled {
                tok::faint()
            } else {
                tok::border2()
            })
        });
    let d = div()
        .id(id.into())
        .min_w_0()
        .flex()
        .items_center()
        .justify_start()
        .gap(px(space::MD))
        .h(px(38.))
        .px(px(space::MD))
        .rounded(px(radius::SM))
        .bg(if selected && enabled {
            tok::wash_selected()
        } else {
            tok::paper().alpha(0.0)
        })
        .text_size(px(fs::BODY))
        .line_height(px(18.))
        .text_color(if !enabled {
            tok::disabled_text()
        } else if selected {
            tok::accent()
        } else {
            tok::text()
        })
        .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(if selected { tok::wash_selected() } else { tok::wash_hover() }))
                .active(|s| s.bg(tok::wash_pressed()))
        })
        .focus_visible(|s| s.border_1().border_color(tok::focus_ring()))
        .child(radio)
        .child(
            div()
                .flex()
                .items_center()
                .h(px(lh::BODY))
                .line_height(px(lh::BODY))
                .child(label.to_string()),
        )
        .child(div().flex_1())
        .when_some(desc, |d, t| {
            d.child(
                div()
                    .text_size(px(fs::META))
                    .line_height(px(lh::META))
                    .font_weight(FontWeight::NORMAL)
                    .text_color(if selected && enabled { tok::muted() } else { tok::faint() })
                    .truncate()
                    .child(t.to_string()),
            )
        });
    if enabled {
        d.on_click(on_click).into_any_element()
    } else {
        d.into_any_element()
    }
}

/// Unified single-select segmented control across the entire app.
/// Borderless inset track + borderless solid accent active pill (zero nested borders,
/// natural flex item width so labels never clip, 0 ms instant state transition).
pub fn seg_enabled(
    id: impl Into<SharedString>,
    labels: &[&str],
    selected: usize,
    enabled: bool,
    cx: &mut Context<super::BarqApp>,
    on_select: impl Fn(usize, &mut Context<super::BarqApp>) + 'static,
) -> impl IntoElement {
    let id = id.into();
    let on_select: Rc<dyn Fn(usize, &mut Context<super::BarqApp>)> = Rc::new(on_select);
    div()
        .id(id.clone())
        .flex_shrink_0()
        .h(px(h::CTRL))
        .flex()
        .items_center()
        .gap(px(2.))
        .p(px(3.))
        .rounded(px(radius::SM))
        .bg(tok::inset())
        .children(labels.iter().enumerate().map(|(i, label)| {
            let active = i == selected;
            let cb = on_select.clone();
            div()
                .id(SharedString::from(format!("{id}-seg-{i}")))
                .h(px(24.))
                .px(px(10.))
                .rounded(px(radius::XS))
                .flex()
                .items_center()
                .justify_center()
                .whitespace_nowrap()
                .when(enabled, |d| {
                    d.cursor_pointer()
                        .focus_visible(|st| st.border_1().border_color(tok::focus_ring()))
                })
                .text_size(px(fs::SUB))
                .line_height(px(lh::SEGMENTED_ITEM))
                .when(active && enabled, |d| {
                    d.bg(tok::panel())
                        .shadow_xs()
                        .text_color(tok::accent())
                        .font_weight(FontWeight::SEMIBOLD)
                })
                .when(active && !enabled, |d| {
                    d.bg(tok::disabled_fill())
                        .text_color(tok::disabled_text())
                })
                .when(!active && enabled, |d| {
                    d.text_color(tok::muted())
                        .hover(|st| st.bg(tok::wash_hover()).text_color(tok::text()))
                        .active(|st| st.bg(tok::wash_pressed()))
                })
                .when(!active && !enabled, |d| d.text_color(tok::disabled_text()))
                .child(label.to_string())
                .when(enabled, |d| {
                    d.on_click(cx.listener(move |_, _, _, cx| {
                        cb(i, cx);
                        cx.notify();
                    }))
                })
        }))
}

pub fn seg(
    id: impl Into<SharedString>,
    labels: &[&str],
    selected: usize,
    cx: &mut Context<super::BarqApp>,
    on_select: impl Fn(usize, &mut Context<super::BarqApp>) + 'static,
) -> impl IntoElement {
    seg_enabled(id, labels, selected, true, cx, on_select)
}

/// Unified multi-select toggle chip (borderless, low-opacity accent tint + accent check icon).
pub fn choice_chip(
    id: impl Into<SharedString>,
    label: impl Into<SharedString>,
    selected: bool,
    enabled: bool,
    cx: &mut Context<super::BarqApp>,
    on_toggle: impl Fn(&mut Context<super::BarqApp>) + 'static,
) -> impl IntoElement {
    let id = id.into();
    let label = label.into();
    let on_toggle: Rc<dyn Fn(&mut Context<super::BarqApp>)> = Rc::new(on_toggle);
    div()
        .id(id)
        .h(px(26.))
        .px(px(10.))
        .rounded(px(radius::SM))
        .flex()
        .items_center()
        .gap(px(5.))
        .whitespace_nowrap()
        .text_size(px(fs::META))
        .line_height(px(lh::META))
        .when(selected && enabled, |d| {
            d.bg(tok::wash_selected())
                .text_color(tok::accent())
                .font_weight(FontWeight::MEDIUM)
                .cursor_pointer()
                .hover(|st| st.bg(tok::accent().alpha(0.20)))
        })
        .when(!selected && enabled, |d| {
            d.bg(tok::inset())
                .text_color(tok::muted())
                .cursor_pointer()
                .hover(|st| st.bg(tok::wash_hover()).text_color(tok::text()))
                .active(|st| st.bg(tok::wash_pressed()))
        })
        .when(!enabled, |d| {
            d.bg(tok::disabled_fill()).text_color(tok::disabled_text())
        })
        .child(if selected {
            Icon::new(IconName::Check)
                .size(px(12.))
                .text_color(if enabled { tok::accent() } else { tok::disabled_text() })
                .into_any_element()
        } else {
            div()
                .size(px(9.))
                .rounded_full()
                .border_1()
                .border_color(if enabled { tok::faint().alpha(0.6) } else { tok::border2() })
                .flex_shrink_0()
                .into_any_element()
        })
        .child(label)
        .when(enabled, |d| {
            let cb = on_toggle.clone();
            d.on_click(cx.listener(move |_, _, _, cx| {
                cb(cx);
                cx.notify();
            }))
        })
}

/// Unified stepped numeric bar slider: clickable progress bar + −/+ step buttons + current value badge.
/// Zero nested borders; ideal for intervals, thresholds, opacity, duration, and retention days.
pub fn step_slider(
    id: impl Into<SharedString>,
    labels: &[&str],
    selected: usize,
    enabled: bool,
    cx: &mut Context<super::BarqApp>,
    on_select: impl Fn(usize, &mut Context<super::BarqApp>) + 'static,
) -> impl IntoElement {
    let id = id.into();
    let count = labels.len().max(1);
    let cur = selected.min(count - 1);
    let on_select: Rc<dyn Fn(usize, &mut Context<super::BarqApp>)> = Rc::new(on_select);
    let cur_label = labels.get(cur).copied().unwrap_or("—").to_string();
    let min_label = labels.first().copied().unwrap_or("").to_string();
    let max_label = labels.last().copied().unwrap_or("").to_string();
    let can_dec = enabled && cur > 0;
    let can_inc = enabled && cur + 1 < count;

    let cb_dec = on_select.clone();
    let cb_inc = on_select.clone();

    let mut track = div()
        .flex_1()
        .min_w(px(116.))
        .h(px(22.))
        .flex()
        .items_center()
        .gap(px(3.));
    for i in 0..count {
        let filled = i <= cur;
        let is_thumb = i == cur;
        let cb = on_select.clone();
        track = track.child(
            div()
                .id(SharedString::from(format!("{id}-st-{i}")))
                .flex_1()
                .h(px(22.))
                .flex()
                .items_center()
                .when(enabled, |d| d.cursor_pointer())
                .child(
                    div()
                        .w_full()
                        .h(px(if is_thumb { 10. } else if filled { 6. } else { 5. }))
                        .rounded_full()
                        .bg(if !enabled {
                            tok::disabled_fill()
                        } else if filled {
                            tok::accent_fill()
                        } else {
                            tok::border2().alpha(0.65)
                        }),
                )
                .when(enabled, |d| {
                    d.on_click(cx.listener(move |_, _, _, cx| {
                        cb(i, cx);
                        cx.notify();
                    }))
                }),
        );
    }

    div()
        .id(id.clone())
        .w(px(252.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .id(SharedString::from(format!("{id}-dec")))
                        .size(px(22.))
                        .rounded(px(radius::XS))
                        .bg(tok::inset())
                        .flex()
                        .items_center()
                        .justify_center()
                        .font(mono_font())
                        .text_size(px(fs::BODY))
                        .line_height(px(14.))
                        .text_color(if can_dec { tok::text() } else { tok::disabled_text() })
                        .when(can_dec, |d| {
                            d.cursor_pointer()
                                .hover(|st| st.bg(tok::wash_hover()))
                                .active(|st| st.bg(tok::wash_pressed()))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cb_dec(cur.saturating_sub(1), cx);
                                    cx.notify();
                                }))
                        })
                        .child("−"),
                )
                .child(track)
                .child(
                    div()
                        .id(SharedString::from(format!("{id}-inc")))
                        .size(px(22.))
                        .rounded(px(radius::XS))
                        .bg(tok::inset())
                        .flex()
                        .items_center()
                        .justify_center()
                        .font(mono_font())
                        .text_size(px(fs::BODY))
                        .line_height(px(14.))
                        .text_color(if can_inc { tok::text() } else { tok::disabled_text() })
                        .when(can_inc, |d| {
                            d.cursor_pointer()
                                .hover(|st| st.bg(tok::wash_hover()))
                                .active(|st| st.bg(tok::wash_pressed()))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cb_inc((cur + 1).min(count - 1), cx);
                                    cx.notify();
                                }))
                        })
                        .child("+"),
                )
                .child(
                    div()
                        .min_w(px(48.))
                        .h(px(24.))
                        .px(px(6.))
                        .rounded(px(radius::XS))
                        .bg(if enabled { tok::accent_dim() } else { tok::disabled_fill() })
                        .flex()
                        .items_center()
                        .justify_center()
                        .font(mono_font())
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if enabled { tok::accent() } else { tok::disabled_text() })
                        .child(cur_label),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pl(px(28.))
                .pr(px(82.))
                .font(mono_font())
                .text_size(px(10.))
                .line_height(px(12.))
                .text_color(tok::faint())
                .child(min_label)
                .child(max_label),
        )
}

/// Fine-grained stepped range slider (e.g. 80..=100°C step 1°C) with clickable bar + −/+ 1-step buttons.
pub fn range_slider(
    id: impl Into<SharedString>,
    min: u64,
    max: u64,
    step: u64,
    value: u64,
    unit: &'static str,
    enabled: bool,
    cx: &mut Context<super::BarqApp>,
    on_change: impl Fn(u64, &mut Context<super::BarqApp>) + 'static,
) -> impl IntoElement {
    let id = id.into();
    let step = step.max(1);
    let cur = value.clamp(min, max);
    let on_change: Rc<dyn Fn(u64, &mut Context<super::BarqApp>)> = Rc::new(on_change);
    let span = max.saturating_sub(min).max(1);
    let total_steps = (span / step) as usize;
    let bins = total_steps.clamp(4, 20);
    let cur_ratio = ((cur.saturating_sub(min)) as f32 / span as f32).clamp(0.0, 1.0);
    let active_bin = (cur_ratio * bins as f32).round() as usize;
    let can_dec = enabled && cur > min;
    let can_inc = enabled && cur < max;
    let cb_dec = on_change.clone();
    let cb_inc = on_change.clone();

    let mut track = div()
        .flex_1()
        .min_w(px(116.))
        .h(px(22.))
        .flex()
        .items_center()
        .gap(px(2.));
    for i in 0..=bins {
        let filled = i <= active_bin;
        let is_thumb = i == active_bin;
        let target_val = (min + ((span as f64 * i as f64 / bins as f64).round() as u64 / step) * step).clamp(min, max);
        let cb = on_change.clone();
        track = track.child(
            div()
                .id(SharedString::from(format!("{id}-rb-{i}")))
                .flex_1()
                .h(px(22.))
                .flex()
                .items_center()
                .when(enabled, |d| d.cursor_pointer())
                .child(
                    div()
                        .w_full()
                        .h(px(if is_thumb { 10. } else if filled { 6. } else { 4. }))
                        .rounded_full()
                        .bg(if !enabled {
                            tok::disabled_fill()
                        } else if filled {
                            tok::accent_fill()
                        } else {
                            tok::border2().alpha(0.65)
                        }),
                )
                .when(enabled, |d| {
                    d.on_click(cx.listener(move |_, _, _, cx| {
                        cb(target_val, cx);
                        cx.notify();
                    }))
                }),
        );
    }

    div()
        .id(id.clone())
        .w(px(252.))
        .flex_shrink_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(
                    div()
                        .id(SharedString::from(format!("{id}-dec")))
                        .size(px(22.))
                        .rounded(px(radius::XS))
                        .bg(tok::inset())
                        .flex()
                        .items_center()
                        .justify_center()
                        .font(mono_font())
                        .text_size(px(fs::BODY))
                        .line_height(px(14.))
                        .text_color(if can_dec { tok::text() } else { tok::disabled_text() })
                        .when(can_dec, |d| {
                            d.cursor_pointer()
                                .hover(|st| st.bg(tok::wash_hover()))
                                .active(|st| st.bg(tok::wash_pressed()))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cb_dec(cur.saturating_sub(step).max(min), cx);
                                    cx.notify();
                                }))
                        })
                        .child("−"),
                )
                .child(track)
                .child(
                    div()
                        .id(SharedString::from(format!("{id}-inc")))
                        .size(px(22.))
                        .rounded(px(radius::XS))
                        .bg(tok::inset())
                        .flex()
                        .items_center()
                        .justify_center()
                        .font(mono_font())
                        .text_size(px(fs::BODY))
                        .line_height(px(14.))
                        .text_color(if can_inc { tok::text() } else { tok::disabled_text() })
                        .when(can_inc, |d| {
                            d.cursor_pointer()
                                .hover(|st| st.bg(tok::wash_hover()))
                                .active(|st| st.bg(tok::wash_pressed()))
                                .on_click(cx.listener(move |_, _, _, cx| {
                                    cb_inc((cur + step).min(max), cx);
                                    cx.notify();
                                }))
                        })
                        .child("+"),
                )
                .child(
                    div()
                        .min_w(px(52.))
                        .h(px(24.))
                        .px(px(6.))
                        .rounded(px(radius::XS))
                        .bg(if enabled { tok::accent_dim() } else { tok::disabled_fill() })
                        .flex()
                        .items_center()
                        .justify_center()
                        .font(mono_font())
                        .text_size(px(fs::SUB))
                        .line_height(px(lh::SUB))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(if enabled { tok::accent() } else { tok::disabled_text() })
                        .child(format!("{cur}{unit}")),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .pl(px(28.))
                .pr(px(86.))
                .font(mono_font())
                .text_size(px(10.))
                .line_height(px(12.))
                .text_color(tok::faint())
                .child(format!("{min}{unit}"))
                .child(format!("{max}{unit}")),
        )
}

/// Miniature 16:10 monitor diagram for picking one of 6 OSD screen positions.
pub fn osd_position_picker(
    id: impl Into<SharedString>,
    current: &str,
    cx: &mut Context<super::BarqApp>,
    on_select: impl Fn(&'static str, &mut Context<super::BarqApp>) + 'static,
) -> impl IntoElement {
    let id = id.into();
    let on_select: Rc<dyn Fn(&'static str, &mut Context<super::BarqApp>)> = Rc::new(on_select);
    const SLOTS: [(&str, &str); 6] = [
        ("tl", "左上"),
        ("tc", "中上"),
        ("tr", "右上"),
        ("bl", "左下"),
        ("bc", "中下"),
        ("br", "右下"),
    ];
    div()
        .id(id.clone())
        .flex()
        .flex_col()
        .items_center()
        .gap(px(3.))
        .child(
            div()
                .w(px(192.))
                .h(px(96.))
                .p(px(6.))
                .rounded(px(radius::MD))
                .bg(tok::inset())
                .border_1()
                .border_color(tok::border2())
                .grid()
                .grid_cols(3)
                .gap(px(4.))
                .children(SLOTS.into_iter().map(|(key, lbl)| {
                    let active = current == key;
                    let cb = on_select.clone();
                    let is_top = key.starts_with('t');
                    div()
                        .id(SharedString::from(format!("{id}-{key}")))
                        .h(px(38.))
                        .px(px(4.))
                        .py(px(4.))
                        .rounded(px(radius::XS))
                        .bg(if active { tok::accent_fill() } else { tok::panel().alpha(0.65) })
                        .flex()
                        .flex_col()
                        .items_center()
                        .justify_between()
                        .cursor_pointer()
                        .when(!active, |d| {
                            d.hover(|st| st.bg(tok::wash_hover()))
                                .active(|st| st.bg(tok::wash_pressed()))
                        })
                        .child(if is_top {
                            div()
                                .w(px(18.))
                                .h(px(4.))
                                .rounded_full()
                                .bg(if active { tok::on_accent() } else { tok::faint().alpha(0.45) })
                                .into_any_element()
                        } else {
                            div()
                                .text_size(px(10.))
                                .line_height(px(12.))
                                .font_weight(if active { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                                .text_color(if active { tok::on_accent() } else { tok::muted() })
                                .child(lbl)
                                .into_any_element()
                        })
                        .child(if is_top {
                            div()
                                .text_size(px(10.))
                                .line_height(px(12.))
                                .font_weight(if active { FontWeight::MEDIUM } else { FontWeight::NORMAL })
                                .text_color(if active { tok::on_accent() } else { tok::muted() })
                                .child(lbl)
                                .into_any_element()
                        } else {
                            div()
                                .w(px(18.))
                                .h(px(4.))
                                .rounded_full()
                                .bg(if active { tok::on_accent() } else { tok::faint().alpha(0.45) })
                                .into_any_element()
                        })
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cb(key, cx);
                            cx.notify();
                        }))
                })),
        )
        .child(div().w(px(28.)).h(px(4.)).rounded_b(px(2.)).bg(tok::border2()))
        .child(div().w(px(56.)).h(px(2.)).rounded_full().bg(tok::border2()))
}

/// Zero-alloc cached canvas sparkline / area chart (replaces heavy per-tick AreaChart).
/// Renders smooth-cornered stroke + subtle linear fill + optional hairline grid.
pub fn sparkline_canvas(
    series: &[f32],
    ymax: f32,
    color: Hsla,
    height_px: f32,
    show_grid: bool,
) -> impl IntoElement {
    sparkline_canvas_range(series, 0.0, ymax, color, height_px, show_grid)
}

pub fn sparkline_canvas_range(
    series: &[f32],
    ymin: f32,
    ymax: f32,
    color: Hsla,
    height_px: f32,
    show_grid: bool,
) -> impl IntoElement {
    let pts: Vec<f32> = series.to_vec();
    let min_v = ymin.min(ymax - 1.0);
    let max_v = ymax.max(min_v + 1.0);
    let grid_col = tok::border();
    div()
        .w_full()
        .h(px(height_px))
        .relative()
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds: Bounds<_>, _, window, _| {
                    let x0 = bounds.origin.x.as_f32();
                    let y0 = bounds.origin.y.as_f32();
                    let w = bounds.size.width.as_f32().max(1.0);
                    let hh = bounds.size.height.as_f32().max(1.0);
                    let pad_t = 2.0_f32;
                    let pad_b = 1.0_f32;
                    let inner_h = (hh - pad_t - pad_b).max(1.0);

                    // Quiet horizontal hairlines when grid enabled
                    if show_grid {
                        for frac in [0.5f32, 1.0] {
                            let gy = y0 + pad_t + inner_h * frac;
                            let mut gb = PathBuilder::stroke(px(1.));
                            gb.move_to(point(px(x0), px(gy)));
                            gb.line_to(point(px(x0 + w), px(gy)));
                            if let Ok(gp) = gb.build() {
                                window.paint_path(gp, grid_col);
                            }
                        }
                    }

                    // Early-sample left-extension: when fewer than 60 samples exist,
                    // extend the first finite sample horizontally to the left edge so
                    // newly launched charts never show an awkward half-blank void.
                    let n = pts.len();
                    if n == 0 {
                        return;
                    }
                    let phase = super::state::chart_phase();
                    let mut coords: Vec<(f32, f32)> = Vec::with_capacity(n + 1);
                    for (i, &raw) in pts.iter().enumerate() {
                        if !raw.is_finite() {
                            continue;
                        }
                        let (t, value) = if n <= 1 {
                            (1.0, raw)
                        } else if phase > 0.0 && i == n - 1 {
                            let prev = pts[n - 2];
                            let v = if prev.is_finite() {
                                prev + (raw - prev) * phase
                            } else {
                                raw
                            };
                            (1.0, v)
                        } else if phase > 0.0 {
                            (((i as f32 - phase) / (n - 1) as f32).max(0.0), raw)
                        } else {
                            (i as f32 / (n - 1) as f32, raw)
                        };
                        let norm = ((value - min_v) / (max_v - min_v)).clamp(0.0, 1.0);
                        coords.push((x0 + t * w, y0 + pad_t + inner_h * (1.0 - norm)));
                    }
                    if let Some(&(fx, fy)) = coords.first() {
                        if fx > x0 + 0.5 {
                            coords.insert(0, (x0, fy));
                        }
                    }
                    // Catmull-Rom resampling: smooth continuous trace without jagged corners.
                    let coords: Vec<(f32, f32)> = if coords.len() > 2 {
                        let mut out = Vec::with_capacity(coords.len() * 3);
                        for i in 0..coords.len() - 1 {
                            let p0 = coords[i.saturating_sub(1)];
                            let p1 = coords[i];
                            let p2 = coords[i + 1];
                            let p3 = coords[(i + 2).min(coords.len() - 1)];
                            for j in 0..3 {
                                let t = j as f32 / 3.0;
                                let t2 = t * t;
                                let t3 = t2 * t;
                                let x = 0.5
                                    * (2.0 * p1.0
                                        + (-p0.0 + p2.0) * t
                                        + (2.0 * p0.0 - 5.0 * p1.0 + 4.0 * p2.0 - p3.0) * t2
                                        + (-p0.0 + 3.0 * p1.0 - 3.0 * p2.0 + p3.0) * t3);
                                let y = 0.5
                                    * (2.0 * p1.1
                                        + (-p0.1 + p2.1) * t
                                        + (2.0 * p0.1 - 5.0 * p1.1 + 4.0 * p2.1 - p3.1) * t2
                                        + (-p0.1 + 3.0 * p1.1 - 3.0 * p2.1 + p3.1) * t3);
                                out.push((x, y.clamp(y0 + pad_t, y0 + pad_t + inner_h)));
                            }
                        }
                        out.push(*coords.last().unwrap());
                        out
                    } else {
                        coords
                    };
                    if coords.len() < 2 {
                        if let Some(&(px_, py_)) = coords.first() {
                            let mut lb = PathBuilder::stroke(px(1.5));
                            lb.move_to(point(px(x0), px(py_)));
                            lb.line_to(point(px(px_), px(py_)));
                            if let Ok(p) = lb.build() {
                                window.paint_path(p, color);
                            }
                        }
                        return;
                    }

                    // Top-to-bottom fading area fill under curve (Argus style)
                    let mut fb = PathBuilder::fill();
                    let first_x = coords[0].0;
                    let last_x = coords[coords.len() - 1].0;
                    let base_y = y0 + pad_t + inner_h;
                    fb.move_to(point(px(first_x), px(base_y)));
                    for &(cx_, cy_) in &coords {
                        fb.line_to(point(px(cx_), px(cy_)));
                    }
                    fb.line_to(point(px(last_x), px(base_y)));
                    fb.close();
                    if let Ok(fp) = fb.build() {
                        let top_a = if super::theme::is_dark() { 0.22 } else { 0.16 };
                        let grad = gpui_kit::linear_gradient(
                            180.0,
                            gpui_kit::linear_color_stop(color.alpha(top_a), 0.0),
                            gpui_kit::linear_color_stop(color.alpha(0.0), 1.0),
                        );
                        window.paint_path(fp, grad);
                    }

                    // Crisp 1.5px stroke (Argus spec)
                    let mut sb = PathBuilder::stroke(px(1.5));
                    sb.move_to(point(px(coords[0].0), px(coords[0].1)));
                    for &(cx_, cy_) in coords.iter().skip(1) {
                        sb.line_to(point(px(cx_), px(cy_)));
                    }
                    if let Ok(sp) = sb.build() {
                        window.paint_path(sp, color);
                    }
                },
            )
            .size_full(),
        )

}

/// Big chart used in performance, power, and detail drawer views.
/// Renders zero-alloc canvas curve + quiet mono Y-axis labels.
pub fn big_chart(series: &[f32], ymax: f32, color: Hsla, height_px: f32, _id: &str) -> impl IntoElement {
    big_chart_range(series, 0.0, ymax, color, height_px, _id)
}

pub fn big_chart_range(
    series: &[f32],
    ymin: f32,
    ymax: f32,
    color: Hsla,
    height_px: f32,
    _id: &str,
) -> impl IntoElement {
    let min_v = ymin.min(ymax - 1.0);
    let max_v = ymax.max(min_v + 1.0);
    let top_lbl = if max_v >= 1000.0 {
        format!("{:.0}", max_v)
    } else if max_v >= 10.0 {
        format!("{:.0}", max_v)
    } else {
        format!("{:.1}", max_v)
    };
    let mid_lbl = if max_v >= 10.0 {
        format!("{:.0}", (min_v + max_v) * 0.5)
    } else {
        format!("{:.1}", (min_v + max_v) * 0.5)
    };
    div()
        .w_full()
        .h(px(height_px))
        .flex()
        .gap(px(space::SM))
        .child(
            div()
                .w(px(32.))
                .h_full()
                .flex()
                .flex_col()
                .justify_between()
                .items_end()
                .font(mono_font())
                .text_size(px(fs::META)).line_height(px(lh::META))
                .text_color(tok::faint())
                .child(top_lbl)
                .child(mid_lbl)
                .child(if min_v == 0.0 { "0".to_string() } else if min_v >= 10.0 { format!("{:.0}", min_v) } else { format!("{:.1}", min_v) }),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .child(sparkline_canvas_range(series, min_v, max_v, color, height_px, true)),
        )
}

/// Unified borderless switch (no redundant 开/关 text; state expressed purely by track & thumb).
/// Track 40x22, thumb 16, inset 3, critically damped spring slide.
pub fn barq_switch(
    id: impl Into<SharedString>,
    checked: bool,
    disabled: bool,
    accent_color: Hsla,
    on_click: impl Fn(&bool, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let id = id.into();
    let on_click: Rc<dyn Fn(&bool, &mut Window, &mut gpui_kit::App)> = Rc::new(on_click);
    let track = if disabled {
        tok::disabled_fill()
    } else if checked {
        accent_color
    } else {
        tok::border2()
    };
    let thumb = if disabled {
        tok::disabled_text()
    } else {
        tok::on_accent()
    };
    let thumb_left = if checked { 21.0 } else { 3.0 };
    let d = div()
        .id(id.clone())
        .relative()
        .w(px(40.))
        .h(px(22.))
        .flex_shrink_0()
        .rounded_full()
        .bg(track)
        .when(!disabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(if checked { accent_color.alpha(0.88) } else { tok::faint().alpha(0.55) }))
        })
        .focus_visible(|st| st.border_1().border_color(tok::focus_ring()))
        .child(
            div()
                .absolute()
                .top(px(3.))
                .size(px(16.))
                .rounded_full()
                .shadow_xs()
                .bg(thumb)
                .with_spring(
                    SharedString::from(format!("{id}-thumb")),
                    SpringAnimation::new(super::theme::motion::SPRING_SNAPPY)
                        .to(thumb_left)
                        .with_epsilon(0.2),
                    |el, left| el.left(px(left)),
                ),
        );
    if disabled {
        d.into_any_element()
    } else {
        d.on_click(move |_, window, cx| {
            let next = !checked;
            on_click(&next, window, cx);
        })
        .into_any_element()
    }
}

pub fn checkbox(
    id: impl Into<SharedString>,
    checked: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .flex_shrink_0()
        .size(px(16.))
        .rounded(px(radius::XS))
        .border_1()
        .border_color(if checked { tok::accent() } else { tok::border2() })
        .bg(if checked { tok::accent_fill() } else { tok::inset() })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.border_color(tok::accent()))
        .active(|s| s.bg(tok::wash_pressed()))
        .focus_visible(|s| s.border_color(tok::focus_ring()))
        .when(checked, |d| {
            d.child(Icon::new(IconName::Check).size(px(12.)).text_color(tok::on_accent()))
        })
        .on_click(on_click)
}

/// Cached numeric X-axis labels retained for callers that still reference it.
#[allow(dead_code)]
pub fn chart_x_label(i: usize) -> SharedString {
    static LABELS: std::sync::OnceLock<Vec<SharedString>> = std::sync::OnceLock::new();
    let v = LABELS.get_or_init(|| (0..256).map(|n| SharedString::from(n.to_string())).collect());
    v.get(i).cloned().unwrap_or_else(|| SharedString::from(i.to_string()))
}
