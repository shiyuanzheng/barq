//! Battery history: slow ring (~1 sample/min, persisted) feeding the 24h
//! trend on the overview BATTERY card and the power page. Real samples only;
//! the UI states the recorded range, never fabricates a full 24h.
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_POINTS: usize = 24 * 60 + 64; // a bit over 24h at 1/min
static RING: Mutex<Option<Vec<(u64, u8)>>> = Mutex::new(None);

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn path() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".into());
    let dir = std::path::Path::new(&base).join("ThinkBookLite");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("battery.hist")
}

pub fn load() {
    let mut g = RING.lock().unwrap_or_else(|e| e.into_inner());
    if g.is_some() {
        return;
    }
    let mut v = Vec::new();
    if let Ok(s) = std::fs::read_to_string(path()) {
        for line in s.lines() {
            if let Some((t, p)) = line.split_once(',') {
                if let (Ok(t), Ok(p)) = (t.parse::<u64>(), p.parse::<u8>()) {
                    if p <= 100 {
                        v.push((t, p));
                    }
                }
            }
        }
    }
    let cutoff = now().saturating_sub(25 * 3600);
    v.retain(|(t, _)| *t >= cutoff);
    if v.len() > MAX_POINTS {
        v.drain(..v.len() - MAX_POINTS);
    }
    *g = Some(v);
}

/// Sampler tick: append at most one point per minute.
pub fn tick(percent: Option<u8>) {
    let Some(p) = percent else { return };
    let t = now();
    let mut g = RING.lock().unwrap_or_else(|e| e.into_inner());
    let v = g.get_or_insert_with(Vec::new);
    if let Some(&(last_t, _)) = v.last() {
        if t.saturating_sub(last_t) < 60 {
            return;
        }
    }
    v.push((t, p));
    if v.len() > MAX_POINTS {
        v.drain(..v.len() - MAX_POINTS);
    }
    // persist every 10 points (~10 min) to keep IO negligible
    if v.len() % 10 == 0 {
        let s: String = v.iter().map(|(t, p)| format!("{t},{p}\n")).collect();
        let _ = std::fs::write(path(), s);
    }
}

/// Percent series (oldest → newest) within the last 24h.
pub fn battery_series() -> Vec<f32> {
    let cutoff = now().saturating_sub(24 * 3600);
    let g = RING.lock().unwrap_or_else(|e| e.into_inner());
    g.as_ref()
        .map(|v| v.iter().filter(|(t, _)| *t >= cutoff).map(|(_, p)| *p as f32).collect())
        .unwrap_or_default()
}

/// Recorded span in minutes (for the "自 X 起记录" note); 0 when empty.
pub fn span_minutes() -> u64 {
    let g = RING.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_ref().and_then(|v| v.first().zip(v.last())) {
        Some(((t0, _), (t1, _))) => t1.saturating_sub(*t0) / 60,
        None => 0,
    }
}