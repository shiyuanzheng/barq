//! Top processes by memory for the memory alert banner and the MEM drawer.
//! Toolhelp snapshot + K32GetProcessMemoryInfo; sampled only when needed
//! (MEM drawer open or memory near alert threshold) so idle kernel time
//! stays near zero.
use std::sync::Mutex;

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
    fn QueryFullProcessImageNameW(h: *mut std::ffi::c_void, flags: u32, buf: *mut u16, size: *mut u32) -> i32;
}

const TH32CS_SNAPPROCESS: u32 = 2;
const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;

/// Resolve a Windows PID to its executable basename (e.g. `dwm.exe`) with minimal overhead.
pub fn process_name_for_pid(pid: u32) -> Option<String> {
    if pid == 0 {
        return Some("System Idle".into());
    }
    if pid == 4 {
        return Some("System".into());
    }
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut buf = [0u16; 260];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0 || len == 0 {
            return None;
        }
        let full = String::from_utf16_lossy(&buf[..(len as usize).min(buf.len())]);
        let base = full.rsplit(['\\', '/']).next().unwrap_or(&full);
        (!base.is_empty()).then(|| base.to_string())
    }
}

#[derive(Clone)]
pub struct ProcRow {
    pub name: String,
    pub ws_mb: f32,
}

#[derive(Clone, Default)]
pub struct TopProcs {
    pub mem: Vec<ProcRow>,
}

static LATEST: Mutex<TopProcs> = Mutex::new(TopProcs { mem: Vec::new() });

/// One memory-enumeration pass; only call when MEM drawer is open or near threshold.
pub fn sample() {
    let mut rows: Vec<ProcRow> = Vec::new();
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
                        CloseHandle(h);
                        if ws > 0.0 {
                            let end = entry.szExeFile.iter().position(|&c| c == 0).unwrap_or(260);
                            let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                            rows.push(ProcRow { name, ws_mb: ws });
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
    rows.sort_by(|a, b| b.ws_mb.partial_cmp(&a.ws_mb).unwrap_or(std::cmp::Ordering::Equal));
    rows.truncate(8);
    *LATEST.lock().unwrap_or_else(|e| e.into_inner()) = TopProcs { mem: rows };
}

pub fn latest() -> TopProcs {
    LATEST.lock().unwrap_or_else(|e| e.into_inner()).clone()
}