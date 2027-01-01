//! Single-source design tokens (DESIGN-system-barq.md) — role-based colors,
//! separated metric identity colors, 4px spacing/radius/type scales, and motion
//! durations. All pages MUST source colors, radii, type sizes, and durations here.
use crate::settings;
use gpui_kit::{App, Font, FontFallbacks, FontFeatures, FontStyle, FontWeight, Hsla, SharedString, px, rgb};
use gpui_kit::component::{Theme, ThemeMode};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};

/// Motion timing tokens (Arke-inspired restraint).
/// Page switches, nav selection, list selection, input, scroll, hover, pressed:
/// INSTANT (0 ms) — never add generic slide/fade transitions.
pub mod motion {
    use gpui_kit::SpringConfig;
    use std::time::Duration;

    /// Critically damped spring (zeta ~ 1.001, zero bounce/overshoot).
    pub const SPRING_SNAPPY: SpringConfig = SpringConfig::new(360.0, 38.0, 1.0);
    #[allow(dead_code)]
    pub const SPRING_GENTLE: SpringConfig = SpringConfig::new(280.0, 33.5, 1.0);

    /// Menus, dropdowns, OSD, tooltips (in-place opacity fade only).
    pub const MENU_MS: u64 = 100;
    /// Switch thumb, tray flyout, toasts, page transitions, sidebar, inline state changes.
    pub const FAST_MS: u64 = 120;
    /// Overlays, detail drawer, overlay right rail, command palette, modal enter.
    pub const BASE_MS: u64 = 180;
    /// Voluntary close / cancel fade out.
    pub const EXIT_MS: u64 = 120;
    /// Chart visual smoothing window between real 1s samples (never alters stored values).
    #[allow(dead_code)]
    pub const CHART_INTERP_MS: u64 = 280;

    #[inline]
    pub fn enabled() -> bool {
        crate::settings::get_bool("anim", true)
    }

    #[inline]
    pub fn dur(ms: u64) -> Duration {
        if enabled() {
            Duration::from_millis(ms)
        } else {
            Duration::from_millis(1)
        }
    }
}

/// 4px spacing grid tokens.
#[allow(dead_code)]
pub mod space {
    pub const NONE: f32 = 0.0;
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 8.0;
    pub const MD: f32 = 12.0;
    pub const LG: f32 = 16.0;
    pub const XL: f32 = 20.0;
    pub const XXL: f32 = 24.0;
    pub const SECTION: f32 = 32.0;
}

/// Nested radius hierarchy (`inner = outer - padding`, minimum 4).
/// Argus-aligned: card 8px, controls 6-8px, panels 8-12px.
#[allow(dead_code)]
pub mod radius {
    pub const XS: f32 = 4.0;
    pub const SM: f32 = 6.0;
    pub const CARD: f32 = 8.0;
    pub const MD: f32 = 8.0;
    pub const LG: f32 = 12.0;
}

/// Role-based type scale (integers only, tabular-nums enabled globally).
/// Argus-aligned: card title 13 Regular, context/scale 12 muted, metric 36 Light.
#[allow(dead_code)]
pub mod fs {
    pub const META: f32 = 11.0;
    pub const SUB: f32 = 12.0;
    pub const BODY: f32 = 13.0;
    pub const SECTION: f32 = 15.0;
    pub const PAGE_TITLE: f32 = 20.0;
    pub const METRIC: f32 = 36.0;
    pub const UNIT: f32 = 14.0;
    pub const HERO: f32 = 52.0;
}

/// Fixed control height tiers.
#[allow(dead_code)]
pub mod h {
    pub const BADGE: f32 = 24.0;
    pub const TOOLBAR: f32 = 28.0;
    pub const CTRL: f32 = 32.0;
    pub const NAV: f32 = 36.0;
    pub const ROW: f32 = 44.0;
}

