// Copyright (C) 2026 Barq Contributors
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Lightweight daily CSV sensor recorder reusing Barq's existing 1s monitor
//! sampler (no extra polling threads or WMI queries).
//!
//! Files are stored under `%LOCALAPPDATA%\Barq\sensor_logs\YYYY-MM-DD.csv`
//! with automatic retention pruning and buffered appends.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

const KEY_ENABLED: &str = "sensor_record_enabled";
const KEY_RETENTION_DAYS: &str = "sensor_record_retention_days";
const DEFAULT_RETENTION_DAYS: u64 = 7;

#[derive(Clone, Debug)]
pub struct SensorSample {
    pub ts_epoch_s: u64,
    pub cpu_pct: f32,
    pub cpu_temp_c: Option<f32>,
    pub cpu_pkg_w: Option<f32>,
    pub mem_pct: f32,
    pub gpu_pct: f32,
    pub gpu_temp_c: Option<f32>,
    pub gpu_power_w: Option<f32>,
    pub batt_pct: Option<u8>,
    pub batt_w: Option<f32>,
    pub batt_temp_c: Option<f32>,
    pub net_rx_bps: u64,
    pub net_tx_bps: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RecordMetric {
    CpuPct,
    CpuTemp,
    CpuPower,
    MemPct,
    GpuPct,
    BattPower,
    NetRxMbps,
}

impl RecordMetric {
    pub const ALL: [RecordMetric; 7] = [
        RecordMetric::CpuPct,
        RecordMetric::CpuTemp,
        RecordMetric::CpuPower,
        RecordMetric::MemPct,
        RecordMetric::GpuPct,
        RecordMetric::BattPower,
        RecordMetric::NetRxMbps,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::CpuPct => "CPU 占用",
            Self::CpuTemp => "CPU 温度",
            Self::CpuPower => "CPU 功耗",
            Self::MemPct => "内存占用",
            Self::GpuPct => "GPU 占用",
            Self::BattPower => "电池功率",
            Self::NetRxMbps => "网络下载",
        }
    }

    pub fn unit(self) -> &'static str {
        match self {
            Self::CpuPct | Self::MemPct | Self::GpuPct => "%",
            Self::CpuTemp => "°C",
            Self::CpuPower | Self::BattPower => "W",
            Self::NetRxMbps => "MB/s",
        }
    }

    pub fn extract(self, s: &SensorSample) -> Option<f32> {
        match self {
            Self::CpuPct => Some(s.cpu_pct),
            Self::CpuTemp => s.cpu_temp_c,
            Self::CpuPower => s.cpu_pkg_w,
            Self::MemPct => Some(s.mem_pct),
            Self::GpuPct => Some(s.gpu_pct),
            Self::BattPower => s.batt_w,
            Self::NetRxMbps => Some(s.net_rx_bps as f32 / (1024.0 * 1024.0)),
        }
    }
}

struct RecorderState {
    last_write: Option<Instant>,
    last_prune_day: String,
    buf: Vec<String>,
}

static STATE: Mutex<Option<RecorderState>> = Mutex::new(None);

pub fn is_enabled() -> bool {
    crate::settings::get_bool(KEY_ENABLED, false)
}

pub fn set_enabled(v: bool) {
    crate::settings::set_bool(KEY_ENABLED, v);
}

pub fn retention_days() -> u64 {
    crate::settings::get_u64(KEY_RETENTION_DAYS, DEFAULT_RETENTION_DAYS).clamp(1, 90)
}

pub fn set_retention_days(days: u64) {
    crate::settings::set_u64(KEY_RETENTION_DAYS, days.clamp(1, 90));
}

pub fn logs_dir() -> PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".into());
    PathBuf::from(base).join("Barq").join("sensor_logs")
}

fn today_ymd() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0);
    // Civil date from Unix days (UTC+8 fallback; exact local offset isn't critical for daily roll)
    let days = (secs + 8 * 3600).div_euclid(86_400);
    let (y, m, d) = civil_from_days(days);
    format!("{y:04}-{m:02}-{d:02}")
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let y = if m <= 2 { y + 1 } else { y };
    (y, m, d)
}

fn fmt_opt(v: Option<f32>) -> String {
    v.map(|x| format!("{x:.2}")).unwrap_or_default()
}

/// Append a sample from the existing monitor tick. Flushes every 5 samples
/// (~5s) to minimize disk wakeups and SSD write amplification.
pub fn record_sample(sample: &SensorSample) {
    if !is_enabled() {
        return;
    }
    let line = format!(
        "{},{:.1},{},{},{:.1},{:.1},{},{},{},{},{},{},{}",
        sample.ts_epoch_s,
        sample.cpu_pct,
        fmt_opt(sample.cpu_temp_c),
        fmt_opt(sample.cpu_pkg_w),
        sample.mem_pct,
        sample.gpu_pct,
        fmt_opt(sample.gpu_temp_c),
        fmt_opt(sample.gpu_power_w),
        sample.batt_pct.map(|p| p.to_string()).unwrap_or_default(),
        fmt_opt(sample.batt_w),
        fmt_opt(sample.batt_temp_c),
        sample.net_rx_bps,
        sample.net_tx_bps,
    );

    let mut guard = STATE.lock().unwrap_or_else(|e| e.into_inner());
    let st = guard.get_or_insert_with(|| RecorderState {
        last_write: None,
        last_prune_day: String::new(),
        buf: Vec::with_capacity(8),
    });
    st.buf.push(line);

    let should_flush = st.buf.len() >= 5
        || st
            .last_write
            .map_or(true, |t| t.elapsed() >= Duration::from_secs(5));
    if !should_flush {
        return;
    }

    let day = today_ymd();
    let dir = logs_dir();
    if fs::create_dir_all(&dir).is_err() {
        st.buf.clear();
        return;
    }
    if st.last_prune_day != day {
        let _ = prune_old_files(retention_days());
        st.last_prune_day = day.clone();
    }

    let path = dir.join(format!("{day}.csv"));
    let need_header = !path.exists()
        || fs::metadata(&path).map(|m| m.len() == 0).unwrap_or(true);
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&path) {
        if need_header {
            let _ = writeln!(
                f,
                "ts_epoch_s,cpu_pct,cpu_temp_c,cpu_pkg_w,mem_pct,gpu_pct,gpu_temp_c,gpu_power_w,batt_pct,batt_w,batt_temp_c,net_rx_bps,net_tx_bps"
            );
        }
        for row in st.buf.drain(..) {
            let _ = writeln!(f, "{row}");
        }
        st.last_write = Some(Instant::now());
    } else {
        st.buf.clear();
    }
}

