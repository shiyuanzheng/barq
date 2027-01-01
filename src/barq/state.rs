//! App state shared between the sampler thread and the GPUI UI thread.
//! `Snapshot` = cheap hardware/driver state (1s cadence when visible).
//! `Slow` = background job results, toasts, per-operation pending state machine,
//! and UI-only transient state.
use crate::{energy, flip, its, media, net, saver, settings};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

/// Lightweight cached snapshot metadata for instant cold-start rendering.
#[derive(Clone, Debug, Default)]
pub struct PendingOp {
    pub label: &'static str,
    pub target_str: Option<String>,
    pub target_bool: Option<bool>,
    pub started_at: Option<Instant>,
}

/// Snapshot revision counter bumped only when real telemetry/hardware state changes.
pub static SNAP_REV: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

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
    pub mic_muted: Option<bool>,
    pub flip: Option<bool>,
    pub fn_lock: Option<bool>,
    pub kbd_bl: String,
    pub mon: crate::monitor::MonState,
    /// Unix epoch seconds when this snapshot was last verified from live sensors.
    pub updated_at: u64,
    /// True when showing cached values while the first live sample is in flight.
    pub is_stale: bool,
}

impl Default for Snapshot {
    fn default() -> Self {
        Self {
            perf: "unknown",
            usb: "?".into(),
            charge: "?".into(),
            battery: None,
            on_battery: false,
            saver_on: false,
            saver_mode: "balanced".into(),
            plan: String::new(),
            net_monitor: false,
            repair_count: 0,
            dolby_avail: false,
            dolby_on: false,
            dolby_profile: String::new(),
            dolby_profiles: Vec::new(),
            vsr_avail: false,
            denoise_on: false,
            mic_muted: None,
            flip: None,
            fn_lock: None,
            kbd_bl: "?".into(),
            mon: Default::default(),
            updated_at: 0,
            is_stale: true,
        }
    }
}

pub fn now_epoch_secs() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn snap_cache_path() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".into());
    std::path::Path::new(&base).join("Barq").join("snapshot.cache")
}

fn intern_perf(s: &str) -> &'static str {
    match s {
        "saving" => "saving",
        "intelligent" => "intelligent",
        "performance" => "performance",
        "geek" => "geek",
        _ => "unknown",
    }
}

/// Load last known real hardware/telemetry values from disk in <1 ms so the
/// first frame renders immediately without blocking on WMI/PDH/powercfg.
pub fn load_cached_snapshot() -> Snapshot {
    let mut s = Snapshot {
        saver_on: settings::get_bool("saver_on", false),
        saver_mode: settings::get("saver_mode").unwrap_or_else(|| "balanced".into()),
        net_monitor: settings::get_bool("net_monitor", true),
        repair_count: settings::get_u64("net_repair_count", 0),
        is_stale: true,
        ..Default::default()
    };
    let Ok(txt) = std::fs::read_to_string(snap_cache_path()) else {
        return s;
    };
    for line in txt.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        match k {
            "perf" => s.perf = intern_perf(v),
            "usb" => s.usb = v.to_string(),
            "charge" => s.charge = v.to_string(),
            "battery" => s.battery = v.parse().ok(),
            "on_battery" => s.on_battery = v == "1",
            "saver_on" => s.saver_on = v == "1",
            "saver_mode" => s.saver_mode = v.to_string(),
            "plan" => s.plan = v.to_string(),
            "net_monitor" => s.net_monitor = v == "1",
            "repair_count" => s.repair_count = v.parse().unwrap_or(s.repair_count),
            "dolby_avail" => s.dolby_avail = v == "1",
            "dolby_on" => s.dolby_on = v == "1",
            "dolby_profile" => s.dolby_profile = v.to_string(),
            "dolby_profiles" => {
                if !v.is_empty() {
                    s.dolby_profiles = v.split(',').map(|p| p.to_string()).collect();
                }
            }
            "vsr_avail" => s.vsr_avail = v == "1",
            "denoise_on" => s.denoise_on = v == "1",
            "flip" => s.flip = match v { "1" => Some(true), "0" => Some(false), _ => None },
            "fn_lock" => s.fn_lock = match v { "1" => Some(true), "0" => Some(false), _ => None },
            "kbd_bl" => s.kbd_bl = v.to_string(),
            "updated_at" => s.updated_at = v.parse().unwrap_or(0),
            "cpu_big" => s.mon.cards.cpu_big = v.to_string(),
            "cpu_sub" => s.mon.cards.cpu_sub = v.to_string(),
            "mem_big" => s.mon.cards.mem_big = v.to_string(),
            "mem_sub" => s.mon.cards.mem_sub = v.to_string(),
            "mem_pct" => {
                if let Ok(x) = v.parse::<f32>() {
                    s.mon.mem = vec![x];
                }
            }
            "gpu_big" => s.mon.cards.gpu_big = v.to_string(),
            "gpu_sub" => s.mon.cards.gpu_sub = v.to_string(),
            "disk_big" => s.mon.cards.disk_big = v.to_string(),
            "disk_unit" => s.mon.cards.disk_unit = v.to_string(),
            "disk_sub" => s.mon.cards.disk_sub = v.to_string(),
            "net_big" => s.mon.cards.net_big = v.to_string(),
            "net_unit" => s.mon.cards.net_unit = v.to_string(),
            "net_sub" => s.mon.cards.net_sub = v.to_string(),
            _ => {}
        }
    }
    s
}

