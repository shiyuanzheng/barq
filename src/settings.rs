//! App settings persisted at %LOCALAPPDATA%\Barq\settings.ini (simple key=value).
//! Reads are served from an in-memory `RwLock<Arc<HashMap<String, String>>>` snapshot
//! with off-thread throttled mtime checks, so UI render frames never stall on NTFS I/O.
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock, RwLock};
use std::time::{Duration, Instant, SystemTime};

static TMP_SEQ: AtomicU64 = AtomicU64::new(0);
static EPOCH: OnceLock<Instant> = OnceLock::new();
static LAST_CHECK_MS: AtomicU64 = AtomicU64::new(0);
static REFRESHING: AtomicBool = AtomicBool::new(false);
static LAST_MTIME: OnceLock<Mutex<Option<SystemTime>>> = OnceLock::new();
static WRITE_LOCK: Mutex<()> = Mutex::new(());
static STORE: OnceLock<RwLock<Arc<HashMap<String, String>>>> = OnceLock::new();

const MTIME_TTL_MS: u64 = 400;

fn now_ms() -> u64 {
    EPOCH.get_or_init(Instant::now).elapsed().as_millis() as u64
}

fn path() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".into());
    std::path::Path::new(&base).join("Barq").join("settings.ini")
}

fn temp_path_for(p: &std::path::Path) -> std::path::PathBuf {
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    p.with_extension(format!("ini.{pid}.{seq}.tmp"))
}

fn file_mtime() -> Option<SystemTime> {
    std::fs::metadata(path()).ok().and_then(|m| m.modified().ok())
}

fn parse_ini(s: &str) -> HashMap<String, String> {
    let mut m = HashMap::new();
    for line in s.lines() {
        if let Some((k, v)) = line.split_once('=') {
            m.insert(k.trim().to_string(), v.trim().to_string());
        }
    }
    m
}

fn load() -> HashMap<String, String> {
    std::fs::read_to_string(path())
        .map(|s| parse_ini(&s))
        .unwrap_or_default()
}

fn mtime_lock() -> &'static Mutex<Option<SystemTime>> {
    LAST_MTIME.get_or_init(|| Mutex::new(None))
}

fn store() -> &'static RwLock<Arc<HashMap<String, String>>> {
    STORE.get_or_init(|| {
        let cur = file_mtime();
        let map = load();
        *mtime_lock().lock().unwrap_or_else(|e| e.into_inner()) = cur;
        LAST_CHECK_MS.store(now_ms(), Ordering::Relaxed);
        RwLock::new(Arc::new(map))
    })
}

/// Trigger at most one off-thread mtime check every `MTIME_TTL_MS` so external
/// writers (e.g. elevated CLI) are observed without blocking the UI thread on NTFS.
fn maybe_schedule_refresh() {
    let now = now_ms();
    let prev = LAST_CHECK_MS.load(Ordering::Relaxed);
    if now.saturating_sub(prev) < MTIME_TTL_MS {
        return;
    }
    if LAST_CHECK_MS
        .compare_exchange(prev, now, Ordering::Relaxed, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    if REFRESHING
        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
        .is_err()
    {
        return;
    }
    let _ = std::thread::Builder::new()
        .name("settings-refresh".into())
        .spawn(|| {
            let cur = file_mtime();
            let changed = {
                let g = mtime_lock().lock().unwrap_or_else(|e| e.into_inner());
                *g != cur
            };
            if changed {
                let _wg = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
                let cur2 = file_mtime();
                let mut mg = mtime_lock().lock().unwrap_or_else(|e| e.into_inner());
                if *mg != cur2 {
                    let map = load();
                    *store().write().unwrap_or_else(|e| e.into_inner()) = Arc::new(map);
                    *mg = cur2;
                }
            }
            REFRESHING.store(false, Ordering::Release);
        });
}

fn snapshot() -> Arc<HashMap<String, String>> {
    let s = store();
    maybe_schedule_refresh();
    s.read().unwrap_or_else(|e| e.into_inner()).clone()
}

fn save(m: &HashMap<String, String>) {
    let s: String = m.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = temp_path_for(&p);
    // 每进程+序号唯一临时文件再 rename 原子替换，避免 daemon 与 UI 并发写 settings.ini.tmp 冲突；
    // Windows NTFS 上短暂共享锁冲突最多重试 3 次。
    let mut ok = std::fs::write(&tmp, &s).is_ok();
    if ok {
        ok = false;
        for attempt in 0..3 {
            if std::fs::rename(&tmp, &p).is_ok() {
                ok = true;
                break;
            }
            if attempt < 2 {
                std::thread::sleep(Duration::from_millis(15));
            }
        }
    }
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        eprintln!("barq: failed to save settings to {}", p.display());
    }
}

pub fn get(key: &str) -> Option<String> {
    snapshot().get(key).cloned()
}

pub fn set(key: &str, val: &str) {
    let _wg = WRITE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let s = store();
    let mut next = (**s.read().unwrap_or_else(|e| e.into_inner())).clone();
    next.insert(key.to_string(), val.to_string());
    save(&next);
    *s.write().unwrap_or_else(|e| e.into_inner()) = Arc::new(next);
    *mtime_lock().lock().unwrap_or_else(|e| e.into_inner()) = file_mtime();
    LAST_CHECK_MS.store(now_ms(), Ordering::Relaxed);
}

pub fn get_bool(key: &str, default: bool) -> bool {
    match snapshot().get(key).map(String::as_str) {
        Some("1") => true,
        Some("0") => false,
        _ => default,
    }
}

pub fn set_bool(key: &str, v: bool) { set(key, if v { "1" } else { "0" }); }

pub fn get_u64(key: &str, default: u64) -> u64 {
    snapshot()
        .get(key)
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

pub fn set_u64(key: &str, v: u64) { set(key, &v.to_string()); }

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn temp_path_is_unique_per_write() {
        let base = std::path::Path::new(r"C:\Temp\settings.ini");
        let a = temp_path_for(base);
        let b = temp_path_for(base);
        assert_ne!(a, b);
        let pid_str = format!(".{}.", std::process::id());
        assert!(a.to_string_lossy().contains(&pid_str));
        assert!(b.to_string_lossy().contains(&pid_str));
    }

    #[test]
    fn parse_ini_trims_whitespace_and_ignores_malformed_lines() {
        let map = parse_ini(" anim = 1 \ninvalid_line\ninterval = 2\nempty=\n");
        assert_eq!(map.get("anim").map(String::as_str), Some("1"));
        assert_eq!(map.get("interval").map(String::as_str), Some("2"));
        assert_eq!(map.get("empty").map(String::as_str), Some(""));
        assert!(!map.contains_key("invalid_line"));
    }
}
