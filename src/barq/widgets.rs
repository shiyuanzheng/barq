//! Shared GPUI page primitives matching DESIGN-final v2.8 dark tokens.
use super::theme::{mono_font, tok};
use gpui_kit::{
    ClickEvent, Context, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled,
    Window, div, linear_color_stop, linear_gradient, prelude::*, px,
};
use gpui_kit::component::{
    Icon, Sizable as _,
    chart::AreaChart,
    tab::{Tab, TabBar},
    tooltip::Tooltip,
};
use gpui_kit::assets::IconName;

pub fn page_title(title: &str, sub: &str) -> impl IntoElement {
    page_title_tip(title, sub, None)
}

pub fn page_title_tip(title: &str, sub: &str, tip: Option<&str>) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::text()).child(title.to_string()))
                .when_some(tip, |d, t| d.child(help_icon(t))),
        )
        .when(!sub.is_empty(), |d| {
            d.child(div().text_size(px(12.)).text_color(tok::muted()).child(sub.to_string()))
        })
}

pub fn panel() -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .bg(tok::panel())
        .border_1()
        .border_color(tok::border())
        .rounded(px(12.))
        .p(px(16.))
}

pub fn rows() -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .bg(tok::panel())
        .border_1()
        .border_color(tok::border())
        .rounded(px(12.))
        .overflow_hidden()
}

pub fn inset_rows() -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .bg(tok::inset())
        .border_1()
        .border_color(tok::border())
        .rounded(px(8.))
        .overflow_hidden()
}

pub fn status_badge(label: &str, color: Hsla) -> impl IntoElement {
    div()
        .px(px(6.))
        .py(px(2.))
        .rounded(px(4.))
        .bg(color.alpha(0.14))
        .border_1()
        .border_color(color.alpha(0.35))
        .font(mono_font())
        .text_size(px(11.))
        .text_color(color)
        .child(label.to_string())
}

pub fn row(
    border_top: bool,
    label: &str,
    tip: Option<&str>,
    right: impl IntoElement,
) -> impl IntoElement {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(16.))
        .py(px(12.))
        .when(border_top, |d| d.border_t_1().border_color(tok::border()))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(div().text_size(px(13.)).text_color(tok::text()).child(label.to_string()))
                .when_some(tip, |d, t| d.child(help_icon(t))),
        )
        .child(div().flex_1())
        .child(right)
}

pub fn row_val(val: &str) -> impl IntoElement {
    div()
        .font(mono_font())
        .text_size(px(12.))
        .text_color(tok::muted())
        .child(val.to_string())
}

pub fn sect(title: &str, sub: &str, right: &str) -> impl IntoElement {
    div()
        .flex()
        .items_baseline()
        .gap(px(8.))
        .pt(px(8.))
        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::text()).child(title.to_string()))
        .when(!sub.is_empty(), |d| d.child(div().text_size(px(12.)).text_color(tok::faint()).child(sub.to_string())))
        .child(div().flex_1())
        .when(!right.is_empty(), |d| {
            d.child(div().font(mono_font()).text_size(px(11.)).text_color(tok::faint()).child(right.to_string()))
        })
}

pub fn help_icon(tip: &str) -> impl IntoElement {
    let tip = tip.to_string();
    div()
        .id(SharedString::from(format!("whelp-{tip}")))
        .size(px(16.))
        .rounded_full()
        .border_1()
        .border_color(tok::border2())
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(10.))
        .text_color(tok::faint())
        .child("?")
        .tooltip(move |window, cx| Tooltip::new(tip.clone()).build(window, cx))
}

pub fn keycap(label: &str) -> impl IntoElement {
    div()
        .font(mono_font())
        .text_size(px(10.))
        .text_color(tok::faint())
        .bg(tok::inset())
        .border_1()
        .border_color(tok::border())
        .rounded(px(4.))
        .px(px(6.))
        .py(px(2.))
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
        .px(px(12.))
        .py(px(8.))
        .rounded(px(8.))
        .text_size(px(13.))
        .font_weight(if primary { FontWeight::MEDIUM } else { FontWeight::NORMAL })
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .when(primary, |d| {
            d.bg(tok::accent_fill())
                .border_color(tok::accent_fill())
                .text_color(tok::on_accent())
                .when(enabled, |d| d.cursor_pointer().hover(|s| s.opacity(0.9)).active(|s| s.opacity(0.82)))
        })
        .when(!primary, |d| {
            d.bg(tok::panel2())
                .border_color(tok::border2())
                .text_color(tok::text())
                .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(tok::panel())).active(|s| s.opacity(0.82)))
        })
        .when(!enabled, |d| d.opacity(0.45))
        .child(label.to_string());
    if enabled {
        d.on_click(on_click).into_any_element()
    } else {
        d.into_any_element()
    }
}