/// Shared line-height table (logical px).
///
/// Every text node MUST declare an explicit line height. Without one, GPUI
/// falls back to the font's default leading (~1.2x the point size), so a
/// 52px hero glyph reserves a ~62px line box whose ascent/descent padding
/// pushes neighbouring text into the glyphs. Declaring the height makes the
/// line box match the intended row height and keeps the glyph optically
/// centred inside its control.
///
/// The values are the line box height for each type size. They are not
/// arbitrary: `SEGMENTED_ITEM` and `BTN_TEXT` match the control they sit in,
/// `HERO` matches the 52px hero so its line box equals the glyph box.
#[allow(dead_code)]
pub mod lh {
    /// 11px meta text in a 20px badge / keycap.
    pub const META: f32 = 20.0;
    /// 12px secondary text.
    pub const SUB: f32 = 17.0;
    /// 13px body text in a 32px button / 42px radio row.
    pub const BODY: f32 = 18.0;
    /// 15px section / card heading.
    pub const SECTION: f32 = 21.0;
    /// 20px page title.
    pub const PAGE_TITLE: f32 = 26.0;
    /// 36px telemetry metric.
    pub const METRIC: f32 = 38.0;
    /// 52px hero number.
    pub const HERO: f32 = 52.0;
    /// Text inside a 28px segmented item.
    pub const SEGMENTED_ITEM: f32 = 16.0;
    /// Text inside a 32px button.
    pub const BTN_TEXT: f32 = 18.0;
}

static IS_DARK: AtomicBool = AtomicBool::new(true);
static IS_MICA: AtomicBool = AtomicBool::new(false);
static ACCENT_IDX: AtomicUsize = AtomicUsize::new(0);
static SYSTEM_ACCENT_HEX: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0x6fc3df);

/// (label, dark accent, light accent, light accent-ink). Persisted index 2
/// remains gray-purple; system accent stays available as a separate pill.
pub const ACCENTS: [(&str, u32, u32, u32); 6] = [
    ("青", 0x6fc3df, 0x2f7d96, 0x26657c),
    ("雾蓝", 0x8fa8c8, 0x3d5a80, 0x334e70),
    ("灰紫", 0xb3a6c9, 0x6f5f8a, 0x5f5177),
    ("沙金", 0xc9b18a, 0x8a6a3c, 0x765a2e),
    ("系统", 0x6fc3df, 0x2f7d96, 0x26657c),
    ("灰绿", 0xa8b8a0, 0x647760, 0x53654f),
];
/// Display order: 青 / 雾蓝 / 灰绿 / 沙金 / 灰紫.
pub const ACCENT_SWATCH_ORDER: [usize; 5] = [0, 1, 5, 3, 2];

pub fn is_dark() -> bool {
    IS_DARK.load(Ordering::Relaxed)
}

pub fn is_mica() -> bool {
    IS_MICA.load(Ordering::Relaxed)
}

pub fn accent_idx() -> usize {
    ACCENT_IDX.load(Ordering::Relaxed).min(ACCENTS.len() - 1)
}

pub fn accent_hex_for(idx: usize, dark: bool) -> u32 {
    if idx == 4 {
        let sys = SYSTEM_ACCENT_HEX.load(Ordering::Relaxed);
        return if dark { sys } else { darken_hex(sys, 0.72) };
    }
    let (_, d, l, _) = ACCENTS[idx.min(ACCENTS.len() - 1)];
    if dark { d } else { l }
}

pub(crate) fn darken_hex(hex: u32, factor: f32) -> u32 {
    let r = (((hex >> 16) & 0xff) as f32 * factor).round().clamp(0.0, 255.0) as u32;
    let g = (((hex >> 8) & 0xff) as f32 * factor).round().clamp(0.0, 255.0) as u32;
    let b = ((hex & 0xff) as f32 * factor).round().clamp(0.0, 255.0) as u32;
    (r << 16) | (g << 8) | b
}

/// Read HKCU DWM AccentColor (ABGR DWORD -> RGB u32).
fn read_windows_accent() -> u32 {
    use crate::ffi::{HANDLE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW, wide};
    const HKCU: isize = 0x8000_0001u32 as i32 as isize;
    unsafe {
        let mut key: HANDLE = std::ptr::null_mut();
        let sub = wide(r"Software\Microsoft\Windows\DWM");
        if RegOpenKeyExW(HKCU as HANDLE, sub.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return 0x6fc3df;
        }
        let mut ty = 0u32;
        let mut data = 0u32;
        let mut size = 4u32;
        let name = wide("AccentColor");
        let r = RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut ty,
            &mut data as *mut u32 as *mut u8,
            &mut size,
        );
        RegCloseKey(key);
        if r != 0 {
            0x6fc3df
        } else {
            // ABGR -> RGB
            let rr = data & 0xff;
            let gg = (data >> 8) & 0xff;
            let bb = (data >> 16) & 0xff;
            (rr << 16) | (gg << 8) | bb
        }
    }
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

