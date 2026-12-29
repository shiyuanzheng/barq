//! egui UI: grouped sidebar + overview cards + 10 feature pages, 2s hardware
//! sampler thread, toasts instead of MessageBoxW. Win32 tray lives in tray.rs.
use crate::{clean, energy, flip, its, media, net, saver, settings, tray};
use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, Vec2};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use tray::pages::*;

// ---------- tokens (Brief v4: full light + dark tables) ----------
pub struct Tokens {
    pub bg: Color32,
    pub surface: Color32,
    pub sidebar: Color32,
    pub hover: Color32,
    pub border: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub muted: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub track: Color32,
    pub ok: Color32,
    pub warn: Color32,
    pub err: Color32,
    pub mon_cpu: Color32,
    pub mon_mem: Color32,
    pub mon_disk: Color32,
    pub mon_gpu: Color32,
    pub spark_a: u8,
}

const LIGHT: Tokens = Tokens {
    bg: Color32::from_rgb(0xF4, 0xF6, 0xF9),
    surface: Color32::from_rgb(0xFF, 0xFF, 0xFF),
    sidebar: Color32::from_rgb(0xEE, 0xF1, 0xF5),
    hover: Color32::from_rgb(0xEC, 0xF0, 0xF4),
    border: Color32::from_rgb(0xE1, 0xE6, 0xED),
    text: Color32::from_rgb(0x1B, 0x23, 0x2C),
    text2: Color32::from_rgb(0x5A, 0x66, 0x72),
    muted: Color32::from_rgb(0x8B, 0x95, 0xA1),
    accent: Color32::from_rgb(0x25, 0x63, 0xEB),
    accent_soft: Color32::from_rgb(0xEA, 0xF0, 0xFE),
    track: Color32::from_rgb(0xCB, 0xD3, 0xDD),
    ok: Color32::from_rgb(0x2E, 0x9E, 0x45),
    warn: Color32::from_rgb(0xC7, 0x7A, 0x00),
    err: Color32::from_rgb(0xD6, 0x3A, 0x34),
    mon_cpu: Color32::from_rgb(0x0E, 0x74, 0x90),
    mon_mem: Color32::from_rgb(0x7C, 0x3A, 0xED),
    mon_disk: Color32::from_rgb(0xB4, 0x53, 0x09),
    mon_gpu: Color32::from_rgb(0xC2, 0x18, 0x5B),
    spark_a: 64,
};

const DARK: Tokens = Tokens {
    bg: Color32::from_rgb(0x17, 0x18, 0x1C),
    surface: Color32::from_rgb(0x1F, 0x21, 0x26),
    sidebar: Color32::from_rgb(0x1A, 0x1C, 0x21),
    hover: Color32::from_rgb(0x26, 0x2A, 0x31),
    border: Color32::from_rgb(0x2A, 0x2F, 0x37),
    text: Color32::from_rgb(0xE8, 0xEA, 0xEE),
    text2: Color32::from_rgb(0xA8, 0xAF, 0xBA),
    muted: Color32::from_rgb(0x7C, 0x84, 0x92),
    accent: Color32::from_rgb(0x5B, 0x9B, 0xFF),
    accent_soft: Color32::from_rgb(0x22, 0x30, 0x44),
    track: Color32::from_rgb(0x3A, 0x41, 0x4B),
    ok: Color32::from_rgb(0x3F, 0xB9, 0x50),
    warn: Color32::from_rgb(0xF0, 0xA0, 0x30),
    err: Color32::from_rgb(0xF8, 0x51, 0x4B),
    mon_cpu: Color32::from_rgb(0x2B, 0xC0, 0xD4),
    mon_mem: Color32::from_rgb(0xB1, 0x8C, 0xFF),
    mon_disk: Color32::from_rgb(0xE9, 0xA2, 0x3B),
    mon_gpu: Color32::from_rgb(0xF0, 0x62, 0x92),
    spark_a: 90,
};

static THEME_DARK: AtomicBool = AtomicBool::new(true);

/// Window visibility for the sampler: false while hidden to the tray or
/// minimized. The tray wake path (show_main) requests a repaint, and winit
/// delivers events on restore, so update() always runs to set this back.
static VISIBLE: AtomicBool = AtomicBool::new(true);
/// Wakes the sampler immediately when the window becomes visible again
/// (notified under the mutex so no wakeup is lost against wait_timeout).
static VIS_WAKE: (Mutex<()>, std::sync::Condvar) = (Mutex::new(()), std::sync::Condvar::new());

fn notify_visible() {
    let _g = VIS_WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
    VIS_WAKE.1.notify_one();
}

fn t() -> &'static Tokens {
    if THEME_DARK.load(Ordering::Relaxed) { &DARK } else { &LIGHT }
}
// ---------- snapshot ----------
#[derive(Clone)]
struct Snapshot {
    perf: &'static str,
    usb: String,
    charge: String,
    battery: Option<u8>,
    on_battery: bool,
    saver_on: bool,
    saver_mode: String,
    plan: String,
    net_monitor: bool,
    repair_count: u64,
    dolby_avail: bool,
    dolby_on: bool,
    dolby_profile: String,
    dolby_profiles: Vec<String>,
    vsr_avail: bool,
    denoise_on: bool,
    flip: Option<bool>,
    mon: crate::monitor::MonState,
}

fn vsr_cached() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(media::vsr_available)
}
fn dolby_avail_cached() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(media::dolby_available)
}

fn collect(read_flip: bool, drv: &mut Option<energy::Energy>) -> Snapshot {
    // Keep the EnergyDrv handle open across ticks instead of CreateFile every
    // 2s; drop it on read failure so the next collect reopens.
    if drv.is_none() {
        *drv = energy::Energy::open().ok();
    }
    let usb = drv.as_ref().and_then(|en| en.usb_mode().ok());
    let charge = drv.as_ref().and_then(|en| en.charge_mode().ok());
    if usb.is_none() || charge.is_none() {
        *drv = None;
    }
    let dolby_avail = dolby_avail_cached();
    Snapshot {
        perf: its::read_mode(),
        usb: usb.unwrap_or("?").to_string(),
        charge: charge.unwrap_or("?").to_string(),
        battery: saver::battery_percent(),
        on_battery: saver::on_battery(),
        saver_on: settings::get_bool("saver_on", false),
        saver_mode: settings::get("saver_mode").unwrap_or_else(|| "balanced".into()),
        plan: String::new(),
        net_monitor: net::monitor_on(),
        repair_count: net::repair_count(),
        dolby_avail,
        dolby_on: media::dolby_enabled(),
        dolby_profile: media::dolby_profile(),
        dolby_profiles: if dolby_avail { media::dolby_profiles() } else { Vec::new() },
        vsr_avail: vsr_cached(),
        denoise_on: media::denoise_enabled(),
        flip: if read_flip { flip::read().ok() } else { None },
        mon: Default::default(),
    }
}

/// Sampler-thread-owned EnergyDrv handle. The raw HANDLE is only ever used
/// and dropped on the sampler thread (opened here or handed over once from
/// App::new before the thread starts), so moving it across threads is sound.
struct DrvHandle(energy::Energy);
unsafe impl Send for DrvHandle {}

