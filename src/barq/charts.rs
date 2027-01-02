// Copyright (C) 2026 Barq Contributors
// Ported and adapted from Ray-lea/Argus (https://github.com/Ray-lea/Argus)
// Upstream commit: 71c9b3f3629536c971ca74f35474febe82596bb8
// Upstream source files:
//   - src-gpui/src/frontend/charts.rs (Slope, curve_tangents, round_ceiling, nice_max)
//   - src-gpui/src/frontend/charts/geometry.rs (Cubic, de Casteljau split/part, clipped_run, geometry_key)
//   - src-gpui/src/frontend/motion.rs (Clock display-lag continuous scroll engine)
// Adaptation date: 2026-12-31
// Adaptation summary: Adapted Argus's monotone cubic Hermite spline, exact de Casteljau
// time-window clipping, geometry caching, discrete scale ceilings, and display-lag scroll
// clock to Barq's gpui-kit 1.2.0 canvas renderer and Snapshot-driven telemetry ring buffers.
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Argus-ported chart rendering core:
//! - Sampling decoupled from rendering via display-lag `ChartClock`
//! - Monotone cubic Hermite interpolation (Fritsch-Carlson tangents, zero overshoot)
//! - Exact de Casteljau time-window clipping at `[start, end]`
//! - Geometry cache (cached time-space cubics keyed by sample revision hash)
//! - Top-to-bottom fading area gradient fill + crisp stroke
//! - Overview sparklines, detail-list mini sparklines, and full detail charts

use super::theme::{fs, lh, tok, ui_font};
use gpui_kit::{
    Bounds, Hsla, IntoElement, ParentElement, PathBuilder, Styled, canvas, div, linear_color_stop,
    linear_gradient, point, prelude::*, px,
};
use std::collections::HashMap;
use std::hash::{Hash, Hasher};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

/// Default live chart window in milliseconds (60 seconds).
pub const WINDOW_MS: f64 = 60_000.0;
/// Display lag multiplier matching Argus `motion.json` (`chartLagIntervals`).
const CHART_LAG_INTERVALS: f64 = 1.15;
/// Extra display lag slack in milliseconds matching Argus `motion.json` (`chartLagSlackMs`).
const CHART_LAG_SLACK_MS: f64 = 40.0;
/// Floating-point slack for `round_ceiling`, matching Argus `charts.rs`.
#[cfg(test)]
const EPSILON: f64 = 1e-9;
/// Maximum cached series geometries before simple eviction.
const MAX_GEOMETRY_CACHE: usize = 64;

// ---------------- Monotonic timestamp clock ----------------

static PROCESS_EPOCH: OnceLock<Instant> = OnceLock::new();

/// Monotonic milliseconds since process start (for timestamping live telemetry samples).
pub fn monotonic_ms() -> f64 {
    PROCESS_EPOCH
        .get_or_init(Instant::now)
        .elapsed()
        .as_secs_f64()
        * 1000.0
}

// ---------------- Display-lag scroll clock (from Argus motion.rs) ----------------

#[derive(Clone, Copy, Debug)]
pub struct ChartClock {
    source: f64,
    anchor: Instant,
    latest: f64,
    interval: f64,
    pause: Option<f64>,
    enabled: bool,
}

impl ChartClock {
    pub fn new(enabled: bool) -> Self {
        Self {
            source: 0.0,
            anchor: Instant::now(),
            latest: 0.0,
            interval: 1000.0,
            pause: None,
            enabled,
        }
    }

    /// Record a new live sample arriving at monotonic timestamp `source_ms`.
    pub fn accept(&mut self, source_ms: f64, interval_ms: f64, now: Instant) {
        let clamped_interval = interval_ms.max(100.0);
        // Keep the scroll clock monotonic and continuous: advance `source` smoothly
        // to the current wall clock while updating `latest` to the actual sample timestamp.
        self.source = source_ms;
        self.anchor = now;
        self.latest = source_ms;
        self.interval = clamped_interval;
    }

    /// Current display right-edge timestamp in milliseconds.
    /// Trails `latest` by `lag = interval * 1.15 + 40ms` so the newest sample is already
    /// buffered before entering the right edge of the viewport, eliminating 1-second jumps.
    pub fn end(&self, now: Instant) -> f64 {
        if let Some(at) = self.pause {
            return at;
        }
        if !self.enabled {
            return self.latest;
        }
        if self.latest <= 0.0 {
            return 0.0;
        }
        let lag = self.interval * CHART_LAG_INTERVALS + CHART_LAG_SLACK_MS;
        let elapsed_ms = now.saturating_duration_since(self.anchor).as_secs_f64() * 1000.0;
        (self.source + elapsed_ms).min(self.latest + lag) - lag
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    pub fn set_paused(&mut self, paused: bool, now: Instant) {
        if paused && self.pause.is_none() {
            self.pause = Some(self.end(now));
        } else if !paused {
            self.pause = None;
        }
    }
}

static GLOBAL_CLOCK: OnceLock<Mutex<ChartClock>> = OnceLock::new();

fn clock_mutex() -> &'static Mutex<ChartClock> {
    GLOBAL_CLOCK.get_or_init(|| Mutex::new(ChartClock::new(true)))
}