/// Role-based color tokens. Kept concise and strictly isolated from metric hues.
pub mod tok {
    use super::{ACCENTS, accent_hex_for, accent_idx, is_dark, is_mica};
    use gpui_kit::{Hsla, rgb};

    #[inline]
    fn pick(dark: u32, light: u32) -> Hsla {
        rgb(if is_dark() { dark } else { light }).into()
    }

    #[inline]
    fn pick_mica(dark: u32, light: u32, dark_a: f32, light_a: f32) -> Hsla {
        let c = pick(dark, light);
        if is_mica() {
            c.alpha(if is_dark() { dark_a } else { light_a })
        } else {
            c
        }
    }

    // Crisp Light & Dark surface hierarchy: clear luminance separation so cards
    // read by elevation rather than heavy wireframes; translucent when Mica is on.
    pub fn bg() -> Hsla { pick_mica(0x161a20, 0xf4f6f9, 0.56, 0.62) }
    pub fn frame() -> Hsla { bg() }
    pub fn window() -> Hsla { pick_mica(0x1a1f26, 0xedf1f6, 0.48, 0.54) }
    pub fn sidebar() -> Hsla { window() }
    pub fn paper() -> Hsla { pick_mica(0x171b22, 0xf5f7fa, 0.72, 0.76) }
    pub fn panel() -> Hsla { pick_mica(0x222730, 0xffffff, 0.92, 0.94) }
    pub fn panel2() -> Hsla { pick(0x292f3b, 0xf7f9fc) }
    pub fn card() -> Hsla { pick_mica(0x222730, 0xffffff, 0.92, 0.94) }
    pub fn card_hover() -> Hsla { pick(0x282e39, 0xf9fbfd) }
    pub fn inset() -> Hsla { pick(0x1b2028, 0xeaf0f6) }
    pub fn pill_bg() -> Hsla { pick(0x282e3a, 0xeef2f7) }
    pub fn overlay() -> Hsla { pick(0x252b35, 0xffffff) }
    pub fn scrim() -> Hsla {
        if is_dark() {
            Hsla::from(rgb(0x05070a)).alpha(0.45)
        } else {
            Hsla::from(rgb(0x0f172a)).alpha(0.22)
        }
    }

    // Hairline borders: whisper-quiet separation (never heavy wireframes).
    pub fn border() -> Hsla {
        if is_dark() {
            Hsla::from(rgb(0xffffff)).alpha(0.08)
        } else {
            Hsla::from(rgb(0x0f172a)).alpha(0.075)
        }
    }
    pub fn border2() -> Hsla {
        if is_dark() {
            Hsla::from(rgb(0xffffff)).alpha(0.15)
        } else {
            Hsla::from(rgb(0x0f172a)).alpha(0.14)
        }
    }

    // Text roles: high contrast primary, crisp legible secondary/meta (WCAG AA >= 4.5:1).
    pub fn text() -> Hsla { pick(0xf0f3f7, 0x141b24) }
    pub fn muted() -> Hsla { pick(0xa8b3c2, 0x435061) }
    pub fn faint() -> Hsla { pick(0x8c98a8, 0x596678) }
    pub fn disabled_text() -> Hsla { pick(0x556070, 0x9aa5b4) }
    pub fn disabled_fill() -> Hsla { pick(0x20252e, 0xe8edf3) }

    // Interactive wash tokens (color-based, never whole-block opacity)
    pub fn wash_hover() -> Hsla {
        if is_dark() {
            Hsla::from(rgb(0xe8ecf2)).alpha(0.06)
        } else {
            Hsla::from(rgb(0x141b24)).alpha(0.05)
        }
    }
    pub fn wash_pressed() -> Hsla {
        if is_dark() {
            Hsla::from(rgb(0xe8ecf2)).alpha(0.09)
        } else {
            Hsla::from(rgb(0x141b24)).alpha(0.09)
        }
    }
    pub fn wash_selected() -> Hsla {
        accent().alpha(if is_dark() { 0.16 } else { 0.12 })
    }
    pub fn focus_ring() -> Hsla {
        accent().alpha(if is_dark() { 0.85 } else { 0.85 })
    }

