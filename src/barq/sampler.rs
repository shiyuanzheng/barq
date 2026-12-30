//! Sampler thread: visibility-adaptive cadence, policies, alerts.
//! B-class migration: egui Context.request_repaint() → tray::wake_ui() (mpsc).
//! The GPUI foreground poller drains UiCmd and calls cx.notify().
use super::state::*;
use crate::{energy, events, monitor, saver, settings, tray};
use super::osd_state as osd;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tray::pages::*;

pub fn spawn(snap: Arc<Mutex<Snapshot>>, slow: Arc<Mutex<Slow>>, drv: Option<energy::Energy>) {
    let mut drv = drv.map(DrvHandle);
    std::thread::spawn(move || {
        let mut tick = 0u64;
        let mut was_visible = true;
        let mut prev_mode: &'static str = snap.lock().unwrap_or_else(|e| e.into_inner()).perf;
        let mut prev_ac = snap.lock().unwrap_or_else(|e| e.into_inner()).on_battery;
        let mut pre_unplug_mode: Option<&'static str> = None;
        let mut mem_over_since: Option<Instant> = None;
        let mut temp_over_since: Option<Instant> = None;
        let mut mem_alerted = false;
        let mut temp_alerted = false;
        let mut batt_alerted = false;
        let mut last_batt_refresh = Instant::now() - Duration::from_secs(300);
        loop {
            let visible = VISIBLE.load(Ordering::Relaxed);
            let interval = sample_interval();
            if !visible || interval <= 0.0 {
                was_visible = false;
                let note = if visible { 2 } else { 1 };
                monitor::publish_meta_last(if visible { 0.0 } else { 5.0 }, note);
                let (lock, cv) = &VIS_WAKE;
                let mut g = lock.lock().unwrap_or_else(|e| e.into_inner());
                loop {
                    let vis_now = VISIBLE.load(Ordering::Relaxed);
                    let int_now = sample_interval();
                    if vis_now != visible || (int_now <= 0.0) != (interval <= 0.0) {
                        break;
                    }
                    let (g2, timeout) = cv.wait_timeout(g, Duration::from_secs(5)).unwrap_or_else(|e| e.into_inner());
                    g = g2;
                    let vis_now = VISIBLE.load(Ordering::Relaxed);
                    let int_now = sample_interval();
                    if vis_now != visible || (int_now <= 0.0) != (interval <= 0.0) {
                        break;
                    }
                    let daemon_alive = tray::has_live_daemon();
                    if !daemon_alive {
                        tick += 1;
                        collect_into(&snap, &mut drv, false, tick);
                        policies(&snap, &mut prev_mode, &mut prev_ac, &mut pre_unplug_mode);
                        saver::full_once_tick();
                        crate::history::tick(saver::battery_percent());
                    }
                    if osd::pending() || (!timeout.timed_out() && visible) {
                        tray::wake_ui();
                    }
                }
                drop(g);
                continue;
            }
            monitor::sample();
            let fresh = !was_visible;
            was_visible = true;
            let (sc, sm) = crate::selfstat::sample();
            let note = if interval <= 0.0 { 2 } else { 0 };
            monitor::publish_meta(sc, sm, interval, note);
            if fresh || tick % 2 == 0 {
                collect_into(&snap, &mut drv, fresh, tick);
            } else {
                snap.lock().unwrap_or_else(|e| e.into_inner()).mon = monitor::snapshot();
            }
            if tick % 2 == 0 {
                let drawer_mem = slow.lock().unwrap_or_else(|e| e.into_inner()).drawer == Some("mem");
                let mem_pct = snap.lock().unwrap_or_else(|e| e.into_inner()).mon.mem.last().copied().unwrap_or(f32::NAN);
                let mem_th = settings::get_u64("mem_threshold", 92) as f32;
                if drawer_mem || (mem_pct.is_finite() && mem_pct >= mem_th - 2.0) {
                    crate::procs::sample();
                }
            }
            if last_batt_refresh.elapsed() > Duration::from_secs(900) {
                last_batt_refresh = Instant::now();
                std::thread::spawn(crate::hwinfo::refresh_battery);
            }
            if !tray::has_live_daemon() {
                policies(&snap, &mut prev_mode, &mut prev_ac, &mut pre_unplug_mode);
                saver::full_once_tick();
                crate::history::tick(saver::battery_percent());
            } else {
                prev_mode = snap.lock().unwrap_or_else(|e| e.into_inner()).perf;
            }
            alerts(&snap, &mut mem_over_since, &mut temp_over_since, &mut mem_alerted, &mut temp_alerted, &mut batt_alerted);
            super::overview::record_pl1(prev_mode, monitor::pl1_watts());
            tray::wake_ui();
            tick += 1;
            std::thread::sleep(Duration::from_secs_f32(interval));
        }
    });
}

