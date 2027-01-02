#![
allow(non_snake_case)]
//! Hardware monitoring: CPU% (GetSystemTimes differential), memory
//! (GlobalMemoryStatusEx), disk rate/activity (PDH English counters), network
//! throughput (GetIfTable2 64-bit byte deltas via telemetry::net), GPU engine
//! utilization (PDH multi-instance array, task-manager grouping: sum per
//! engine type, max across types), CPU clock (CallNtPowerInformation).
//! One sample() per 1s tick from the sampler thread; UI reads snapshot() only.
use crate::ffi::wide;
use pawnio::intel_msr::{
    decode_intel_pkg_temp, decode_rapl_energy_unit, decode_rapl_watts, decode_tjmax,
};
use pawnio::PawnIoModule;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, OnceLock};
use std::time::Instant;

const CAP: usize = 60;
static CORES: OnceLock<usize> = OnceLock::new();

// Scratch channels written by the sampler tick, drained by view().
static CORE_LOADS: Mutex<Vec<f32>> = Mutex::new(Vec::new());
static SELF_CPU: AtomicF32 = AtomicF32::new(f32::NAN);
static SELF_MEM: AtomicF32 = AtomicF32::new(f32::NAN);
static SAMPLE_SECS: AtomicF32 = AtomicF32::new(1.0);
static SAMPLE_NOTE: AtomicU8 = AtomicU8::new(0);
static GPU_DED_MB: AtomicF32 = AtomicF32::new(f32::NAN);

/// Minimal atomic f32 (bit-pattern in AtomicU32; relaxed sampler use only).
pub struct AtomicF32(std::sync::atomic::AtomicU32);
impl AtomicF32 {
    pub const fn new(v: f32) -> Self { Self(std::sync::atomic::AtomicU32::new(v.to_bits())) }
    pub fn load(&self, o: Ordering) -> f32 { f32::from_bits(self.0.load(o)) }
    pub fn store(&self, v: f32, o: Ordering) { self.0.store(v.to_bits(), o) }
}

/// Called by the sampler thread each tick: publish self footprint + cadence.
pub fn publish_meta(self_cpu: f32, self_mem: f32, secs: f32, note: u8) {
    SELF_CPU.store(self_cpu, Ordering::Relaxed);
    SELF_MEM.store(self_mem, Ordering::Relaxed);
    SAMPLE_SECS.store(secs, Ordering::Relaxed);
    SAMPLE_NOTE.store(note, Ordering::Relaxed);
}

/// Cadence-only update for the hidden branch (keeps last self readings).
pub fn publish_meta_last(secs: f32, note: u8) {
    SAMPLE_SECS.store(secs, Ordering::Relaxed);
    SAMPLE_NOTE.store(note, Ordering::Relaxed);
}

fn note_str(v: u8) -> &'static str {
    match v {
        1 => "窗口隐藏",
        2 => "已暂停",
        _ => "窗口可见",
    }
}

/// P/E classification via CPUID leaf 0x1A (Intel hybrid). Enumerates logical
/// processors by pinning briefly; returns 'P'/'E' per core, '?' when the
/// probe is unavailable. Cached for the process lifetime.
pub fn core_kinds() -> &'static [u8] {
    static KINDS: OnceLock<Vec<u8>> = OnceLock::new();
    KINDS.get_or_init(|| {
        let n = *CORES.get_or_init(|| std::thread::available_parallelism().map(|c| c.get()).unwrap_or(1));
        let mut out = vec![b'?'; n];
        #[cfg(target_arch = "x86_64")]
        unsafe {
            // leaf 0 max
            let max = std::arch::x86_64::__cpuid(0).eax;
            if max < 0x1A {
                return out;
            }
            let h = GetCurrentThread();
            for (i, slot) in out.iter_mut().enumerate().take(64) {
                let prev = SetThreadAffinityMask(h, 1usize << i);
                if prev == 0 {
                    break;
                }
                let r = std::arch::x86_64::__cpuid_count(0x1A, 0);
                SetThreadAffinityMask(h, prev);
                let native = (r.eax >> 24) & 0xFF;
                *slot = match native {
                    0x40 => b'P',
                    0x20 => b'E',
                    _ => b'?',
                };
            }
        }
        out
    })
}

/// Pair a value ring with the monotonic sample timestamps (ms) for Argus charts.
pub fn zip_series(ts: &[f64], vals: &[f32]) -> Vec<(f64, Option<f64>)> {
    let n = vals.len();
    if n == 0 {
        return Vec::new();
    }
    if ts.len() == n {
        return ts
            .iter()
            .zip(vals.iter())
            .map(|(&t, &v)| (t, if v.is_finite() { Some(v as f64) } else { None }))
            .collect();
    }
    // Align from the tail when a device/sensor history is shorter than sample_ts.
    if ts.len() > n {
        let tail = &ts[ts.len() - n..];
        return tail
            .iter()
            .zip(vals.iter())
            .map(|(&t, &v)| (t, if v.is_finite() { Some(v as f64) } else { None }))
            .collect();
    }
    let end_ms = ts.last().copied().unwrap_or_else(crate::barq::charts::monotonic_ms);
    crate::barq::charts::synthetic_series(vals, end_ms, 1000.0)
}

#[derive(Clone)]
pub struct MonState {
    /// Monotonic sample timestamps in milliseconds, aligned with `cpu`/`mem`/`rw`/`net`/`gpu`.
    pub sample_ts: Vec<f64>,
    pub cpu: Vec<f32>,
    pub mem: Vec<f32>,
    pub rw: Vec<f32>,
    pub net: Vec<f32>,
    pub net_rx: Vec<f32>,
    pub net_tx: Vec<f32>,
    pub gpu: Vec<f32>,
    /// Per-logical-core utilization (PDH Processor Information), NaN when absent.
    pub cores: Vec<f32>,
    /// Per-logical-core frequency in MHz (CallNtPowerInformation).
    pub core_freqs_mhz: Vec<f32>,
    /// 'P' / 'E' / '?' per logical core (CPUID core-type probe).
    pub core_kinds: &'static [u8],
    /// Live CPU frequency in GHz (effective when sensor active, else OS reported).
    pub cpu_freq_ghz: f32,
    /// Live CPU package power in watts (NAN when sensor off).
    pub cpu_power_w: f32,
    /// Physical memory used and total in bytes.
    pub mem_used_bytes: u64,
    pub mem_total_bytes: u64,
    /// Committed memory used and limit in bytes (pagefile + physical).
    pub mem_commit_bytes: u64,
    pub mem_commit_limit_bytes: u64,
    /// P-core and E-core average live frequency in GHz.
    pub p_core_avg_ghz: Option<f32>,
    pub e_core_avg_ghz: Option<f32>,
    /// Session battery power min/max in watts (signed: negative = discharging).
    pub batt_min_w: Option<f32>,
    pub batt_max_w: Option<f32>,
    /// Per-physical-disk telemetry (Argus-adapted).
    pub disks: Vec<crate::telemetry::disk::DiskSnapshot>,
    /// Per-network-adapter telemetry (Argus-adapted, WLAN/Tailscale/FlClash separated).
    pub nics: Vec<crate::telemetry::net::NicSnapshot>,
    /// 60-second CPU temperature & power history and internal sensors.
    pub thermal_power: crate::telemetry::sensors::ThermalPowerSummary,
    /// Honest PawnIO driver / authorization status.
    pub pawnio_status: crate::telemetry::sensors::PawnIoStatus,
    /// Optional GPU power/temperature from vendor API.
    pub gpu_extra: crate::telemetry::gpu::GpuExtra,
    /// Top GPU-consuming process (name, utilization %) from PDH GPU Engine pid attribution.
    pub gpu_top_proc: Option<(String, f32)>,
    /// Native Windows IOCTL battery telemetry.
    pub batt: crate::telemetry::battery::BatteryTelemetry,
    /// Self footprint: process CPU% (whole machine) and working set MB.
    pub self_cpu: f32,
    pub self_mem_mb: f32,
    /// Current sampler interval in seconds and why (shown in the status bar).
    pub sample_secs: f32,
    pub sample_note: &'static str,
    /// GPU dedicated memory usage in MB (NAN when counters unavailable).
    pub gpu_ded_mb: f32,
    /// Battery percent history (slow ring, ~1/min) for the 24h trend.
    pub batt_hist: Vec<f32>,
    /// Disk active time % (NAN when unavailable) — drives card status word (P2-5).
    pub disk_act: f32,
    /// CPU temperature in °C (NAN when the sensor is off); drives the warn dot.
    pub temp_c: f32,
    pub sensor_state: u8,
    /// Preformatted monitor-card texts, refreshed by the sampler (1 Hz) so
    /// the UI thread does no per-frame number formatting.
    pub cards: MonCards,
}

