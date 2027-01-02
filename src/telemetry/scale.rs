// Copyright (C) 2026 Barq Contributors
// Adapted in part from Ray-lea/Argus (https://github.com/Ray-lea/Argus)
// Source commit: 71c9b3f3629536c971ca74f35474febe82596bb8
// Source file: crates/argus-core/src/units.rs (design reference)
// Adaptations (2026-12-31): Discrete adaptive Y-axis ceiling tiers and
// human-readable rate/byte formatting for Barq disk and network telemetry.
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Adaptive Y-axis scaling and human-readable rate/size formatting.
//! Ensures charts always display clean rounded ceiling labels (e.g. `5 MB/s`,
//! `500 MB/s`) and never raw unformatted values like `1024000 KB/s`.

const KB: f64 = 1024.0;
const MB: f64 = 1024.0 * 1024.0;
const GB: f64 = 1024.0 * 1024.0 * 1024.0;
const TB: f64 = 1024.0 * 1024.0 * 1024.0 * 1024.0;

/// Discrete byte/sec ceiling tiers for disk & network charts.
const RATE_TIERS: &[f64] = &[
    10.0 * KB,
    50.0 * KB,
    100.0 * KB,
    250.0 * KB,
    500.0 * KB,
    1.0 * MB,
    2.0 * MB,
    5.0 * MB,
    10.0 * MB,
    25.0 * MB,
    50.0 * MB,
    100.0 * MB,
    250.0 * MB,
    500.0 * MB,
    1.0 * GB,
    2.0 * GB,
    5.0 * GB,
    10.0 * GB,
    25.0 * GB,
];

/// Compute a clean rounded Y-axis ceiling (bytes/sec) from a peak value and floor.
pub fn adaptive_rate_ymax(series: &[f32], floor_bps: f32) -> f32 {
    // Age-decayed peak: a spike's influence fades ~2%/sample so the ceiling
    // steps down gradually instead of cliff-dropping the second the peak
    // leaves the window (which visibly rescales the whole curve at once).
    let n = series.len();
    let peak = series
        .iter()
        .enumerate()
        .filter(|(_, v)| v.is_finite() && **v > 0.0)
        .map(|(i, v)| v * 0.98f32.powi((n - 1 - i) as i32))
        .fold(0.0f32, f32::max);
    let target = (peak * 1.15).max(floor_bps) as f64;
    for &tier in RATE_TIERS {
        if target <= tier {
            return tier as f32;
        }
    }
    // Beyond 25 GB/s: round up to next 10 GB/s
    let gbs = (target / GB / 10.0).ceil() * 10.0;
    (gbs * GB) as f32
}

/// Format a Y-axis ceiling (bytes/sec) as a crisp tier label (e.g. `5 MB/s`, `500 KB/s`, `1 GB/s`).
pub fn fmt_rate_ceiling(bps: f32) -> String {
    let b = bps as f64;
    if !b.is_finite() || b <= 0.0 {
        return "—".into();
    }
    if b >= GB {
        let v = b / GB;
        if (v - v.round()).abs() < 0.05 {
            format!("{:.0} GB/s", v.round())
        } else {
            format!("{v:.1} GB/s")
        }
    } else if b >= MB {
        let v = b / MB;
        if (v - v.round()).abs() < 0.05 {
            format!("{:.0} MB/s", v.round())
        } else {
            format!("{v:.1} MB/s")
        }
    } else if b >= KB {
        let v = b / KB;
        format!("{:.0} KB/s", v.round())
    } else {
        format!("{:.0} B/s", b.round())
    }
}

/// Split a live byte/sec rate into `(number, unit)` for big telemetry cards.
pub fn split_rate(bps: f32) -> (String, &'static str) {
    let b = bps as f64;
    if !b.is_finite() || b < 0.0 {
        return ("—".into(), "");
    }
    if b >= GB {
        let v = b / GB;
        (if v >= 10.0 { format!("{v:.1}") } else { format!("{v:.2}") }, "GB/s")
    } else if b >= MB {
        let v = b / MB;
        (if v >= 100.0 { format!("{v:.0}") } else { format!("{v:.1}") }, "MB/s")
    } else if b >= KB {
        (format!("{:.0}", b / KB), "KB/s")
    } else {
        (format!("{:.0}", b), "B/s")
    }
}

