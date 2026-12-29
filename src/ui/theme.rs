//! Design tokens (DESIGN-final v2.8). Dark is the reference palette; light is
//! a muted grey-blue ramp (no glare). Accent is user-selectable; system theme
//! follows HKCU Personalize. All colors resolve once per change, never per
//! frame.
use crate::settings;
use eframe::egui::{self, Color32, FontId, Stroke, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::RwLock;

#[derive(Clone, Copy)]
pub struct Tokens {
    pub bg: Color32,
    pub window: Color32,
    pub surface: Color32, // panel
    pub panel2: Color32,
    pub inset: Color32,
    pub sidebar: Color32,
    pub hover: Color32,
    pub border: Color32,
    pub border2: Color32,
    pub text: Color32,
    pub text2: Color32, // muted role
    pub muted: Color32, // faint role
    pub accent: Color32,
    pub accent_ink: Color32, // accent usable as text on surfaces
    pub accent_soft: Color32,
    pub track: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub err: Color32,
    pub violet: Color32,
    pub mon_cpu: Color32,
    pub mon_mem: Color32,
    pub mon_disk: Color32,
    pub mon_gpu: Color32,
    pub spark_a: u8,
}

const fn rgb(r: u8, g: u8, b: u8) -> Color32 {
    Color32::from_rgb(r, g, b)
}

/// Spec dark palette (v2 tokens).
const DARK: Tokens = Tokens {
    bg: rgb(0x0b, 0x0d, 0x10),
    window: rgb(0x12, 0x15, 0x1a),
    surface: rgb(0x17, 0x1b, 0x21),
    panel2: rgb(0x1c, 0x21, 0x2a),
    inset: rgb(0x0e, 0x11, 0x16),
    sidebar: rgb(0x12, 0x15, 0x1a),
    hover: rgb(0x1c, 0x21, 0x2a),
    border: rgb(0x26, 0x2d, 0x38),
    border2: rgb(0x32, 0x3b, 0x49),
    text: rgb(0xe8, 0xec, 0xf2),
    text2: rgb(0x98, 0xa2, 0xb3),
    muted: rgb(0x66, 0x70, 0x7f),
    accent: rgb(0x4c, 0xc2, 0xff),
    accent_ink: rgb(0x4c, 0xc2, 0xff),
    accent_soft: rgb(0x17, 0x39, 0x4d),
    track: rgb(0x32, 0x3b, 0x49),
    ok: rgb(0x3f, 0xb9, 0x6f),
    warn: rgb(0xe8, 0xa3, 0x3d),
    err: rgb(0xe5, 0x53, 0x4b),
    violet: rgb(0xb0, 0x83, 0xf0),
    mon_cpu: rgb(0x4c, 0xc2, 0xff),
    mon_mem: rgb(0xe8, 0xa3, 0x3d),
    mon_disk: rgb(0xe8, 0xa3, 0x3d),
    mon_gpu: rgb(0xb0, 0x83, 0xf0),
    spark_a: 70,
};

/// Light: muted grey-blue, deliberately dimmed (spec: 非亮白).
const LIGHT: Tokens = Tokens {
    bg: rgb(0xc9, 0xcf, 0xd8),
    window: rgb(0xd6, 0xdb, 0xe3),
    surface: rgb(0xdf, 0xe3, 0xea),
    panel2: rgb(0xe7, 0xea, 0xf0),
    inset: rgb(0xc2, 0xc9, 0xd3),
    sidebar: rgb(0xd2, 0xd8, 0xe0),
    hover: rgb(0xe7, 0xea, 0xf0),
    border: rgb(0xb2, 0xba, 0xc6),
    border2: rgb(0x9c, 0xa6, 0xb4),
    text: rgb(0x1c, 0x24, 0x2e),
    text2: rgb(0x47, 0x52, 0x61),
    muted: rgb(0x67, 0x72, 0x82),
    accent: rgb(0x1f, 0x7f, 0xb8),
    accent_ink: rgb(0x14, 0x63, 0x94),
    accent_soft: rgb(0xc2, 0xd8, 0xe8),
    track: rgb(0x9c, 0xa6, 0xb4),
    ok: rgb(0x1e, 0x7d, 0x43),
    warn: rgb(0x9a, 0x62, 0x06),
    err: rgb(0xb3, 0x2d, 0x26),
    violet: rgb(0x7a, 0x4f, 0xc4),
    mon_cpu: rgb(0x14, 0x63, 0x94),
    mon_mem: rgb(0x9a, 0x62, 0x06),
    mon_disk: rgb(0x9a, 0x62, 0x06),
    mon_gpu: rgb(0x7a, 0x4f, 0xc4),
    spark_a: 56,
};

/// (label, dark accent, light accent, light accent-ink)
pub const ACCENTS: [(&str, Color32, Color32, Color32); 4] = [
    ("蓝", rgb(0x4c, 0xc2, 0xff), rgb(0x1f, 0x7f, 0xb8), rgb(0x14, 0x63, 0x94)),
    ("绿", rgb(0x3f, 0xb9, 0x6f), rgb(0x1e, 0x7d, 0x43), rgb(0x17, 0x66, 0x36)),
    ("紫", rgb(0xb0, 0x83, 0xf0), rgb(0x7a, 0x4f, 0xc4), rgb(0x63, 0x3d, 0xa6)),
    ("橙", rgb(0xe8, 0xa3, 0x3d), rgb(0xb0, 0x6e, 0x0a), rgb(0x8f, 0x58, 0x06)),
];

static CURRENT: RwLock<Tokens> = RwLock::new(DARK);
static IS_DARK: AtomicBool = AtomicBool::new(true);
static ANIM: AtomicBool = AtomicBool::new(true);

pub fn t() -> Tokens {
    *CURRENT.read().unwrap_or_else(|e| e.into_inner())
}
pub fn is_dark() -> bool {
    IS_DARK.load(Ordering::Relaxed)
}
pub fn anim() -> bool {
    ANIM.load(Ordering::Relaxed)
}

fn mix(a: Color32, b: Color32, f: f32) -> Color32 {
    let l = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * f).round() as u8;
    Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
}