/// Display strings for the overview monitor cards.
#[derive(Clone, Default)]
pub struct MonCards {
    pub cpu_big: String,
    pub cpu_sub: String,
    pub mem_big: String,
    pub mem_sub: String,
    pub disk_big: String,
    pub disk_unit: String,
    pub disk_sub: String,
    pub net_big: String,
    pub net_unit: String,
    pub net_sub: String,
    pub gpu_big: String,
    pub gpu_sub: String,
    pub disk_ymax: f32,
    pub net_ymax: f32,
}

impl Default for MonState {
    fn default() -> Self {
        MonState {
            sample_ts: Vec::new(),
            cpu: Vec::new(),
            mem: Vec::new(),
            rw: Vec::new(),
            net: Vec::new(),
            net_rx: Vec::new(),
            net_tx: Vec::new(),
            gpu: Vec::new(),
            cores: Vec::new(),
            core_freqs_mhz: Vec::new(),
            core_kinds: &[],
            cpu_freq_ghz: f32::NAN,
            cpu_power_w: f32::NAN,
            mem_used_bytes: 0,
            mem_total_bytes: 0,
            mem_commit_bytes: 0,
            mem_commit_limit_bytes: 0,
            p_core_avg_ghz: None,
            e_core_avg_ghz: None,
            batt_min_w: None,
            batt_max_w: None,
            disks: Vec::new(),
            nics: Vec::new(),
            thermal_power: crate::telemetry::sensors::ThermalPowerSummary::default(),
            pawnio_status: crate::telemetry::sensors::PawnIoStatus::NotInstalled,
            gpu_extra: crate::telemetry::gpu::GpuExtra::default(),
            gpu_top_proc: None,
            batt: crate::telemetry::battery::BatteryTelemetry::default(),
            self_cpu: f32::NAN,
            self_mem_mb: f32::NAN,
            sample_secs: 1.0,
            sample_note: "窗口可见",
            gpu_ded_mb: f32::NAN,
            batt_hist: Vec::new(),
            disk_act: f32::NAN,
            temp_c: f32::NAN,
            sensor_state: 0,
            cards: MonCards::default(),
        }
    }
}

struct Monitor {
    sample_ts: VecDeque<f64>,
    cpu: VecDeque<f32>,
    mem: VecDeque<f32>,
    rw: VecDeque<f32>,
    act: VecDeque<f32>,
    net: VecDeque<f32>,
    net_rx: VecDeque<f32>,
    net_tx: VecDeque<f32>,
    gpu: VecDeque<f32>,
    mem_used: u64,
    mem_total: u64,
    mem_commit: u64,
    mem_commit_limit: u64,
    batt_min_w: Option<f32>,
    batt_max_w: Option<f32>,
    last_batt_w: Option<f32>,
    disk_ok: bool,
    net_ok: bool,
    gpu_ok: bool,
    gpu_type: String,
    last_gpu: f32,
    freq_mhz: f32,
    last_rx: f32,
    last_tx: f32,
    temp_c: f32,
    power_w: f32,
    eff_mhz: f32,
    sensor_fails: u32,
    prev_idle: u64,
    prev_total: u64,
    cpu_ok: bool,
    query: usize,
    c_r: usize,
    c_w: usize,
    c_idle: usize,
    gpu_query: usize,
    gpu_counters: Vec<(usize, String, Option<u32>)>,
    gpu_top_proc: Option<(String, f32)>,
    pid_name_cache: std::collections::HashMap<u32, String>,
    gpu_expand_at: u32,
    gpu_ticks: u32,
    core_counters: Vec<usize>,
    core_ok: bool,
    core_tried: bool,
    gpu_mem_counters: Vec<usize>,
    gpu_mem_ok: bool,
    gpu_mem_tried: bool,
    pdh_ok: bool,
    pdh_failed: bool,
    pdh_ticks: u32,
    core_freqs_mhz: Vec<f32>,
    core_vid_v: f32,
    tjmax_c: f32,
    power_limits: crate::telemetry::sensors::PowerLimits,
    disk_tracker: crate::telemetry::disk::DiskTracker,
    net_tracker: crate::telemetry::net::NetTracker,
    sensor_hist: crate::telemetry::sensors::SensorHistory,
    last_disks: Vec<crate::telemetry::disk::DiskSnapshot>,
    last_nics: Vec<crate::telemetry::net::NicSnapshot>,
    last_gpu_extra: crate::telemetry::gpu::GpuExtra,
    last_batt: crate::telemetry::battery::BatteryTelemetry,
    pawnio_present: Option<bool>,
    tick_count: u32,
}

impl Monitor {
    fn new() -> Self {
        Monitor {
            sample_ts: VecDeque::new(),
            cpu: VecDeque::new(),
            mem: VecDeque::new(),
            rw: VecDeque::new(),
            act: VecDeque::new(),
            net: VecDeque::new(),
            net_rx: VecDeque::new(),
            net_tx: VecDeque::new(),
            gpu: VecDeque::new(),
            mem_used: 0,
            mem_total: 0,
            mem_commit: 0,
            mem_commit_limit: 0,
            batt_min_w: None,
            batt_max_w: None,
            last_batt_w: None,
            disk_ok: false,
            net_ok: false,
            gpu_ok: false,
            gpu_type: String::new(),
            last_gpu: f32::NAN,
            freq_mhz: f32::NAN,
            last_rx: f32::NAN,
            last_tx: f32::NAN,
            temp_c: f32::NAN,
            power_w: f32::NAN,
            eff_mhz: f32::NAN,
            sensor_fails: 0,
            prev_idle: 0,
            prev_total: 0,
            cpu_ok: false,
            query: 0,
            c_r: 0,
            c_w: 0,
            c_idle: 0,
            gpu_query: 0,
            gpu_counters: Vec::new(),
            gpu_top_proc: None,
            pid_name_cache: std::collections::HashMap::new(),
            gpu_expand_at: 0,
            gpu_ticks: 0,
            core_counters: Vec::new(),
            core_ok: false,
            core_tried: false,
            gpu_mem_counters: Vec::new(),
            gpu_mem_ok: false,
            gpu_mem_tried: false,
            pdh_ok: false,
            pdh_failed: false,
            pdh_ticks: 0,
            core_freqs_mhz: Vec::new(),
            core_vid_v: f32::NAN,
            tjmax_c: f32::NAN,
            power_limits: crate::telemetry::sensors::PowerLimits::default(),
            disk_tracker: crate::telemetry::disk::DiskTracker::new(),
            net_tracker: crate::telemetry::net::NetTracker::new(),
            sensor_hist: crate::telemetry::sensors::SensorHistory::new(),
            last_disks: Vec::new(),
            last_nics: Vec::new(),
            last_gpu_extra: crate::telemetry::gpu::GpuExtra::default(),
            last_batt: crate::telemetry::battery::BatteryTelemetry::default(),
            pawnio_present: None,
            tick_count: 0,
        }
    }