/// Called by the sampler thread whenever a real sample completes.
pub fn accept_sample(sample_ts_ms: f64, interval_secs: f32) {
    let mut g = clock_mutex().lock().unwrap_or_else(|e| e.into_inner());
    let anim = crate::settings::get_bool("anim", true);
    g.set_enabled(anim);
    if interval_secs <= 0.0 {
        g.set_paused(true, Instant::now());
    } else {
        g.set_paused(false, Instant::now());
        g.accept(sample_ts_ms, (interval_secs as f64) * 1000.0, Instant::now());
    }
}

/// Current right-edge timestamp for live charts (monotonic ms).
pub fn clock_end() -> f64 {
    let g = clock_mutex().lock().unwrap_or_else(|e| e.into_inner());
    g.end(Instant::now())
}

fn clock_interval_ms() -> f64 {
    let g = clock_mutex().lock().unwrap_or_else(|e| e.into_inner());
    g.interval
}

/// Maximum allowed gap between consecutive samples in one continuous run.
/// Live charts split runs across background/sleep pauses so unsampled gaps never
/// render as a flat horizontal bridge across the 60s window.
fn live_gap_ms(use_live_clock: bool) -> Option<f64> {
    if use_live_clock {
        Some((clock_interval_ms() * 3.0).max(6_000.0))
    } else {
        None
    }
}

// ---------------- Scale tiers (from Argus charts.rs) ----------------

/// The least whole number at or above `x`, at least 1; above ten, the least multiple of ten.
#[cfg(test)]
pub fn round_ceiling(x: f64) -> f64 {
    if x.is_nan() || x <= 1.0 {
        return 1.0;
    }
    let whole = (x - EPSILON).ceil();
    if whole <= 10.0 {
        whole
    } else {
        (x / 10.0 - EPSILON).ceil() * 10.0
    }
}

/// Clean decimal upper bound (1, 2, ..., 10, 20, ..., 100, 200, ...).
#[cfg(test)]
pub fn nice_max(value: f64) -> f64 {
    if !value.is_finite() || value <= 0.0 {
        return 1.0;
    }
    let unit = 10f64.powf(value.log10().floor());
    (value / unit).ceil() * unit
}

// ---------------- Monotone cubic Hermite spline (from Argus charts.rs + geometry.rs) ----------------

#[derive(Clone, Copy)]
struct Slope {
    span: f64,
    value: f64,
}

impl Slope {
    fn between(a: (f64, f64), b: (f64, f64)) -> Self {
        let span = (b.0 - a.0).max(f64::EPSILON);
        Self {
            span,
            value: (b.1 - a.1) / span,
        }
    }

    fn tangent(self, next: Self) -> f64 {
        if self.value * next.value > 0.0 {
            let left = 2.0 * next.span + self.span;
            let right = next.span + 2.0 * self.span;
            (left + right) / (left / self.value + right / next.value)
        } else {
            0.0
        }
    }
}

/// Fritsch-Carlson monotone Hermite tangents per segment (from Argus `charts.rs`).
fn curve_tangents(points: &[(f64, f64)]) -> impl Iterator<Item = (f64, f64)> + '_ {
    let mut slopes = points
        .windows(2)
        .map(|p| Slope::between(p[0], p[1]))
        .peekable();
    let mut previous = None;
    std::iter::from_fn(move || {
        let slope = slopes.next()?;
        let left = previous.unwrap_or(slope.value);
        let right = slopes
            .peek()
            .map_or(slope.value, |&next| slope.tangent(next));
        previous = Some(right);
        Some((left, right))
    })
}

/// Cubic Bezier segment where `x` is linear in parameter `t ∈ [0, 1]`
/// (ported verbatim from Argus `charts/geometry.rs`).
#[derive(Clone, Copy, Debug)]
pub struct Cubic(pub [(f64, f64); 4]);

impl Cubic {
    /// Monotone cubic Hermite segments through `points`, with control points at
    /// thirds of each segment so `x` runs linearly with `t`.
    pub fn through(points: &[(f64, f64)], smooth: bool) -> Vec<Self> {
        if points.len() < 2 {
            return Vec::new();
        }
        let mut tangents = curve_tangents(points);
        points
            .windows(2)
            .map(|pair| {
                let ((x, y), (next_x, next_y)) = (pair[0], pair[1]);
                let third = (next_x - x) / 3.0;
                let (c1, c2) = if smooth {
                    let (left, right) = tangents.next().expect("one pair per segment");
                    (y + left * third, next_y - right * third)
                } else {
                    (y + (next_y - y) / 3.0, next_y - (next_y - y) / 3.0)
                };
                Self([
                    (x, y),
                    (x + third, c1),
                    (next_x - third, c2),
                    (next_x, next_y),
                ])
            })
            .collect()
    }

    pub fn at(&self, t: f64) -> (f64, f64) {
        let [p0, p1, p2, p3] = self.0;
        let u = 1.0 - t;
        let (a, b, c, d) = (u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t);
        (
            a * p0.0 + b * p1.0 + c * p2.0 + d * p3.0,
            a * p0.1 + b * p1.1 + c * p2.1 + d * p3.1,
        )
    }

