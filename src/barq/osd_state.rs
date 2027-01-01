//! OSD state: borderless always-on-top pill, configurable duration/opacity/position,
//! click-through & non-activating. Uses semantic non-text `icon_kind` keys
//! (never single-character Chinese glyphs) and auto-hides the desktop sensor
//! OSD while the main window is visible unless `sensor_osd_always_top` is on.
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Clone)]
pub struct OsdState {
    pub seq: u64,
    pub title: String,
    pub sub: String,
    /// Semantic non-text icon key: "saving" | "intelligent" | "performance" |
    /// "sound" | "mic" | "sun" | "moon" | "display" | "power" | "caps" | "default".
    pub icon_kind: String,
    pub until: Instant,
    pub opacity: f32,
    pub position: String,
}

static OSD: Mutex<Option<OsdState>> = Mutex::new(None);
static OSD_SEQ: AtomicU64 = AtomicU64::new(1);

/// Normalize either a semantic icon key or legacy single-char CLI glyph to a
/// canonical non-text `icon_kind` key.
pub fn normalize_icon_kind(raw: &str) -> &'static str {
    match raw {
        "saving" | "节" => "saving",
        "intelligent" | "衡" => "intelligent",
        "performance" | "geek" | "兽" => "performance",
        "sound" | "音" => "sound",
        "mic" | "麦" => "mic",
        "sun" | "light" | "光" | "日" => "sun",
        "moon" | "dark" | "月" => "moon",
        "display" | "refresh" | "屏" => "display",
        "power" | "battery" | "电" | "充" => "power",
        "caps" | "A" | "a" => "caps",
        _ => "default",
    }
}

/// Map a performance mode key to its canonical non-text OSD `icon_kind`.
pub fn mode_osd_icon(mode: &str) -> &'static str {
    match mode {
        "saving" => "saving",
        "intelligent" => "intelligent",
        "performance" | "geek" => "performance",
        _ => "default",
    }
}

/// Decide whether the desktop sensor OSD should be visible right now.
/// By default (`always_top == false`), it hides while the main Barq window is
/// open/visible so it never overlaps the top-right titlebar or cards.
pub fn should_show_sensor_osd(
    enabled: bool,
    always_top: bool,
    main_window_visible: bool,
) -> bool {
    enabled && (always_top || !main_window_visible)
}

/// Configured OSD display duration in milliseconds (default 1500ms, clamped 800..=5000ms).
pub fn osd_duration_ms() -> u64 {
    crate::settings::get_u64("osd_duration_ms", 1500).clamp(800, 5000)
}

/// Configured OSD opacity 0.45..=1.0 (default 0.92).
pub fn osd_opacity() -> f32 {
    (crate::settings::get_u64("osd_opacity_pct", 92).clamp(45, 100) as f32) / 100.0
}

/// Configured OSD position key: "tl" | "tr" | "bl" | "br" | "tc" | "bc" (default "bc").
pub fn osd_position() -> String {
    match crate::settings::get("osd_position").as_deref() {
        Some("tl") => "tl".into(),
        Some("tr") => "tr".into(),
        Some("bl") => "bl".into(),
        Some("br") => "br".into(),
        Some("tc") => "tc".into(),
        _ => "bc".into(),
    }
}

/// Queue an OSD (any thread) using current user settings.
pub fn show(title: impl Into<String>, sub: impl Into<String>, icon_or_glyph: impl AsRef<str>) {
    let seq = OSD_SEQ.fetch_add(1, Ordering::Relaxed);
    let dur = Duration::from_millis(osd_duration_ms());
    *OSD.lock().unwrap_or_else(|e| e.into_inner()) = Some(OsdState {
        seq,
        title: title.into(),
        sub: sub.into(),
        icon_kind: normalize_icon_kind(icon_or_glyph.as_ref()).into(),
        until: Instant::now() + dur,
        opacity: osd_opacity(),
        position: osd_position(),
    });
    crate::tray::wake_ui();
}

/// Show an instant preview OSD (ignores the "osd" enabled switch so users can preview before toggling).
pub fn show_preview() {
    let pl1 = crate::monitor::pl1_watts();
    let power = if pl1.is_finite() {
        format!("PL1 {:.0}W 实测", pl1)
    } else {
        "外观与位置预览".to_string()
    };
    show("均衡模式", format!("{power} · OSD 预览"), mode_osd_icon("intelligent"));
}

/// Whether an OSD is waiting to be shown/expired.
pub fn pending() -> bool {
    OSD.lock()
        .unwrap_or_else(|e| e.into_inner())
        .as_ref()
        .map(|s| s.until > Instant::now())
        .unwrap_or(false)
}