    fn push(dq: &mut VecDeque<f32>, v: f32) {
        if dq.len() == CAP {
            dq.pop_front();
        }
        dq.push_back(v);
    }

    fn push_ts(dq: &mut VecDeque<f64>, v: f64) {
        if dq.len() == CAP {
            dq.pop_front();
        }
        dq.push_back(v);
    }

    fn tick(&mut self) {
        let tick_ts_ms = crate::barq::charts::monotonic_ms();
        Self::push_ts(&mut self.sample_ts, tick_ts_ms);
        // CPU: GetSystemTimes differential (kernel includes idle; total = kernel + user)
        let mut idle = FILETIME { lo: 0, hi: 0 };
        let mut kernel = FILETIME { lo: 0, hi: 0 };
        let mut user = FILETIME { lo: 0, hi: 0 };
        let mut cpu = f32::NAN;
        unsafe {
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) != 0 {
                let i = (idle.lo as u64) | ((idle.hi as u64) << 32);
                let k = (kernel.lo as u64) | ((kernel.hi as u64) << 32);
                let u = (user.lo as u64) | ((user.hi as u64) << 32);
                let total = k + u;
                if self.cpu_ok && total > self.prev_total {
                    let td = (total - self.prev_total) as f32;
                    let idl = i.saturating_sub(self.prev_idle) as f32;
                    cpu = ((1.0 - idl / td) * 100.0).clamp(0.0, 100.0);
                }
                self.prev_idle = i;
                self.prev_total = total;
                self.cpu_ok = true;
            }
        }
        Self::push(&mut self.cpu, cpu);