    /// Both halves at `t` (de Casteljau).
    pub fn split(&self, t: f64) -> (Self, Self) {
        let lerp = |a: (f64, f64), b: (f64, f64)| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        let [p0, p1, p2, p3] = self.0;
        let (a, b, c) = (lerp(p0, p1), lerp(p1, p2), lerp(p2, p3));
        let (d, e) = (lerp(a, b), lerp(b, c));
        let f = lerp(d, e);
        (Self([p0, a, d, f]), Self([f, e, c, p3]))
    }

    /// Exact sub-curve from `t0` to `t1`.
    pub fn part(&self, t0: f64, t1: f64) -> Self {
        let head = if t1 < 1.0 { self.split(t1).0 } else { *self };
        if t0 <= 0.0 || t1 <= 0.0 {
            head
        } else {
            head.split((t0 / t1).min(1.0)).1
        }
    }
}

/// Split a timestamped series into contiguous finite runs.
/// When `max_gap_ms` is `Some(gap)`, any timestamp jump `t - prev_t > gap`
/// (e.g. window hidden to tray or system sleep) starts a new run so the gap
/// stays honestly blank instead of being bridged by a flat interpolated line.
fn finite_runs(points: &[(f64, Option<f64>)], max_gap_ms: Option<f64>) -> Vec<Vec<(f64, f64)>> {
    let mut runs = Vec::new();
    let mut current = Vec::new();
    for &(t, v) in points {
        match v {
            Some(val) if t.is_finite() && val.is_finite() => {
                // Ensure strictly increasing timestamps for monotone tangent stability.
                if let Some(&(prev_t, _)) = current.last() {
                    if t <= prev_t {
                        continue;
                    }
                    if let Some(gap) = max_gap_ms {
                        if t - prev_t > gap {
                            runs.push(std::mem::take(&mut current));
                        }
                    }
                }
                current.push((t, val));
            }
            _ => {
                if !current.is_empty() {
                    runs.push(std::mem::take(&mut current));
                }
            }
        }
    }
    if !current.is_empty() {
        runs.push(current);
    }
    runs
}

/// Content hash of finite runs (from Argus `charts/geometry.rs::geometry_key`).
pub fn geometry_key(runs: &[Vec<(f64, f64)>]) -> u64 {
    let mut key = std::collections::hash_map::DefaultHasher::new();
    for run in runs {
        run.len().hash(&mut key);
        for (x, y) in run {
            x.to_bits().hash(&mut key);
            y.to_bits().hash(&mut key);
        }
    }
    key.finish()
}

/// Precomputed monotone cubic runs in data `(time_ms, value)` space.
/// Cached by `geometry_key` so 90fps intermediate frames never recompute tangents.
struct CachedGeometry {
    runs: Vec<(Vec<Cubic>, (f64, f64))>, // (cubics, first_point_fallback)
}

struct GeometryCache {
    entries: HashMap<u64, (u64, Arc<CachedGeometry>)>,
    seq: u64,
}

impl GeometryCache {
    fn new() -> Self {
        Self { entries: HashMap::with_capacity(MAX_GEOMETRY_CACHE), seq: 0 }
    }

    fn get(&mut self, key: u64) -> Option<Arc<CachedGeometry>> {
        self.seq = self.seq.wrapping_add(1);
        let seq = self.seq;
        if let Some((last_used, geom)) = self.entries.get_mut(&key) {
            *last_used = seq;
            return Some(geom.clone());
        }
        None
    }

    fn insert(&mut self, key: u64, geom: Arc<CachedGeometry>) {
        if !self.entries.contains_key(&key) && self.entries.len() >= MAX_GEOMETRY_CACHE {
            if let Some(oldest_key) = self
                .entries
                .iter()
                .min_by_key(|(_, (used, _))| *used)
                .map(|(&k, _)| k)
            {
                self.entries.remove(&oldest_key);
            }
        }
        self.seq = self.seq.wrapping_add(1);
        self.entries.insert(key, (self.seq, geom));
    }
}

static GEOMETRY_CACHE: OnceLock<Mutex<GeometryCache>> = OnceLock::new();

struct RevSlotEntry {
    rev: u64,
    geom: Option<Arc<CachedGeometry>>,
    last_ts: f64,
}

static REV_SLOTS: OnceLock<Mutex<HashMap<&'static str, RevSlotEntry>>> = OnceLock::new();

/// Look up precomputed geometry for `(slot, rev)`. When `rev` matches the cached
/// entry, `build` is NOT called at all, skipping per-frame `Vec` cloning, `zip_series`,
/// `finite_runs`, hashing, and `GEOMETRY_CACHE` locking on intermediate animation frames.
fn rev_slot_geometry(
    slot: &'static str,
    rev: u64,
    build: impl FnOnce() -> Vec<(f64, Option<f64>)>,
    max_gap_ms: Option<f64>,
) -> (Option<Arc<CachedGeometry>>, f64) {
    let map = REV_SLOTS.get_or_init(|| Mutex::new(HashMap::with_capacity(16)));
    {
        let g = map.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(entry) = g.get(slot) {
            if entry.rev == rev {
                return (entry.geom.clone(), entry.last_ts);
            }
        }
    }
    let series = build();
    let last_ts = series.last().map(|&(t, _)| t).unwrap_or(0.0);
    let geom = cached_geometry(&series, max_gap_ms);
    map.lock().unwrap_or_else(|e| e.into_inner()).insert(
        slot,
        RevSlotEntry {
            rev,
            geom: geom.clone(),
            last_ts,
        },
    );
    (geom, last_ts)
}