fn spawn_sampler(ctx: egui::Context, snap: Arc<Mutex<Snapshot>>, drv: Option<energy::Energy>) {
    let mut drv = drv.map(DrvHandle);
    std::thread::spawn(move || {
        let mut tick = 0u64;
        let mut was_visible = true;
        loop {
            let visible = VISIBLE.load(Ordering::Relaxed);
            if !visible {
                // Hidden to tray / minimized: no collect, no repaint; keep the
                // history alive at a slow 20s cadence (idle power savings).
                // A visibility notification wakes us immediately for a fresh
                // collect when the window is shown again.
                was_visible = false;
                let (lock, cv) = &VIS_WAKE;
                let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
                while !VISIBLE.load(Ordering::Relaxed) {
                    let (g2, timeout) = cv.wait_timeout(g, Duration::from_secs(20))
                        .unwrap_or_else(|e| e.into_inner());
                    g = g2;
                    if timeout.timed_out() && !VISIBLE.load(Ordering::Relaxed) {
                        crate::monitor::sample();
                    }
                }
                continue;
            }
            crate::monitor::sample();
            let fresh = !was_visible;
            was_visible = true;
            if fresh || tick % 2 == 0 {
                let read_flip = fresh || tick == 0 || tray::PAGE.load(Ordering::Relaxed) == FLIP;
                let mut inner = drv.take().map(|d| d.0);
                let mut s = collect(read_flip, &mut inner);
                drv = inner.map(DrvHandle);
                if !read_flip {
                    s.flip = snap.lock().unwrap_or_else(|e| e.into_inner()).flip;
                }
                // powercfg subprocess is expensive: refresh the plan at most
                // once per minute (and right after the window is shown).
                if fresh || tick % 60 == 0 {
                    s.plan = saver::current_plan();
                } else {
                    s.plan = snap.lock().unwrap_or_else(|e| e.into_inner()).plan.clone();
                }
                s.mon = crate::monitor::snapshot();
                *snap.lock().unwrap_or_else(|e| e.into_inner()) = s;
            } else {
                snap.lock().unwrap_or_else(|e| e.into_inner()).mon = crate::monitor::snapshot();
            }
            ctx.request_repaint();
            tick += 1;
            std::thread::sleep(Duration::from_secs(1));
        }
    });
}

// ---------- slow-state (bg results + toasts) ----------
#[derive(Clone)]
struct Toast {
    msg: String,
    err: bool,
    at: Instant,
}
#[derive(Clone, Default)]
struct Slow {
    diag: Option<Vec<(&'static str, String, bool)>>,
    diag_running: bool,
    speed: Option<String>,
    speed_running: bool,
    busy: Option<String>,
    busy_at: Option<Instant>,
    toasts: Vec<Toast>,
}

fn toast(slow: &mut Slow, msg: impl Into<String>, err: bool) {
    slow.toasts.push(Toast { msg: msg.into(), err, at: Instant::now() });
}

/// Busy-slot watchdog: a bg thread that panics while holding the slot would
/// leave every write button disabled forever. Claims older than this are
/// treated as abandoned and may be re-claimed. All real operations finish
/// well within it (longest chain: dolby stop/edit/start ≈ 16s).
const BUSY_MAX: Duration = Duration::from_secs(60);

/// Expire an abandoned busy claim (caller holds the lock).
fn expire_busy(g: &mut Slow) {
    if let Some(at) = g.busy_at {
        if at.elapsed() >= BUSY_MAX {
            g.busy = None;
            g.busy_at = None;
        }
    }
}

/// Atomically claim the global busy slot: rejects the action when another
/// write operation is still in flight (no interleaved IOCTL/service sequences).
fn claim_busy(slow: &Arc<Mutex<Slow>>, msg: &str) -> bool {
    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
    expire_busy(&mut g);
    if g.busy.is_some() {
        return false;
    }
    g.busy = Some(msg.into());
    g.busy_at = Some(Instant::now());
    true
}

fn release_busy(slow: &Arc<Mutex<Slow>>) {
    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
    g.busy = None;
    g.busy_at = None;
}

fn is_busy(slow: &Arc<Mutex<Slow>>) -> bool {
    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
    expire_busy(&mut g);
    g.busy.is_some()
}

// ---------- labels ----------
fn page_name(p: usize) -> &'static str {
    match p {
        OVERVIEW => "概览",
        PERF => "性能切换",
        SAVER => "智能续航",
        NETREPAIR => "断网恢复",
        NETDIAG => "网络诊断",
        CHARGE => "充电设置",
        FLIP => "开盖开机",
        DOLBY => "杜比音效",
        VSR => "超级分辨率",
        DENOISE => "扬声器降噪",
        _ => "空间清理",
    }
}
fn mode_cn(m: &str) -> &'static str {
    match m {
        "intelligent" => "智能模式",
        "saving" => "节能模式",
        "performance" => "野兽模式",
        "geek" => "极速模式",
        _ => "未知",
    }
}
fn charge_cn(m: &str) -> &'static str {
    match m {
        "conservation" => "养护模式",
        "normal" => "常规模式",
        "rapid" => "智能快充",
        _ => "未知",
    }
}
fn profile_cn(p: &str) -> &'static str {
    match p {
        "movie" => "影院",
        "music" => "音乐",
        "game" => "游戏",
        "personalize" => "个性化",
        "auto" => "自动",
        "voice" => "语音",
        "custom" => "定制模式",
        _ => "未知",
    }
}
fn usb_cn(m: &str) -> &'static str {
    match m {
        "off" => "关闭",
        "sleep" => "睡眠时供电",
        "always" => "始终供电",
        _ => "未知",
    }
}
fn page_sub(snap: &Snapshot, p: usize) -> String {
    match p {
        OVERVIEW => "设备状态一览".into(),
        PERF => mode_cn(snap.perf).into(),
        SAVER => {
            if snap.saver_on {
                if snap.saver_mode == "extreme" { "极致续航".into() } else { "智能均衡".into() }
            } else {
                "关".into()
            }
        }
        NETREPAIR => if snap.net_monitor { "开".into() } else { "关".into() },
        NETDIAG => "7 项检测".into(),
        CHARGE => charge_cn(&snap.charge).into(),
        FLIP => match snap.flip {
            Some(true) => "开".into(),
            Some(false) => "关".into(),
            None => "需提权".into(),
        },
        DOLBY => {
            if !snap.dolby_avail {
                "本机无杜比".into()
            } else if snap.dolby_on {
                profile_cn(&snap.dolby_profile).into()
            } else {
                "关".into()
            }
        }
        VSR => if snap.vsr_avail { "Intel 显卡".into() } else { "本机不支持".into() },
        DENOISE => if snap.denoise_on { "开".into() } else { "关".into() },
        _ => "临时文件".into(),
    }
}

fn is_admin() -> bool {
    // Admin status is fixed for the process lifetime (token never changes).
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(crate::is_admin)
}

/// GUI elevation: relaunch as admin with "tray". On failure (UAC declined,
/// missing exe path) surface a toast instead of silently exiting.
fn elevate(slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    match crate::elevate(&["tray".to_string()]) {
        Ok(()) => {
            // Tear this process down BEFORE exiting so the new elevated
            // instance never sees a dying-but-alive tray window (N2):
            // hide the viewport, destroy the tray icon window (WM_DESTROY
            // removes the icon and quits its message loop), give the window
            // procedure a moment to run, then exit.
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            crate::shutdown_tray_window();
            std::thread::sleep(Duration::from_millis(150));
            std::process::exit(0);
        }
        Err(e) => {
            toast(&mut slow.lock().unwrap_or_else(|e| e.into_inner()), format!("提权失败：{e}"), true);
            ctx.request_repaint();
        }
    }
}

fn need_admin(slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) -> bool {
    if is_admin() {
        return true;
    }
    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
    toast(&mut g, "需要管理员权限，请先提权", true);
    drop(g);
    ctx.request_repaint();
    false
}

// ---------- app ----------
struct App {
    snap: Arc<Mutex<Snapshot>>,
    slow: Arc<Mutex<Slow>>,
}

