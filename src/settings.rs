//! App settings persisted at %LOCALAPPDATA%\Barq\settings.ini (simple key=value).
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime};

fn path() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".into());
    std::path::Path::new(&base).join("Barq").join("settings.ini")
}

struct Cache {
    map: HashMap<String, String>,
    mtime: Option<SystemTime>,
    last_check: Instant,
}

static CACHE: Mutex<Option<Cache>> = Mutex::new(None);
const MTIME_TTL: Duration = Duration::from_millis(400);

fn file_mtime() -> Option<SystemTime> {
    std::fs::metadata(path()).ok().and_then(|m| m.modified().ok())
}

fn load() -> HashMap<String, String> {
    let mut m = HashMap::new();
    if let Ok(s) = std::fs::read_to_string(path()) {
        for line in s.lines() {
            if let Some((k, v)) = line.split_once('=') {
                m.insert(k.trim().to_string(), v.trim().to_string());
            }
        }
    }
    m
}

// mtime 变化即整体失效重读（400ms 节流避免渲染帧频繁触发 NTFS metadata 查询）：
// 提权 CLI 等外部进程写完 settings.ini 后，本进程很快就能看到。
fn ensure_loaded(g: &mut Option<Cache>) -> &mut Cache {
    if let Some(c) = g.as_ref() {
        if c.last_check.elapsed() < MTIME_TTL {
            return g.as_mut().unwrap();
        }
    }
    let cur = file_mtime();
    let now = Instant::now();
    if g.as_ref().map_or(true, |c| c.mtime != cur) {
        let map = load();
        *g = Some(Cache { map, mtime: cur, last_check: now });
    } else if let Some(c) = g.as_mut() {
        c.last_check = now;
    }
    g.as_mut().unwrap()
}

fn save(m: &HashMap<String, String>) {
    let s: String = m.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    let p = path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let tmp = p.with_extension("ini.tmp");
    // 先写临时文件再 rename 原子替换，写一半被杀不会损坏既有配置；失败必须报出来。
    let ok = std::fs::write(&tmp, &s).is_ok() && std::fs::rename(&tmp, &p).is_ok();
    if !ok {
        let _ = std::fs::remove_file(&tmp);
        eprintln!("barq: failed to save settings to {}", p.display());
    }
}

pub fn get(key: &str) -> Option<String> {
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    ensure_loaded(&mut g).map.get(key).cloned()
}

pub fn set(key: &str, val: &str) {
    let mut g = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    let cache = ensure_loaded(&mut g);
    cache.map.insert(key.to_string(), val.to_string());
    save(&cache.map);
    cache.mtime = file_mtime();
    cache.last_check = Instant::now();
}

pub fn get_bool(key: &str, default: bool) -> bool {
    match get(key).as_deref() { Some("1") => true, Some("0") => false, _ => default }
}

pub fn set_bool(key: &str, v: bool) { set(key, if v { "1" } else { "0" }); }

pub fn get_u64(key: &str, default: u64) -> u64 {
    get(key).and_then(|v| v.parse().ok()).unwrap_or(default)
}

pub fn set_u64(key: &str, v: u64) { set(key, &v.to_string()); }
