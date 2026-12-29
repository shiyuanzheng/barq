//! OSD state: borderless always-on-top pill, ~1.5s, reports changes only.
//! B-class migration: egui viewport replaced by GPUI PopUp window managed
//! from BarqApp. This module holds only the state + queue (no rendering).
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub struct OsdState {
    pub title: String,
    pub sub: String,
    pub glyph: String,
    pub until: Instant,
}

static OSD: Mutex<Option<OsdState>> = Mutex::new(None);

/// Queue an OSD (any thread).
pub fn show(title: impl Into<String>, sub: impl Into<String>, glyph: impl Into<String>) {
    *OSD.lock().unwrap_or_else(|e| e.into_inner()) = Some(OsdState {
        title: title.into(),
        sub: sub.into(),
        glyph: glyph.into(),
        until: Instant::now() + Duration::from_millis(1500),
    });
}

/// Whether an OSD is waiting to be shown/expired.
pub fn pending() -> bool {
    OSD.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|s| s.until > Instant::now()).unwrap_or(false)
}

/// Take the current OSD state if still pending (for rendering).
pub fn take_pending() -> Option<OsdState> {
    let mut g = OSD.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_ref() {
        Some(s) if s.until > Instant::now() => Some(OsdState {
            title: s.title.clone(),
            sub: s.sub.clone(),
            glyph: s.glyph.clone(),
            until: s.until,
        }),
        Some(_) => { *g = None; None }
        None => None,
    }
}

/// Clear the OSD (window closed / expired).
pub fn clear() {
    *OSD.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

pub fn show_mode(mode: &str, ac: bool) {
    if !crate::settings::get_bool("osd", true) {
        return;
    }
    let (name, glyph) = match mode {
        "saving" => ("节能模式", "节"),
        "intelligent" => ("均衡模式", "衡"),
        "performance" => ("野兽模式", "兽"),
        "geek" => ("极速模式", "极"),
        _ => return,
    };
    let pl1 = crate::monitor::pl1_watts();
    let power = if pl1.is_finite() { format!("PL1 {:.0}W 实测", pl1) } else { "功耗上限 —".to_string() };
    let acs = if ac { "AC 接入" } else { "电池供电" };
    show(name, format!("{power} · {acs}"), glyph);
}