fn cached_geometry(
    points: &[(f64, Option<f64>)],
    max_gap_ms: Option<f64>,
) -> Option<Arc<CachedGeometry>> {
    let runs = finite_runs(points, max_gap_ms);
    if runs.is_empty() {
        return None;
    }
    let key = geometry_key(&runs);
    let cache = GEOMETRY_CACHE.get_or_init(|| Mutex::new(GeometryCache::new()));
    if let Some(hit) = cache.lock().unwrap_or_else(|e| e.into_inner()).get(key) {
        return Some(hit);
    }
    let built = Arc::new(CachedGeometry {
        runs: runs
            .into_iter()
            .map(|run| {
                let first = run[0];
                let cubics = Cubic::through(&run, true);
                (cubics, first)
            })
            .collect(),
    });
    cache.lock().unwrap_or_else(|e| e.into_inner()).insert(key, built.clone());
    Some(built)
}

/// Convert legacy `Vec<f32>` series (without explicit timestamps) into timestamped
/// samples anchored at `end_ms` with spacing `interval_ms`. Used for slow series like
/// 24h battery history or fallback callers.
pub fn synthetic_series(values: &[f32], end_ms: f64, interval_ms: f64) -> Vec<(f64, Option<f64>)> {
    let n = values.len();
    if n == 0 {
        return Vec::new();
    }
    let step = interval_ms.max(100.0);
    let start = end_ms - ((n.saturating_sub(1)) as f64) * step;
    values
        .iter()
        .enumerate()
        .map(|(i, &v)| {
            let t = start + (i as f64) * step;
            let opt = if v.is_finite() { Some(v as f64) } else { None };
            (t, opt)
        })
        .collect()
}

#[derive(Debug, PartialEq)]
enum ProjectedRun {
    Empty,
    SingleDot(f32, f32),
    Polyline(Vec<(f32, f32)>),
}

/// Pure time-window projection for one continuous cubic run.
/// With `extend_left = false`, unsampled left regions remain blank (no fake flat lines),
/// empty clips yield `Empty`, and a single finite sample yields `SingleDot`.
#[allow(clippy::too_many_arguments)]
fn project_run(
    cubics: &[Cubic],
    first_pt: (f64, f64),
    win_start: f64,
    win_end: f64,
    x0: f64,
    y0: f64,
    w: f64,
    pad_t: f64,
    inner_h: f64,
    ymin: f64,
    ymax: f64,
    extend_left: bool,
) -> ProjectedRun {
    let span = (win_end - win_start).max(1.0);
    let v_scale = (ymax - ymin).max(f64::EPSILON);
    let proj_x = |t: f64| x0 + ((t - win_start) / span) * w;
    let proj_y = |v: f64| {
        let norm = ((v - ymin) / v_scale).clamp(0.0, 1.0);
        y0 + pad_t + inner_h * (1.0 - norm)
    };

    if cubics.is_empty() {
        if first_pt.0 < win_start {
            return ProjectedRun::Empty;
        }
        let px_ = proj_x(first_pt.0.min(win_end)) as f32;
        let py_ = proj_y(first_pt.1) as f32;
        return ProjectedRun::SingleDot(px_, py_);
    }

    // Clip cached time-space cubics to [win_start, win_end] via exact de Casteljau.
    let mut clipped: Vec<Cubic> = Vec::new();
    for cubic in cubics {
        let a = cubic.0[0].0;
        let b = cubic.0[3].0;
        if b < win_start || a > win_end || b <= a {
            continue;
        }
        let from = a.max(win_start);
        let to = b.min(win_end);
        if to <= from {
            continue;
        }
        let piece = if from > a || to < b {
            cubic.part((from - a) / (b - a), (to - a) / (b - a))
        } else {
            *cubic
        };
        clipped.push(piece);
    }

    if clipped.is_empty() {
        return ProjectedRun::Empty;
    }

    let mut pts: Vec<(f32, f32)> = Vec::new();
    if extend_left {
        let first_vis_x = proj_x(clipped[0].0[0].0);
        let first_vis_y = proj_y(clipped[0].0[0].1);
        if first_vis_x > x0 + 0.5 {
            pts.push((x0 as f32, first_vis_y as f32));
        }
    }

    // Sample on a fixed absolute-time grid (100ms) plus segment endpoints.
    // Per-segment fractional sampling redistributes points inside the
    // clipped leftmost segment as the window slides, making its shape
    // wobble frame to frame; a fixed grid keeps every point anchored in
    // time so the curve only translates.
    const GRID_MS: f64 = 100.0;
    for c in &clipped {
        let (a, b) = (c.0[0].0, c.0[3].0);
        let mut times = vec![a];
        let mut gt = (a / GRID_MS).ceil() * GRID_MS;
        while gt < b {
            if gt > a {
                times.push(gt);
            }
            gt += GRID_MS;
        }
        times.push(b);
        for ct in times {
            let t = ((ct - a) / (b - a)).clamp(0.0, 1.0);
            let (st, sv) = c.at(t);
            let pt = (proj_x(st) as f32, proj_y(sv) as f32);
            if pts.last().is_none_or(|&last| (pt.0 - last.0).abs() > 0.01) {
                pts.push(pt);
            }
        }
    }

    if pts.len() < 2 {
        ProjectedRun::Empty
    } else {
        ProjectedRun::Polyline(pts)
    }
}

