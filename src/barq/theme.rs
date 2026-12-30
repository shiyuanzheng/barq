//! DESIGN-final v2.8 dark & muted grey-blue light tokens + GPUI theme mapping.
//! Follows settings `theme` ("dark" | "light" | "system") and `accent` (0..4).
use crate::settings;
use gpui_kit::{rgb, Font, FontFeatures, FontFallbacks, FontWeight, FontStyle, Hsla, SharedString};
use gpui_kit::component::{Theme, ThemeMode};
use gpui_kit::{App, px};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

pub mod motion {
    use gpui_kit::SpringConfig;

    pub const SPRING_SNAPPY: SpringConfig = SpringConfig::new(380.0, 34.0, 1.0);
    #[allow(dead_code)]
    pub const SPRING_GENTLE: SpringConfig = SpringConfig::new(260.0, 28.0, 1.0);
    pub const PAGE_MS: u64 = 160;
    pub const OVERLAY_MS: u64 = 180;
    pub const DRAWER_MS: u64 = 220;
    pub const TOAST_MS: u64 = 200;
}

static IS_DARK: AtomicBool = AtomicBool::new(true);
static ACCENT_IDX: AtomicUsize = AtomicUsize::new(0);

/// (label, dark accent, light accent, light accent-ink)
pub const ACCENTS: [(&str, u32, u32, u32); 4] = [
    ("蓝", 0x4cc2ff, 0x1f7fb8, 0x146394),
    ("绿", 0x3fb96f, 0x1e7d43, 0x176636),
    ("紫", 0xb083f0, 0x7a4fc4, 0x633da6),
    ("橙", 0xe8a33d, 0xb06e0a, 0x8f5806),
];

pub fn is_dark() -> bool {
    IS_DARK.load(Ordering::Relaxed)
}

pub fn accent_idx() -> usize {
    ACCENT_IDX.load(Ordering::Relaxed).min(ACCENTS.len() - 1)
}

/// HKCU Personalize: AppsUseLightTheme (0 = dark apps, 1 = light apps).
pub fn system_dark() -> bool {
    use crate::ffi::{HANDLE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW, wide};
    const HKCU: isize = 0x8000_0001u32 as i32 as isize;
    unsafe {
        let mut key: HANDLE = std::ptr::null_mut();
        let sub = wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        if RegOpenKeyExW(HKCU as HANDLE, sub.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return true;
        }
        let mut ty = 0u32;
        let mut data = 0u32;
        let mut size = 4u32;
        let name = wide("AppsUseLightTheme");
        let r = RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut ty,
            &mut data as *mut u32 as *mut u8,
            &mut size,
        );
        RegCloseKey(key);
        if r != 0 { true } else { data == 0 }
    }
}

pub mod tok {
    use super::{is_dark, accent_idx, ACCENTS};
    use gpui_kit::{Hsla, rgb};

    #[inline]
    fn pick(dark: u32, light: u32) -> Hsla {
        rgb(if is_dark() { dark } else { light }).into()
    }