pub fn prune_old_files(keep_days: u64) -> usize {
    let dir = logs_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return 0;
    };
    let cutoff = SystemTime::now()
        .checked_sub(Duration::from_secs(keep_days.saturating_mul(86_400)))
        .unwrap_or(UNIX_EPOCH);
    let mut removed = 0usize;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) != Some("csv") {
            continue;
        }
        let mtime = entry
            .metadata()
            .ok()
            .and_then(|m| m.modified().ok())
            .unwrap_or(SystemTime::now());
        if mtime < cutoff && fs::remove_file(&p).is_ok() {
            removed += 1;
        }
    }
    removed
}

pub fn clear_logs() -> Result<usize, String> {
    let dir = logs_dir();
    if !dir.exists() {
        return Ok(0);
    }
    let mut count = 0usize;
    let entries = fs::read_dir(&dir).map_err(|e| format!("读取日志目录失败: {e}"))?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) == Some("csv") {
            if fs::remove_file(&p).is_ok() {
                count += 1;
            }
        }
    }
    Ok(count)
}

pub fn log_stats() -> (usize, u64) {
    let dir = logs_dir();
    let Ok(entries) = fs::read_dir(&dir) else {
        return (0, 0);
    };
    let mut files = 0usize;
    let mut bytes = 0u64;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.extension().and_then(|s| s.to_str()) == Some("csv") {
            files += 1;
            bytes += entry.metadata().map(|m| m.len()).unwrap_or(0);
        }
    }
    (files, bytes)
}

/// Read up to `max_points` downsampled values for `metric` from today's CSV log
/// (or the most recent CSV file if today's is absent).
pub fn read_recent_series(metric: RecordMetric, max_points: usize) -> Vec<f32> {
    let dir = logs_dir();
    let today_path = dir.join(format!("{}.csv", today_ymd()));
    let path = if today_path.exists() {
        today_path
    } else {
        let mut csvs: Vec<PathBuf> = fs::read_dir(&dir)
            .ok()
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("csv"))
            .collect();
        csvs.sort();
        match csvs.pop() {
            Some(p) => p,
            None => return Vec::new(),
        }
    };

    let Ok(content) = fs::read_to_string(&path) else {
        return Vec::new();
    };
    let mut vals = Vec::new();
    for line in content.lines().skip(1) {
        if let Some(s) = parse_csv_line(line) {
            if let Some(v) = metric.extract(&s) {
                vals.push(v);
            }
        }
    }
    if vals.len() <= max_points || max_points == 0 {
        return vals;
    }
    let step = (vals.len() as f64) / (max_points as f64);
    let mut out = Vec::with_capacity(max_points);
    for i in 0..max_points {
        let idx = ((i as f64) * step).floor() as usize;
        out.push(vals[idx.min(vals.len() - 1)]);
    }
    out
}

fn parse_csv_line(line: &str) -> Option<SensorSample> {
    let c: Vec<&str> = line.split(',').collect();
    if c.len() < 13 {
        return None;
    }
    Some(SensorSample {
        ts_epoch_s: c[0].parse().ok()?,
        cpu_pct: c[1].parse().ok()?,
        cpu_temp_c: c[2].parse().ok(),
        cpu_pkg_w: c[3].parse().ok(),
        mem_pct: c[4].parse().ok()?,
        gpu_pct: c[5].parse().ok()?,
        gpu_temp_c: c[6].parse().ok(),
        gpu_power_w: c[7].parse().ok(),
        batt_pct: c[8].parse().ok(),
        batt_w: c[9].parse().ok(),
        batt_temp_c: c[10].parse().ok(),
        net_rx_bps: c[11].parse().ok().unwrap_or(0),
        net_tx_bps: c[12].parse().ok().unwrap_or(0),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_csv_roundtrip() {
        let line = "1735689600,42.5,58.00,18.20,61.2,12.0,,4.50,82,-14.30,31.20,1048576,204800";
        let s = parse_csv_line(line).expect("valid csv");
        assert_eq!(s.ts_epoch_s, 1735689600);
        assert!((s.cpu_pct - 42.5).abs() < 0.01);
        assert_eq!(s.cpu_temp_c, Some(58.0));
        assert_eq!(s.gpu_temp_c, None);
        assert_eq!(s.batt_pct, Some(82));
        assert_eq!(s.batt_temp_c, Some(31.2));
        assert_eq!(RecordMetric::NetRxMbps.extract(&s), Some(1.0));
    }
}