    // Selection/focus/primary-action accent ONLY (never tints telemetry series)
    pub fn accent() -> Hsla {
        let idx = accent_idx();
        if idx == 4 {
            rgb(accent_hex_for(4, is_dark())).into()
        } else {
            let (_, d, _, l_ink) = ACCENTS[idx];
            pick(d, l_ink)
        }
    }
    pub fn accent_fill() -> Hsla {
        // Restrained fill for primary action buttons and active switches/slider tracks.
        if !is_dark() {
            return rgb(accent_hex_for(accent_idx(), false)).into();
        }
        match accent_idx() {
            1 => rgb(0x3d5a80).into(),
            2 => rgb(0x635584).into(),
            3 => rgb(0x8a6a3c).into(),
            4 => rgb(super::darken_hex(accent_hex_for(4, true), 0.65)).into(),
            5 => rgb(0x52614b).into(),
            _ => rgb(0x2b6b82).into(),
        }
    }
    pub fn accent_dim() -> Hsla {
        if is_dark() {
            accent().alpha(0.14)
        } else {
            accent().alpha(0.11)
        }
    }
    pub fn on_accent() -> Hsla { pick(0xffffff, 0xffffff) }
    pub fn dolby_icon_hex(dark: bool, active: bool) -> u32 {
        match (dark, active) {
            (true, true) => 0xe9edf3,
            (true, false) => 0xa9b3c2,
            (false, true) => 0x202833,
            (false, false) => 0x4d5a6c,
        }
    }
    pub fn dolby_icon(active: bool) -> Hsla {
        rgb(dolby_icon_hex(is_dark(), active)).into()
    }
    pub fn on_danger() -> Hsla { rgb(0xffffff).into() }
    #[allow(dead_code)]
    pub fn on_amber() -> Hsla { pick(0x0b0d10, 0xfaf7f2) }

    // Semantic status colors (used sparingly for real states/alerts)
    pub fn green() -> Hsla { pick(0x49ad73, 0x1e7a44) }
    pub fn amber() -> Hsla { pick(0xd99b3d, 0x96600b) }
    pub fn red() -> Hsla { pick(0xd95b55, 0xae322c) }
    pub fn violet() -> Hsla { pick(0x9b87d9, 0x624ea8) }
    // refined-v2 switch: ON = pale track #d7e6ee + dark thumb #26313d;
    // OFF = inset track + light thumb #c3ccd9. Track is NEUTRAL, not accent.
    pub fn switch_on_track() -> Hsla { pick(0xd7e6ee, 0x34495e) }
    pub fn switch_on_thumb() -> Hsla { pick(0x26313d, 0xf5f8fc) }
    pub fn switch_off_thumb() -> Hsla { pick(0xc3ccd9, 0x9aa5b3) }
    pub fn switch_off() -> Hsla { pick(0x343a44, 0x9aa5b3) }

    // Fixed metric identity colors (Argus spec, decoupled from selection accent):
    // CPU blue, Memory purple, Disk orange, Network green, GPU pink, Battery yellow-green.
    pub fn metric_cpu() -> Hsla { pick(0x5ba8f5, 0x2172c7) }
    pub fn metric_mem() -> Hsla { pick(0xa685f0, 0x7b4cc7) }
    pub fn metric_disk() -> Hsla { pick(0xe69a4c, 0xcf7219) }
    pub fn metric_net() -> Hsla { pick(0x4bc27f, 0x1e8a52) }
    pub fn metric_gpu() -> Hsla { pick(0xe478a4, 0xc24478) }
    pub fn metric_batt() -> Hsla { pick(0x98ca4b, 0x639120) }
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
    IS_MICA.store(settings::get_bool("mica", false), Ordering::Relaxed);
    let idx = (settings::get_u64("accent", 0) as usize).min(ACCENTS.len() - 1);
    ACCENT_IDX.store(idx, Ordering::Relaxed);
    if idx == 4 {
        SYSTEM_ACCENT_HEX.store(read_windows_accent(), Ordering::Relaxed);
    }
}