/// HKCU Personalize: AppsUseLightTheme (0 = dark apps).
fn system_dark() -> bool {
    unsafe {
        let mut key: crate::ffi::HANDLE = std::ptr::null_mut();
        let sub = crate::ffi::wide(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
        if crate::ffi::RegOpenKeyExW(
            HKEY_CURRENT_USER,
            sub.as_ptr(),
            0,
            crate::ffi::KEY_READ,
            &mut key,
        ) != 0
        {
            return true;
        }
        let mut ty = 0u32;
        let mut data = 1u32;
        let mut size = 4u32;
        let name = crate::ffi::wide("AppsUseLightTheme");
        let r = crate::ffi::RegQueryValueExW(
            key,
            name.as_ptr(),
            std::ptr::null_mut(),
            &mut ty,
            &mut data as *mut u32 as *mut u8,
            &mut size,
        );
        crate::ffi::RegCloseKey(key);
        r == 0 && ty == 4 && data == 0
    }
}

const HKEY_CURRENT_USER: crate::ffi::HANDLE = 0x8000_0001isize as crate::ffi::HANDLE;

/// System "show animations" accessibility setting (SPI_GETCLIENTAREAANIMATION).
fn system_anim() -> bool {
    #[link(name = "user32")]
    extern "system" {
        fn SystemParametersInfoW(action: u32, param: u32, pv: *mut i32, winini: u32) -> i32;
    }
    let mut on: i32 = 1;
    unsafe {
        SystemParametersInfoW(0x1042, 0, &mut on, 0);
    }
    on != 0
}

pub fn accent_index() -> usize {
    settings::get_u64("accent", 0).min(3) as usize
}

/// Recompute the token table from settings + system state. Returns whether
/// the resolved dark/light state changed (caller re-applies egui style).
pub fn rebuild() -> bool {
    let choice = settings::get("theme").unwrap_or_else(|| "dark".into());
    let dark = match choice.as_str() {
        "light" => false,
        "system" => system_dark(),
        _ => true,
    };
    let changed = IS_DARK.swap(dark, Ordering::Relaxed) != dark;
    let mut tk = if dark { DARK } else { LIGHT };
    let ai = accent_index();
    let (_, da, la, li) = ACCENTS[ai];
    if ai != 0 {
        if dark {
            tk.accent = da;
            tk.accent_ink = da;
            tk.accent_soft = mix(tk.surface, da, 0.24);
        } else {
            tk.accent = la;
            tk.accent_ink = li;
            tk.accent_soft = mix(tk.surface, la, 0.18);
        }
        tk.mon_cpu = tk.accent_ink;
    }
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = tk;
    ANIM.store(settings::get_bool("anim", true) && system_anim(), Ordering::Relaxed);
    changed
}

/// Sampler-side poll: only re-resolves when theme == system (cheap reg read).
pub fn poll_system(ctx: &egui::Context) {
    if settings::get("theme").as_deref() == Some("system") && rebuild() {
        apply_style(ctx);
        ctx.request_repaint();
    }
}

pub fn init(ctx: &egui::Context) {
    rebuild();
    setup_fonts(ctx);
    apply_style(ctx);
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(b) = std::fs::read(r"C:\Windows\Fonts\msyh.ttc") {
        fonts.font_data.insert("msyh".into(), egui::FontData::from_owned(b).into());
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "msyh".into());
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("msyh".into());
    }
    if let Ok(b) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts.font_data.insert("consolas".into(), egui::FontData::from_owned(b).into());
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, "consolas".into());
    }
    if let Ok(b) = std::fs::read(r"C:\Windows\Fonts\CascadiaMono.ttf") {
        fonts.font_data.insert("cascadia".into(), egui::FontData::from_owned(b).into());
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .insert(0, "cascadia".into());
    }
    ctx.set_fonts(fonts);
}