pub fn run() {
    std::panic::set_hook(Box::new(|info| {
        let t = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let line = format!("[epoch={t}] {info}");
        eprintln!("{line}");
        if let Ok(mut f) = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(std::env::temp_dir().join("thinkbook-lite-panic.log"))
        {
            use std::io::Write;
            let _ = writeln!(f, "{line}");
        }
    }));
    net::set_repair_count(settings::get_u64("net_repair_count", 0));
    net::start_monitor(settings::get_bool("net_monitor", true));
    // Elevate race: the previous process exits right after launching the
    // elevated one, so the single-instance mutex may still be held for a
    // moment — probe with short retries before deciding.
    crate::wait_single_instance();
    if tray::instance_running() {
        return;
    }
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("ThinkBook Lite")
            .with_inner_size([1020.0, 700.0])
            .with_min_inner_size([860.0, 600.0]),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "ThinkBook Lite",
        options,
        Box::new(|cc| {
            Ok(Box::new(App::new(cc)) as Box<dyn eframe::App>)
        }),
    ) {
        eprintln!("thinkbook-lite: eframe failed: {e}");
    }
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        if settings::get("theme").as_deref() == Some("light") {
            THEME_DARK.store(false, Ordering::Relaxed);
        }
        setup_fonts(&cc.egui_ctx);
        setup_style(&cc.egui_ctx);
        let mut drv = None;
        let snap = Arc::new(Mutex::new(collect(true, &mut drv)));
        spawn_sampler(cc.egui_ctx.clone(), snap.clone(), drv);
        tray::spawn(cc.egui_ctx.clone());
        let slow = Arc::new(Mutex::new(Slow::default()));
        // Temporary test hook (#114): TBLITE_AUTO_SENSOR=1 skips the modal and
        // runs the full enable chain on a background thread at startup.
        if std::env::var("TBLITE_AUTO_SENSOR").as_deref() == Ok("1") {
            eprintln!("[sensor] TBLITE_AUTO_SENSOR=1: auto-enabling sensor");
            sensor_enable_flow(&cc.egui_ctx, &slow);
        }
        App { snap, slow }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Any pass means the window is shown (tray wake / winit restore both
        // repaint); minimized windows keep the sampler in slow mode.
        let minimized = ctx.input(|i| i.viewport().minimized.unwrap_or(false));
        let was_visible = VISIBLE.swap(!minimized, Ordering::Relaxed);
        if !was_visible && !minimized {
            notify_visible();
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            VISIBLE.store(false, Ordering::Relaxed);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        }

        let page = tray::PAGE.load(Ordering::Relaxed);
        let snap = self.snap.lock().unwrap_or_else(|e| e.into_inner()).clone();
        let slow = self.slow.clone();
        sidebar(ctx, page, &slow);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(t().bg).inner_margin(egui::Margin::same(20)))
            .show(ctx, |ui| {
                egui::TopBottomPanel::bottom("footer")
                    .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(0, 6)))
                    .show_inside(ui, |ui| {
                        ui.separator();
                        ui.label(
                            egui::RichText::new(footer_text())
                                .text_style(egui::TextStyle::Small)
                                .color(t().muted),
                        );
                    });
                egui::ScrollArea::vertical().show(ui, |ui| match page {
                    OVERVIEW => page_overview(ui, &snap),
                    PERF => page_perf(ui, &snap, &slow, ctx),
                    SAVER => page_saver(ui, &snap, &slow, ctx),
                    NETREPAIR => page_netrepair(ui, &snap, &slow, ctx),
                    NETDIAG => page_netdiag(ui, &snap, &slow, ctx),
                    CHARGE => page_charge(ui, &snap, &slow, ctx),
                    FLIP => page_flip(ui, &snap, &slow, ctx),
                    DOLBY => page_dolby(ui, &snap, &slow, ctx),
                    VSR => page_vsr(ui, &snap, &slow, ctx),
                    DENOISE => page_denoise(ui, &snap, &slow, ctx),
                    _ => page_clean(ui, &snap, &slow, ctx),
                });
            });
        while let Some(ev) = crate::monitor::take_sensor_event() {
            eprintln!("[sensor] event: {ev}");
            let mut g = self.slow.lock().unwrap_or_else(|e| e.into_inner());
            toast(&mut g, ev, true);
        }
        draw_toasts(ctx, &self.slow);
        draw_sensor_modal(ctx, &self.slow);
    }

}

fn footer_text() -> &'static str {
    if is_admin() {
        "管理员模式 · 全部功能可用"
    } else {
        "普通模式 · 写操作需提权"
    }
}

// ---------- fonts & style ----------
fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    if let Ok(b) = std::fs::read(r"C:\Windows\Fonts\msyh.ttc") {
        fonts.font_data.insert("msyh".into(), egui::FontData::from_owned(b).into());
        fonts.families.entry(egui::FontFamily::Proportional).or_default().insert(0, "msyh".into());
        fonts.families.entry(egui::FontFamily::Monospace).or_default().push("msyh".into());
    }
    if let Ok(b) = std::fs::read(r"C:\Windows\Fonts\consola.ttf") {
        fonts.font_data.insert("consolas".into(), egui::FontData::from_owned(b).into());
        fonts.families.entry(egui::FontFamily::Monospace).or_default().insert(0, "consolas".into());
    }
    ctx.set_fonts(fonts);
}

fn setup_style(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.visuals = if THEME_DARK.load(Ordering::Relaxed) {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };
    let v = &mut style.visuals;
    v.window_fill = t().surface;
    v.panel_fill = t().surface;
    v.extreme_bg_color = t().bg;
    v.faint_bg_color = t().accent_soft;
    v.widgets.noninteractive.bg_fill = t().surface;
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, t().text2);
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, t().border);
    v.widgets.inactive.bg_fill = t().surface;
    v.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, t().text);
    v.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, t().border);
    v.widgets.hovered.bg_fill = t().hover;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, t().border);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0_f32, t().text);
    v.widgets.active.bg_fill = t().accent_soft;
    v.widgets.active.fg_stroke = Stroke::new(1.0_f32, t().accent);
    v.selection.bg_fill = t().accent;
    v.selection.stroke = Stroke::new(1.0_f32, t().surface);
    style.spacing.item_spacing = Vec2::new(8.0, 8.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    style.text_styles = [
        (egui::TextStyle::Heading, FontId::new(20.0, egui::FontFamily::Proportional)),
        (egui::TextStyle::Body, FontId::new(14.0, egui::FontFamily::Proportional)),
        (egui::TextStyle::Button, FontId::new(14.0, egui::FontFamily::Proportional)),
        (egui::TextStyle::Small, FontId::new(12.0, egui::FontFamily::Proportional)),
        (egui::TextStyle::Monospace, FontId::new(13.0, egui::FontFamily::Monospace)),
    ]
    .into();
    ctx.set_style(style);
}

// ---------- widgets ----------
fn nav_row(ui: &mut egui::Ui, label: &str, selected: bool, id: usize) -> bool {
    let avail = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(avail, 32.0), Sense::hover());
    let resp = ui.interact(rect, egui::Id::new(("nav", id)), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(rect, 6, t().accent_soft);
        p.rect_filled(
            Rect::from_min_size(rect.left_top() + Vec2::new(0.0, 4.0), Vec2::new(3.0, 24.0)),
            2,
            t().accent,
        );
    } else if resp.hovered() {
        p.rect_filled(rect, 6, t().hover);
    }
    p.text(
        Pos2::new(rect.left() + 14.0, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        egui::TextStyle::Body.resolve(ui.style()),
        if selected { t().accent } else { t().text },
    );
    resp.clicked()
}

fn sidebar(ctx: &egui::Context, page: usize, slow: &Arc<Mutex<Slow>>) {
    egui::SidePanel::left("sidebar")
        .exact_width(240.0)
        .resizable(false)
        .frame(egui::Frame::new().fill(t().sidebar).inner_margin(egui::Margin::same(12)))
        .show(ctx, |ui| {
            egui::TopBottomPanel::bottom("side_admin")
                .frame(egui::Frame::new().inner_margin(egui::Margin::same(0)))
                .show_inside(ui, |ui| {
                    ui.separator();
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        theme_toggle(ui, ctx);
                        if is_admin() {
                            ui.label(
                                egui::RichText::new(ADMIN_NOTE)
                                    .text_style(egui::TextStyle::Small)
                                    .color(t().muted),
                            );
                        } else {
                            if btn(ui, ELEVATE_LABEL, false, true).clicked() {
                                elevate(slow, ctx);
                            }
                        }
                    });
                    ui.add_space(4.0);
                });
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 9.0, t().accent);
                ui.label(
                    egui::RichText::new("ThinkBook Lite")
                        .text_style(egui::TextStyle::Body)
                        .strong()
                        .color(t().text),
                );
            });
            ui.add_space(16.0);
            egui::ScrollArea::vertical().show(ui, |ui| {
                let groups: &[(&str, &[usize])] = &[
                    ("系统", &[OVERVIEW, PERF, SAVER]),
                    ("网络", &[NETREPAIR, NETDIAG]),
                    ("电源", &[CHARGE, FLIP]),
                    ("音视频", &[DOLBY, VSR, DENOISE]),
                    ("清理", &[CLEAN]),
                ];
                for (gi, (g, members)) in groups.iter().enumerate() {
                    if gi > 0 {
                        ui.add_space(16.0);
                    }
                    ui.label(egui::RichText::new(*g).text_style(egui::TextStyle::Small).color(t().muted));
                    for &p in *members {
                        if nav_row(ui, page_name(p), p == page, p) {
                            tray::PAGE.store(p, Ordering::Relaxed);
                        }
                    }
                }
            });
        });
}