/// Persist a tiny snapshot cache (<1 KB) for instant subsequent opens.
pub fn save_cached_snapshot(s: &Snapshot) {
    let p = snap_cache_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let flip_v = match s.flip {
        Some(true) => "1",
        Some(false) => "0",
        None => "",
    };
    let fn_lock_v = match s.fn_lock {
        Some(true) => "1",
        Some(false) => "0",
        None => "",
    };
    let mem_pct = s.mon.mem.last().copied().filter(|x| x.is_finite()).map(|x| format!("{x:.1}")).unwrap_or_default();
    let content = format!(
        "perf={}\nusb={}\ncharge={}\nbattery={}\non_battery={}\nsaver_on={}\nsaver_mode={}\nplan={}\nnet_monitor={}\nrepair_count={}\ndolby_avail={}\ndolby_on={}\ndolby_profile={}\ndolby_profiles={}\nvsr_avail={}\ndenoise_on={}\nflip={}\nfn_lock={}\nkbd_bl={}\nupdated_at={}\ncpu_big={}\ncpu_sub={}\nmem_big={}\nmem_sub={}\nmem_pct={}\ngpu_big={}\ngpu_sub={}\ndisk_big={}\ndisk_unit={}\ndisk_sub={}\nnet_big={}\nnet_unit={}\nnet_sub={}\n",
        s.perf,
        s.usb,
        s.charge,
        s.battery.map(|b| b.to_string()).unwrap_or_default(),
        if s.on_battery { 1 } else { 0 },
        if s.saver_on { 1 } else { 0 },
        s.saver_mode,
        s.plan.replace('\n', " "),
        if s.net_monitor { 1 } else { 0 },
        s.repair_count,
        if s.dolby_avail { 1 } else { 0 },
        if s.dolby_on { 1 } else { 0 },
        s.dolby_profile,
        s.dolby_profiles.join(","),
        if s.vsr_avail { 1 } else { 0 },
        if s.denoise_on { 1 } else { 0 },
        flip_v,
        fn_lock_v,
        s.kbd_bl,
        s.updated_at,
        s.mon.cards.cpu_big,
        s.mon.cards.cpu_sub,
        s.mon.cards.mem_big,
        s.mon.cards.mem_sub,
        mem_pct,
        s.mon.cards.gpu_big,
        s.mon.cards.gpu_sub,
        s.mon.cards.disk_big,
        s.mon.cards.disk_unit,
        s.mon.cards.disk_sub,
        s.mon.cards.net_big,
        s.mon.cards.net_unit,
        s.mon.cards.net_sub,
    );
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, content).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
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
    let fn_lock = drv.as_ref().and_then(|en| en.fn_lock().ok());
    let kbd_bl = drv.as_ref().and_then(|en| en.kbd_backlight().ok());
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
        mic_muted: media::mic_muted(),
        flip: if read_flip { flip::read().ok() } else { None },
        fn_lock,
        kbd_bl: kbd_bl.unwrap_or("?").to_string(),
        mon: Default::default(),
        updated_at: now_epoch_secs(),
        is_stale: false,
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
static SAMPLE_EPOCH: OnceLock<Instant> = OnceLock::new();
static LAST_SAMPLE_MS: AtomicU64 = AtomicU64::new(0);