pub fn apply_style(ctx: &egui::Context) {
    let tk = t();
    let mut style = (*ctx.style()).clone();
    let mut v = if is_dark() { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.window_fill = tk.window;
    v.panel_fill = tk.window;
    v.extreme_bg_color = tk.inset;
    v.faint_bg_color = tk.inset;
    v.override_text_color = Some(tk.text);
    v.widgets.noninteractive.bg_fill = tk.surface;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, tk.text2);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, tk.border);
    v.widgets.inactive.bg_fill = tk.surface;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, tk.text);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, tk.border);
    v.widgets.hovered.bg_fill = tk.hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, tk.border2);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, tk.text);
    v.widgets.active.bg_fill = tk.accent_soft;
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, tk.accent_ink);
    v.widgets.active.bg_stroke = Stroke::new(1.0_f32, tk.accent);
    v.widgets.open.bg_fill = tk.panel2;
    v.widgets.open.bg_stroke = Stroke::new(1.0_f32, tk.border2);
    v.selection.bg_fill = mix(tk.accent, tk.window, 0.55);
    v.selection.stroke = Stroke::new(1.0_f32, tk.text);
    v.window_corner_radius = egui::CornerRadius::same(12);
    v.menu_corner_radius = egui::CornerRadius::same(10);
    style.visuals = v;
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.spacing.menu_margin = egui::Margin::same(6);
    style.text_styles = [
        (egui::TextStyle::Heading, FontId::new(19.0, egui::FontFamily::Proportional)),
        (egui::TextStyle::Body, FontId::new(14.0, egui::FontFamily::Proportional)),
        (egui::TextStyle::Button, FontId::new(13.5, egui::FontFamily::Proportional)),
        (egui::TextStyle::Small, FontId::new(12.0, egui::FontFamily::Proportional)),
        (egui::TextStyle::Monospace, FontId::new(12.5, egui::FontFamily::Monospace)),
    ]
    .into();
    ctx.set_style(style);
}