fn btn(ui: &mut egui::Ui, label: &str, primary: bool, enabled: bool) -> egui::Response {
    let text = egui::RichText::new(label)
        .text_style(egui::TextStyle::Button)
        .color(if primary { t().surface } else { t().text });
    let b = egui::Button::new(text)
        .min_size(Vec2::new(0.0, 36.0))
        .fill(if primary { t().accent } else { t().surface })
        .stroke(Stroke::new(1.0_f32, if primary { t().accent } else { t().border }))
        .corner_radius(egui::CornerRadius::same(8));
    ui.add_enabled(enabled, b)
}

fn pill(ui: &mut egui::Ui, label: &str, selected: bool, enabled: bool) -> egui::Response {
    let text = egui::RichText::new(label)
        .text_style(egui::TextStyle::Button)
        .color(if selected { t().accent } else { t().text });
    let b = egui::Button::new(text)
        .min_size(Vec2::new(0.0, 36.0))
        .fill(if selected { t().accent_soft } else { t().surface })
        .stroke(Stroke::new(1.0_f32, if selected { t().accent } else { t().border }))
        .corner_radius(egui::CornerRadius::same(8));
    ui.add_enabled(enabled, b)
}

fn switch(ui: &mut egui::Ui, on: bool, enabled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(40.0, 22.0), Sense::click());
    let resp = if enabled {
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    } else {
        resp
    };
    let p = ui.painter();
    p.rect_filled(rect, 11, if enabled && on { t().accent } else { t().track });
    let anim = ui.ctx().animate_value_with_time(resp.id, if on { 1.0 } else { 0.0 }, 0.15);
    let cx = egui::lerp((rect.left() + 11.0)..=(rect.right() - 11.0), anim);
    p.circle_filled(Pos2::new(cx, rect.center().y), 9.0, t().surface);
    resp
}

fn header(
    ui: &mut egui::Ui,
    snap: &Snapshot,
    page: usize,
    with_switch: Option<(bool, bool)>,
) -> Option<egui::Response> {
    let mut sw = None;
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.add_space(4.0);
            ui.heading(page_name(page));
            ui.label(egui::RichText::new(page_sub(snap, page)).color(t().text2));
        });
        if let Some((on, enabled)) = with_switch {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                sw = Some(switch(ui, on, enabled));
            });
        }
    });
    ui.add_space(8.0);
    sw
}

fn divider(ui: &mut egui::Ui) {
    ui.add_space(4.0);
    ui.separator();
    ui.add_space(12.0);
}

fn busy_row(ui: &mut egui::Ui, slow: &Arc<Mutex<Slow>>) {
    let b = slow.lock().unwrap_or_else(|e| e.into_inner()).busy.clone();
    if let Some(msg) = b {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(16.0));
            ui.label(egui::RichText::new(msg).color(t().accent));
        });
    }
}

fn status_icon(ui: &mut egui::Ui, ok: bool) {
    let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
    let p = ui.painter();
    let c = r.center();
    if ok {
        p.circle_filled(c, 8.0, t().ok);
        p.line_segment(
            [pos2(c.x - 4.0, c.y), pos2(c.x - 1.0, c.y + 3.0)],
            Stroke::new(2.0_f32, t().surface),
        );
        p.line_segment(
            [pos2(c.x - 1.0, c.y + 3.0), pos2(c.x + 4.0, c.y - 3.0)],
            Stroke::new(2.0_f32, t().surface),
        );
    } else {
        p.circle_filled(c, 8.0, t().surface);
        p.circle_stroke(c, 8.0, Stroke::new(1.5_f32, t().err));
        p.line_segment(
            [pos2(c.x, c.y - 4.0), pos2(c.x, c.y + 2.0)],
            Stroke::new(2.0_f32, t().err),
        );
        p.circle_filled(pos2(c.x, c.y + 6.0), 1.5, t().err);
    }
}

fn pos2(x: f32, y: f32) -> Pos2 {
    Pos2::new(x, y)
}

fn status_card(ui: &mut egui::Ui, label: &str, value: &str, dot: Color32, target: usize) -> bool {
    let w = (ui.available_width() - 32.0) / 3.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 96.0), Sense::hover());
    let resp = ui.interact(rect, egui::Id::new(("ov", target)), Sense::click());
    let p = ui.painter();
    p.rect_filled(rect, 12, if resp.hovered() { t().hover } else { t().surface });
    p.rect_stroke(rect, 12.0, Stroke::new(1.0_f32, t().border), egui::StrokeKind::Inside);
    p.text(
        rect.left_top() + Vec2::new(16.0, 14.0),
        Align2::LEFT_TOP,
        label,
        egui::TextStyle::Small.resolve(ui.style()),
        t().text2,
    );
    p.circle_filled(rect.left_bottom() + Vec2::new(22.0, -23.0), 4.0, dot);
    p.text(
        rect.left_bottom() + Vec2::new(34.0, -14.0),
        Align2::LEFT_BOTTOM,
        value,
        FontId::new(18.0, egui::FontFamily::Monospace),
        t().text,
    );
    resp.clicked()
}

fn radio(ui: &mut egui::Ui, label: &str, selected: bool, enabled: bool) -> egui::Response {
    ui.add_enabled(
        enabled,
        egui::RadioButton::new(selected, egui::RichText::new(label).text_style(egui::TextStyle::Body)),
    )
}

// ---------- pages ----------
fn page_overview(ui: &mut egui::Ui, snap: &Snapshot) {
    ui.heading("概览");
    ui.label(egui::RichText::new("设备状态一览").color(t().text2));
    ui.add_space(8.0);
    monitor_row(ui, snap);
    ui.add_space(20.0);
    let cards: [(String, String, Color32, usize); 6] = [
        ("性能模式".into(), mode_cn(snap.perf).into(), if snap.perf == "unknown" { t().warn } else { t().ok }, PERF),
        (
            "智能续航".into(),
            if snap.saver_on {
                if snap.saver_mode == "extreme" { "极致续航" } else { "智能均衡" }.to_string()
            } else {
                "关".to_string()
            },
            if snap.saver_on { t().ok } else { t().muted },
            SAVER,
        ),
        ("断网恢复".into(), format!("{} 次", snap.repair_count), t().ok, NETREPAIR),
        (
            "电池与充电".into(),
            format!(
                "{}% {}",
                snap.battery.map(|p| p.to_string()).unwrap_or_else(|| "?".into()),
                charge_cn(&snap.charge)
            ),
            if snap.on_battery { t().warn } else { t().ok },
            CHARGE,
        ),
        (
            "杜比音效".into(),
            if !snap.dolby_avail {
                "本机无杜比".into()
            } else if snap.dolby_on {
                profile_cn(&snap.dolby_profile).into()
            } else {
                "关".into()
            },
            if snap.dolby_on { t().ok } else { t().muted },
            DOLBY,
        ),
        (
            "扬声器降噪".into(),
            if snap.denoise_on { "开" } else { "关" }.to_string(),
            if snap.denoise_on { t().ok } else { t().muted },
            DENOISE,
        ),
    ];
    for row in cards.chunks(3) {
        ui.horizontal(|ui| {
            for (label, value, dot, target) in row {
                if status_card(ui, label, value, *dot, *target) {
                    tray::PAGE.store(*target, Ordering::Relaxed);
                }
            }
        });
        ui.add_space(16.0);
    }
}

