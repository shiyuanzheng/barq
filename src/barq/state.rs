//! App state shared between the sampler thread and the GPUI UI thread.
//! `Snapshot` = cheap hardware/driver state (1s cadence when visible).
//! `Slow` = background job results, toasts, the global busy slot and UI-only
//! transient state. B-class migration: egui Context replaced by mpsc wake.
use crate::{energy, flip, its, media, net, saver, settings};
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

pub fn collect(read_flip: bool, drv: &mut Option<energy::Energy>) -> Snapshot {
    if drv.is_none() {
        *drv = energy::Energy::open().ok();
    }
    let usb = drv.as_ref().and_then(|en| en.usb_mode().ok());
    let charge = drv.as_ref().and_then(|en| en.charge_mode().ok());
    if usb.is_none() || charge.is_none() {
        *drv = None;
    }
    let dolby = media::dolby_state();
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
        dolby_avail: dolby.avail,
        dolby_on: dolby.enabled,
        dolby_profile: dolby.profile,
        dolby_profiles: dolby.profiles,
        vsr_avail: vsr_cached(),
        denoise_on: media::denoise_enabled(),
        flip: if read_flip { flip::read().ok() } else { None },
        mon: Default::default(),
    }
}

/// Sampler-thread-owned EnergyDrv handle.
pub struct DrvHandle(pub energy::Energy);
unsafe impl Send for DrvHandle {}

/// Window visibility for the sampler: false while hidden to the tray or
/// minimized. Updated by GPUI observe_window_visibility.
pub static VISIBLE: AtomicBool = AtomicBool::new(true);
/// Explicit hidden-to-tray latch.
pub static HIDDEN: AtomicBool = AtomicBool::new(false);
pub static VIS_WAKE: (Mutex<()>, std::sync::Condvar) = (Mutex::new(()), std::sync::Condvar::new());

pub fn notify_visible() {
    let _g = VIS_WAKE.0.lock().unwrap_or_else(|e| e.into_inner());
    VIS_WAKE.1.notify_one();
}

/// Effective visible-cadence seconds from settings (0.5 / 1 / 2 / 5 / 0=paused).
pub fn sample_interval() -> f32 {
    match settings::get("sample_secs").as_deref() {
        Some("0.5") => 0.5,
        Some("2") => 2.0,
        Some("5") => 5.0,
        Some("0") => 0.0,
        _ => 1.0,
    }
}

// ---------- slow state ----------
#[derive(Clone)]
pub struct Toast {
    pub id: u64,
    pub msg: String,
    pub err: bool,
    pub at: Instant,
}

static NEXT_TOAST_ID: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

#[derive(Clone, Default)]
pub struct Slow {
    pub diag: Option<Vec<(&'static str, String, bool)>>,
    pub diag_running: bool,
    pub speed: Option<String>,
    pub speed_running: bool,
    pub busy: Option<String>,
    pub busy_at: Option<Instant>,
    pub toasts: Vec<Toast>,
    pub palette_open: bool,
    pub palette_query: String,
    pub palette_focus: bool,
    pub palette_idx: usize,
    pub drawer: Option<&'static str>,
    pub settings_group: usize,
    pub mem_alert_dismissed_at: Option<Instant>,
    pub hw_hidden: bool,
    pub clean_scan: Option<Vec<crate::clean::CleanCat>>,
    pub clean_selected: Vec<bool>,
    pub clean_scanning: bool,
    pub sensor_modal: bool,
    pub right_rail_open: bool,
}

impl Slow {
    pub fn with_settings() -> Self {
        Self {
            right_rail_open: settings::get_bool("right_rail", true),
            ..Default::default()
        }
    }
}

pub fn toast(slow: &mut Slow, msg: impl Into<String>, err: bool) {
    let id = NEXT_TOAST_ID.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    slow.toasts.push(Toast { id, msg: msg.into(), err, at: Instant::now() });
}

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
/// B-class: egui ViewportCommand replaced by tray::hide_main_window() FFI.
pub fn elevate(slow: &Arc<Mutex<Slow>>) {
    match crate::elevate(&["tray".into(), "--from-elevate".into(), "--open-ui".into()]) {
        Ok(()) => {
            crate::shutdown_tray_window();
            std::thread::sleep(Duration::from_millis(120));
            std::process::exit(0);
        }
        Err(e) => {
            toast(&mut slow.lock().unwrap_or_else(|e| e.into_inner()), format!("提权失败：{e}"), true);
            crate::tray::wake_ui();
        }
    }
}

pub fn need_admin(slow: &Arc<Mutex<Slow>>) -> bool {
    if is_admin() {
        return true;
    }
    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
    toast(&mut g, "需要管理员权限，请先提权（设置 → 通用）", true);
    drop(g);
    crate::tray::wake_ui();
    false
}
