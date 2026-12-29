//! DESIGN-final v2.8 dark tokens + GPUI theme mapping + font configuration.
//! Barq for ThinkBook 14+ — GPUI migration phase 1.
use gpui_kit::{Hsla, rgb, Font, FontFeatures, FontFallbacks, FontWeight, FontStyle, SharedString};
use gpui_kit::component::{Theme, ThemeColor, ThemeMode};
use gpui_kit::{App, px};
use std::sync::Arc;

pub mod tok {
    use gpui_kit::{Hsla, rgb};
    pub fn bg() -> Hsla { rgb(0x0b0d10).into() }
    pub fn window() -> Hsla { rgb(0x12151a).into() }
    pub fn panel() -> Hsla { rgb(0x171b21).into() }
    pub fn panel2() -> Hsla { rgb(0x1c212a).into() }
    pub fn inset() -> Hsla { rgb(0x0e1116).into() }
    pub fn border() -> Hsla { rgb(0x262d38).into() }
    pub fn border2() -> Hsla { rgb(0x323b49).into() }
    pub fn text() -> Hsla { rgb(0xe8ecf2).into() }
    pub fn muted() -> Hsla { rgb(0x98a2b3).into() }
    pub fn faint() -> Hsla { rgb(0x66707f).into() }
    pub fn accent() -> Hsla { rgb(0x4cc2ff).into() }
    pub fn accent_dim() -> Hsla { rgb(0x17394d).into() }
    pub fn green() -> Hsla { rgb(0x3fb96f).into() }
    pub fn amber() -> Hsla { rgb(0xe8a33d).into() }
    pub fn red() -> Hsla { rgb(0xe5534b).into() }
    pub fn violet() -> Hsla { rgb(0xb083f0).into() }
    /// Desaturated status colors for charts (visual QA: reduce tri-color noise).
    pub fn green_dim() -> Hsla { rgb(0x2d8a52).into() }
    pub fn amber_dim() -> Hsla { rgb(0xb8832f).into() }
}

/// Tabular-numerals OpenType feature.
pub fn tnum() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

/// UI font: Segoe UI Variable Text + Microsoft YaHei UI fallback + tnum.
pub fn ui_font() -> Font {
    Font {
        family: SharedString::from("Segoe UI Variable Text"),
        features: tnum(),
        fallbacks: Some(FontFallbacks::from_fonts(vec![
            "Microsoft YaHei UI".into(),
            "Segoe UI".into(),
        ])),
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
    }
}

/// Mono font: Cascadia Mono + YaHei fallback + tnum.
pub fn mono_font() -> Font {
    Font {
        family: SharedString::from("Cascadia Mono"),
        features: tnum(),
        fallbacks: Some(FontFallbacks::from_fonts(vec![
            "Microsoft YaHei UI".into(),
            "Consolas".into(),
        ])),
        weight: FontWeight::NORMAL,
        style: FontStyle::Normal,
    }
}

pub fn apply_theme(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
    Theme::update(cx, |t| {
        let mut c = ThemeColor::default();
        c.background = tok::bg();
        c.foreground = tok::text();
        c.border = tok::border();
        c.input = tok::border();
        c.primary = tok::accent();
        c.primary_foreground = rgb(0x06202f).into();
        c.secondary = tok::panel2();
        c.secondary_foreground = tok::text();
        c.muted = tok::inset();
        c.muted_foreground = tok::faint();
        c.accent = tok::panel2();
        c.accent_foreground = tok::text();
        c.selection = tok::accent_dim();
        c.sidebar = tok::window();
        c.sidebar_foreground = tok::muted();
        c.sidebar_border = tok::border();
        c.sidebar_accent = tok::accent_dim();
        c.sidebar_accent_foreground = tok::accent();
        c.title_bar = tok::window();
        c.title_bar_border = tok::border();
        c.popover = tok::panel2();
        c.popover_foreground = tok::text();
        c.list = tok::panel();
        c.list_active = tok::accent_dim();
        c.list_active_border = tok::accent();
        c.list_hover = tok::panel2();
        c.success = tok::green();
        c.warning = tok::amber();
        c.danger = tok::red();
        c.info = tok::accent();
        c.chart_1 = tok::accent();
        c.chart_2 = tok::violet();
        c.chart_3 = tok::green();
        c.chart_4 = tok::amber();
        c.chart_5 = tok::red();
        c.chart_grid = tok::border();
        c.link = tok::accent();
        t.colors = c;
        t.font_family = "Segoe UI Variable Text".into();
        t.mono_font_family = "Cascadia Mono".into();
        t.font_size = px(14.);
        t.mono_font_size = px(12.);
        t.radius = px(8.);
        t.radius_lg = px(11.);
    });
}