fn page_perf(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    header(ui, snap, PERF, None);
    ui.label(egui::RichText::new("根据使用场景选择性能释放策略，切换后立即生效").color(t().text2));
    ui.add_space(16.0);
    let opts: [(&str, &str, &str); 4] = [
        ("intelligent", "智能模式", "系统自动平衡性能与功耗，日常办公推荐"),
        ("saving", "节能模式", "限制功耗与风扇噪音，延长续航"),
        ("performance", "野兽模式", "解锁功耗墙，游戏与重负载推荐"),
        ("geek", "极速模式", "野兽模式 + 全速散热叠加，性能最大化"),
    ];
    for (m, name, desc) in opts {
        ui.horizontal(|ui| {
            if pill(ui, name, snap.perf == m, !is_busy(slow)).clicked()
                && need_admin(slow, ctx)
                && claim_busy(slow, "正在切换性能模式…")
            {
                let m = m.to_string();
                let c2 = ctx.clone();
                let s2 = slow.clone();
                std::thread::spawn(move || {
                    let e = energy::Energy::open().ok();
                    let r = its::set_mode(&m, e.as_ref());
                    let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                    g.busy = None;
                    if let Err(err) = r {
                        toast(&mut g, format!("切换失败：{err}"), true);
                    }
                    drop(g);
                    c2.request_repaint();
                });
            }
            ui.label(egui::RichText::new(desc).text_style(egui::TextStyle::Small).color(t().muted));
        });
        ui.add_space(8.0);
    }
    divider(ui);
    ui.label(egui::RichText::new(format!("USB 常供电：{}", usb_cn(&snap.usb))).color(t().text));
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        for (m, label) in [("off", "关闭"), ("sleep", "睡眠时供电"), ("always", "始终供电")] {
            if pill(ui, label, snap.usb == m, !is_busy(slow)).clicked()
                && need_admin(slow, ctx)
                && claim_busy(slow, "正在设置 USB 供电…")
            {
                let m = m.to_string();
                let c2 = ctx.clone();
                let s2 = slow.clone();
                std::thread::spawn(move || {
                    let r = energy::Energy::open().and_then(|en| en.set_usb_mode(&m));
                    let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                    g.busy = None;
                    if let Err(e) = r {
                        toast(&mut g, format!("USB 设置失败：{e}"), true);
                    }
                    drop(g);
                    c2.request_repaint();
                });
            }
        }
    });
    ui.add_space(12.0);
    busy_row(ui, slow);
}

fn page_saver(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let sw = header(ui, snap, SAVER, Some((snap.saver_on, !is_busy(slow))));
    if let Some(r) = sw {
        if r.clicked() && claim_busy(slow, "正在切换智能续航…") {
            let on = !snap.saver_on;
            let s2 = slow.clone();
            let c2 = ctx.clone();
            std::thread::spawn(move || {
                // Persist only after the action succeeded: a failed powercfg
                // must not leave the UI claiming a state that never applied.
                if on {
                    let mode = settings::get("saver_mode").unwrap_or_else(|| "balanced".into());
                    match saver::apply(&mode) {
                        Ok(()) => settings::set_bool("saver_on", true),
                        Err(e) => {
                            let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                            toast(&mut g, e, true);
                        }
                    }
                } else {
                    // Persist only after restore succeeded: a failed powercfg
                    // must not leave the UI claiming "off".
                    match saver::restore() {
                        Ok(()) => settings::set_bool("saver_on", false),
                        Err(e) => {
                            let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                            toast(&mut g, e, true);
                        }
                    }
                }
                release_busy(&s2);
                c2.request_repaint();
            });
        }
    }
    ui.label(
        egui::RichText::new("开启后自动调度应用优先级，降低能耗的同时保证前台软件流畅运行").color(t().text2),
    );
    if snap.saver_on && !matches!(snap.perf, "intelligent" | "saving") {
        ui.label(
            egui::RichText::new("提示：性能切换为智能/节能模式后效果最佳（当前为高性能模式）")
                .text_style(egui::TextStyle::Small)
                .color(t().warn),
        );
    }
    divider(ui);
    for (mode, label, desc) in [
        ("balanced", "智能均衡", "平衡性能与续航（Windows 平衡计划）"),
        ("extreme", "极致续航", "拔除电源时生效，最大化续航，可能带来卡顿"),
    ] {
        ui.horizontal(|ui| {
            if radio(ui, label, snap.saver_mode == mode, snap.saver_on && !is_busy(slow)).clicked()
                && claim_busy(slow, "正在切换续航模式…")
            {
                let s2 = slow.clone();
                let c2 = ctx.clone();
                std::thread::spawn(move || {
                    // settings only after apply succeeded (no phantom state)
                    match saver::apply(mode) {
                        Ok(()) => settings::set("saver_mode", mode),
                        Err(e) => {
                            let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                            toast(&mut g, e, true);
                        }
                    }
                    release_busy(&s2);
                    c2.request_repaint();
                });
            }
            ui.label(egui::RichText::new(desc).text_style(egui::TextStyle::Small).color(t().muted));
        });
        ui.add_space(12.0);
    }
    divider(ui);
    let bat = snap.battery.map(|p| p.to_string()).unwrap_or_else(|| "?".into());
    let state = if snap.on_battery { "（使用电池）" } else { "（接通电源）" };
    ui.horizontal(|ui| {
        ui.label(egui::RichText::new("当前电源计划：").text_style(egui::TextStyle::Small).color(t().muted));
        ui.label(egui::RichText::new(if snap.plan.is_empty() { "读取中…" } else { &snap.plan }).color(t().text));
        ui.label(egui::RichText::new("电池：").text_style(egui::TextStyle::Small).color(t().muted));
        ui.label(egui::RichText::new(format!("{bat}%")).text_style(egui::TextStyle::Monospace).color(t().text));
        ui.label(egui::RichText::new(state).text_style(egui::TextStyle::Small).color(t().muted));
    });
}

fn page_netrepair(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let sw = header(ui, snap, NETREPAIR, Some((snap.net_monitor, true)));
    if let Some(r) = sw {
        if r.clicked() {
            let on = !snap.net_monitor;
            net::start_monitor(on);
            settings::set_bool("net_monitor", on);
            ctx.request_repaint();
        }
    }
    ui.label(
        egui::RichText::new("开启后每 30 秒检测网络连接，确认断网时自动执行轻量修复（刷新 DNS、重新获取 IP）")
            .color(t().text2),
    );
    divider(ui);
    ui.horizontal(|ui| {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
        ui.painter().circle_filled(r.center(), 8.0, t().ok);
        ui.label(egui::RichText::new("已成功帮您恢复").color(t().text));
        ui.label(
            egui::RichText::new(format!("{}", snap.repair_count))
                .text_style(egui::TextStyle::Monospace)
                .color(t().text),
        );
        ui.label(egui::RichText::new("次网络").color(t().text));
    });
    ui.add_space(16.0);
    ui.horizontal(|ui| {
        if btn(ui, "立即诊断网络", true, true).clicked() {
            start_diag(ctx, slow);
        }
        if btn(ui, "深度修复（重置）", false, !is_busy(slow)).clicked()
            && need_admin(slow, ctx)
            && claim_busy(slow, "正在深度修复…")
        {
            start_deep_repair(ctx, slow);
        }
    });
    ui.add_space(8.0);
    ui.label(
        egui::RichText::new("深度修复会重置 Winsock/TCP-IP，完成后建议重启电脑")
            .text_style(egui::TextStyle::Small)
            .color(t().muted),
    );
}

/// Shared "deep repair" background job (netrepair + netdiag buttons).
/// Caller must have claimed the busy slot.
fn start_deep_repair(ctx: &egui::Context, slow: &Arc<Mutex<Slow>>) {
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = net::repair();
        let all_ok = r.iter().all(|(_, ok)| *ok);
        let s: Vec<String> = r.iter().map(|(n, ok)| format!("{n}: {}", if *ok { "OK" } else { "失败" })).collect();
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        toast(&mut g, format!("{}\n建议重启电脑", s.join("\n")), !all_ok);
        drop(g);
        c2.request_repaint();
    });
    ctx.request_repaint();
}

