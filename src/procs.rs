//! Top processes by memory / CPU for the memory alert banner and the MEM
//! drawer. Toolhelp snapshot + K32GetProcessMemoryInfo + GetProcessTimes
//! deltas; sampled at ~2s cadence by the sampler thread, UI reads the cache.
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;

#[repr(C)]
#[allow(non_snake_case)]
struct PROCESSENTRY32W {
    dwSize: u32,
    cntUsage: u32,
    th32ProcessID: u32,
    th32DefaultHeapID: usize,
    th32ModuleID: u32,
    cntThreads: u32,
    th32ParentProcessID: u32,
    pcPriClassBase: i32,
    dwFlags: u32,
    szExeFile: [u16; 260],
}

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
    fn CreateToolhelp32Snapshot(flags: u32, pid: u32) -> *mut std::ffi::c_void;
    fn Process32FirstW(snap: *mut std::ffi::c_void, entry: *mut PROCESSENTRY32W) -> i32;
    fn Process32NextW(snap: *mut std::ffi::c_void, entry: *mut PROCESSENTRY32W) -> i32;
    fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut std::ffi::c_void;
    fn CloseHandle(h: *mut std::ffi::c_void) -> i32;
    fn K32GetProcessMemoryInfo(h: *mut std::ffi::c_void, pmc: *mut PROCESS_MEMORY_COUNTERS, cb: u32) -> i32;
    fn GetProcessTimes(
        h: *mut std::ffi::c_void,
        creation: *mut FILETIME,
        exit: *mut FILETIME,
        kernel: *mut FILETIME,
        user: *mut FILETIME,
    ) -> i32;
}

const TH32CS_SNAPPROCESS: u32 = 2;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

#[derive(Clone)]
pub struct ProcRow {
    pub name: String,
    pub pid: u32,
    pub ws_mb: f32,
    pub cpu: f32,
}

#[derive(Clone, Default)]
pub struct TopProcs {
    pub mem: Vec<ProcRow>,
    pub cpu: Vec<ProcRow>,
}

struct Prev {
    times: HashMap<u32, u64>,
    at: Instant,
}

static PREV: Mutex<Option<Prev>> = Mutex::new(None);
static LATEST: Mutex<TopProcs> = Mutex::new(TopProcs { mem: Vec::new(), cpu: Vec::new() });

fn ft(f: &FILETIME) -> u64 {
    f.lo as u64 | ((f.hi as u64) << 32)
}

/// One enumeration pass; call every ~2s from the sampler thread.
pub fn sample() {
    let cpus = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1) as f64;
    let mut rows: Vec<ProcRow> = Vec::new();
    let mut times: HashMap<u32, u64> = HashMap::new();
    let now = Instant::now();
    let (prev_times, dt) = {
        let g = PREV.lock().unwrap_or_else(|e| e.into_inner());
        match g.as_ref() {
            Some(p) => (Some(p.times.clone()), now.duration_since(p.at).as_secs_f64()),
            None => (None, 0.0),
        }
    };
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap.is_null() || snap == -1isize as *mut _ {
            return;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let pid = entry.th32ProcessID;
                if pid > 4 {
                    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                    if !h.is_null() {
                        let mut pmc: PROCESS_MEMORY_COUNTERS = std::mem::zeroed();
                        pmc.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
                        let ws = if K32GetProcessMemoryInfo(h, &mut pmc, pmc.cb) != 0 {
                            pmc.WorkingSetSize as f32 / 1_048_576.0
                        } else {
                            0.0
                        };
                        let mut c: FILETIME = std::mem::zeroed();
                        let mut e: FILETIME = std::mem::zeroed();
                        let mut k: FILETIME = std::mem::zeroed();
                        let mut u: FILETIME = std::mem::zeroed();
                        let mut cpu = 0.0f32;
                        if GetProcessTimes(h, &mut c, &mut e, &mut k, &mut u) != 0 {
                            let total = ft(&k) + ft(&u);
                            times.insert(pid, total);
                            if let (Some(pt), true) = (prev_times.as_ref().and_then(|m| m.get(&pid)), dt > 0.0) {
                                cpu = ((total.saturating_sub(*pt) as f64 / 1e7) / dt / cpus * 100.0) as f32;
                            }
                        }
                        CloseHandle(h);
                        if ws > 0.0 {
                            let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(260);
                            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                            rows.push(ProcRow { name, pid, ws_mb: ws, cpu });
                        }
                    }
                }
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    *PREV.lock().unwrap_or_else(|e| e.into_inner()) = Some(Prev { times, at: now });
    let mut mem = rows.clone();
    mem.sort_by(|a, b| b.ws_mb.partial_cmp(&a.ws_mb).unwrap_or(std::cmp::Ordering::Equal));
    mem.truncate(8);
    let mut cpu = rows;
    cpu.sort_by(|a, b| b.cpu.partial_cmp(&a.cpu).unwrap_or(std::cmp::Ordering::Equal));
    cpu.truncate(8);
    *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = TopProcs { mem, cpu };
}

pub fn latest() -> TopProcs {
    LATEST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}