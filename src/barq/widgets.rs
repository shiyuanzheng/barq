//! Shared GPUI page primitives matching DESIGN-final v2.8 dark tokens.
use super::theme::{mono_font, tok};
use gpui_kit::{
    ClickEvent, Context, FontWeight, Hsla, IntoElement, ParentElement, SharedString, Styled,
    Window, div, linear_color_stop, linear_gradient, prelude::*, px, rgb,
};
use gpui_kit::component::{
    Sizable as _,
    chart::AreaChart,
    tab::{Tab, TabBar},
    tooltip::Tooltip,
};

pub fn page_title(title: &str, sub: &str) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(div().text_size(px(19.)).font_weight(FontWeight::BOLD).text_color(tok::text()).child(title.to_string()))
        .when(!sub.is_empty(), |d| {
            d.child(div().text_size(px(12.5)).text_color(tok::muted()).child(sub.to_string()))
        })
}

pub fn panel() -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .bg(tok::panel())
        .border_1()
        .border_color(tok::border())
        .rounded(px(11.))
        .p(px(16.))
}

pub fn rows() -> gpui_kit::Div {
    div()
        .flex()
        .flex_col()
        .bg(tok::panel())
        .border_1()
        .border_color(tok::border())
        .rounded(px(11.))
        .overflow_hidden()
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
        .px(px(14.))
        .py(px(11.))
        .when(border_top, |d| d.border_t_1().border_color(tok::border()))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().text_size(px(13.5)).text_color(tok::text()).child(label.to_string()))
                .when_some(tip, |d, t| d.child(help_icon(t))),
        )
        .child(div().flex_1())
        .child(right)
}

pub fn row_val(val: &str) -> impl IntoElement {
    div()
        .font(mono_font())
        .text_size(px(12.5))
        .text_color(tok::muted())
        .child(val.to_string())
}

pub fn sect(title: &str, sub: &str, right: &str) -> impl IntoElement {
    div()
        .flex()
        .items_baseline()
        .gap(px(10.))
        .pt(px(6.))
        .child(div().text_size(px(13.)).font_weight(FontWeight::SEMIBOLD).text_color(tok::text()).child(title.to_string()))
        .when(!sub.is_empty(), |d| d.child(div().text_size(px(11.5)).text_color(tok::faint()).child(sub.to_string())))
        .child(div().flex_1())
        .when(!right.is_empty(), |d| {
            d.child(div().font(mono_font()).text_size(px(11.)).text_color(tok::faint()).child(right.to_string()))
        })
}

pub fn help_icon(tip: &str) -> impl IntoElement {
    let tip = tip.to_string();
    div()
        .id(SharedString::from(format!("whelp-{tip}")))
        .size(px(15.))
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
        .py(px(6.))
        .rounded(px(8.))
        .text_size(px(12.5))
        .font_weight(if primary { FontWeight::SEMIBOLD } else { FontWeight::NORMAL })
        .flex()
        .items_center()
        .justify_center()
        .border_1()
        .when(primary, |d| {
            d.bg(tok::accent())
                .border_color(tok::accent())
                .text_color(rgb(0x06202f))
                .when(enabled, |d| d.cursor_pointer().hover(|s| s.opacity(0.9)))
        })
        .when(!primary, |d| {
            d.bg(tok::panel2())
                .border_color(tok::border2())
                .text_color(tok::text())
                .when(enabled, |d| d.cursor_pointer().hover(|s| s.bg(tok::panel())))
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
        .px(px(8.))
        .py(px(4.))
        .rounded(px(7.))
        .text_size(px(14.))
        .text_color(tok::muted())
        .cursor_pointer()
        .hover(|s| s.bg(tok::panel2()).text_color(tok::text()))
        .child(label.to_string())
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
        .justify_between()
        .px(px(14.))
        .py(px(10.))
        .rounded(px(9.))
        .border_1()
        .border_color(if selected { tok::accent() } else { tok::border() })
        .bg(if selected { tok::accent_dim() } else { tok::inset() })
        .text_size(px(13.))
        .text_color(if selected { tok::accent() } else { tok::text() })
        .when(selected, |d| d.font_weight(FontWeight::SEMIBOLD))
        .when(!enabled, |d| d.opacity(0.45))
        .when(enabled, |d| d.cursor_pointer().hover(|s| s.border_color(tok::border2())))
        .child(label.to_string())
        .child(
            div()
                .size(px(8.))
                .rounded_full()
                .bg(if selected { tok::accent() } else { tok::border2() }),
        );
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

pub fn big_chart(series: &[f32], ymax: f32, color: Hsla, height_px: f32, id: &str) -> impl IntoElement {
    let data: Vec<(String, f32)> = series.iter().enumerate().map(|(i, &v)| (i.to_string(), v)).collect();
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
        .size(px(18.))
        .rounded(px(5.))
        .border_1()
        .border_color(if checked { tok::accent() } else { tok::border2() })
        .bg(if checked { tok::accent() } else { tok::inset() })
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0x06202f))
        .when(checked, |d| d.child("✓"))
        .on_click(on_click)
}