/// Paint one cached geometry into `bounds` for time window `[win_start, win_end]`.
fn paint_series(
    window: &mut gpui_kit::Window,
    bounds: Bounds<gpui_kit::Pixels>,
    geom: &CachedGeometry,
    win_start: f64,
    win_end: f64,
    ymin: f64,
    ymax: f64,
    color: Hsla,
    stroke_px: f32,
    fill_area: bool,
    dashed: bool,
    min_bottom_lift_px: f32,
) {
    let x0 = bounds.origin.x.as_f32() as f64;
    let y0 = bounds.origin.y.as_f32() as f64;
    let w = (bounds.size.width.as_f32() as f64).max(1.0);
    let h = (bounds.size.height.as_f32() as f64).max(1.0);
    let pad_t = (stroke_px as f64 * 1.4).max(4.0);
    let pad_b = (min_bottom_lift_px as f64).max(stroke_px as f64 * 1.2);
    let inner_h = (h - pad_t - pad_b).max(1.0);
    let base_y = (y0 + h) as f32;

    for (cubics, first_pt) in &geom.runs {
        let pts = match project_run(
            cubics, *first_pt, win_start, win_end, x0, y0, w, pad_t, inner_h, ymin, ymax, false,
        ) {
            ProjectedRun::Empty => continue,
            ProjectedRun::SingleDot(cx, cy) => {
                let r = 2.2_f32;
                let mut dot = PathBuilder::fill();
                for i in 0..=16 {
                    let a = (i as f32 / 16.0) * std::f32::consts::TAU;
                    let p = point(px(cx + r * a.cos()), px(cy + r * a.sin()));
                    if i == 0 {
                        dot.move_to(p);
                    } else {
                        dot.line_to(p);
                    }
                }
                dot.close();
                if let Ok(dp) = dot.build() {
                    window.paint_path(dp, color);
                }
                continue;
            }
            ProjectedRun::Polyline(pts) => pts,
        };

        // Top-to-bottom fading area gradient fill (Argus style)
        if fill_area {
            let mut fb = PathBuilder::fill();
            fb.move_to(point(px(pts[0].0), px(base_y)));
            for &(px_, py_) in &pts {
                fb.line_to(point(px(px_), px(py_)));
            }
            fb.line_to(point(px(pts[pts.len() - 1].0), px(base_y)));
            fb.close();
            if let Ok(fp) = fb.build() {
                let top_a = if super::theme::is_dark() { 0.24 } else { 0.16 };
                let grad = linear_gradient(
                    180.0,
                    linear_color_stop(color.alpha(top_a), 0.0),
                    linear_color_stop(color.alpha(0.0), 1.0),
                );
                window.paint_path(fp, grad);
            }
        }

        // Stroke path (solid or dashed secondary series)
        if !dashed {
            let mut sb = PathBuilder::stroke(px(stroke_px));
            sb.move_to(point(px(pts[0].0), px(pts[0].1)));
            for &(px_, py_) in pts.iter().skip(1) {
                sb.line_to(point(px(px_), px(py_)));
            }
            if let Ok(sp) = sb.build() {
                window.paint_path(sp, color);
            }
        } else {
            // Simple crisp dash pattern (4px dash, 3px gap, matching Argus geometry.rs)
            let dash_len = 4.0_f32;
            let gap_len = 3.0_f32;
            let period = dash_len + gap_len;
            // Anchor dash phase to absolute time so dashes travel with the
            // curve instead of staying fixed in screen space while the
            // curve slides underneath (which reads as crawling/jitter).
            let px_per_sec = (w / ((win_end - win_start) / 1000.0).max(1.0)) as f32;
            let mut dist = ((win_start / 1000.0) as f32 * px_per_sec).rem_euclid(period);
            let mut sb = PathBuilder::stroke(px(stroke_px));
            let mut drawing = false;
            for seg in pts.windows(2) {
                let (ax, ay) = seg[0];
                let (bx, by) = seg[1];
                let dx = bx - ax;
                let dy = by - ay;
                let len = dx.hypot(dy);
                if len < 1e-4 {
                    continue;
                }
                let mut walked = 0.0_f32;
                while walked < len {
                    let phase = dist % period;
                    let in_dash = phase < dash_len;
                    let rem_phase = if in_dash { dash_len - phase } else { period - phase };
                    let step = rem_phase.min(len - walked);
                    let t0 = walked / len;
                    let t1 = (walked + step) / len;
                    let p0 = point(px(ax + dx * t0), px(ay + dy * t0));
                    let p1 = point(px(ax + dx * t1), px(ay + dy * t1));
                    if in_dash {
                        if !drawing {
                            sb.move_to(p0);
                            drawing = true;
                        }
                        sb.line_to(p1);
                    } else {
                        drawing = false;
                    }
                    walked += step;
                    dist += step;
                }
            }
            if let Ok(sp) = sb.build() {
                window.paint_path(sp, color);
            }
        }
    }
}