pub fn ghost_btn(
    id: impl Into<SharedString>,
    label: &str,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(6.))
        .text_size(px(12.))
        .text_color(tok::muted())
        .cursor_pointer()
        .hover(|s| s.bg(tok::panel2()).text_color(tok::text()))
        .active(|s| s.opacity(0.82))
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
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(6.))
        .text_size(px(12.))
        .text_color(tok::muted())
        .cursor_pointer()
        .hover(|s| s.bg(tok::panel2()).text_color(tok::text()))
        .active(|s| s.opacity(0.82))
        .child(Icon::new(icon).size(px(14.)).text_color(tok::muted()))
        .when(!label.is_empty(), |d| d.child(label.to_string()))
        .on_click(on_click)
}

pub fn pill(
    id: impl Into<SharedString>,
    label: &str,
    selected: bool,
    enabled: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    let d = div()
        .id(id.into())
        .flex()
        .items_center()
        .justify_start()
        .gap(px(10.))
        .h(px(40.))
        .px(px(12.))
        .rounded(px(8.))
        .border_1()
        .border_color(if selected { tok::accent() } else { tok::border() })
        .bg(if selected { tok::accent_dim() } else { tok::inset() })
        .text_size(px(13.))
        .text_color(if selected { tok::accent() } else { tok::text() })
        .when(selected, |d| d.font_weight(FontWeight::MEDIUM))
        .when(!enabled, |d| d.opacity(0.45))
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.border_color(tok::border2())).active(|s| s.opacity(0.82)))
        .child(
            div()
                .size(px(14.))
                .rounded_full()
                .border_1()
                .border_color(if selected { tok::accent() } else { tok::border2() })
                .flex()
                .items_center()
                .justify_center()
                .when(selected, |d| {
                    d.child(div().size(px(6.)).rounded_full().bg(tok::accent()))
                }),
        )
        .child(label.to_string());
    if enabled {
        d.on_click(on_click).into_any_element()
    } else {
        d.into_any_element()
    }
}

pub fn seg(
    id: impl Into<SharedString>,
    labels: &[&str],
    selected: usize,
    cx: &mut Context<super::BarqApp>,
    on_select: impl Fn(usize, &mut Context<super::BarqApp>) + 'static,
) -> impl IntoElement {
    let mut tb = TabBar::new(id.into())
        .segmented()
        .small()
        .selected_index(selected);
    for l in labels {
        tb = tb.child(Tab::new().label(l.to_string()));
    }
    tb.on_click(cx.listener(move |_, ix, _, cx| {
        on_select(*ix, cx);
        cx.notify();
    }))
}

/// Cached numeric X-axis labels so AreaCharts avoid allocating Strings every frame.
pub fn chart_x_label(i: usize) -> SharedString {
    static LABELS: std::sync::OnceLock<Vec<SharedString>> = std::sync::OnceLock::new();
    let v = LABELS.get_or_init(|| (0..256).map(|n| SharedString::from(n.to_string())).collect());
    v.get(i).cloned().unwrap_or_else(|| SharedString::from(i.to_string()))
}

pub fn big_chart(series: &[f32], ymax: f32, color: Hsla, height_px: f32, id: &str) -> impl IntoElement {
    let data: Vec<(SharedString, f32)> = series.iter().enumerate().map(|(i, &v)| (chart_x_label(i), v)).collect();
    let fill = linear_gradient(
        180.0,
        linear_color_stop(color.alpha(0.24), 0.0),
        linear_color_stop(color.alpha(0.02), 1.0),
    );
    div().w_full().h(px(height_px)).child(
        AreaChart::new(data)
            .id(SharedString::from(id.to_string()))
            .x(|d| d.0.clone())
            .y(|d| d.1)
            .stroke(color)
            .fill(fill)
            .natural()
            .grid(true)
            .x_axis(false)
            .y_axis(true)
            .y_domain(0.0, ymax.max(1.0))
            .y_padding(0.0, 0.0)
            .interactive(false)
            .appear(false),
    )
}

pub fn checkbox(
    id: impl Into<SharedString>,
    checked: bool,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut gpui_kit::App) + 'static,
) -> impl IntoElement {
    div()
        .id(id.into())
        .size(px(16.))
        .rounded(px(4.))
        .border_1()
        .border_color(if checked { tok::accent() } else { tok::border2() })
        .bg(if checked { tok::accent() } else { tok::inset() })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .when(checked, |d| {
            d.child(Icon::new(IconName::Check).size(px(12.)).text_color(tok::on_accent()))
        })
        .on_click(on_click)
}