fn start_diag(ctx: &egui::Context, slow: &Arc<Mutex<Slow>>) {
    {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        if g.diag_running {
            return;
        }
        g.diag_running = true;
    }
    tray::PAGE.store(NETDIAG, Ordering::Relaxed);
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = net::diag();
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.diag = Some(r);
        g.diag_running = false;
        drop(g);
        c2.request_repaint();
    });
    ctx.request_repaint();
}

fn page_netdiag(ui: &mut egui::Ui, _snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    header(ui, _snap, NETDIAG, None);
    ui.label(egui::RichText::new("检测网络连接状态，发现网络问题并尝试修复").color(t().text2));
    divider(ui);
    // Snapshot the slow fields under a short-lived lock, then drop the guard:
    // button handlers below call start_diag / claim_busy which lock the same
    // non-reentrant mutex — holding the guard across them deadlocks (N1).
    let (diag, diag_running, busy, speed, speed_running) = {
        let g = slow.lock().unwrap_or_else(|e| e.into_inner());
        (g.diag.clone(), g.diag_running, g.busy.is_some(), g.speed.clone(), g.speed_running)
    };
    if diag_running {
        ui.horizontal(|ui| {
            ui.add(egui::Spinner::new().size(16.0));
            ui.label(egui::RichText::new("正在进行网络诊断，请稍候…").color(t().accent));
        });
        return;
    }
    match &diag {
        None => {
            if btn(ui, "开始诊断", true, true).clicked() {
                start_diag(ctx, slow);
            }
        }
        Some(rows) => {
            for (name, detail, ok) in rows {
                ui.horizontal(|ui| {
                    status_icon(ui, *ok);
                    ui.label(egui::RichText::new(*name).color(t().text));
                    ui.label(egui::RichText::new(detail).text_style(egui::TextStyle::Small).color(t().muted));
                });
            }
            ui.add_space(12.0);
            ui.horizontal(|ui| {
                if btn(ui, "重新诊断", false, true).clicked() {
                    start_diag(ctx, slow);
                }
                if btn(ui, "一键修复", true, !busy).clicked()
                    && need_admin(slow, ctx)
                    && claim_busy(slow, "正在深度修复…")
                {
                    start_deep_repair(ctx, slow);
                }
                if let Some(s) = &speed {
                    ui.label(egui::RichText::new(s).text_style(egui::TextStyle::Monospace).color(t().accent));
                }
            });
            ui.add_space(8.0);
            if btn(ui, if speed_running { "测速中…" } else { "网络测速" }, false, !speed_running)
                .clicked()
            {
                let mut gg = slow.lock().unwrap_or_else(|e| e.into_inner());
                gg.speed_running = true;
                gg.speed = Some("测速中…".into());
                drop(gg);
                let c2 = ctx.clone();
                let s2 = slow.clone();
                std::thread::spawn(move || {
                    let r = net::speedtest("https://speed.cloudflare.com/__down?bytes=10000000");
                    let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                    g.speed = Some(match r {
                        Ok(m) => format!("下载速度：{m:.1} Mbps"),
                        Err(e) => format!("测速失败：{e}"),
                    });
                    g.speed_running = false;
                    drop(g);
                    c2.request_repaint();
                });
                ctx.request_repaint();
            }
        }
    }
}

fn page_charge(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    header(ui, snap, CHARGE, None);
    ui.label(egui::RichText::new("满足您在不同使用场景下的充电需求").color(t().text2));
    divider(ui);
    ui.add_space(8.0);
    for (m, label) in [("conservation", "养护模式"), ("normal", "常规模式"), ("rapid", "智能快充")] {
        if pill(ui, label, snap.charge == m, !is_busy(slow)).clicked()
            && need_admin(slow, ctx)
            && claim_busy(slow, "正在设置充电模式…")
        {
            let m = m.to_string();
            let c2 = ctx.clone();
            let s2 = slow.clone();
            std::thread::spawn(move || {
                let r = energy::Energy::open().and_then(|en| en.set_charge_mode(&m));
                let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                g.busy = None;
                if let Err(e) = r {
                    toast(&mut g, format!("充电设置失败：{e}"), true);
                }
                drop(g);
                c2.request_repaint();
            });
        }
        ui.add_space(8.0);
    }
    ui.add_space(12.0);
    busy_row(ui, slow);
    let desc = match snap.charge.as_str() {
        "conservation" => "电量维持在 55%-60%，适合长期插电使用，可延长电池寿命",
        "normal" => "充至 100%，适合外出前使用",
        "rapid" => "快速充电，适合临时快速补电",
        _ => "读取充电模式失败（需要管理员权限）",
    };
    ui.label(egui::RichText::new(desc).color(t().text));
}

fn page_flip(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let sw = header(ui, snap, FLIP, Some((snap.flip.unwrap_or(false), snap.flip.is_some() && !is_busy(slow))));
    if let Some(r) = sw {
        if r.clicked() && need_admin(slow, ctx) && claim_busy(slow, "正在设置开盖开机…") {
            let target = !snap.flip.unwrap_or(false);
            let c2 = ctx.clone();
            let s2 = slow.clone();
            std::thread::spawn(move || {
                let r = flip::set(target);
                let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                g.busy = None;
                if let Err(e) = r {
                    toast(&mut g, format!("设置失败：{e}"), true);
                }
                drop(g);
                c2.request_repaint();
            });
        }
    }
    ui.label(
        egui::RichText::new("开启后，打开笔记本盖子时系统自动开机（设置改变后，重启电脑方可生效）").color(t().text2),
    );
    divider(ui);
    match snap.flip {
        None => {
            ui.label(
                egui::RichText::new("读取开盖开机状态需要管理员权限，请点击左下角「提权」")
                    .text_style(egui::TextStyle::Small)
                    .color(t().warn),
            );
        }
        Some(on) => {
            ui.label(egui::RichText::new(format!("当前状态：{}", if on { "已开启" } else { "已关闭" })).color(t().text));
        }
    }
}

fn page_dolby(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let sw = header(ui, snap, DOLBY, Some((snap.dolby_on, snap.dolby_avail && !is_busy(slow))));
    if let Some(r) = sw {
        if r.clicked() && need_admin(slow, ctx) && claim_busy(slow, "正在切换杜比音效…") {
            let on = !snap.dolby_on;
            let c2 = ctx.clone();
            let s2 = slow.clone();
            std::thread::spawn(move || {
                let r = media::dolby_set(on);
                let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                g.busy = None;
                if let Err(e) = r {
                    toast(&mut g, e, true);
                }
                drop(g);
                c2.request_repaint();
            });
        }
    }
    ui.label(
        egui::RichText::new("杜比音效已接入系统 Dolby DAX 组件，可提升扬声器与耳机的听觉体验").color(t().text2),
    );
    divider(ui);
    if !snap.dolby_avail {
        ui.label(egui::RichText::new("本机未检测到 Dolby DAX 组件").color(t().text2));
    } else {
        // profile list comes from the sampler snapshot (disk read every 2s,
        // not every frame)
        for k in &snap.dolby_profiles {
            if radio(ui, profile_cn(k), snap.dolby_profile == *k, snap.dolby_on && !is_busy(slow)).clicked()
                && need_admin(slow, ctx)
                && claim_busy(slow, "正在切换杜比模式…")
            {
                let k = k.clone();
                let c2 = ctx.clone();
                let s2 = slow.clone();
                std::thread::spawn(move || {
                    let r = media::dolby_set_profile(&k);
                    let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                    g.busy = None;
                    match r {
                        Ok(()) => toast(&mut g, "杜比模式已切换", false),
                        Err(e) => toast(&mut g, e, true),
                    }
                    drop(g);
                    c2.request_repaint();
                });
            }
            ui.add_space(6.0);
        }
        ui.add_space(4.0);
        if btn(ui, "打开 Dolby Access（个性化调音）", false, true).clicked() {
            media::open_dolby_access();
        }
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("开关与模式切换会重启 Dolby 服务，声音中断约 2-4 秒后生效")
                .text_style(egui::TextStyle::Small)
                .color(t().muted),
        );
    }
}