/// Overview card sparkline keyed by `(slot, SNAP_REV)`: skips series assembly and
/// geometry hashing completely when `rev` is unchanged across 60 Hz animation frames.
pub fn argus_sparkline_cached(
    slot: &'static str,
    rev: u64,
    build_series: impl FnOnce() -> Vec<(f64, Option<f64>)>,
    ymin: f64,
    ymax: f64,
    color: Hsla,
    height_px: f32,
    use_live_clock: bool,
) -> impl IntoElement {
    let min_v = ymin.min(ymax - 1.0);
    let max_v = ymax.max(min_v + 1.0);
let (geom, last_ts) =
        rev_slot_geometry(slot, rev, build_series, live_gap_ms(use_live_clock));

    div()
        .w_full()
        .h(px(height_px))
        .relative()
        .overflow_hidden()
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds: Bounds<_>, _, window, _| {
                    let Some(ref g) = geom else { return };
                    let win_end = if use_live_clock {
                        let clk = clock_end();
                        if clk > 0.0 { clk } else { last_ts }
                    } else {
                        last_ts
                    };
                    if win_end <= 0.0 {
                        return;
                    }
                    let win_start = win_end - WINDOW_MS;
                    paint_series(
                        window, bounds, g, win_start, win_end, min_v, max_v, color, 1.5, true,
                        false, 4.0,
                    );
                },
            )
            .size_full(),
        )
}

/// Dual-series overview sparkline keyed by `(primary_slot, secondary_slot, SNAP_REV)`:
/// solid + area gradient for primary (Rx), dashed without area fill for secondary (Tx).
pub fn argus_dual_sparkline_cached(
    primary_slot: &'static str,
    secondary_slot: &'static str,
    rev: u64,
    build_primary: impl FnOnce() -> Vec<(f64, Option<f64>)>,
    build_secondary: impl FnOnce() -> Vec<(f64, Option<f64>)>,
    ymin: f64,
    ymax: f64,
    primary_color: Hsla,
    secondary_color: Hsla,
    height_px: f32,
    use_live_clock: bool,
) -> impl IntoElement {
    let min_v = ymin.min(ymax - 1.0);
    let max_v = ymax.max(min_v + 1.0);
let gap = live_gap_ms(use_live_clock);
    let (primary_geom, primary_ts) =
        rev_slot_geometry(primary_slot, rev, build_primary, gap);
    let (secondary_geom, secondary_ts) =
        rev_slot_geometry(secondary_slot, rev, build_secondary, gap);
    let last_ts = if primary_ts > 0.0 { primary_ts } else { secondary_ts };

    div()
        .w_full()
        .h(px(height_px))
        .relative()
        .overflow_hidden()
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds: Bounds<_>, _, window, _| {
                    let win_end = if use_live_clock {
                        let clk = clock_end();
                        if clk > 0.0 { clk } else { last_ts }
                    } else {
                        last_ts
                    };
                    if win_end <= 0.0 {
                        return;
                    }
                    let win_start = win_end - WINDOW_MS;
                    if let Some(ref pg) = primary_geom {
                        paint_series(
                            window, bounds, pg, win_start, win_end, min_v, max_v, primary_color,
                            1.5, true, false, 4.0,
                        );
                    }
                    if let Some(ref sg) = secondary_geom {
                        paint_series(
                            window, bounds, sg, win_start, win_end, min_v, max_v, secondary_color,
                            1.35, false, true, 4.0,
                        );
                    }
                },
            )
            .size_full(),
        )
}

/// Detail-list mini sparkline (Argus `rail_view.rs`: `76×36`, crisp 1.25px stroke,
/// area gradient, guaranteed visible curve even at 0% or early startup).
pub fn argus_mini_sparkline(
    series: Vec<(f64, Option<f64>)>,
    ymax: f64,
    color: Hsla,
    use_live_clock: bool,
) -> impl IntoElement {
    let max_v = ymax.max(1.0);
    let geom = cached_geometry(&series, live_gap_ms(use_live_clock));
    let last_ts = series.last().map(|&(t, _)| t).unwrap_or(0.0);

    div()
        .w(px(76.))
        .h(px(36.))
        .flex_shrink_0()
        .rounded(px(4.))
        .bg(tok::inset().alpha(if super::theme::is_dark() { 0.45 } else { 0.35 }))
        .border_1()
        .border_color(tok::border())
        .overflow_hidden()
        .child(
            canvas(
                move |_, _, _| {},
                move |bounds: Bounds<_>, _, window, _| {
                    let Some(ref g) = geom else { return };
                    let win_end = if use_live_clock {
                        let clk = clock_end();
                        if clk > 0.0 { clk } else { last_ts }
                    } else {
                        last_ts
                    };
                    if win_end <= 0.0 {
                        return;
                    }
                    let win_start = win_end - WINDOW_MS;
                    paint_series(
                        window, bounds, g, win_start, win_end, 0.0, max_v, color, 1.3, true,
                        false, 2.5,
                    );
                },
            )
            .size_full(),
        )
}