/// Synchronize Windows 11 DWM Mica backdrop & dark-mode attribute on the live HWND.
pub fn apply_window_backdrop(window: &mut gpui_kit::Window) {
    let mica = is_mica();
    let dark = is_dark();
    window.set_background_appearance(if mica {
        gpui_kit::WindowBackgroundAppearance::MicaBackdrop
    } else {
        gpui_kit::WindowBackgroundAppearance::Opaque
    });
    if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) {
        if let raw_window_handle::RawWindowHandle::Win32(h) = handle.as_raw() {
            let hwnd = h.hwnd.get() as *mut std::ffi::c_void;
            const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
            const DWMWA_SYSTEMBACKDROP_TYPE: u32 = 38;
            const DWMSBT_NONE: i32 = 1;
            const DWMSBT_MAINWINDOW: i32 = 2;
            #[link(name = "dwmapi")]
            extern "system" {
                fn DwmSetWindowAttribute(
                    hwnd: *mut std::ffi::c_void,
                    attr: u32,
                    val: *const std::ffi::c_void,
                    cb: u32,
                ) -> i32;
            }
            unsafe {
                let dark_val: i32 = if dark { 1 } else { 0 };
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_USE_IMMERSIVE_DARK_MODE,
                    &dark_val as *const i32 as *const std::ffi::c_void,
                    std::mem::size_of::<i32>() as u32,
                );
                let backdrop: i32 = if mica { DWMSBT_MAINWINDOW } else { DWMSBT_NONE };
                let _ = DwmSetWindowAttribute(
                    hwnd,
                    DWMWA_SYSTEMBACKDROP_TYPE,
                    &backdrop as *const i32 as *const std::ffi::c_void,
                    std::mem::size_of::<i32>() as u32,
                );
            }
        }
    }
}

pub fn apply_theme(cx: &mut App) {
    resolve_theme_from_settings();
    cx.set_reduce_motion(!settings::get_bool("anim", true));
    let mode = if is_dark() { ThemeMode::Dark } else { ThemeMode::Light };
    Theme::change(mode, None, cx);
    Theme::update(cx, |t| {
        let mut c = t.colors;
        c.background = tok::paper();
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
        c.selection = tok::wash_selected();
        c.switch = tok::switch_off();
        c.switch_thumb = if is_dark() { tok::text() } else { Hsla::from(rgb(0xf5f7fa)) };
        c.tab_bar = tok::inset();
        c.tab_bar_segmented = tok::inset();
        c.tab_foreground = tok::muted();
        c.tab_active = tok::panel2();
        c.tab_active_foreground = tok::text();
        c.sidebar = tok::sidebar();
        c.sidebar_foreground = tok::muted();
        c.sidebar_border = tok::border();
        c.sidebar_accent = tok::wash_selected();
        c.sidebar_accent_foreground = tok::accent();
        c.title_bar = tok::sidebar();
        c.title_bar_border = tok::border();
        c.popover = tok::overlay();
        c.popover_foreground = tok::text();
        c.list = tok::panel();
        c.list_active = tok::wash_selected();
        c.list_active_border = tok::accent();
        c.list_hover = tok::wash_hover();
        c.success = tok::green();
        c.warning = tok::amber();
        c.danger = tok::red();
        c.info = tok::accent();
        c.chart_1 = tok::metric_cpu();
        c.chart_2 = tok::metric_mem();
        c.chart_3 = tok::metric_disk();
        c.chart_4 = tok::metric_net();
        c.chart_5 = tok::metric_gpu();
        c.chart_grid = tok::border();
        // Scrollbars follow the neutral ramp (never kit defaults / accent hues).
        c.scrollbar = Hsla::from(rgb(0x000000)).alpha(0.0);
        c.scrollbar_thumb = if is_dark() {
            Hsla::from(rgb(0xf2f5f9)).alpha(0.14)
        } else {
            Hsla::from(rgb(0x1c242e)).alpha(0.22)
        };
        c.scrollbar_thumb_hover = if is_dark() {
            Hsla::from(rgb(0xf2f5f9)).alpha(0.26)
        } else {
            Hsla::from(rgb(0x1c242e)).alpha(0.36)
        };
        c.link = tok::accent();
        t.colors = c;
        t.font_family = "Segoe UI Variable Text".into();
        t.mono_font_family = "Cascadia Mono".into();
        t.font_size = px(fs::BODY);
        t.mono_font_size = px(fs::SUB);
        t.radius = px(radius::SM);
        t.radius_lg = px(radius::LG);
    });
    cx.refresh_windows();
}

#[cfg(test)]
mod token_guard_tests {
    use std::path::Path;

    fn collect_rs(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
        if let Ok(entries) = std::fs::read_dir(dir) {
            for entry in entries.flatten() {
                let p = entry.path();
                if p.is_dir() {
                    collect_rs(&p, out);
                } else if p.extension().and_then(|e| e.to_str()) == Some("rs") {
                    out.push(p);
                }
            }
        }
    }

    fn contrast_ratio(a: u32, b: u32) -> f32 {
        fn luminance(hex: u32) -> f32 {
            let channel = |shift: u32| {
                let v = ((hex >> shift) & 0xff) as f32 / 255.0;
                if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0)
        }
        let (hi, lo) = { let x = luminance(a); let y = luminance(b); (x.max(y), x.min(y)) };
        (hi + 0.05) / (lo + 0.05)
    }