fn collect_into(snap: &Arc<Mutex<Snapshot>>, drv: &mut Option<DrvHandle>, fresh: bool, tick: u64) {
    let page = tray::PAGE.load(Ordering::Relaxed);
    let read_flip = fresh || tick == 0 || page == POWER || page == OVERVIEW;
    let mut inner = drv.take().map(|d| d.0);
    let mut s = collect(read_flip, &mut inner);
    *drv = inner.map(DrvHandle);
    let mut g = snap.lock().unwrap_or_else(|e| e.into_inner());
    if !read_flip {
        s.flip = g.flip;
    }
    if fresh || tick % 60 == 0 {
        s.plan = saver::current_plan();
    } else {
        s.plan = g.plan.clone();
    }
    s.mon = monitor::snapshot();
    *g = s;
}

fn policies(
    snap: &Arc<Mutex<Snapshot>>,
    prev_mode: &mut &'static str,
    prev_ac: &mut bool,
    pre_unplug: &mut Option<&'static str>,
) {
    let (mode, on_battery) = {
        let g = snap.lock().unwrap_or_else(|e| e.into_inner());
        (g.perf, g.on_battery)
    };
    if mode != *prev_mode {
        if !events::recently_logged_mode(mode, 10) {
            events::log(events::Level::Acc, "Fn+Q", format!("mode: {} → {} (external)", *prev_mode, mode));
        }
        osd::show_mode(mode, !on_battery);
        *prev_mode = mode;
    }
    if on_battery != *prev_ac {
        events::log(
            events::Level::Info,
            "daemon",
            if on_battery { "ac: unplugged".to_string() } else { format!("ac: plugged · battery {}%", saver::battery_percent().map(|p| p.to_string()).unwrap_or_else(|| "—".into())) },
        );
        if settings::get_bool("unplug_saving", false) {
            if on_battery && mode != "saving" {
                *pre_unplug = Some(mode);
                let e = energy::Energy::open().ok();
                match crate::its::set_mode("saving", e.as_ref()) {
                    Ok(()) => events::log(events::Level::Acc, "policy", format!("unplug: {} → saving", mode)),
                    Err(err) => events::log(events::Level::Err, "policy", format!("unplug switch failed: {err}")),
                }
            } else if !on_battery {
                if let Some(prev) = pre_unplug.take() {
                    if prev != "saving" {
                        let e = energy::Energy::open().ok();
                        match crate::its::set_mode(prev, e.as_ref()) {
                            Ok(()) => events::log(events::Level::Acc, "policy", format!("plug-back: saving → {}", prev)),
                            Err(err) => events::log(events::Level::Err, "policy", format!("plug-back restore failed: {err}")),
                        }
                    }
                }
            }
        }
        *prev_ac = on_battery;
    }
}

fn alerts(
    snap: &Arc<Mutex<Snapshot>>,
    mem_since: &mut Option<Instant>,
    temp_since: &mut Option<Instant>,
    mem_alerted: &mut bool,
    temp_alerted: &mut bool,
    batt_alerted: &mut bool,
) {
    if !settings::get_bool("alerts", true) {
        return;
    }
    let g = snap.lock().unwrap_or_else(|e| e.into_inner());
    let mem_pct = g.mon.mem.last().copied().unwrap_or(f32::NAN);
    let mem_th = settings::get_u64("mem_threshold", 92) as f32;
    let temp_th = settings::get_u64("temp_threshold", 95) as f32;
    let batt_th = settings::get_u64("batt_threshold", 20) as u8;
    let temp = g.mon.temp_c;
    let battery = g.battery;
    let on_battery = g.on_battery;
    drop(g);
    let sustain = Duration::from_secs(120);
    if mem_pct.is_finite() && mem_pct >= mem_th {
        let since = *mem_since.get_or_insert_with(Instant::now);
        if since.elapsed() >= sustain && !*mem_alerted {
            *mem_alerted = true;
            events::log(events::Level::Warn, "daemon", format!("mem: {:.0}% for {}s · no auto action", mem_pct, since.elapsed().as_secs()));
            osd::show("内存占用过高", format!("{:.0}% 已持续 {} 分钟", mem_pct, since.elapsed().as_secs() / 60), "存");
        }
    } else {
        *mem_since = None;
        *mem_alerted = false;
    }
    if temp.is_finite() && temp >= temp_th {
        let since = *temp_since.get_or_insert_with(Instant::now);
        if since.elapsed() >= sustain && !*temp_alerted {
            *temp_alerted = true;
            events::log(events::Level::Warn, "daemon", format!("temp: {:.0}°C for {}s", temp, since.elapsed().as_secs()));
            osd::show("CPU 温度过高", format!("{:.0}°C 已持续 {} 分钟", temp, since.elapsed().as_secs() / 60), "温");
        }
    } else {
        *temp_since = None;
        *temp_alerted = false;
    }
    if on_battery && battery.map(|b| b <= batt_th).unwrap_or(false) {
        if !*batt_alerted {
            *batt_alerted = true;
            events::log(events::Level::Warn, "daemon", format!("battery: {}% (threshold {}%)", battery.unwrap_or(0), batt_th));
            osd::show("电量不足", format!("剩余 {}%", battery.unwrap_or(0)), "电");
        }
    } else if !on_battery || battery.map(|b| b > batt_th + 5).unwrap_or(false) {
        *batt_alerted = false;
    }
}
