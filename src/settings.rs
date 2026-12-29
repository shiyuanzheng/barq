//! App settings persisted at %LOCALAPPDATA%\ThinkBookLite\settings.ini (simple key=value).
use std::collections::HashMap;
use std::sync::Mutex;

fn path() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".into());
    let dir = std::path::Path::new(&base).join("ThinkBookLite");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("settings.ini")
}

static CACHE: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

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

fn save(m: &HashMap<String, String>) {
    let s: String = m.iter().map(|(k, v)| format!("{k}={v}\n")).collect();
    let _ = std::fs::write(path(), s);
}

pub fn get(key: &str) -> Option<String> {
    let mut g = CACHE.lock().unwrap();
    let m = g.get_or_insert_with(load);
    m.get(key).cloned()
}

pub fn set(key: &str, val: &str) {
    let mut g = CACHE.lock().unwrap();
    let m = g.get_or_insert_with(load);
    m.insert(key.to_string(), val.to_string());
    save(m);
}

pub fn get_bool(key: &str, default: bool) -> bool {
    match get(key).as_deref() { Some("1") => true, Some("0") => false, _ => default }
}

pub fn set_bool(key: &str, v: bool) { set(key, if v { "1" } else { "0" }); }

pub fn get_u64(key: &str, default: u64) -> u64 {
    get(key).and_then(|v| v.parse().ok()).unwrap_or(default)
}

pub fn set_u64(key: &str, v: u64) { set(key, &v.to_string()); }
