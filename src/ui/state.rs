//! App state shared between the sampler thread and the UI thread.
//! `Snapshot` = cheap hardware/driver state (1s cadence when visible).
//! `Slow` = background job results, toasts, the global busy slot and UI-only
//! transient state (palette / drawer / settings group).
use crate::{energy, flip, its, media, net, saver, settings};
use eframe::egui;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct Snapshot {
    pub perf: &'static str,
    pub usb: String,
    pub charge: String,
    pub battery: Option<u8>,
    pub on_battery: bool,
    pub saver_on: bool,
    pub saver_mode: String,
    pub plan: String,
    pub net_monitor: bool,
    pub repair_count: u64,
    pub dolby_avail: bool,
    pub dolby_on: bool,
    pub dolby_profile: String,
    pub dolby_profiles: Vec<String>,
    pub vsr_avail: bool,
    pub denoise_on: bool,
    pub flip: Option<bool>,
    pub mon: crate::monitor::MonState,
}

pub fn vsr_cached() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(media::vsr_available)
}
pub fn dolby_avail_cached() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(media::dolby_available)
}

pub fn collect(read_flip: bool, drv: &mut Option<energy::Energy>) -> Snapshot {
    // Keep the EnergyDrv handle open across ticks instead of CreateFile every
    // tick; drop it on read failure so the next collect reopens.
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
/// and dropped on the sampler thread, so moving it across threads is sound.
pub struct DrvHandle(pub energy::Energy);
unsafe impl Send for DrvHandle {}

/// Window visibility for the sampler: false while hidden to the tray or
/// minimized. The tray wake path requests a repaint, winit delivers events
/// on restore, so update() always runs to set this back.
pub static VISIBLE: AtomicBool = AtomicBool::new(true);
/// Explicit hidden-to-tray latch. The sampler's request_repaint can land one
/// frame after close; without this latch update() would flip VISIBLE back to
/// true and keep rendering while hidden. Cleared only on tray/flyout restore
/// or when the window actually regains focus.
pub static HIDDEN: AtomicBool = AtomicBool::new(false);
pub static VIS_WAKE: (Mutex<()>, std::sync::Condvar) = (Mutex::new(()), std::sync::Condvar::new());

pub fn notify_visible() {
    let _g = VIS_WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
    VIS_WAKE.1.notify_one();
}

/// Effective visible-cadence seconds from settings (0.5 / 1 / 2 / 5).
pub fn sample_interval() -> f32 {
    match settings::get("sample_secs").as_deref() {
        Some("0.5") => 0.5,
        Some("2") => 2.0,
        Some("5") => 5.0,
        Some("0") => 0.0, // paused (event-driven only)
        _ => 1.0,
    }
}

// ---------- slow state ----------
#[derive(Clone)]
pub struct Toast {
    pub msg: String,
    pub err: bool,
    pub at: Instant,
}

#[derive(Clone, Default)]
pub struct Slow {
    pub diag: Option<Vec<(&'static str, String, bool)>>,
    pub diag_running: bool,
    pub speed: Option<String>,
    pub speed_running: bool,
    pub busy: Option<String>,
    pub busy_at: Option<Instant>,
    pub toasts: Vec<Toast>,
    // UI transients
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_focus: bool,
    pub drawer: Option<&'static str>, // telemetry key: cpu/mem/gpu/disk/net
    pub settings_group: usize,
    pub mem_alert_dismissed_at: Option<Instant>,
    pub hw_hidden: bool,
    pub clean_scan: Option<Vec<crate::clean::CleanCat>>,
    pub clean_selected: Vec<bool>,
    pub clean_scanning: bool,
    pub sensor_modal: bool,
}

pub fn toast(slow: &mut Slow, msg: impl Into<String>, err: bool) {
    slow.toasts.push(Toast { msg: msg.into(), err, at: Instant::now() });
}

/// Busy-slot watchdog: a bg thread that panics while holding the slot would
/// leave every write button disabled forever. Claims older than this are
/// treated as abandoned and may be re-claimed.
const BUSY_MAX: Duration = Duration::from_secs(60);

fn expire_busy(g: &mut Slow) {
    if let Some(at) = g.busy_at {
        if at.elapsed() >= BUSY_MAX {
            g.busy = None;
            g.busy_at = None;
        }
    }
}

pub fn claim_busy(slow: &Arc<Mutex<Slow>>, msg: &str) -> bool {
    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
    expire_busy(&mut g);
    if g.busy.is_some() {
        return false;
    }
    g.busy = Some(msg.into());
    g.busy_at = Some(Instant::now());
    true
}

#[allow(dead_code)]
pub fn release_busy(slow: &Arc<Mutex<Slow>>) {
    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
    g.busy = None;
    g.busy_at = None;
}

pub fn is_busy(slow: &Arc<Mutex<Slow>>) -> bool {
    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
    expire_busy(&mut g);
    g.busy.is_some()
}

pub fn is_admin() -> bool {
    static V: OnceLock<bool> = OnceLock::new();
    *V.get_or_init(crate::is_admin)
}

/// GUI elevation: relaunch as admin with "tray". On failure surface a toast.
pub fn elevate(slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    match crate::elevate(&["tray".to_string()]) {
        Ok(()) => {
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

pub fn need_admin(slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) -> bool {
    if is_admin() {
        return true;
    }
    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
    toast(&mut g, "需要管理员权限，请先提权（设置 → 通用）", true);
    drop(g);
    ctx.request_repaint();
    false
}