        // Memory: GlobalMemoryStatusEx (task-manager "in use" = total - available)
        unsafe {
            let mut ms: MEMORYSTATUSEX = std::mem::zeroed();
            ms.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut ms) != 0 {
                self.mem_used = ms.ullTotalPhys.saturating_sub(ms.ullAvailPhys);
                self.mem_total = ms.ullTotalPhys;
                self.mem_commit = ms.ullTotalPageFile.saturating_sub(ms.ullAvailPageFile);
                self.mem_commit_limit = ms.ullTotalPageFile;
            }
        }
        let mem_pct = if self.mem_total > 0 {
            self.mem_used as f32 / self.mem_total as f32 * 100.0
        } else {
            f32::NAN
        };
        Self::push(&mut self.mem, mem_pct);

        // Disk + GPU: PDH persistent query, English counter paths (locale-independent)
        if !self.pdh_ok && !self.pdh_failed {
            unsafe {
                let mut q = 0usize;
                if PdhOpenQueryW(std::ptr::null(), 0, &mut q) == 0 {
                    let r = PdhAddEnglishCounterW(q, wide("\\PhysicalDisk(_Total)\\Disk Read Bytes/sec").as_ptr(), 0, &mut self.c_r);
                    let w = PdhAddEnglishCounterW(q, wide("\\PhysicalDisk(_Total)\\Disk Write Bytes/sec").as_ptr(), 0, &mut self.c_w);
                    let ic = PdhAddEnglishCounterW(q, wide("\\PhysicalDisk(_Total)\\% Idle Time").as_ptr(), 0, &mut self.c_idle);
                    if r == 0 && w == 0 && ic == 0 {
                        self.query = q;
                        self.pdh_ok = true;
                        // Prime PDH baseline + GPU counters immediately on first init
                        // (runs on background sampler thread, never blocks UI first frame)
                        // so tick 1 already produces real Disk and GPU values.
                        if PdhCollectQueryData(self.query) == 0 {
                            self.pdh_ticks = 1;
                        }
                        self.gpu_ok = true;
                        let _ = self.gpu_max();
                        std::thread::sleep(std::time::Duration::from_millis(80));
                    } else {
                        PdhCloseQuery(q);
                        self.pdh_failed = true;
                    }
                } else {
                    self.pdh_failed = true;
                }
            }
        }
        self.disk_ok = self.pdh_ok;
        let mut rw = f32::NAN;
        let mut act = f32::NAN;
        let mut gpu = f32::NAN;
        if self.pdh_ok {
            unsafe {
                if PdhCollectQueryData(self.query) == 0 {
                    self.pdh_ticks += 1;
                    // rate/derived counters only valid from the 2nd collection
                    if self.pdh_ticks >= 2 {
                        if let (Some(r), Some(w), Some(ip)) =
                            (fmt_counter(self.c_r), fmt_counter(self.c_w), fmt_counter(self.c_idle))
                        {
                            rw = (r + w) as f32;
                            act = (100.0 - ip as f32).clamp(0.0, 100.0);
                        }
                        if self.gpu_ok && (!self.last_gpu.is_finite() || self.pdh_ticks % 2 == 0 || self.gpu_ticks < 2) {
                            let (mx, ty) = self.gpu_max();
                            gpu = mx;
                            if mx.is_finite() {
                                self.last_gpu = mx;
                                if !ty.is_empty() {
                                    self.gpu_type = ty;
                                }
                            }
                        } else if self.gpu_ok && self.last_gpu.is_finite() {
                            gpu = self.last_gpu;
                        }
                    }
                }
            }
        }
        Self::push(&mut self.rw, rw);
        Self::push(&mut self.act, act);
        Self::push(&mut self.gpu, gpu);

        // Per-core utilization: individual Processor Information counters
        // (the ArrayW API crashes natively on this machine, same as GPU #106).
        if self.pdh_ok && !self.core_tried {
            self.core_tried = true;
            let n = *CORES.get_or_init(|| std::thread::available_parallelism().map(|c| c.get()).unwrap_or(1));
            let mut ok = true;
            for i in 0..n.min(64) {
                let path = format!("\\Processor Information(0,{i})\\% Processor Time");
                let mut h = 0usize;
                if unsafe { PdhAddEnglishCounterW(self.query, wide(&path).as_ptr(), 0, &mut h) } == 0 {
                    self.core_counters.push(h);
                } else {
                    ok = false;
                    break;
                }
            }
            self.core_ok = ok && !self.core_counters.is_empty();
        }
        if self.core_ok {
            let mut loads = CORE_LOADS.lock().unwrap_or_else(|e| e.into_inner());
            for &h in &self.core_counters {
                loads.push(fmt_counter(h).map(|v| (v as f32).clamp(0.0, 100.0)).unwrap_or(f32::NAN));
            }
        }

        // GPU dedicated memory (sum over adapter instances), tried once.
        if self.pdh_ok && !self.gpu_mem_tried {
            self.gpu_mem_tried = true;
            for path in expand_wildcard("\\GPU Adapter Memory(*)\\Dedicated Usage") {
                let mut h = 0usize;
                if unsafe { PdhAddEnglishCounterW(self.query, wide(&path).as_ptr(), 0, &mut h) } == 0 {
                    self.gpu_mem_counters.push(h);
                }
            }
            self.gpu_mem_ok = !self.gpu_mem_counters.is_empty();
        }
        if self.gpu_mem_ok {
            let mut sum = 0.0f64;
            let mut any = false;
            for &h in &self.gpu_mem_counters {
                if let Some(v) = fmt_counter(h) {
                    sum += v;
                    any = true;
                }
            }
            GPU_DED_MB.store(if any { (sum / 1_048_576.0) as f32 } else { f32::NAN }, Ordering::Relaxed);
        }

        // Per-physical-disk telemetry (Argus-adapted)
        self.last_disks = self.disk_tracker.sample();

        // Per-adapter 64-bit network telemetry via GetIfTable2 (Argus-adapted)
        let (rx, tx, nics) = self.net_tracker.sample();
        self.last_nics = nics;
        self.last_rx = rx;
        self.last_tx = tx;
        self.net_ok = !self.last_nics.is_empty() || rx.is_finite();
        Self::push(
            &mut self.net,
            if rx.is_finite() && tx.is_finite() { rx + tx } else { f32::NAN },
        );
        Self::push(
            &mut self.net_rx,
            if rx.is_finite() { rx.max(0.0) } else { f32::NAN },
        );
        Self::push(
            &mut self.net_tx,
            if tx.is_finite() { tx.max(0.0) } else { f32::NAN },
        );

        // CPU clock: CallNtPowerInformation(ProcessorInformation) — also record per-core MHz
        unsafe {
            let cores = *CORES.get_or_init(|| std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1));
            let cnt = cores.min(64);
            let mut buf = [0u32; 6 * 64];
            let st = CallNtPowerInformation(11, std::ptr::null(), 0, buf.as_mut_ptr() as *mut c_void, (buf.len() * 4) as u32);
            if st == 0 && cnt > 0 {
                let mut sum = 0u64;
                self.core_freqs_mhz.clear();
                for i in 0..cnt {
                    let mhz = buf[i * 6 + 2];
                    sum += mhz as u64;
                    self.core_freqs_mhz.push(mhz as f32);
                }
                self.freq_mhz = sum as f32 / cnt as f32;
            }
        }

        // PawnIO sensor: temperature / package power / effective freq / core VID
        if SENSOR_ON.load(Ordering::Relaxed) {
            let mut g = SENSOR.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(rt) = g.as_mut() {
                self.tjmax_c = rt.tjmax as f32;
                if self.pdh_ticks % 5 == 0 || self.power_limits.pl1_w.is_none() {
                    let lim = rt.power_limits();
                    PL1_W.store(lim.pl1_w.unwrap_or(f32::NAN), Ordering::Relaxed);
                    self.power_limits = lim;
                }
                match rt.sample() {
                    Ok((tc, pw, ef, vid)) => {
                        if self.sensor_fails != 0 || !self.temp_c.is_finite() {
                            eprintln!("[sensor] first reading: temp={tc:.1}C power={pw:.2}W eff={ef:.0}MHz vid={vid:.3}V");
                        }
                        self.sensor_fails = 0;
                        self.temp_c = tc;
                        self.power_w = pw;
                        self.eff_mhz = ef;
                        self.core_vid_v = vid;
                    }
                    Err(()) => {
                        self.sensor_fails += 1;
                        if self.sensor_fails == 3 {
                            rt.reload_from_cache();
                        }
                        if self.sensor_fails > 3 {
                            SENSOR_ON.store(false, Ordering::Relaxed);
                            SENSOR_ERR.store(true, Ordering::Relaxed);
                            self.temp_c = f32::NAN;
                            self.power_w = f32::NAN;
                            self.eff_mhz = f32::NAN;
                            self.core_vid_v = f32::NAN;
                            eprintln!("[sensor] read failures exceeded limit, auto-disabled");
                            SENSOR_EVENTS
                                .lock()
                                .unwrap_or_else(|e| e.into_inner())
                                .push("传感器读取连续失败，已停用".into());
                        }
                    }
                }
            }
        } else {
            self.temp_c = f32::NAN;
            self.power_w = f32::NAN;
            self.eff_mhz = f32::NAN;
            self.core_vid_v = f32::NAN;
            self.tjmax_c = f32::NAN;
            self.power_limits = crate::telemetry::sensors::PowerLimits::default();
            PL1_W.store(f32::NAN, Ordering::Relaxed);
            if self.pawnio_present.is_none() || self.tick_count % 30 == 0 {
                self.pawnio_present = Some(crate::telemetry::sensors::probe_pawnio_driver_present());
            }
        }
        self.sensor_hist.push(self.temp_c, self.power_w);

        // Supplemental GPU extra (2s cadence) & native battery IOCTL (5s cadence)
        if self.tick_count % 2 == 0 {
            self.last_gpu_extra = crate::telemetry::gpu::sample_gpu_extra();
        }
        if self.tick_count % 5 == 0 {
            self.last_batt = crate::telemetry::battery::sample_battery();
            if let Some(w) = self.last_batt.watts() {
                crate::telemetry::battery::update_battery_power_extremes(
                    &mut self.batt_min_w,
                    &mut self.batt_max_w,
                    &mut self.last_batt_w,
                    w,
                );
            }
        }
        // Optional low-overhead CSV sensor recorder reusing current tick values.
        if crate::telemetry::recorder::is_enabled() {
            let ts_epoch_s = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let batt_pct = match (self.last_batt.remaining_mwh, self.last_batt.full_mwh) {
                (Some(r), Some(f)) if f > 0 => Some(((r as f64 / f as f64) * 100.0).round().clamp(0.0, 100.0) as u8),
                _ => None,
            };
            let sample = crate::telemetry::recorder::SensorSample {
                ts_epoch_s,
                cpu_pct: self.cpu.back().copied().filter(|v| v.is_finite()).unwrap_or(0.0),
                cpu_temp_c: self.temp_c.is_finite().then_some(self.temp_c),
                cpu_pkg_w: self.power_w.is_finite().then_some(self.power_w),
                mem_pct: self.mem.back().copied().filter(|v| v.is_finite()).unwrap_or(0.0),
                gpu_pct: self.gpu.back().copied().filter(|v| v.is_finite()).unwrap_or(0.0),
                gpu_temp_c: self.last_gpu_extra.temp_c,
                gpu_power_w: self.last_gpu_extra.power_w,
                batt_pct,
                batt_w: self.last_batt.watts(),
                batt_temp_c: self.last_batt.temp_c,
                net_rx_bps: if self.last_rx.is_finite() { self.last_rx.max(0.0) as u64 } else { 0 },
                net_tx_bps: if self.last_tx.is_finite() { self.last_tx.max(0.0) as u64 } else { 0 },
            };
            crate::telemetry::recorder::record_sample(&sample);
        }
        self.tick_count = self.tick_count.wrapping_add(1);
    }

    /// GPU utilization, task-manager semantics: sum instances per engine type,
    /// then take the max across engine types (NOT a global sum).
    ///
    /// Uses per-instance counters read via PdhGetFormattedCounterValue:
    /// PdhGetFormattedCounterArrayW crashes natively inside pdh.dll on this
    /// machine (0xC0000005 at fixed offset, probe-verified for every call
    /// shape incl. canonical NULL-buffer sizing — see #106). Instances are
    /// re-expanded every 45 ticks because they come and go with processes.
    fn gpu_max(&mut self) -> (f32, String) {
        // Keep GPU Engine counters in their own query collected at 2s cadence:
        // Windows can expose 800+ instances (many with empty engtype_).
        if self.gpu_query == 0 {
            let mut gq = 0usize;
            if unsafe { PdhOpenQueryW(std::ptr::null(), 0, &mut gq) } != 0 {
                self.gpu_ok = false;
                return (f32::NAN, String::new());
            }
            self.gpu_query = gq;
        }
        if self.pdh_ticks >= self.gpu_expand_at {
            // Re-expansion costs 10-50ms with many instances; 60 ticks keeps the
            // process churn coverage without frequent kernel spikes.
            self.gpu_expand_at = self.pdh_ticks + 60;
            let paths = expand_wildcard("\\GPU Engine(*)\\Utilization Percentage");
            if !paths.is_empty() {
                unsafe {
                    for (h, _, _) in &self.gpu_counters {
                        let rc = PdhRemoveCounter(*h);
                        if rc != 0 {
                            eprintln!("[monitor] PdhRemoveCounter failed: 0x{rc:08X}");
                        }
                    }
                }
                self.gpu_counters.clear();
                self.pid_name_cache.clear();
                self.gpu_ticks = 0;
                for path in paths {
                    let Some((_, rest)) = path.rsplit_once("engtype_") else { continue };
                    let ty = rest.split(')').next().unwrap_or(rest);
                    // Skip unnamed engine instances (~35% of counters on Iris Xe).
                    if ty.is_empty() {
                        continue;
                    }
                    let pid = extract_gpu_pid(&path);
                    let mut h = 0usize;
                    let rc = unsafe {
                        PdhAddEnglishCounterW(self.gpu_query, wide(&path).as_ptr(), 0, &mut h)
                    };
                    if rc == 0 {
                        self.gpu_counters.push((h, ty.to_string(), pid));
                    }
                }
                if !self.gpu_counters.is_empty() {
                    self.gpu_ok = true;
                    let _ = unsafe { PdhCollectQueryData(self.gpu_query) };
                    self.gpu_ticks = 1;
                    // Newly added rate counters need one collection to prime;
                    // keep last valid reading so the card never flashes `… %` (P2-7).
                    if self.last_gpu.is_finite() {
                        return (self.last_gpu, self.gpu_type.clone());
                    }
                    return (f32::NAN, String::new());
                }
                self.gpu_expand_at = self.pdh_ticks + 1;
            } else if !self.gpu_counters.is_empty() {
                self.gpu_expand_at = self.pdh_ticks + 1;
            } else {
                self.gpu_expand_at = self.pdh_ticks + 5;
            }
            self.gpu_ok = !self.gpu_counters.is_empty();
        }
        if !self.gpu_ok {
            return (f32::NAN, String::new());
        }
        if unsafe { PdhCollectQueryData(self.gpu_query) } != 0 {
            return (self.last_gpu, self.gpu_type.clone());
        }
        self.gpu_ticks = self.gpu_ticks.saturating_add(1);
        if self.gpu_ticks < 2 {
            return (self.last_gpu, self.gpu_type.clone());
        }
        // Group by engine type and per-PID utilization for top-process attribution.
        let mut groups: Vec<(&str, f64)> = Vec::new();
        let mut by_pid_engine: Vec<(u32, &str, f64)> = Vec::new();
        for (h, ty, pid_opt) in &self.gpu_counters {
            if let Some(v) = fmt_counter(*h) {
                match groups.iter_mut().find(|(t, _)| *t == ty.as_str()) {
                    Some((_, sum)) => *sum += v,
                    None => groups.push((ty.as_str(), v)),
                }
                if v > 0.1 {
                    if let Some(pid) = *pid_opt {
                        match by_pid_engine.iter_mut().find(|(p, t, _)| *p == pid && *t == ty.as_str()) {
                            Some((_, _, sum)) => *sum += v,
                            None => by_pid_engine.push((pid, ty.as_str(), v)),
                        }
                    }
                }
            }
        }
        let mut best_v = 0.0f64;
        let mut best_t = String::new();
        let mut best_raw_ty = "";
        for (ty, v) in groups {
            if v > best_v {
                best_v = v;
                best_raw_ty = ty;
                best_t = translate_engine(ty);
            }
        }
        let mut top_pid: Option<(u32, f64)> = None;
        for (pid, ty, v) in &by_pid_engine {
            if (!best_raw_ty.is_empty() && *ty != best_raw_ty) || *v < 1.0 {
                continue;
            }
            if top_pid.map(|(_, pv)| *v > pv).unwrap_or(true) {
                top_pid = Some((*pid, *v));
            }
        }
        self.gpu_top_proc = top_pid.and_then(|(pid, v)| {
            let name = self.pid_name_cache.entry(pid).or_insert_with(|| {
                crate::procs::process_name_for_pid(pid).unwrap_or_else(|| format!("PID {pid}"))
            });
            Some((name.clone(), (v as f32).clamp(0.0, 100.0)))
        });
        ((best_v as f32).clamp(0.0, 100.0), best_t)
    }
    fn view(&self) -> MonState {
        use crate::telemetry::sensors::PawnIoStatus;
        let sensor_on = SENSOR_ON.load(Ordering::Relaxed);
        let sensor_err = SENSOR_ERR.load(Ordering::Relaxed);
        let pawnio_status = if sensor_on {
            PawnIoStatus::Active
        } else if sensor_err {
            PawnIoStatus::Error
        } else if self.pawnio_present.unwrap_or(false) {
            PawnIoStatus::NeedsAuth
        } else {
            PawnIoStatus::NotInstalled
        };
        let cpu_freq_ghz = if sensor_on && self.eff_mhz.is_finite() {
            self.eff_mhz / 1000.0
        } else if self.freq_mhz.is_finite() {
            self.freq_mhz / 1000.0
        } else {
            f32::NAN
        };
        MonState {
            sample_ts: self.sample_ts.iter().copied().collect(),
            cpu: self.cpu.iter().copied().collect(),
            mem: self.mem.iter().copied().collect(),
            rw: self.rw.iter().copied().collect(),
            net: self.net.iter().copied().collect(),
            net_rx: self.net_rx.iter().copied().collect(),
            net_tx: self.net_tx.iter().copied().collect(),
            gpu: self.gpu.iter().copied().collect(),
            cores: CORE_LOADS.lock().unwrap_or_else(|e| e.into_inner()).drain(..).collect(),
            core_freqs_mhz: self.core_freqs_mhz.clone(),
            core_kinds: core_kinds(),
            cpu_freq_ghz,
            cpu_power_w: self.power_w,
            mem_used_bytes: self.mem_used,
            mem_total_bytes: self.mem_total,
            mem_commit_bytes: self.mem_commit,
            mem_commit_limit_bytes: self.mem_commit_limit,
            p_core_avg_ghz: avg_core_ghz(&self.core_freqs_mhz, core_kinds(), b'P'),
            e_core_avg_ghz: avg_core_ghz(&self.core_freqs_mhz, core_kinds(), b'E'),
            batt_min_w: self.batt_min_w,
            batt_max_w: self.batt_max_w,
            disks: self.last_disks.clone(),
            nics: self.last_nics.clone(),
            thermal_power: self.sensor_hist.summary(
                self.core_vid_v,
                self.tjmax_c,
                PL1_W.load(Ordering::Relaxed),
                self.power_limits.clone(),
            ),
            pawnio_status,
            gpu_extra: self.last_gpu_extra.clone(),
            gpu_top_proc: self.gpu_top_proc.clone(),
            batt: self.last_batt.clone(),
            self_cpu: SELF_CPU.load(Ordering::Relaxed),
            self_mem_mb: SELF_MEM.load(Ordering::Relaxed),
            sample_secs: SAMPLE_SECS.load(Ordering::Relaxed),
            sample_note: note_str(SAMPLE_NOTE.load(Ordering::Relaxed)),
            gpu_ded_mb: GPU_DED_MB.load(Ordering::Relaxed),
            batt_hist: crate::history::battery_series(),
            disk_act: self.act.back().copied().unwrap_or(f32::NAN),
            temp_c: self.temp_c,
            sensor_state: if sensor_on {
                1
            } else if sensor_err {
                2
            } else {
                0
            },
            cards: self.cards(),
        }
    }
}