pub fn mark_sample() {
    let epoch = *SAMPLE_EPOCH.get_or_init(Instant::now);
    LAST_SAMPLE_MS.store(epoch.elapsed().as_millis() as u64, Ordering::Relaxed);
}

/// 0..1 progress through the current sampling interval. Charts use this to
/// scroll/interpolate continuously between real 1s samples; values themselves
/// are never fabricated. Returns 0 when animation is disabled/paused.
pub fn chart_phase() -> f32 {
    if !settings::get_bool("anim", true) {
        return 0.0;
    }
    let interval = sample_interval();
    if interval <= 0.0 {
        return 0.0;
    }
    let Some(epoch) = SAMPLE_EPOCH.get() else {
        return 0.0;
    };
    let last = LAST_SAMPLE_MS.load(Ordering::Relaxed);
    if last == 0 {
        return 0.0;
    }
    let now = epoch.elapsed().as_millis() as u64;
    ((now.saturating_sub(last) as f32) / (interval * 1000.0)).clamp(0.0, 1.0)
}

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

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum CleanTab {
    #[default]
    Regular,
    Social,
    Large,
}

#[derive(Clone, Default)]
pub struct CleanState {
    pub tab: CleanTab,
    pub disks: Vec<crate::clean::DiskUsage>,
    pub scanning: bool,
    pub progress: Arc<Mutex<crate::clean::ScanProgress>>,
    // Regular
    pub regular_include_dev: bool,
    pub regular_scan: Option<Vec<crate::clean::CleanCat>>,
    pub regular_selected: HashSet<&'static str>,
    pub regular_expanded: HashSet<&'static str>,
    // Social
    pub social_custom_dirs: Vec<PathBuf>,
    pub social_roots: Vec<crate::clean::social::SocialRoot>,
    pub social_age: crate::clean::social::AgeFilter,
    pub social_kind: Option<crate::clean::social::SocialKind>,
    pub social_query: String,
    pub social_query_active: bool,
    pub social_scan: Option<Vec<crate::clean::social::SocialItem>>,
    pub social_selected: HashSet<PathBuf>,
    // Large
    pub large_drives: HashSet<char>,
    pub large_custom_dirs: Vec<PathBuf>,
    pub large_min_mb: u64,
    pub large_type: crate::clean::large::LargeType,
    pub large_sort: crate::clean::large::LargeSort,
    pub large_scan: Option<Vec<crate::clean::FileEntry>>,
    pub large_selected: HashSet<PathBuf>,
}

#[derive(Clone, Default)]
pub struct SpeedtestState {
    pub node_idx: usize,
    pub active_node: String,
    pub phase: crate::net::SpeedPhase,
    pub latency_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub down_mbps: Option<f64>,
    pub up_mbps: Option<f64>,
    /// Live 200ms download throughput samples (Mbps).
    pub down_samples: Vec<f32>,
    /// Live 200ms upload throughput samples (Mbps).
    pub up_samples: Vec<f32>,
    pub note: Option<String>,
    pub error: Option<String>,
    pub history: Vec<crate::net::SpeedRecord>,
    pub cancel: Option<Arc<AtomicBool>>,
}