    #[test]
    fn dolby_disc_ink_is_legible_when_enabled_or_disabled_in_both_themes() {
        for dark in [false, true] {
            let face = if dark { 0x2c333f } else { 0xedf0f5 };
            for active in [false, true] {
                let ink = super::tok::dolby_icon_hex(dark, active);
                assert!(contrast_ratio(ink, face) >= 4.5, "dark={dark}, active={active}, ink={ink:06x}");
            }
        }
    }

    #[test]
    fn persisted_accent_two_is_the_gray_purple_swatch() {
        assert_eq!(super::ACCENTS[2].0, "灰紫");
        assert_eq!(super::ACCENT_SWATCH_ORDER.iter().position(|idx| *idx == 2), Some(4));
    }

    #[test]
    fn mica_toggle_modifies_surface_translucency_and_restores() {
        use std::sync::atomic::Ordering;
        let prev_mica = super::is_mica();
        super::IS_MICA.store(false, Ordering::Relaxed);
        assert!(!super::is_mica());
        let opaque_bg_a = super::tok::bg().a;
        super::IS_MICA.store(true, Ordering::Relaxed);
        assert!(super::is_mica());
        let mica_bg_a = super::tok::bg().a;
        assert!(mica_bg_a < opaque_bg_a, "expected translucent bg when mica is enabled");
        super::IS_MICA.store(prev_mica, Ordering::Relaxed);
    }

    /// Every text node must declare an explicit line height.
    ///
    /// GPUI's default `line_height` is the golden ratio (1.618x the font
    /// size), so a 52px hero without an explicit height reserves an 84px
    /// line box. `items_center` then centres that phantom box instead of
    /// the glyphs, which pushes the optical centre off and — in the power
    /// page — overlapped the subtitle with the "77%" digits.
    #[test]
    fn every_text_node_declares_an_explicit_line_height() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("barq");
        let mut files = Vec::new();
        collect_rs(&root, &mut files);
        assert!(!files.is_empty(), "expected rust source files under src/barq");

        let mut violations = Vec::new();
        for path in files {
            let src = std::fs::read_to_string(&path).unwrap();
            let lines: Vec<&str> = src.lines().collect();
            for (idx, line) in lines.iter().enumerate() {
                if !line.contains(".text_size(px(") {
                    continue;
                }
                if line.contains(".line_height(") {
                    continue;
                }
                // Look ahead a few lines: the height may be set on the next
                // chained call of the same element.
                let window: String = lines[idx..(idx + 6).min(lines.len())].join(" ");
                let element = window.split(".child(").next().unwrap_or("");
                if element.contains(".line_height(") {
                    continue;
                }
                violations.push(format!(
                    "{}:{}: text node without explicit line_height: {}",
                    path.display(),
                    idx + 1,
                    line.trim()
                ));
            }
        }
        assert!(
            violations.is_empty(),
            "Vertical-centering guard violations:\n{}",
            violations.join("\n")
        );
    }

    #[test]
    fn no_raw_hex_colors_or_unicode_checks_outside_theme() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src").join("barq");
        let mut files = Vec::new();
        collect_rs(&root, &mut files);
        assert!(!files.is_empty(), "expected rust source files under src/barq");

        let mut violations = Vec::new();
        for path in files {
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("");
            if name == "theme.rs" {
                continue;
            }
            let src = std::fs::read_to_string(&path).unwrap();
            for (idx, line) in src.lines().enumerate() {
                let ln = idx + 1;
                if line.contains("rgb(0x") && !line.trim_start().starts_with("//") {
                    violations.push(format!("{}:{ln}: raw rgb(0x...) literal", path.display()));
                }
                if line.contains('✓') && !line.trim_start().starts_with("//") {
                    violations.push(format!("{}:{ln}: raw Unicode check glyph", path.display()));
                }
                if line.contains("with_animation") {
                    let window: String = src.lines().skip(idx).take(8).collect::<Vec<_>>().join(" ");
                    if window.contains(".mt(px(") || window.contains(".mr(px(") || window.contains(".ml(px(") {
                        violations.push(format!("{}:{ln}: layout-thrashing margin inside with_animation", path.display()));
                    }
                }
            }
        }
        assert!(
            violations.is_empty(),
            "Design-token guard violations:\n{}",
            violations.join("\n")
        );
    }
}