fn page_vsr(ui: &mut egui::Ui, snap: &Snapshot, _slow: &Arc<Mutex<Slow>>, _ctx: &egui::Context) {
    header(ui, snap, VSR, None);
    ui.label(
        egui::RichText::new("通过 Intel 显卡 AI 辅助自动提升低画质视频显示效果，提供更好视觉体验").color(t().text2),
    );
    divider(ui);
    if !snap.vsr_avail {
        ui.label(egui::RichText::new("本机未检测到 Intel 显卡驱动，无法使用超级分辨率").color(t().text2));
    } else {
        ui.label(egui::RichText::new("超级分辨率由 Intel 显卡驱动提供（Video Super Resolution）").color(t().text));
        ui.label(
            egui::RichText::new("在 Intel Graphics Software 的「视频」页开启，支持 Chromium 系浏览器与播放器")
                .text_style(egui::TextStyle::Small)
                .color(t().muted),
        );
        ui.add_space(12.0);
        if btn(ui, "打开 Intel 显卡控制中心", true, true).clicked() {
            media::open_intel_graphics();
        }
    }
}

fn page_denoise(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let sw = header(ui, snap, DENOISE, Some((snap.denoise_on, !is_busy(slow))));
    if let Some(r) = sw {
        if r.clicked() && need_admin(slow, ctx) && claim_busy(slow, "正在切换扬声器降噪…") {
            let on = !snap.denoise_on;
            let c2 = ctx.clone();
            let s2 = slow.clone();
            std::thread::spawn(move || {
                let r = media::denoise_set(on);
                let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                g.busy = None;
                if let Err(e) = r {
                    toast(&mut g, e, true);
                }
                drop(g);
                c2.request_repaint();
            });
        }
    }
    ui.label(
        egui::RichText::new("开启后关闭系统音频增强，扬声器以纯净模式播放，适合线上会议人声场景").color(t().text2),
    );
    divider(ui);
    ui.label(
        egui::RichText::new("建议线上会议遇到噪音时开启；日常播放音乐、观看视频请关闭，避免影响扬声器效果")
            .text_style(egui::TextStyle::Small)
            .color(t().warn),
    );
    ui.add_space(8.0);
    ui.label(
        egui::RichText::new("切换会自动重启音频服务，播放中的声音会中断约 1 秒")
            .text_style(egui::TextStyle::Small)
            .color(t().muted),
    );
}

fn page_clean(ui: &mut egui::Ui, snap: &Snapshot, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    header(ui, snap, CLEAN, None);
    ui.label(egui::RichText::new("安全清理用户与系统临时文件（跳过 1 天内与占用中的文件）").color(t().text2));
    divider(ui);
    let busy = is_busy(slow);
    if btn(ui, "立即清理", true, !busy).clicked() && need_admin(slow, ctx) && claim_busy(slow, "正在清理…") {
        let c2 = ctx.clone();
        let s2 = slow.clone();
        std::thread::spawn(move || {
            let (f, c) = clean::run(1);
            let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
            g.busy = None;
            toast(&mut g, format!("清理完成：删除 {c} 项，释放 {:.1} MB", f as f64 / 1_048_576.0), false);
            drop(g);
            c2.request_repaint();
        });
        ctx.request_repaint();
    }
    ui.add_space(12.0);
    if busy {
        busy_row(ui, slow);
    } else {
        ui.label(
            egui::RichText::new("清理不会触碰个人文档，可放心使用")
                .text_style(egui::TextStyle::Small)
                .color(t().muted),
        );
    }
}

// ---------- toasts ----------
fn draw_toasts(ctx: &egui::Context, slow: &Arc<Mutex<Slow>>) {
    let list: Vec<Toast> = {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        g.toasts.retain(|t| {
            now.duration_since(t.at) < if t.err { Duration::from_secs(6) } else { Duration::from_secs(4) }
        });
        g.toasts.clone()
    };
    if list.is_empty() {
        return;
    }
    egui::Area::new(egui::Id::new("toasts"))
        .anchor(egui::Align2::RIGHT_BOTTOM, [-16.0, -16.0])
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            for toast in list {
                egui::Frame::new()
                    .fill(if toast.err { t().err } else { t().text })
                    .corner_radius(egui::CornerRadius::same(8))
                    .inner_margin(egui::Margin::same(12))
                    .show(ui, |ui| {
                        ui.set_max_width(320.0);
                        ui.label(
                            egui::RichText::new(&toast.msg)
                                .text_style(egui::TextStyle::Small)
                                .color(t().surface),
                        );
                    });
                ui.add_space(8.0);
            }
        });
}

// ---------- Argus-style monitor cards (Brief v3) ----------
// All number formatting is precomputed by the sampler (MonState.cards);
// the UI thread only paints.

fn monitor_row(ui: &mut egui::Ui, snap: &Snapshot) {
    let m = &snap.mon;
    let c = &m.cards;
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        let w = (ui.available_width() - 48.0) / 5.0;
        // CPU (phase 2: sensor-aware)
        let sensor_on = m.sensor_state == 1;
        let cpu_dot = if sensor_on && m.temp_c >= 85.0 { t().warn } else { t().mon_cpu };
        let cpu_entry = if sensor_on { "" } else { "\u{6e29}\u{5ea6}/\u{529f}\u{8017}\u{672a}\u{542f}\u{7528} \u{b7} \u{542f}\u{7528}\u{4f20}\u{611f}\u{5668}" };
        monitor_card(ui, w, "CPU", cpu_dot, "100%", &c.cpu_big, "%", &c.cpu_sub, &m.cpu, 100.0, cpu_entry);
        // memory
        monitor_card(ui, w, "\u{5185}\u{5b58}", t().mon_mem, &c.mem_range, &c.mem_big, "", &c.mem_sub, &m.mem, 100.0, "");
        // disk
        monitor_card(ui, w, "\u{78c1}\u{76d8}", t().mon_disk, &c.disk_range, &c.disk_big, &c.disk_unit, &c.disk_sub, &m.rw, c.disk_ymax, "");
        // network
        monitor_card(ui, w, "\u{7f51}\u{7edc}", t().ok, &c.net_range, &c.net_big, &c.net_unit, &c.net_sub, &m.net, c.net_ymax, "");
        // gpu
        monitor_card(ui, w, "GPU", t().mon_gpu, &c.gpu_range, &c.gpu_big, "%", &c.gpu_sub, &m.gpu, 100.0, "");
    });
}
fn monitor_card(ui: &mut egui::Ui, w: f32, label: &str, dot: Color32, range: &str, big: &str, unit: &str, sub: &str, series: &[f32], ymax: f32, entry: &str) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, 120.0), Sense::hover());
    let p = ui.painter();
    let hovered = ui.rect_contains_pointer(rect);
    p.rect_filled(rect, 12, if hovered { t().hover } else { t().surface });
    p.rect_stroke(rect, 12.0, Stroke::new(1.0_f32, t().border), egui::StrokeKind::Inside);
    let small = egui::TextStyle::Small.resolve(ui.style());
    let row_y = rect.top() + 22.0;
    p.circle_filled(Pos2::new(rect.left() + 20.0, row_y), 4.0, dot);
    p.text(Pos2::new(rect.left() + 32.0, row_y), Align2::LEFT_CENTER, label, small.clone(), t().text2);
    p.text(Pos2::new(rect.right() - 16.0, row_y), Align2::RIGHT_CENTER, range, small.clone(), t().muted);
    let big_y = rect.top() + 50.0;
    let big_font = FontId::new(18.0, egui::FontFamily::Monospace);
    p.text(Pos2::new(rect.left() + 16.0, big_y), Align2::LEFT_CENTER, big, big_font.clone(), t().text);
    if !unit.is_empty() {
        let galley = ui.ctx().fonts(|f| f.layout_delayed_color(big.to_string(), big_font.clone(), f32::INFINITY));
        let big_w = galley.size().x;
        p.text(Pos2::new(rect.left() + 16.0 + big_w + 6.0, big_y), Align2::LEFT_CENTER, unit, small.clone(), t().text2);
    }
    p.text(Pos2::new(rect.left() + 16.0, rect.top() + 70.0), Align2::LEFT_CENTER, sub, small, t().text2);
    let area = Rect::from_min_size(Pos2::new(rect.left() + 16.0, rect.bottom() - 40.0), Vec2::new(w - 32.0, 30.0));
    if entry.is_empty() {
        draw_spark(p, area, series, ymax, dot);
    } else {
        let resp = ui.allocate_rect(area, Sense::click());
        let ar = resp.rect;
        let pe = ui.painter_at(ar);
        if resp.hovered() {
            pe.rect_filled(ar, 6, t().hover);
        }
        let small2 = egui::TextStyle::Small.resolve(ui.style());
        pe.text(ar.center(), Align2::CENTER_CENTER, entry, small2, t().accent);
        if resp.clicked() {
            SENSOR_MODAL.store(true, Ordering::Relaxed);
        }
    }
}