#[derive(Clone, Default)]
pub struct Slow {
    pub diag: Option<Vec<(&'static str, String, bool)>>,
    pub diag_running: bool,
    pub speedtest: SpeedtestState,
    pub speedtest_modal_open: bool,
    pub speedtest_closing_at: Option<Instant>,
    pub busy: Option<String>,
    pub busy_at: Option<Instant>,
    pub toasts: Vec<Toast>,
    pub palette_open: bool,
    pub palette_closing_at: Option<Instant>,
    pub palette_query: String,
    pub palette_focus: bool,
    pub palette_idx: usize,
    pub drawer: Option<&'static str>,
    pub drawer_closing_at: Option<Instant>,
    pub drawer_closing_key: Option<&'static str>,
    /// Active Argus-style telemetry detail target (e.g. "cpu", "mem", "disk:0", "net:0", "gpu", "batt").
    pub detail_device: Option<String>,
    /// Active segment inside telemetry detail view: 0 = 概览, 1 = 详情.
    pub detail_tab: usize,
    /// True when the user jumped into Hardware -> 实时遥测 from an Overview card.
    pub detail_from_overview: bool,
    /// Active segment inside Hardware Info page: 0 = 实时遥测, 1 = 本机配置, 2 = 驱动更新.
    pub hw_tab: usize,
    pub settings_group: usize,
    pub mem_alert_dismissed_at: Option<Instant>,
    pub hw_hidden: bool,
    pub clean: CleanState,
    pub clean_confirm_delete: bool,
    pub clean_last_result: Option<String>,
    pub sensor_modal: bool,
    pub modal_closing_at: Option<Instant>,
    pub right_rail_open: bool,
    pub rail_closing_at: Option<Instant>,
    pub nav_collapsed: bool,
    /// Per-operation optimistic pending state machine (`idle → pending → success/error`).
    pub pending: HashMap<&'static str, PendingOp>,
    /// Count of unseen events while right rail is closed or hovered.
    pub unread_events: usize,
    /// True while pointer hovers right-rail event log (freezes row order).
    pub log_hovered: bool,
    /// Cached Win32 display mode & refresh rate enumeration.
    pub display_info: Option<crate::display::DisplayInfo>,
    /// Lenovo public catalog driver scan state.
    pub driver_scanning: bool,
    pub driver_scan: Option<crate::driver_catalog::CatalogScanResult>,
    pub driver_error: Option<String>,
    pub driver_show_up_to_date: bool,
    pub driver_busy_id: Option<String>,
    pub driver_confirm_bios: Option<crate::driver_catalog::CatalogEntry>,
    /// Sensor CSV history curve viewer state in telemetry detail.
    pub record_curve_open: bool,
    pub record_curve_metric: usize,
}

impl Slow {
    pub fn open_rail(&mut self) {
        self.right_rail_open = true;
        self.rail_closing_at = None;
        self.unread_events = 0;
    }

    pub fn request_close_rail(&mut self) {
        if !self.right_rail_open && self.rail_closing_at.is_none() {
            return;
        }
        self.right_rail_open = false;
        self.log_hovered = false;
        self.unread_events = 0;
        if super::theme::motion::enabled() {
            self.rail_closing_at = Some(Instant::now());
        } else {
            self.rail_closing_at = None;
        }
    }

    pub fn open_palette(&mut self) {
        self.palette_open = true;
        self.palette_closing_at = None;
        self.palette_query.clear();
        self.palette_idx = 0;
        self.palette_focus = true;
    }

    pub fn request_close_palette(&mut self) {
        if !self.palette_open && self.palette_closing_at.is_none() {
            return;
        }
        self.palette_open = false;
        if super::theme::motion::enabled() {
            self.palette_closing_at = Some(Instant::now());
        } else {
            self.palette_closing_at = None;
        }
    }

    pub fn open_sensor_modal(&mut self) {
        self.sensor_modal = true;
        self.modal_closing_at = None;
    }

    pub fn request_close_sensor_modal(&mut self) {
        if !self.sensor_modal && self.modal_closing_at.is_none() {
            return;
        }
        self.sensor_modal = false;
        if super::theme::motion::enabled() {
            self.modal_closing_at = Some(Instant::now());
        } else {
            self.modal_closing_at = None;
        }
    }

    pub fn open_speedtest_modal(&mut self) {
        self.speedtest_modal_open = true;
        self.speedtest_closing_at = None;
    }

    pub fn request_close_speedtest_modal(&mut self) {
        if !self.speedtest_modal_open && self.speedtest_closing_at.is_none() {
            return;
        }
        self.speedtest_modal_open = false;
        if super::theme::motion::enabled() {
            self.speedtest_closing_at = Some(Instant::now());
        } else {
            self.speedtest_closing_at = None;
        }
    }

    pub fn request_close_drawer(&mut self) {
        if let Some(k) = self.drawer.take() {
            if super::theme::motion::enabled() {
                self.drawer_closing_key = Some(k);
                self.drawer_closing_at = Some(Instant::now());
            } else {
                self.drawer_closing_key = None;
                self.drawer_closing_at = None;
            }
        }
    }

    pub fn has_closing_overlay(&self) -> bool {
        self.rail_closing_at.is_some()
            || self.palette_closing_at.is_some()
            || self.modal_closing_at.is_some()
            || self.speedtest_closing_at.is_some()
            || self.drawer_closing_at.is_some()
    }