/// Format a byte/sec rate inline (e.g. `8 KB/s`, `1.4 MB/s`, `0 B/s`).
pub fn fmt_rate(bps: f32) -> String {
    let (num, unit) = split_rate(bps);
    if unit.is_empty() {
        num
    } else {
        format!("{num} {unit}")
    }
}

/// Format byte capacity cleanly (e.g. `512 GB`, `1.82 TB`, `16.0 GB`).
pub fn fmt_bytes(bytes: u64) -> String {
    let b = bytes as f64;
    if b >= TB {
        format!("{:.2} TB", b / TB)
    } else if b >= GB {
        let v = b / GB;
        if v >= 100.0 {
            format!("{v:.0} GB")
        } else {
            format!("{v:.1} GB")
        }
    } else if b >= MB {
        format!("{:.0} MB", b / MB)
    } else if b >= KB {
        format!("{:.0} KB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Format link speed in bits/sec (e.g. `1.2 Gbps`, `866 Mbps`).
pub fn fmt_link_speed(bits_per_sec: u64) -> String {
    if bits_per_sec == 0 || bits_per_sec == u64::MAX {
        return "—".into();
    }
    let bps = bits_per_sec as f64;
    if bps >= 1_000_000_000.0 {
        let g = bps / 1_000_000_000.0;
        if (g - g.round()).abs() < 0.05 {
            format!("{:.0} Gbps", g.round())
        } else {
            format!("{g:.1} Gbps")
        }
    } else if bps >= 1_000_000.0 {
        format!("{:.0} Mbps", bps / 1_000_000.0)
    } else if bps >= 1_000.0 {
        format!("{:.0} Kbps", bps / 1_000.0)
    } else {
        format!("{bits_per_sec} bps")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn disk_and_net_ceiling_never_outputs_raw_large_kbps() {
        // Previously 1000 MB/s could show as "1024000 KB/s"
        let ymax = adaptive_rate_ymax(&[420.0 * MB as f32], 1.0 * MB as f32);
        assert_eq!(fmt_rate_ceiling(ymax), "500 MB/s");

        let ymax_gb = adaptive_rate_ymax(&[1.0 * GB as f32], 1.0 * MB as f32);
        assert_eq!(fmt_rate_ceiling(ymax_gb), "2 GB/s");

        let ymax_net = adaptive_rate_ymax(&[3.8 * MB as f32], 100.0 * KB as f32);
        assert_eq!(fmt_rate_ceiling(ymax_net), "5 MB/s");

        let ymax_idle = adaptive_rate_ymax(&[0.0, f32::NAN], 100.0 * KB as f32);
        assert_eq!(fmt_rate_ceiling(ymax_idle), "100 KB/s");
    }

    #[test]
    fn split_rate_handles_nan_and_units() {
        assert_eq!(split_rate(f32::NAN), ("—".into(), ""));
        assert_eq!(split_rate(0.0), ("0".into(), "B/s"));
        assert_eq!(split_rate(8192.0), ("8".into(), "KB/s"));
        assert_eq!(split_rate(1.5 * MB as f32), ("1.5".into(), "MB/s"));
        assert_eq!(split_rate(2.25 * GB as f32), ("2.25".into(), "GB/s"));
    }

    #[test]
    fn fmt_bytes_and_link_speed_work() {
        assert_eq!(fmt_bytes(16 * 1024 * 1024 * 1024), "16.0 GB");
        assert_eq!(fmt_bytes(512 * 1024 * 1024 * 1024), "512 GB");
        assert_eq!(fmt_link_speed(0), "—");
        assert_eq!(fmt_link_speed(1_000_000_000), "1 Gbps");
        assert_eq!(fmt_link_speed(866_700_000), "867 Mbps");
    }
}