fn avg_core_ghz(freqs_mhz: &[f32], kinds: &[u8], target: u8) -> Option<f32> {
    let mut sum = 0.0f64;
    let mut n = 0usize;
    for (i, &mhz) in freqs_mhz.iter().enumerate() {
        if kinds.get(i).copied() == Some(target) && mhz.is_finite() && mhz > 0.0 {
            sum += mhz as f64;
            n += 1;
        }
    }
    if n > 0 {
        Some((sum / n as f64 / 1000.0) as f32)
    } else {
        None
    }
}

impl Monitor {

    /// Preformat the monitor-card display strings once per sampler tick so
    /// the UI thread does no per-frame number formatting.
    fn cards(&self) -> MonCards {
        use crate::telemetry::scale::{adaptive_rate_ymax, fmt_rate, split_rate};
        const GB: f64 = 1_073_741_824.0;
        let last = |v: &VecDeque<f32>| v.back().copied().unwrap_or(f32::NAN);
        let avg = |v: &VecDeque<f32>| {
            let s: f32 = v.iter().filter(|x| x.is_finite()).sum();
            let n = v.iter().filter(|x| x.is_finite()).count();
            if n == 0 { f32::NAN } else { s / n as f32 }
        };
        let unavailable = "不可用";
        let dash = "—";

        let cpu_last = last(&self.cpu);
        let cpu_big = if cpu_last.is_finite() { format!("{:.0}", cpu_last) } else { dash.to_string() };
        let cpu_sub = if SENSOR_ON.load(Ordering::Relaxed) {
            let g = if self.eff_mhz.is_finite() {
                format!("{:.2} GHz", self.eff_mhz / 1000.0)
            } else if self.freq_mhz.is_finite() {
                format!("{:.2} GHz", self.freq_mhz / 1000.0)
            } else {
                dash.to_string()
            };
            let tc = if self.temp_c.is_finite() { format!("{:.0} °C", self.temp_c) } else { "— °C".to_string() };
            let pw = if self.power_w.is_finite() { format!("{:.0} W（含核显）", self.power_w) } else { "— W".to_string() };
            format!("{g} · {tc} · {pw}")
        } else {
            let a = avg(&self.cpu);
            let mut parts = Vec::new();
            if self.freq_mhz.is_finite() {
                parts.push(format!("{:.2} GHz", self.freq_mhz / 1000.0));
            } else if a.is_finite() {
                parts.push(format!("均值 {:.0}%", a));
            }
            parts.push("— °C".into());
            parts.push("— W".into());
            parts.join(" · ")
        };

        let (mem_big, mem_sub) = if self.mem_total > 0 {
            (
                format!("{:.1}/{:.1}", self.mem_used as f64 / GB, self.mem_total as f64 / GB),
                format!("占用 {:.0}%", self.mem_used as f64 / self.mem_total as f64 * 100.0),
            )
        } else {
            (dash.to_string(), String::new())
        };

        let rw_slice: Vec<f32> = self.rw.iter().copied().collect();
        let disk_ymax = adaptive_rate_ymax(&rw_slice, 1_048_576.0);
        let (disk_big, disk_unit) = split_rate(last(&self.rw));
        let act = last(&self.act);
        let disk_sub = if !self.disk_ok {
            unavailable.to_string()
        } else if act.is_finite() {
            format!("活动 {:.0}%", act)
        } else {
            dash.to_string()
        };

        let net_slice: Vec<f32> = self.net.iter().copied().collect();
        let net_ymax = adaptive_rate_ymax(&net_slice, 100.0 * 1024.0);
        let (net_big, net_unit) = split_rate(last(&self.net));
        let net_sub = if !self.net_ok {
            unavailable.to_string()
        } else if self.last_rx.is_finite() && self.last_tx.is_finite() {
            format!("收 {}  发 {}", fmt_rate(self.last_rx), fmt_rate(self.last_tx))
        } else {
            dash.to_string()
        };

        let gpu_last = last(&self.gpu);
        let gpu_big = if self.gpu_ok && gpu_last.is_finite() { format!("{:.0}", gpu_last) } else { dash.to_string() };
        let gpu_sub = if !self.gpu_ok {
            unavailable.to_string()
        } else if gpu_last.is_finite() {
            if self.gpu_type.is_empty() {
                "引擎 —".to_string()
            } else {
                format!("{}", self.gpu_type)
            }
        } else {
            dash.to_string()
        };

        MonCards {
            cpu_big,
            cpu_sub,
            mem_big,
            mem_sub,
            disk_big,
            disk_unit: disk_unit.to_string(),
            disk_sub,
            net_big,
            net_unit: net_unit.to_string(),
            net_sub,
            gpu_big,
            gpu_sub,
            disk_ymax,
            net_ymax,
        }
    }
}

