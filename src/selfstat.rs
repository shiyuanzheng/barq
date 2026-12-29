//! Self footprint: process CPU% (GetProcessTimes differential over all
//! logical CPUs) and working set (K32GetProcessMemoryInfo). Sampled by the
//! sampler thread; the status bar shows real numbers, never estimates.
use std::sync::Mutex;
use std::time::Instant;

#[repr(C)]
struct FILETIME {
    lo: u32,
    hi: u32,
}

#[repr(C)]
#[allow(non_snake_case)]
struct PROCESS_MEMORY_COUNTERS {
    cb: u32,
    PageFaultCount: u32,
    PeakWorkingSetSize: usize,
    WorkingSetSize: usize,
    QuotaPeakPagedPoolUsage: usize,
    QuotaPagedPoolUsage: usize,
    QuotaPeakNonPagedPoolUsage: usize,
    QuotaNonPagedPoolUsage: usize,
    PagefileUsage: usize,
    PeakPagefileUsage: usize,
}

#[link(name = "kernel32")]
extern "system" {
    fn GetCurrentProcess() -> *mut std::ffi::c_void;
    fn GetProcessTimes(
        h: *mut std::ffi::c_void,
        creation: *mut FILETIME,
        exit: *mut FILETIME,
        kernel: *mut FILETIME,
        user: *mut FILETIME,
    ) -> i32;
    fn K32GetProcessMemoryInfo(h: *mut std::ffi::c_void, pmc: *mut PROCESS_MEMORY_COUNTERS, cb: u32) -> i32;
}

fn ft(f: &FILETIME) -> u64 {
    f.lo as u64 | ((f.hi as u64) << 32)
}

static PREV: Mutex<Option<(u64, Instant)>> = Mutex::new(None);
static CPUS: std::sync::OnceLock<f64> = std::sync::OnceLock::new();

/// Returns (cpu_percent_of_whole_machine, working_set_mb).
pub fn sample() -> (f32, f32) {
    let cpus = *CPUS.get_or_init(|| {
        std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64
    });
    let mut cpu = 0.0f32;
    let mut ws = 0.0f32;
    unsafe {
        let h = GetCurrentProcess();
        let mut c: FILETIME = std::mem::zeroed();
        let mut e: FILETIME = std::mem::zeroed();
        let mut k: FILETIME = std::mem::zeroed();
        let mut u: FILETIME = std::mem::zeroed();
        if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) != 0 {
            let total = ft(&k) + ft(&u); // 100ns units
            let now = Instant::now();
            let mut g = PREV.lock().unwrap_or_else(|e| e.into_inner());
            if let Some((prev, t0)) = g.replace((total, now)) {
                let dt = now.duration_since(t0).as_secs_f64();
                if dt > 0.0 {
                    cpu = ((total.saturating_sub(prev) as f64 / 1e7) / dt / cpus * 100.0) as f32;
                }
            }
        }
        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(h, &mut pmc, pmc.cb) != 0 {
            ws = pmc.WorkingSetSize as f32 / 1_048_576.0;
        }
    }
    (cpu, ws)
}

/// Process uptime string "6d 04:12" / "04:12" from a fixed start instant.
pub fn uptime(start: Instant) -> String {
    let s = start.elapsed().as_secs();
    let (d, h, m) = (s / 86400, (s / 3600) % 24, (s / 60) % 60);
    if d > 0 {
        format!("{d}d {h:02}:{m:02}")
    } else {
        format!("{h:02}:{m:02}")
    }
}