/// Full detail-pane chart (Argus `performance.rs` style):
/// - Optional dashed secondary series (e.g. write alongside read, tx alongside rx)
/// - Subtle top-right ceiling label and fading horizontal scale line
/// - Quiet bottom time-axis labels (`60 秒前` / `现在`)
pub fn argus_detail_chart(
    primary: Vec<(f64, Option<f64>)>,
    secondary: Option<(Vec<(f64, Option<f64>)>, Hsla)>,
    ymin: f64,
    ymax: f64,
    color: Hsla,
    height_px: f32,
    top_label: String,
    bottom_left: &'static str,
    bottom_right: &'static str,
    use_live_clock: bool,
) -> impl IntoElement {
    let min_v = ymin.min(ymax - 1.0);
    let max_v = ymax.max(min_v + 1.0);
    let gap = live_gap_ms(use_live_clock);
    let primary_geom = cached_geometry(&primary, gap);
    let secondary_geom = secondary
        .as_ref()
        .and_then(|(s, c)| cached_geometry(s, gap).map(|g| (g, *c)));
    let last_ts = primary.last().map(|&(t, _)| t).unwrap_or(0.0);
    let grid_col = tok::border();

    div()
        .w_full()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .w_full()
                .h(px(height_px))
                .relative()
                .rounded(px(6.))
                .bg(tok::inset().alpha(if super::theme::is_dark() { 0.35 } else { 0.28 }))
                .border_1()
                .border_color(tok::border())
                .overflow_hidden()
                .child(
                    canvas(
                        move |_, _, _| {},
                        move |bounds: Bounds<_>, _, window, _| {
                            // Subtle 50% horizontal guide line
                            let x0 = bounds.origin.x.as_f32();
                            let y0 = bounds.origin.y.as_f32();
                            let w = bounds.size.width.as_f32().max(1.0);
                            let h = bounds.size.height.as_f32().max(1.0);
                            let mid_y = y0 + h * 0.5;
                            let mut gb = PathBuilder::stroke(px(1.));
                            gb.move_to(point(px(x0), px(mid_y)));
                            gb.line_to(point(px(x0 + w), px(mid_y)));
                            if let Ok(gp) = gb.build() {
                                window.paint_path(gp, grid_col.alpha(0.55));
                            }

                            let win_end = if use_live_clock {
                                let clk = clock_end();
                                if clk > 0.0 { clk } else { last_ts }
                            } else {
                                last_ts
                            };
                            if win_end <= 0.0 {
                                return;
                            }
                            let win_start = win_end - WINDOW_MS;

                            if let Some((ref sg, scol)) = secondary_geom {
                                paint_series(
                                    window, bounds, sg, win_start, win_end, min_v, max_v, scol,
                                    1.4, false, true, 2.0,
                                );
                            }
                            if let Some(ref pg) = primary_geom {
                                paint_series(
                                    window, bounds, pg, win_start, win_end, min_v, max_v, color,
                                    1.6, true, false, 2.0,
                                );
                            }
                        },
                    )
                    .size_full(),
                )
                .when(!top_label.is_empty(), |d| {
                    d.child(
                        div()
                            .absolute()
                            .top(px(6.))
                            .right(px(8.))
                            .font(ui_font())
                            .text_size(px(fs::META))
                            .line_height(px(lh::META))
                            .text_color(tok::faint())
                            .child(top_label),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .font(ui_font())
                .text_size(px(fs::META))
                .line_height(px(lh::META))
                .text_color(tok::faint())
                .child(bottom_left)
                .child(bottom_right),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn clock_advances_smoothly_without_jumps() {
        let t0 = Instant::now();
        let mut clock = ChartClock::new(true);
        clock.accept(10_000.0, 1000.0, t0);
        let e0 = clock.end(t0);
        let e1 = clock.end(t0 + Duration::from_millis(16));
        assert!((e1 - e0 - 16.0).abs() < 0.01);

        // Next sample arrives 1000ms later; end() must NOT jump backwards or snap.
        let before = clock.end(t0 + Duration::from_millis(1000));
        clock.accept(11_000.0, 1000.0, t0 + Duration::from_millis(1000));
        let after = clock.end(t0 + Duration::from_millis(1000));
        assert!((after - before).abs() < 0.01);
    }

    #[test]
    fn clock_stops_gracefully_when_stale() {
        let t0 = Instant::now();
        let mut clock = ChartClock::new(true);
        clock.accept(10_000.0, 1000.0, t0);
        // After 30s with no new sample, end() caps exactly at latest (10_000.0).
        assert_eq!(clock.end(t0 + Duration::from_secs(30)), 10_000.0);
    }

    #[test]
    fn monotone_cubic_never_overshoots_step() {
        let pts = vec![(0.0, 0.0), (1000.0, 0.0), (2000.0, 100.0), (3000.0, 100.0)];
        let cubics = Cubic::through(&pts, true);
        assert_eq!(cubics.len(), 3);
        for (i, c) in cubics.iter().enumerate() {
            let y_lo = pts[i].1.min(pts[i + 1].1);
            let y_hi = pts[i].1.max(pts[i + 1].1);
            for step in 0..=20 {
                let (_, y) = c.at(step as f64 / 20.0);
                assert!(
                    y >= y_lo - 1e-6 && y <= y_hi + 1e-6,
                    "overshoot at seg {i} step {step}: {y} not in [{y_lo}, {y_hi}]"
                );
            }
        }
    }

    #[test]
    fn round_ceiling_and_nice_max_tiers() {
        assert_eq!(round_ceiling(0.2), 1.0);
        assert_eq!(round_ceiling(7.2), 8.0);
        assert_eq!(round_ceiling(30.000000000004), 30.0);
        assert_eq!(round_ceiling(31.0), 40.0);
        assert_eq!(nice_max(0.0), 1.0);
        assert_eq!(nice_max(23.0), 30.0);
        assert_eq!(nice_max(150.0), 200.0);
    }

    #[test]
    fn geometry_cache_hits_on_unchanged_series() {
        let s = vec![(1000.0, Some(10.0)), (2000.0, Some(30.0)), (3000.0, Some(20.0))];
        let g1 = cached_geometry(&s, Some(6_000.0)).unwrap();
        let g2 = cached_geometry(&s, Some(6_000.0)).unwrap();
        assert!(Arc::ptr_eq(&g1, &g2));
    }

    #[test]
    fn finite_runs_splits_on_background_sampling_gap() {
        let pts = vec![
            (10_000.0, Some(15.0)),
            (11_000.0, Some(20.0)),
            (101_000.0, Some(22.0)),
            (102_000.0, Some(45.0)),
        ];
        let split = finite_runs(&pts, Some(6_000.0));
        assert_eq!(split.len(), 2);
        assert_eq!(split[0].len(), 2);
        assert_eq!(split[1].len(), 2);

        let unsplit = finite_runs(&pts, None);
        assert_eq!(unsplit.len(), 1);
        assert_eq!(unsplit[0].len(), 4);
    }

    #[test]
    fn project_run_single_sample_returns_dot_not_full_width_line() {
        let out = project_run(&[], (59_000.0, 40.0), 0.0, 60_000.0, 0.0, 0.0, 300.0, 4.0, 50.0, 0.0, 100.0, false);
        match out {
            ProjectedRun::SingleDot(x, y) => {
                assert!((x - 295.0).abs() < 0.1);
                assert!((y - 34.0).abs() < 0.1);
            }
            other => panic!("expected SingleDot, got {:?}", other),
        }
    }

    #[test]
    fn project_run_empty_clip_returns_empty_not_full_width_line() {
        let cubics = Cubic::through(&[(61_000.0, 20.0), (62_000.0, 50.0)], true);
        let out = project_run(&cubics, (61_000.0, 20.0), 0.0, 60_000.0, 0.0, 0.0, 300.0, 4.0, 50.0, 0.0, 100.0, false);
        assert_eq!(out, ProjectedRun::Empty);
    }

    #[test]
    fn project_run_early_startup_leaves_left_empty_when_extend_left_false() {
        let cubics = Cubic::through(&[(55_000.0, 25.0), (60_000.0, 75.0)], true);
        let out = project_run(&cubics, (55_000.0, 25.0), 0.0, 60_000.0, 0.0, 0.0, 300.0, 4.0, 50.0, 0.0, 100.0, false);
        match out {
            ProjectedRun::Polyline(pts) => {
                assert!(pts.first().unwrap().0 > 270.0);
                assert!((pts.last().unwrap().0 - 300.0).abs() < 0.5);
            }
            other => panic!("expected Polyline, got {:?}", other),
        }
    }

    #[test]
    fn geometry_cache_evicts_oldest_without_clearing_active_entries() {
        let mut cache = GeometryCache::new();
        let hot = Arc::new(CachedGeometry { runs: Vec::new() });
        cache.insert(1, hot.clone());
        for k in 2..=(MAX_GEOMETRY_CACHE as u64) {
            cache.insert(k, Arc::new(CachedGeometry { runs: Vec::new() }));
        }
        // Touch key=1 so key=2 becomes the least-recently-used entry.
        assert!(cache.get(1).is_some());
        cache.insert((MAX_GEOMETRY_CACHE as u64) + 1, Arc::new(CachedGeometry { runs: Vec::new() }));
        assert_eq!(cache.entries.len(), MAX_GEOMETRY_CACHE);
        assert!(cache.get(1).is_some(), "hot entry must remain cached");
        assert!(cache.get(2).is_none(), "oldest untouched entry must be evicted");
    }

    #[test]
    fn rev_slot_cache_skips_builder_on_same_rev() {
        let mut calls = 0usize;
        let (g1, ts1) = rev_slot_geometry("test_rev_slot", 42, || {
            calls += 1;
            vec![(1000.0, Some(10.0)), (2000.0, Some(40.0))]
        }, None);
        let (g2, ts2) = rev_slot_geometry("test_rev_slot", 42, || {
            calls += 1;
            vec![(3000.0, Some(99.0))]
        }, None);
        assert_eq!(calls, 1, "builder must not run on same rev");
        assert_eq!(ts1, 2000.0);
        assert_eq!(ts2, 2000.0);
        assert!(Arc::ptr_eq(g1.as_ref().unwrap(), g2.as_ref().unwrap()));

        let (_g3, ts3) = rev_slot_geometry("test_rev_slot", 43, || {
            calls += 1;
            vec![(1000.0, Some(10.0)), (3000.0, Some(60.0))]
        }, None);
        assert_eq!(calls, 2, "builder must run when rev advances");
        assert_eq!(ts3, 3000.0);
    }
}