static MON: Mutex<Option<Monitor>> = Mutex::new(None);

/// One hardware sample; called once per 1s tick by the sampler thread.
pub fn sample() {
    let mut g = MON.lock().unwrap_or_else(|e| e.into_inner());
    g.get_or_insert_with(Monitor::new).tick();
}

/// Point-in-time view for the UI thread (clone per frame, ~KBs).
pub fn snapshot() -> MonState {
    MON.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|m| m.view()).unwrap_or_default()
}

fn fmt_counter(h: usize) -> Option<f64> {
    let mut v = PDH_FMT_COUNTERVALUE { CStatus: 0, d: 0.0 };
    unsafe {
        if PdhGetFormattedCounterValue(h, PDH_FMT_DOUBLE, std::ptr::null_mut(), &mut v as *mut PDH_FMT_COUNTERVALUE as *mut std::ffi::c_void) != 0
            || v.CStatus != 0
        {
            return None;
        }
    }
    Some(v.d)
}


fn extract_gpu_pid(path: &str) -> Option<u32> {
    let (_, rest) = path.split_once("pid_")?;
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<u32>().ok()
}

fn translate_engine(ty: &str) -> String {
    match ty {
        "Copy" => "复制".into(),
        "VideoDecode" => "视频解码".into(),
        "VideoEncode" => "视频编码".into(),
        "Compute" => "计算".into(),
        other => other.to_string(),
    }
}

// ---------------- Win32 / PDH / IPHLPAPI / powrprof FFI ----------------

#[repr(C)]
struct FILETIME {
    lo: u32,
    hi: u32,
}

#[repr(C)]
struct MEMORYSTATUSEX {
    dwLength: u32,
    dwMemoryLoad: u32,
    ullTotalPhys: u64,
    ullAvailPhys: u64,
    ullTotalPageFile: u64,
    ullAvailPageFile: u64,
    ullTotalVirtual: u64,
    ullAvailVirtual: u64,
    ullAvailExtendedVirtual: u64,
}

#[repr(C)]
struct PDH_FMT_COUNTERVALUE {
    CStatus: u32,
    d: f64,
}


const PDH_FMT_DOUBLE: u32 = 0x0000_0200;
const PDH_MORE_DATA: u32 = 0x8000_07D2;

#[link(name = "kernel32")]
extern "system" {
    fn GetSystemTimes(idle: *mut FILETIME, kernel: *mut FILETIME, user: *mut FILETIME) -> i32;
    fn GlobalMemoryStatusEx(buf: *mut MEMORYSTATUSEX) -> i32;
}

#[link(name = "pdh")]
extern "system" {
    fn PdhOpenQueryW(datasource: *const u16, userdata: usize, query: *mut usize) -> u32;
    fn PdhAddEnglishCounterW(query: usize, path: *const u16, userdata: usize, counter: *mut usize) -> u32;
    fn PdhCollectQueryData(query: usize) -> u32;
    fn PdhGetFormattedCounterValue(counter: usize, format: u32, ty: *mut u32, value: *mut std::ffi::c_void) -> u32;
    fn PdhExpandWildCardPathW(datasource: *const u16, path: *const u16, list: *mut u16, size: *mut u32, flags: u32) -> u32;
    fn PdhRemoveCounter(counter: usize) -> u32;
    fn PdhCloseQuery(query: usize) -> u32;
}