fn draw_spark(p: &egui::Painter, area: Rect, series: &[f32], ymax: f32, color: Color32) {
    let n = series.len();
    if n < 2 || !(ymax > 0.0) { return; }
    let base = area.bottom();
    let mut run: Vec<Pos2> = Vec::new();
    for (i, v) in series.iter().enumerate() {
        if v.is_finite() && *v >= 0.0 {
            let x = area.left() + area.width() * (i as f32 / (n - 1) as f32);
            let y = base - (v / ymax).clamp(0.0, 1.0) * area.height();
            run.push(Pos2::new(x, y));
        } else if !run.is_empty() {
            flush_run(p, &run, base, color);
            run.clear();
        }
    }
    if !run.is_empty() {
        flush_run(p, &run, base, color);
    }
}

fn flush_run(p: &egui::Painter, run: &[Pos2], base: f32, color: Color32) {
    if run.len() < 2 { return; }
    let mut mesh = egui::Mesh::default();
    let top = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), t().spark_a);
    let bot = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 0);
    for pt in run {
        mesh.colored_vertex(*pt, top);
        mesh.colored_vertex(Pos2::new(pt.x, base), bot);
    }
    for i in 0..run.len() - 1 {
        let a = (i * 2) as u32;
        mesh.indices.extend_from_slice(&[a, a + 2, a + 1, a + 1, a + 2, a + 3]);
    }
    p.add(egui::Shape::Mesh(mesh.into()));
    p.add(egui::Shape::line(run.to_vec(), Stroke::new(2.0_f32, color)));
}

const ADMIN_NOTE: &str = "\u{7ba1}\u{7406}\u{5458}\u{6a21}\u{5f0f} \u{b7} \u{5168}\u{90e8}\u{529f}\u{80fd}\u{53ef}\u{7528}";
const ELEVATE_LABEL: &str = "\u{63d0}\u{6743}";

fn theme_toggle(ui: &mut egui::Ui, ctx: &egui::Context) {
    let dark = THEME_DARK.load(Ordering::Relaxed);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(36.0, 28.0), Sense::click());
    let p = ui.painter();
    if resp.hovered() {
        p.rect_filled(rect, 6, t().hover);
    }
    let c = rect.center();
    let stroke = Stroke::new(1.6_f32, t().text2);
    if dark {
        // sun: click to switch to light
        p.circle_filled(c, 5.0, t().text2);
        for i in 0..8 {
            let a = i as f32 * std::f32::consts::TAU / 8.0;
            let d = egui::vec2(a.cos(), a.sin());
            p.line_segment([c + d * 7.0, c + d * 10.0], stroke);
        }
    } else {
        // moon: click to switch to dark
        p.circle_filled(c + egui::vec2(1.5, 0.0), 6.5, t().text2);
        p.circle_filled(c + egui::vec2(5.5, -1.0), 6.0, if resp.hovered() { t().hover } else { t().sidebar });
    }
    if resp.clicked() {
        let nd = !dark;
        THEME_DARK.store(nd, Ordering::Relaxed);
        settings::set("theme", if nd { "dark" } else { "light" });
        // style is set once at startup and here on theme switch — never per frame
        setup_style(ctx);
        ctx.request_repaint();
    }
}

// ---------- PawnIO sensor entry (Brief v4 phase 2) ----------

static SENSOR_MODAL: AtomicBool = AtomicBool::new(false);
static SENSOR_BUSY: AtomicBool = AtomicBool::new(false);

fn sensor_enable_flow(ctx: &egui::Context, slow: &Arc<Mutex<Slow>>) {
    if SENSOR_BUSY.swap(true, Ordering::SeqCst) {
        return;
    }
    let ctx = ctx.clone();
    let slow = slow.clone();
    std::thread::spawn(move || {
        let r = crate::monitor::sensor_start();
        match &r {
            Ok(msg) => eprintln!("[sensor] enable ok: {msg}"),
            Err(e) => eprintln!("[sensor] enable failed: {e}"),
        }
        {
            let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
            match r {
                Ok(msg) => toast(&mut g, msg, false),
                Err(e) => toast(&mut g, format!("\u{542f}\u{7528}\u{5931}\u{8d25}\u{ff1a}{e}"), true),
            }
        }
        SENSOR_BUSY.store(false, Ordering::SeqCst);
        ctx.request_repaint();
    });
}

fn draw_sensor_modal(ctx: &egui::Context, slow: &Arc<Mutex<Slow>>) {
    if !SENSOR_MODAL.load(Ordering::Relaxed) {
        return;
    }
    let body = if crate::monitor::driver_available() {
        "\u{5c06}\u{4e0b}\u{8f7d}\u{5b98}\u{65b9} PawnIO \u{4f20}\u{611f}\u{5668}\u{6a21}\u{5757}\u{ff08}IntelMSR\u{ff0c}\u{7ea6} 80 KB\u{ff0c}\u{6821}\u{9a8c} SHA256 \u{540e}\u{7f13}\u{5b58}\u{5230}\u{672c}\u{673a}\u{ff09}\u{ff0c}\u{4ec5}\u{7528}\u{4e8e}\u{53ea}\u{8bfb}\u{6e29}\u{5ea6}/\u{529f}\u{8017}\u{76d1}\u{6d4b}\u{3002}"
    } else {
        "\u{672c}\u{673a}\u{672a}\u{68c0}\u{6d4b}\u{5230} PawnIO \u{9a71}\u{52a8}\u{ff0c}\u{8bf7}\u{4ece}\u{5b98}\u{65b9} github.com/namazso/PawnIO releases \u{5b89}\u{88c5}\u{540e}\u{91cd}\u{8bd5}\u{3002}"
    };
    egui::Area::new(egui::Id::new("sensor_modal_dim"))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.painter()
                .rect_filled(ui.ctx().screen_rect(), 0, Color32::from_black_alpha(96));
        });
    egui::Area::new(egui::Id::new("sensor_modal"))
        .order(egui::Order::Foreground)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .show(ctx, |ui| {
            egui::Frame::new()
                .fill(t().surface)
                .stroke(Stroke::new(1.0_f32, t().border))
                .corner_radius(12u8)
                .inner_margin(egui::Margin::same(20))
                .show(ui, |ui| {
                    ui.set_max_width(320.0);
                    ui.label(egui::RichText::new("\u{542f}\u{7528}\u{4f20}\u{611f}\u{5668}").strong().color(t().text));
                    ui.add_space(8.0);
                    ui.label(
                        egui::RichText::new(body)
                            .text_style(egui::TextStyle::Small)
                            .color(t().text2),
                    );
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        if ui
                            .add(egui::Button::new(egui::RichText::new("\u{53d6}\u{6d88}").color(t().text2)))
                            .clicked()
                        {
                            SENSOR_MODAL.store(false, Ordering::Relaxed);
                        }
                        let cont = egui::Button::new(egui::RichText::new("\u{7ee7}\u{7eed}").color(Color32::WHITE))
                            .fill(t().accent);
                        if ui.add(cont).clicked() {
                            SENSOR_MODAL.store(false, Ordering::Relaxed);
                            sensor_enable_flow(ctx, slow);
                        }
                    });
                });
        });
}