/// Take a clone of the current OSD state if still pending (for rendering).
pub fn take_pending() -> Option<OsdState> {
    let mut g = OSD.lock().unwrap_or_else(|e| e.into_inner());
    match g.as_ref() {
        Some(s) if s.until > Instant::now() => Some(s.clone()),
        Some(_) => {
            *g = None;
            None
        }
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
    let name = match mode {
        "saving" => "节能模式",
        "intelligent" => "均衡模式",
        "performance" | "geek" => "野兽模式",
        _ => return,
    };
    let pl1 = crate::monitor::pl1_watts();
    let power = if pl1.is_finite() {
        format!("PL1 {:.0}W 实测", pl1)
    } else {
        "功耗上限 —".to_string()
    };
    let acs = if ac { "AC 接入" } else { "电池供电" };
    show(name, format!("{power} · {acs}"), mode_osd_icon(mode));
}

/// Sensor OSD overlay configuration (independent of transient mode-switch OSD).
#[derive(Clone, Debug)]
pub struct SensorOsdConfig {
    pub enabled: bool,
    pub always_top: bool,
    pub show_cpu_temp: bool,
    pub show_cpu_power: bool,
    pub show_cpu_load: bool,
    pub show_gpu: bool,
    pub show_mem: bool,
    pub show_batt: bool,
    pub show_net: bool,
}

pub fn sensor_osd_config() -> SensorOsdConfig {
    use crate::settings::get_bool;
    SensorOsdConfig {
        enabled: get_bool("sensor_osd_on", false),
        always_top: get_bool("sensor_osd_always_top", false),
        show_cpu_temp: get_bool("sensor_osd_cpu_temp", true),
        show_cpu_power: get_bool("sensor_osd_cpu_power", true),
        show_cpu_load: get_bool("sensor_osd_cpu_load", true),
        show_gpu: get_bool("sensor_osd_gpu", false),
        show_mem: get_bool("sensor_osd_mem", true),
        show_batt: get_bool("sensor_osd_batt", false),
        show_net: get_bool("sensor_osd_net", false),
    }
}

/// Iconized sensor OSD pill descriptor (no text labels like "CPU"/"温度").
#[derive(Clone, Debug)]
pub struct SensorOsdPill {
    pub kind: &'static str, // "cpu" | "temp" | "power" | "gpu" | "mem" | "batt" | "net"
    pub value: String,
    pub severity: u8,       // 0 = normal, 1 = warn (amber), 2 = high (red)
    pub batt_pct: Option<u8>,
}

/// Format live sensor OSD pills from the latest `MonState` snapshot.
pub fn format_sensor_osd_items(mon: &crate::monitor::MonState) -> Vec<SensorOsdPill> {
    let cfg = sensor_osd_config();
    if !cfg.enabled {
        return Vec::new();
    }
    let mem_th = crate::settings::get_u64("mem_threshold", 92) as f32;
    let mut out = Vec::new();
    if cfg.show_cpu_load {
        let v = mon
            .cpu
            .last()
            .copied()
            .filter(|x| x.is_finite())
            .map(|x| format!("{x:.0}%"))
            .unwrap_or_else(|| "—".into());
        out.push(SensorOsdPill { kind: "cpu", value: v, severity: 0, batt_pct: None });
    }
    if cfg.show_cpu_temp {
        let (v, sev) = if mon.temp_c.is_finite() {
            let s = if mon.temp_c >= 90.0 { 2 } else if mon.temp_c >= 80.0 { 1 } else { 0 };
            (format!("{:.0}°C", mon.temp_c), s)
        } else {
            ("—".into(), 0)
        };
        out.push(SensorOsdPill { kind: "temp", value: v, severity: sev, batt_pct: None });
    }
    if cfg.show_cpu_power {
        let v = if mon.cpu_power_w.is_finite() {
            format!("{:.1}W", mon.cpu_power_w)
        } else {
            "—".into()
        };
        out.push(SensorOsdPill { kind: "power", value: v, severity: 0, batt_pct: None });
    }
    if cfg.show_gpu {
        let v = mon
            .gpu
            .last()
            .copied()
            .filter(|x| x.is_finite())
            .map(|x| format!("{x:.0}%"))
            .unwrap_or_else(|| "—".into());
        out.push(SensorOsdPill { kind: "gpu", value: v, severity: 0, batt_pct: None });
    }
    if cfg.show_mem {
        let cur = mon.mem.last().copied().filter(|x| x.is_finite());
        let (v, sev) = match cur {
            Some(x) => (format!("{x:.0}%"), if x >= mem_th { 1 } else { 0 }),
            None => ("—".into(), 0),
        };
        out.push(SensorOsdPill { kind: "mem", value: v, severity: sev, batt_pct: None });
    }
    if cfg.show_batt {
        let pct = mon.batt_hist.last().copied().filter(|x| x.is_finite()).map(|x| x.clamp(0.0, 100.0) as u8);
        let v = mon
            .batt
            .watts()
            .map(|w| format!("{w:+.1}W"))
            .or_else(|| pct.map(|p| format!("{p}%")))
            .unwrap_or_else(|| "—".into());
        let sev = pct.map(|p| if p <= 15 { 2 } else if p <= 25 { 1 } else { 0 }).unwrap_or(0);
        out.push(SensorOsdPill { kind: "batt", value: v, severity: sev, batt_pct: pct });
    }
    if cfg.show_net {
        let v = mon
            .net
            .last()
            .copied()
            .filter(|x| x.is_finite())
            .map(|bps| format!("{:.1}MB/s", bps / (1024.0 * 1024.0)))
            .unwrap_or_else(|| "—".into());
        out.push(SensorOsdPill { kind: "net", value: v, severity: 0, batt_pct: None });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sensor_osd_hides_when_main_window_open_unless_always_top() {
        assert!(!should_show_sensor_osd(false, true, false));
        assert!(!should_show_sensor_osd(true, false, true));
        assert!(should_show_sensor_osd(true, false, false));
        assert!(should_show_sensor_osd(true, true, true));
    }

    #[test]
    fn mode_osd_maps_to_non_text_icon_kinds() {
        assert_eq!(mode_osd_icon("saving"), "saving");
        assert_eq!(mode_osd_icon("intelligent"), "intelligent");
        assert_eq!(mode_osd_icon("performance"), "performance");
        assert_eq!(normalize_icon_kind("节"), "saving");
        assert_eq!(normalize_icon_kind("衡"), "intelligent");
        assert_eq!(normalize_icon_kind("兽"), "performance");
    }
}