#[link(name = "powrprof")]
extern "system" {
    fn CallNtPowerInformation(level: i32, input: *const c_void, in_len: u32, output: *mut c_void, out_len: u32) -> i32;
}

// ---------------- PawnIO sensor (Brief v4 phase 2) ----------------
// Temperature/package-power/effective-frequency via the official IntelMSR.bin
// PawnIO module (namazso/PawnIO.Modules, LGPL-2.1). The module binary is never
// bundled: it is cached from the pinned official release and verified by
// load_from_bytes_verified against the pinned SHA-256 before every load.
// Binding crate: pawnio-rs 0.1.0 (MIT OR Apache-2.0) - the only new dependency.

const MODULE_ZIP_URL: &str = "https://github.com/namazso/PawnIO.Modules/releases/download/0.2.12/release_0_2_12.zip";
const MODULE_SHA256: &str = "30a5a302283de1e080dfee99e686eca91d7e53e911095cb91a320fb961f1ce12";
const MODULE_NAME: &str = "IntelMSR.bin";

const MSR_TJMAX: u64 = 0x1A2;
const MSR_PKG_THERM: u64 = 0x1B1;
const MSR_CORE_THERM: u64 = 0x19C;
const MSR_RAPL_UNIT: u64 = 0x606;
const MSR_PKG_ENERGY: u64 = 0x611;
const MSR_PKG_LIMIT: u64 = 0x610;
const MSR_APERF: u64 = 0xE7;
const MSR_MPERF: u64 = 0xE8;

static SENSOR_ON: AtomicBool = AtomicBool::new(false);
static SENSOR_ERR: AtomicBool = AtomicBool::new(false);
static SENSOR: Mutex<Option<SensorRuntime>> = Mutex::new(None);
static SENSOR_EVENTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static PL1_W: AtomicF32 = AtomicF32::new(f32::NAN);

/// Measured package power limit (PL1) in watts; NAN until the sensor runs.
pub fn pl1_watts() -> f32 {
    PL1_W.load(Ordering::Relaxed)
}

/// Drained by the UI thread to surface sensor auto-disable notices as toasts.
pub fn take_sensor_event() -> Option<String> {
    SENSOR_EVENTS.lock().unwrap_or_else(|e| e.into_inner()).pop()
}

fn module_cache_path() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".into());
    let dir = std::path::Path::new(&base).join("Barq").join("modules");
    let _ = std::fs::create_dir_all(&dir);
    dir.join(MODULE_NAME)
}

/// Download the pinned official modules release and extract IntelMSR.bin.
/// The zip digest was verified by hand against the GitHub asset digest
/// (probe phase); the extracted .bin is re-verified against MODULE_SHA256 at
/// load time, which is the actual security gate: a tampered zip cannot yield
/// a .bin matching the pinned SHA-256.
fn download_module() -> Result<Vec<u8>, String> {
    eprintln!("[sensor] download start: {MODULE_ZIP_URL}");
    let tmp = std::env::temp_dir().join("barq-intelmsr.zip");
    let ex = std::env::temp_dir().join("barq-intelmsr-x");
    let _ = std::fs::remove_file(&tmp);
    let _ = std::fs::remove_dir_all(&ex);
    std::fs::create_dir_all(&ex).map_err(|e| e.to_string())?;
    let ps = format!(
        "Invoke-WebRequest -Uri '{}' -OutFile '{}' -UseBasicParsing",
        MODULE_ZIP_URL,
        tmp.display()
    );
    let st = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps])
        .status()
        .map_err(|e| format!("\u{4e0b}\u{8f7d}\u{5931}\u{8d25}: {e}"))?;
    if !st.success() {
        return Err("\u{4e0b}\u{8f7d}\u{5931}\u{8d25}\u{ff0c}\u{8bf7}\u{68c0}\u{67e5}\u{7f51}\u{7edc}\u{540e}\u{91cd}\u{8bd5}".into());
    }
    let st = std::process::Command::new("tar.exe")
        .args(["-xf"])
        .arg(&tmp)
        .arg("-C")
        .arg(&ex)
        .status()
        .map_err(|e| format!("\u{89e3}\u{538b}\u{5931}\u{8d25}: {e}"))?;
    if !st.success() {
        return Err("\u{6a21}\u{5757}\u{5305}\u{89e3}\u{538b}\u{5931}\u{8d25}".into());
    }
    let bin = std::fs::read(ex.join(MODULE_NAME))
        .map_err(|_| "\u{6a21}\u{5757}\u{5305}\u{4e2d}\u{672a}\u{627e}\u{5230} IntelMSR.bin".to_string())?;
    eprintln!("[sensor] download ok, extracted {} bytes, caching", bin.len());
    std::fs::write(module_cache_path(), &bin).map_err(|e| format!("\u{7f13}\u{5b58}\u{5199}\u{5165}\u{5931}\u{8d25}: {e}"))?;
    let _ = std::fs::remove_file(&tmp);
    let _ = std::fs::remove_dir_all(&ex);
    Ok(bin)
}

fn ensure_module_bytes() -> Result<(Vec<u8>, bool), String> {
    if let Ok(b) = std::fs::read(module_cache_path()) {
        return Ok((b, true));
    }
    download_module().map(|b| (b, false))
}

/// Enable flow: runs on a background thread only (network/process IO here).
pub fn sensor_start() -> Result<String, String> {
    SENSOR_ERR.store(false, Ordering::Relaxed);
    if !pawnio::is_device_available() {
        return Err("\u{672c}\u{673a}\u{672a}\u{5b89}\u{88c5} PawnIO \u{9a71}\u{52a8}\u{ff0c}\u{6e29}\u{5ea6}/\u{529f}\u{8017}\u{9700}\u{9a71}\u{52a8}\u{652f}\u{6301}".into());
    }
    let (bytes, from_cache) = ensure_module_bytes()?;
    eprintln!("[sensor] module bytes ready ({} bytes, from_cache={from_cache})", bytes.len());
    let mut loaded = PawnIoModule::load_from_bytes_verified(MODULE_NAME, &bytes, MODULE_SHA256);
    if loaded.is_err() && from_cache {
        // Corrupt/truncated cache: delete it, re-download once, retry (#107).
        let _ = std::fs::remove_file(module_cache_path());
        let fresh = download_module()?;
        loaded = PawnIoModule::load_from_bytes_verified(MODULE_NAME, &fresh, MODULE_SHA256);
    }
    let module = loaded
        .map_err(|e| format!("\u{6a21}\u{5757}\u{52a0}\u{8f7d}\u{5931}\u{8d25}: {e}"))?;
    let mut g = SENSOR.lock().unwrap_or_else(|e| e.into_inner());
    eprintln!("[sensor] hash ok + module load ok");
    let rt = SensorRuntime::new(module).map_err(|e| format!("\u{4f20}\u{611f}\u{5668}\u{521d}\u{59cb}\u{5316}\u{5931}\u{8d25}: {e}"))?;
    eprintln!("[sensor] runtime ready: tjmax={} energy_unit={:?}", rt.tjmax, rt.energy_unit);
    *g = Some(rt);
    SENSOR_ON.store(true, Ordering::Relaxed);
    crate::settings::set_bool("sensor_enabled", true);
    Ok("\u{6e29}\u{5ea6}/\u{529f}\u{8017}\u{4f20}\u{611f}\u{5668}\u{5df2}\u{542f}\u{7528}".into())
}