    pub fn bg() -> Hsla { pick(0x0b0d10, 0xc9cfd8) }
    pub fn window() -> Hsla { pick(0x12151a, 0xd6dbe3) }
    pub fn panel() -> Hsla { pick(0x171b21, 0xdfe3ea) }
    pub fn panel2() -> Hsla { pick(0x1c212a, 0xe7eaf0) }
    pub fn inset() -> Hsla { pick(0x0e1116, 0xc2c9d3) }
    pub fn border() -> Hsla { pick(0x262d38, 0xb2bac6) }
    pub fn border2() -> Hsla { pick(0x323b49, 0x9ca6b4) }
    pub fn text() -> Hsla { pick(0xe8ecf2, 0x1c242e) }
    pub fn muted() -> Hsla { pick(0x98a2b3, 0x475261) }
    pub fn faint() -> Hsla { pick(0x66707f, 0x5c6776) }
    pub fn accent() -> Hsla {
        let (_, d, _, l_ink) = ACCENTS[accent_idx()];
        pick(d, l_ink)
    }
    pub fn accent_fill() -> Hsla {
        let (_, d, l, _) = ACCENTS[accent_idx()];
        pick(d, l)
    }
    pub fn accent_dim() -> Hsla {
        match (is_dark(), accent_idx()) {
            (true, 1) => rgb(0x123322).into(),
            (true, 2) => rgb(0x2a1f3d).into(),
            (true, 3) => rgb(0x362712).into(),
            (true, _) => rgb(0x17394d).into(),
            (false, 1) => rgb(0xc3dfd0).into(),
            (false, 2) => rgb(0xd4cae6).into(),
            (false, 3) => rgb(0xe3d2b6).into(),
            (false, _) => rgb(0xc2d8e8).into(),
        }
    }
    pub fn on_accent() -> Hsla { pick(0x06202f, 0xf5f8fc) }
    pub fn on_amber() -> Hsla { pick(0x0b0d10, 0xfaf7f2) }
    pub fn green() -> Hsla { pick(0x3fb96f, 0x1e7d43) }
    pub fn amber() -> Hsla { pick(0xe8a33d, 0x9a6206) }
    pub fn red() -> Hsla { pick(0xe5534b, 0xb32d26) }
    pub fn violet() -> Hsla { pick(0xb083f0, 0x7a4fc4) }
    pub fn switch_off() -> Hsla { pick(0x2b3340, 0x9ea8b6) }
}

/// Tabular-numerals OpenType feature.
pub fn tnum() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".into(), 1)]))
}

/// UI font: Segoe UI Variable Text + Microsoft YaHei UI fallback + tnum (cached).
pub fn ui_font() -> Font {
    static UI_FONT: OnceLock<Font> = OnceLock::new();
    UI_FONT
        .get_or_init(|| Font {
            family: SharedString::from("Segoe UI Variable Text"),
            features: tnum(),
            fallbacks: Some(FontFallbacks::from_fonts(vec![
                "Microsoft YaHei UI".into(),
                "Segoe UI".into(),
            ])),
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
        })
        .clone()
}

/// Mono font: Cascadia Mono + YaHei fallback + tnum (cached).
pub fn mono_font() -> Font {
    static MONO_FONT: OnceLock<Font> = OnceLock::new();
    MONO_FONT
        .get_or_init(|| Font {
            family: SharedString::from("Cascadia Mono"),
            features: tnum(),
            fallbacks: Some(FontFallbacks::from_fonts(vec![
                "Microsoft YaHei UI".into(),
                "Consolas".into(),
            ])),
            weight: FontWeight::NORMAL,
            style: FontStyle::Normal,
        })
        .clone()
}

pub fn resolve_theme_from_settings() {
    let dark = match settings::get("theme").as_deref() {
        Some("light") => false,
        Some("system") => system_dark(),
        _ => true,
    };
    IS_DARK.store(dark, Ordering::Relaxed);
    let idx = settings::get_u64("accent", 0) as usize;
    ACCENT_IDX.store(idx.min(ACCENTS.len() - 1), Ordering::Relaxed);
}

pub fn apply_theme(cx: &mut App) {
    resolve_theme_from_settings();
    cx.set_reduce_motion(!settings::get_bool("anim", true));
    let mode = if is_dark() { ThemeMode::Dark } else { ThemeMode::Light };
    Theme::change(mode, None, cx);
    Theme::update(cx, |t| {
        let mut c = t.colors;
        c.background = tok::bg();
        c.foreground = tok::text();
        c.border = tok::border();
        c.input = tok::border2();
        c.primary = tok::accent_fill();
        c.primary_foreground = tok::on_accent();
        c.secondary = tok::panel2();
        c.secondary_foreground = tok::text();
        c.muted = tok::inset();
        c.muted_foreground = tok::muted();
        c.accent = tok::panel2();
        c.accent_foreground = tok::text();
        c.selection = tok::accent_dim();
        c.switch = tok::switch_off();
        c.switch_thumb = if is_dark() { tok::text() } else { Hsla::from(rgb(0xf5f7fa)) };
        c.tab_bar = tok::inset();
        c.tab_bar_segmented = tok::inset();
        c.tab_foreground = tok::muted();
        c.tab_active = tok::panel2();
        c.tab_active_foreground = tok::text();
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
        t.radius_lg = px(12.);
    });
    cx.refresh_windows();
}