    pub fn tick_closing_overlays(&mut self) -> bool {
        let ttl = Duration::from_millis(super::theme::motion::FAST_MS + 16);
        let mut changed = false;
        if self.rail_closing_at.map(|t| t.elapsed() >= ttl).unwrap_or(false) {
            self.rail_closing_at = None;
            changed = true;
        }
        if self.palette_closing_at.map(|t| t.elapsed() >= ttl).unwrap_or(false) {
            self.palette_closing_at = None;
            changed = true;
        }
        if self.modal_closing_at.map(|t| t.elapsed() >= ttl).unwrap_or(false) {
            self.modal_closing_at = None;
            changed = true;
        }
        if self.speedtest_closing_at.map(|t| t.elapsed() >= ttl).unwrap_or(false) {
            self.speedtest_closing_at = None;
            changed = true;
        }
        if self.drawer_closing_at.map(|t| t.elapsed() >= ttl).unwrap_or(false) {
            self.drawer_closing_at = None;
            self.drawer_closing_key = None;
            changed = true;
        }
        changed
    }
}

impl Slow {
    pub fn with_settings() -> Self {
        let disks = crate::clean::disks();
        let social_custom_dirs = crate::clean::load_custom_dirs("clean_custom_social");
        let social_roots = crate::clean::social::discover_roots(&social_custom_dirs);
        let large_custom_dirs = crate::clean::load_custom_dirs("clean_custom_large");
        let mut large_drives = HashSet::new();
        if disks.iter().any(|d| d.letter == 'C') {
            large_drives.insert('C');
        } else if let Some(first) = disks.first() {
            large_drives.insert(first.letter);
        } else {
            large_drives.insert('C');
        }
        let speed_history = crate::net::load_speed_history();
        Self {
            right_rail_open: settings::get_bool("right_rail", false),
            nav_collapsed: settings::get_bool("nav_collapsed", false),
            speedtest: SpeedtestState {
                history: speed_history,
                ..Default::default()
            },
            clean: CleanState {
                disks,
                social_custom_dirs,
                social_roots,
                large_drives,
                large_custom_dirs,
                large_min_mb: 500,
                ..Default::default()
            },
            ..Default::default()
        }
    }
}

/// Begin a per-operation optimistic pending state (blocks duplicate submits of
/// the same key without locking unrelated controls).
pub fn begin_pending(
    slow: &Arc<Mutex<Slow>>,
    key: &'static str,
    label: &'static str,
    target_str: Option<String>,
    target_bool: Option<bool>,
) -> bool {
    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(existing) = g.pending.get(key) {
        if existing.started_at.map(|t| t.elapsed() < BUSY_MAX).unwrap_or(false) {
            return false;
        }
    }
    g.pending.insert(
        key,
        PendingOp {
            label,
            target_str,
            target_bool,
            started_at: Some(Instant::now()),
        },
    );
    true
}

pub fn finish_pending(slow: &mut Slow, key: &'static str) {
    slow.pending.remove(key);
}

pub fn is_pending(slow: &Arc<Mutex<Slow>>, key: &'static str) -> bool {
    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
    let expired = g
        .pending
        .get(key)
        .and_then(|p| p.started_at)
        .map(|t| t.elapsed() >= BUSY_MAX)
        .unwrap_or(false);
    if expired {
        g.pending.remove(key);
        return false;
    }
    g.pending.contains_key(key)
}

/// Effective optimistic string state for a control (`pending` target wins over `snap`).
pub fn effective_str<'a>(slow: &Arc<Mutex<Slow>>, key: &'static str, fallback: &'a str) -> String {
    let g = slow.lock().unwrap_or_else(|e| e.into_inner());
    g.pending
        .get(key)
        .and_then(|p| p.target_str.clone())
        .unwrap_or_else(|| fallback.to_string())
}

/// Effective optimistic bool state for a switch (`pending` target wins over `snap`).
pub fn effective_bool(slow: &Arc<Mutex<Slow>>, key: &'static str, fallback: bool) -> bool {
    let g = slow.lock().unwrap_or_else(|e| e.into_inner());
    g.pending
        .get(key)
        .and_then(|p| p.target_bool)
        .unwrap_or(fallback)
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