type HANDLE = *mut c_void;

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentThread() -> HANDLE;
    fn SetThreadAffinityMask(h: HANDLE, mask: usize) -> usize;
}

fn read_msr(m: &PawnIoModule, msr: u64) -> Result<u64, ()> {
    let mut out = [0u64; 1];
    match m.execute("ioctl_read_msr", &[msr], &mut out) {
        Ok(n) if n > 0 => Ok(out[0]),
        _ => Err(()),
    }
}

fn base_clock_mhz() -> u32 {
    unsafe {
        let mut buf = [0u32; 6 * 64];
        let st = CallNtPowerInformation(
            11,
            std::ptr::null(),
            0,
            buf.as_mut_ptr() as *mut c_void,
            (buf.len() * 4) as u32,
        );
        if st == 0 {
            buf[1] // MaxMhz of the first processor
        } else {
            0
        }
    }
}

struct SensorRuntime {
    module: PawnIoModule,
    tjmax: f64,
    energy_unit: Option<f64>,
    prev_energy: Option<(u64, Instant)>,
    prev_am: Option<(u64, u64)>,
    base_mhz: u32,
    pin_cpu: usize,
}

impl SensorRuntime {
    fn new(module: PawnIoModule) -> Result<Self, String> {
        let tjmax = read_msr(&module, MSR_TJMAX).map(decode_tjmax).unwrap_or(100.0);
        let energy_unit = read_msr(&module, MSR_RAPL_UNIT)
            .map(decode_rapl_energy_unit)
            .ok()
            .filter(|u| u.is_finite() && *u > 0.0);
        let prev_energy = read_msr(&module, MSR_PKG_ENERGY)
            .ok()
            .map(|raw| (raw, Instant::now()));
        // Probe the first usable CPU: SetThreadAffinityMask returns the previous
        // mask, which also restores the original pinning immediately.
        let pin_cpu = unsafe {
            let h = GetCurrentThread();
            let prev = SetThreadAffinityMask(h, 1);
            if prev != 0 {
                SetThreadAffinityMask(h, prev);
            }
            0usize
        };
        Ok(SensorRuntime {
            module,
            tjmax,
            energy_unit,
            prev_energy,
            prev_am: None,
            base_mhz: base_clock_mhz(),
            pin_cpu,
        })
    }

    /// Reload the module once from cache (no network on the sampler thread).
    fn reload_from_cache(&mut self) {
        if let Ok(b) = std::fs::read(module_cache_path()) {
            if let Ok(m) = PawnIoModule::load_from_bytes_verified(MODULE_NAME, &b, MODULE_SHA256) {
                if let Ok(rt) = SensorRuntime::new(m) {
                    self.module = rt.module;
                    self.tjmax = rt.tjmax;
                    self.energy_unit = rt.energy_unit;
                    self.prev_energy = rt.prev_energy;
                    self.prev_am = None;
                }
            }
        }
    }

    fn read(&self, msr: u64) -> Result<u64, ()> {
        read_msr(&self.module, msr)
    }

    /// PKG_POWER_LIMIT (0x610) + RAPL_POWER_UNIT (0x606) + active throttle reasons (0x1B1 / 0x64F).
    fn power_limits(&self) -> crate::telemetry::sensors::PowerLimits {
        const MSR_PERF_LIMIT_REASONS: u64 = 0x64F;
        let mut lim = match (self.read(MSR_PKG_LIMIT), self.read(MSR_RAPL_UNIT)) {
            (Ok(raw), Ok(unit_raw)) => crate::telemetry::sensors::decode_pkg_power_limit(raw, unit_raw),
            _ => crate::telemetry::sensors::PowerLimits::default(),
        };
        lim.throttle_reasons = crate::telemetry::sensors::decode_throttle_reasons(
            self.read(MSR_PKG_THERM).ok(),
            self.read(MSR_PERF_LIMIT_REASONS).ok(),
        );
        lim
    }

    /// One sample: package temp (hottest-core fallback), RAPL package power
    /// (differential across ticks), effective frequency (APERF/MPERF), and
    /// Intel core VID (IA32_PERF_STATUS 0x198).
    fn sample(&mut self) -> Result<(f32, f32, f32, f32), ()> {
        const MSR_PERF_STATUS: u64 = 0x198;
        let temp = self
            .read(MSR_PKG_THERM)
            .ok()
            .and_then(|r| decode_intel_pkg_temp(self.tjmax, r))
            .or_else(|| {
                self.read(MSR_CORE_THERM)
                    .ok()
                    .and_then(|r| decode_intel_pkg_temp(self.tjmax, r))
            })
            .map(|(t, _)| t as f32)
            .unwrap_or(f32::NAN);

        let mut power = f32::NAN;
        if let Some(unit) = self.energy_unit {
            if let Ok(raw) = self.read(MSR_PKG_ENERGY) {
                let now = Instant::now();
                let prev = self.prev_energy.replace((raw, now));
                if let Some((p, t0)) = prev {
                    let dt = now.duration_since(t0).as_secs_f64();
                    if let Some(w) = decode_rapl_watts(p, raw, unit, dt) {
                        power = w as f32;
                    }
                }
            }
        }

        let eff = self.freq_sample().unwrap_or(f32::NAN);
        let vid = self
            .read(MSR_PERF_STATUS)
            .ok()
            .and_then(crate::telemetry::sensors::decode_intel_core_vid)
            .unwrap_or(f32::NAN);

        if temp.is_nan() && power.is_nan() && eff.is_nan() {
            Err(())
        } else {
            Ok((temp, power, eff, vid))
        }
    }

    fn freq_sample(&mut self) -> Option<f32> {
        unsafe {
            let h = GetCurrentThread();
            // SetThreadAffinityMask returns the thread's previous mask on
            // success; use it as the restore value (no GetThreadAffinityMask).
            let prev = SetThreadAffinityMask(h, 1usize << self.pin_cpu);
            if prev == 0 {
                return None;
            }
            let a = self.read(MSR_APERF);
            let m = self.read(MSR_MPERF);
            SetThreadAffinityMask(h, prev); // always restore the original mask
            let (a2, m2) = (a.ok()?, m.ok()?);
            let (a1, m1) = self.prev_am.replace((a2, m2))?;
            let da = a2.wrapping_sub(a1);
            let dm = m2.wrapping_sub(m1);
            if dm == 0 || self.base_mhz == 0 {
                return None;
            }
            Some((da as f64 / dm as f64 * self.base_mhz as f64) as f32)
        }
    }
}
/// Expand a PDH wildcard path into individual English instance paths.
/// Multi-string buffer: NUL-separated, double-NUL terminated.
fn expand_wildcard(path: &str) -> Vec<String> {
    let w = wide(path);
    let mut size: u32 = 0;
    unsafe {
        let st = PdhExpandWildCardPathW(std::ptr::null(), w.as_ptr(), std::ptr::null_mut(), &mut size, 0);
        if st != PDH_MORE_DATA || size == 0 {
            return Vec::new();
        }
        let mut buf: Vec<u16> = vec![0; size as usize + 16];
        let mut cap = buf.len() as u32;
        let st = PdhExpandWildCardPathW(std::ptr::null(), w.as_ptr(), buf.as_mut_ptr(), &mut cap, 0);
        if st != 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut cur: Vec<u16> = Vec::new();
        for &c in &buf[..cap as usize] {
            if c == 0 {
                if cur.is_empty() {
                    break;
                }
                out.push(String::from_utf16_lossy(&cur));
                cur.clear();
            } else {
                cur.push(c);
            }
        }
        out
    }
}