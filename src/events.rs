//! Event log: every mode switch / toggle / diag / cleanup writes one line
//! with a source tag (Fn+Q / tray / ui / policy / daemon). Ring buffer in
//! memory (right rail), append-only file on disk (settings → 关于 can open it).
use std::collections::VecDeque;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, PartialEq)]
pub enum Level {
    Info,
    Ok,
    Warn,
    Err,
    /// accent: mode switches and other primary state changes
    Acc,
}

#[derive(Clone)]
pub struct Event {
    pub ts: u64,
    pub level: Level,
    pub source: &'static str,
    pub msg: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct FileSig {
    mtime: Option<SystemTime>,
    len: u64,
}

const CAP: usize = 400;
const MTIME_TTL: Duration = Duration::from_millis(400);
static LOG: Mutex<Option<(FileSig, Instant, VecDeque<Event>)>> = Mutex::new(None);

fn file_sig() -> FileSig {
    match std::fs::metadata(path()) {
        Ok(m) => FileSig { mtime: m.modified().ok(), len: m.len() },
        Err(_) => FileSig { mtime: None, len: 0 },
    }
}

fn sync_if_stale(g: &mut Option<(FileSig, Instant, VecDeque<Event>)>, force: bool) -> &mut VecDeque<Event> {
    let need_check = force || g.as_ref().map_or(true, |(_, at, _)| at.elapsed() >= MTIME_TTL);
    if need_check {
        let sig = file_sig();
        let now = Instant::now();
        match g.as_mut() {
            Some(entry) => {
                if entry.0 != sig {
                    entry.0 = sig;
                    entry.2 = read_tail();
                }
                entry.1 = now;
            }
            None => {
                *g = Some((sig, now, read_tail()));
            }
        }
    }
    &mut g.as_mut().unwrap().2
}

fn path() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".into());
    let dir = std::path::Path::new(&base).join("Barq");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("events.log")
}

fn level_tag(l: Level) -> &'static str {
    match l {
        Level::Info => "info",
        Level::Ok => "ok",
        Level::Warn => "warn",
        Level::Err => "err",
        Level::Acc => "acc",
    }
}

fn parse_level(s: &str) -> Level {
    match s {
        "ok" => Level::Ok,
        "warn" => Level::Warn,
        "err" => Level::Err,
        "acc" => Level::Acc,
        _ => Level::Info,
    }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn read_tail() -> VecDeque<Event> {
    let mut dq: VecDeque<Event> = VecDeque::new();
    if let Ok(bytes) = std::fs::read(path()) {
        // strict UTF-8: legacy GBK lines (pre-fix builds) fail the decode;
        // fall back to lossy so history stays readable, new writes are UTF-8
        let s = match String::from_utf8(bytes) {
            Ok(s) => s,
            Err(e) => String::from_utf8_lossy(e.as_bytes()).to_string(),
        };
        for line in s.lines().rev().take(CAP) {
            let mut it = line.splitn(4, '|');
            let (Some(ts), Some(lv), Some(src), Some(msg)) = (it.next(), it.next(), it.next(), it.next()) else {
                continue;
            };
            let Ok(ts) = ts.parse::<u64>() else { continue };
            let source: &'static str = match src {
                "Fn+Q" => "Fn+Q",
                "tray" => "tray",
                "ui" => "ui",
                "policy" => "policy",
                _ => "daemon",
            };
            dq.push_front(Event { ts, level: parse_level(lv), source, msg: msg.to_string() });
        }
    }
    dq
}

/// Load the tail of the persisted log at startup (best effort).
pub fn load() {
    let mut g = LOG.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_some() {
        return;
    }
    let sig = file_sig();
    *g = Some((sig, Instant::now(), read_tail()));
}

pub fn log(level: Level, source: &'static str, msg: impl Into<String>) {
    let msg = msg.into();
    let ts = now();
    let p = path();
    let mut rotated: Option<String> = None;
    {
        let mut g = LOG.lock().unwrap_or_else(|e| e.into_inner());
        let sig = file_sig();
        let now = Instant::now();
        let entry = g.get_or_insert_with(|| (sig, now, read_tail()));
        if entry.0 != sig {
            entry.2 = read_tail();
        }
        entry.1 = now;
        let dq = &mut entry.2;
        if dq.len() >= CAP {
            dq.pop_front();
        }
        dq.push_back(Event { ts, level, source, msg: msg.clone() });
        if sig.len > 512 * 1024 {
            rotated = Some(
                dq.iter()
                    .map(|e| format!("{}|{}|{}|{}\n", e.ts, level_tag(e.level), e.source, e.msg))
                    .collect(),
            );
        }
    }
    if let Some(s) = rotated {
        let _ = std::fs::write(&p, s);
    } else if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
        use std::io::Write;
        let _ = writeln!(f, "{}|{}|{}|{}", ts, level_tag(level), source, msg);
    }
    if let Some(entry) = LOG.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        entry.0 = file_sig();
        entry.1 = Instant::now();
    }
}

/// Newest-first limited slice for the right rail; avoids cloning all 400 events.
pub fn recent_rev(limit: usize) -> Vec<Event> {
    let mut g = LOG.lock().unwrap_or_else(|e| e.into_inner());
    sync_if_stale(&mut g, false).iter().rev().take(limit).cloned().collect()
}

/// True if a transition to `mode` was logged (from any source: ui/Fn+Q/policy)
/// within the last `within_secs` seconds. Bypasses mtime TTL and compares
/// (mtime, len) so daemon + UI never double-log the same external transition.
pub fn recently_logged_mode(mode: &str, within_secs: u64) -> bool {
    let needle = format!("→ {mode}");
    let cutoff = now().saturating_sub(within_secs);
    let mut g = LOG.lock().unwrap_or_else(|e| e.into_inner());
    sync_if_stale(&mut g, true)
        .iter()
        .rev()
        .take(16)
        .any(|e| e.ts >= cutoff && e.msg.contains(&needle))
}

pub fn log_path() -> std::path::PathBuf {
    path()
}

/// HH:MM:SS local-ish display from epoch (UTC+8 for this product's audience;
/// derived from the system timezone via a minimal offset probe).
pub fn fmt_time(ts: u64) -> String {
    static OFF: std::sync::OnceLock<i64> = std::sync::OnceLock::new();
    let off = *OFF.get_or_init(|| {
        #[repr(C)]
        #[allow(non_snake_case)]
        struct SystemTimeInfo {
            wYear: u16, wMonth: u16, wDayOfWeek: u16, wDay: u16,
            wHour: u16, wMinute: u16, wSecond: u16, wMilliseconds: u16,
        }
        #[repr(C)]
        #[allow(non_snake_case)]
        struct TzInfo {
            Bias: i32,
            StandardName: [u16; 32],
            StandardDate: SystemTimeInfo,
            StandardBias: i32,
            DaylightName: [u16; 32],
            DaylightDate: SystemTimeInfo,
            DaylightBias: i32,
        }
        #[link(name = "kernel32")]
        extern "system" {
            fn GetTimeZoneInformation(tz: *mut TzInfo) -> u32;
        }
        unsafe {
            let mut tz: TzInfo = std::mem::zeroed();
            let r = GetTimeZoneInformation(&mut tz);
            // bias is minutes west of UTC; r==2 means daylight active
            let bias = tz.Bias + if r == 2 { tz.DaylightBias } else { 0 };
            -(bias as i64) * 60
        }
    });
    let local = (ts as i64 + off).max(0) as u64;
    let (h, m, s) = ((local / 3600) % 24, (local / 60) % 60, local % 60);
    format!("{h:02}:{m:02}:{s:02}")
}