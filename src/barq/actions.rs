//! Write actions shared by pages / tray / palette / policy. Every action:
//! admin gate → busy slot → background thread → event log with source →
//! settings persisted only on success. Backend modules are untouched.
//! B-class migration: egui Context params removed; repaint wake via tray::wake_ui().
use super::state::*;
use crate::events::{self, Level};
use crate::{energy, its, media, net, saver, settings, tray};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

pub const SRC_UI: &str = "ui";

pub fn switch_mode(
    mode: &'static str,
    source: &'static str,
    snap: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
) {
    let cur = snap.lock().unwrap_or_else(|e| e.into_inner()).perf;
    if cur == mode && !is_pending(slow, "perf") {
        return;
    }
    if !need_admin(slow) || !begin_pending(slow, "perf", "切换性能模式", Some(mode.into()), None) {
        return;
    }
    tray::wake_ui();
    let sn2 = snap.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = crate::daemon_ipc::execute_in_daemon(&format!("perf {mode}"));
        let actual = its::read_mode();
        if r.is_ok() || actual != "unknown" {
            let mut sn = sn2.lock().unwrap_or_else(|e| e.into_inner());
            if actual != "unknown" {
                sn.perf = actual;
            } else if r.is_ok() {
                sn.perf = mode;
            }
            sn.updated_at = now_epoch_secs();
            save_cached_snapshot(&sn);
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "perf");
        match r {
            Ok(()) => events::log(Level::Acc, source, format!("mode: {} → {}", cur, mode)),
            Err(err) => {
                events::log(Level::Err, source, format!("mode switch failed: {err}"));
                toast(&mut g, format!("切换失败：{err}（已恢复原模式）"), true);
            }
        }
        drop(g);
        SNAP_REV.fetch_add(1, Ordering::Relaxed);
        tray::wake_ui();
    });
}

pub fn set_charge(mode: &'static str, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    if !need_admin(slow) || !begin_pending(slow, "charge", "设置充电模式", Some(mode.into()), None) {
        return;
    }
    tray::wake_ui();
    saver::full_once_cancel();
    let sn2 = snap.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = crate::daemon_ipc::execute_in_daemon(&format!("charge {mode}"));
        if r.is_ok() {
            let mut sn = sn2.lock().unwrap_or_else(|e| e.into_inner());
            sn.charge = mode.to_string();
            sn.updated_at = now_epoch_secs();
            save_cached_snapshot(&sn);
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "charge");
        match r {
            Ok(()) => events::log(Level::Ok, SRC_UI, format!("charge mode = {mode}")),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("charge mode failed: {e}"));
                toast(&mut g, format!("充电设置失败：{e}（已恢复原状态）"), true);
            }
        }
        drop(g);
        SNAP_REV.fetch_add(1, Ordering::Relaxed);
        tray::wake_ui();
    });
}

pub fn set_usb(mode: &'static str, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    if !need_admin(slow) || !begin_pending(slow, "usb", "设置 USB 供电", Some(mode.into()), None) {
        return;
    }
    tray::wake_ui();
    let sn2 = snap.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = crate::daemon_ipc::execute_in_daemon(&format!("usb {mode}"));
        if r.is_ok() {
            let mut sn = sn2.lock().unwrap_or_else(|e| e.into_inner());
            sn.usb = mode.to_string();
            sn.updated_at = now_epoch_secs();
            save_cached_snapshot(&sn);
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "usb");
        match r {
            Ok(()) => events::log(Level::Ok, SRC_UI, format!("usb power = {mode}")),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("usb power failed: {e}"));
                toast(&mut g, format!("USB 设置失败：{e}（已恢复原状态）"), true);
            }
        }
        drop(g);
        SNAP_REV.fetch_add(1, Ordering::Relaxed);
        tray::wake_ui();
    });
}

pub fn set_saver(on: bool, mode: Option<&'static str>, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    if !begin_pending(slow, "saver", "切换智能续航", None, Some(on)) {
        return;
    }
    tray::wake_ui();
    let mode = mode
        .map(|s| s.to_string())
        .unwrap_or_else(|| snap.lock().unwrap_or_else(|e| e.into_inner()).saver_mode.clone());
    let sn2 = snap.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = if on {
            saver::apply(&mode).map(|()| {
                settings::set_bool("saver_on", true);
                settings::set("saver_mode", &mode);
            })
        } else {
            saver::restore().map(|()| settings::set_bool("saver_on", false))
        };
        if r.is_ok() {
            let plan = saver::current_plan();
            let mut sn = sn2.lock().unwrap_or_else(|e| e.into_inner());
            sn.saver_on = on;
            sn.saver_mode = mode.clone();
            sn.plan = plan;
            sn.updated_at = now_epoch_secs();
            save_cached_snapshot(&sn);
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "saver");
        match r {
            Ok(()) => events::log(
                Level::Ok,
                SRC_UI,
                if on { format!("saver = on ({mode})") } else { "saver = off".into() },
            ),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("saver failed: {e}"));
                toast(&mut g, format!("智能续航切换失败：{e}（已回滚）"), true);
            }
        }
        drop(g);
        SNAP_REV.fetch_add(1, Ordering::Relaxed);
        tray::wake_ui();
    });
}

pub fn toggle_net_monitor(on: bool, snap: &Arc<Mutex<Snapshot>>) {
    settings::set_bool("net_monitor", on);
    if !on {
        settings::set_bool("net_repair_stalled", false);
    }
    // Only manage an in-process monitor when running standalone without the
    // headless daemon; otherwise the daemon's monitor_loop picks up settings.ini.
    if !tray::has_live_daemon() {
        net::start_monitor(on);
    }
    let mut sn = snap.lock().unwrap_or_else(|e| e.into_inner());
    sn.net_monitor = on;
    save_cached_snapshot(&sn);
    drop(sn);
    events::log(Level::Ok, SRC_UI, format!("net auto-recovery = {}", if on { "on" } else { "off" }));
    SNAP_REV.fetch_add(1, Ordering::Relaxed);
    tray::wake_ui();
}

pub fn set_flip(target: bool, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    if !need_admin(slow) || !begin_pending(slow, "flip", "设置开盖开机", None, Some(target)) {
        return;
    }
    tray::wake_ui();
    let sn2 = snap.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let arg = if target { "on" } else { "off" };
        let r = crate::daemon_ipc::execute_in_daemon(&format!("flip {arg}"));
        if r.is_ok() {
            let cur = crate::flip::read().unwrap_or(target);
            let mut sn = sn2.lock().unwrap_or_else(|e| e.into_inner());
            sn.flip = Some(cur);
            sn.updated_at = now_epoch_secs();
            save_cached_snapshot(&sn);
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "flip");
        match r {
            Ok(_) => events::log(Level::Ok, SRC_UI, format!("flip-to-boot = {}", if target { "on" } else { "off" })),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("flip-to-boot failed: {e}"));
                toast(&mut g, format!("开盖开机设置失败：{e}（已回滚）"), true);
            }
        }
        drop(g);
        SNAP_REV.fetch_add(1, Ordering::Relaxed);
        tray::wake_ui();
    });
}

pub fn set_dolby(on: bool, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    if !need_admin(slow) || !begin_pending(slow, "dolby", "切换杜比音效", None, Some(on)) {
        return;
    }
    tray::wake_ui();
    let sn2 = snap.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let arg = if on { "on" } else { "off" };
        let r = crate::daemon_ipc::execute_in_daemon(&format!("dolby_on {arg}"));
        if r.is_ok() {
            let mut sn = sn2.lock().unwrap_or_else(|e| e.into_inner());
            sn.dolby_on = on;
            sn.updated_at = now_epoch_secs();
            save_cached_snapshot(&sn);
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "dolby");
        match r {
            Ok(()) => events::log(Level::Ok, SRC_UI, format!("dolby = {}", if on { "on" } else { "off" })),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("dolby failed: {e}"));
                toast(&mut g, format!("杜比音效切换失败：{e}（已回滚）"), true);
            }
        }
        drop(g);
        SNAP_REV.fetch_add(1, Ordering::Relaxed);
        tray::wake_ui();
    });
}

pub fn set_dolby_profile(profile: String, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    // No blanket admin gate: the DAX RPC write is attempted with the current
    // token first (it may succeed for standard users). Only if it fails AND
    // the process is not elevated do we ask for UAC and retry via a one-shot
    // elevated helper. Success always requires RPC read-back — no fake OK.
    if !begin_pending(slow, "dolby_profile", "切换杜比模式", Some(profile.clone()), None) {
        return;
    }
    tray::wake_ui();
    let sn2 = snap.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let mut r = media::dolby_set_profile_rpc(&profile);
        if r.is_err() && !is_admin() {
            // Honest elevation: one UAC prompt for the write itself. The
            // helper exits 0 only after its own read-back matched.
            let first_err = r.unwrap_err();
            match crate::elevate(&["dolby".into(), profile.clone(), "--no-fallback".into()]) {
                Ok(()) => {
                    // Wait for the elevated helper to finish the write; the
                    // sampler refreshes dolby_state from RPC, so verify by
                    // read-back here rather than trusting the spawn.
                    let mut verified = false;
                    for _ in 0..40 {
                        std::thread::sleep(std::time::Duration::from_millis(250));
                        if media::dolby_state().profile == profile {
                            verified = true;
                            break;
                        }
                    }
                    r = if verified {
                        Ok(())
                    } else {
                        Err(format!("提权写入后回读仍不一致（原错误：{first_err}）"))
                    };
                }
                Err(e) => {
                    r = Err(format!("{first_err}；提权未完成：{e}"));
                }
            }
        } else if r.is_err() && is_admin() {
            // Elevated already and RPC failed: for persisted profiles the
            // stopped-service Runtime.xml route is legitimate; voice/dynamic
            // must never be fabricated there.
            let rpc_err = r.unwrap_err();
            r = media::dolby_set_profile(&profile).map_err(|e| format!("{rpc_err}；回退写入也失败：{e}"));
        }
        if r.is_ok() {
            let mut sn = sn2.lock().unwrap_or_else(|e| e.into_inner());
            sn.dolby_profile = profile.clone();
            sn.updated_at = now_epoch_secs();
            save_cached_snapshot(&sn);
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "dolby_profile");
        match r {
            Ok(()) => {
                events::log(Level::Ok, SRC_UI, format!("dolby profile = {profile}"));
            }
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("dolby profile failed: {e}"));
                toast(&mut g, format!("杜比模式切换失败：{e}（已回滚）"), true);
            }
        }
        drop(g);
        SNAP_REV.fetch_add(1, Ordering::Relaxed);
        tray::wake_ui();
    });
}


pub fn set_denoise(on: bool, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    if !need_admin(slow) || !begin_pending(slow, "denoise", "切换扬声器降噪", None, Some(on)) {
        return;
    }
    tray::wake_ui();
    let sn2 = snap.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let arg = if on { "on" } else { "off" };
        let r = crate::daemon_ipc::execute_in_daemon(&format!("denoise {arg}"));
        if r.is_ok() {
            let mut sn = sn2.lock().unwrap_or_else(|e| e.into_inner());
            sn.denoise_on = on;
            sn.updated_at = now_epoch_secs();
            save_cached_snapshot(&sn);
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "denoise");
        match r {
            Ok(()) => events::log(Level::Ok, SRC_UI, format!("speaker denoise = {arg}")),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("denoise failed: {e}"));
                toast(&mut g, format!("扬声器降噪切换失败：{e}（已回滚）"), true);
            }
        }
        drop(g);
        SNAP_REV.fetch_add(1, Ordering::Relaxed);
        tray::wake_ui();
    });
}

pub fn set_fn_lock(on: bool, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    if !need_admin(slow) || !begin_pending(slow, "fn_lock", "切换 FnLock", None, Some(on)) {
        return;
    }
    tray::wake_ui();
    let sn2 = snap.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let arg = if on { "on" } else { "off" };
        let r = crate::daemon_ipc::execute_in_daemon(&format!("fnlock {arg}"));
        let readback = energy::Energy::open().ok().and_then(|e| e.fn_lock().ok());
        if r.is_ok() || readback.is_some() {
            let mut sn = sn2.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(v) = readback {
                sn.fn_lock = Some(v);
            } else if r.is_ok() {
                sn.fn_lock = Some(on);
            }
            sn.updated_at = now_epoch_secs();
            save_cached_snapshot(&sn);
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "fn_lock");
        match r {
            Ok(()) => events::log(Level::Ok, SRC_UI, format!("fn_lock = {arg}")),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("fn_lock failed: {e}"));
                toast(&mut g, format!("FnLock 切换失败：{e}"), true);
            }
        }
        drop(g);
        SNAP_REV.fetch_add(1, Ordering::Relaxed);
        tray::wake_ui();
    });
}

pub fn set_kbd_bl(mode: &'static str, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    if !need_admin(slow)
        || !begin_pending(slow, "kbd_bl", "切换键盘背光", Some(mode.to_string()), None)
    {
        return;
    }
    tray::wake_ui();
    let sn2 = snap.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = crate::daemon_ipc::execute_in_daemon(&format!("kbd_bl {mode}"));
        let readback = energy::Energy::open().ok().and_then(|e| e.kbd_backlight().ok());
        if r.is_ok() || readback.is_some() {
            let mut sn = sn2.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(v) = readback {
                sn.kbd_bl = v.to_string();
            } else if r.is_ok() {
                sn.kbd_bl = mode.to_string();
            }
            sn.updated_at = now_epoch_secs();
            save_cached_snapshot(&sn);
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "kbd_bl");
        match r {
            Ok(()) => events::log(Level::Ok, SRC_UI, format!("kbd_bl = {mode}")),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("kbd_bl failed: {e}"));
                toast(&mut g, format!("键盘背光切换失败：{e}"), true);
            }
        }
        drop(g);
        SNAP_REV.fetch_add(1, Ordering::Relaxed);
        tray::wake_ui();
    });
}

pub fn set_mic_muted(mute: bool, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>) {
    if !begin_pending(slow, "mic_muted", "切换麦克风静音", None, Some(mute)) {
        return;
    }
    tray::wake_ui();
    let sn2 = snap.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = media::set_mic_muted(mute);
        let readback = media::mic_muted();
        if r.is_ok() || readback.is_some() {
            let mut sn = sn2.lock().unwrap_or_else(|e| e.into_inner());
            sn.mic_muted = readback.or(Some(mute));
            sn.updated_at = now_epoch_secs();
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "mic_muted");
        match r {
            Ok(()) => events::log(Level::Ok, SRC_UI, format!("mic_muted = {mute}")),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("mic_muted failed: {e}"));
                toast(&mut g, format!("麦克风静音切换失败：{e}"), true);
            }
        }
        drop(g);
        SNAP_REV.fetch_add(1, Ordering::Relaxed);
        tray::wake_ui();
    });
}

pub fn start_deep_repair(slow: &Arc<Mutex<Slow>>) {
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = net::repair();
        let all_ok = r.iter().all(|(_, ok)| *ok);
        let s: Vec<String> = r.iter().map(|(n, ok)| format!("{n}: {}", if *ok { "OK" } else { "失败" })).collect();
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        g.busy_at = None;
        events::log(
            if all_ok { Level::Ok } else { Level::Warn },
            SRC_UI,
            format!("net repair: {}", if all_ok { "all ok (reboot advised)" } else { "partial failure" }),
        );
        toast(&mut g, format!("{}\n建议重启电脑", s.join("\n")), !all_ok);
        drop(g);
        tray::wake_ui();
    });
    tray::wake_ui();
}

pub fn start_diag(slow: &Arc<Mutex<Slow>>) {
    {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        if g.diag_running {
            return;
        }
        g.diag_running = true;
        g.diag = Some(Vec::with_capacity(7));
        g.diag_active_step = Some(0);
    }
    tray::PAGE.store(tray::pages::NETWORK, Ordering::Relaxed);
    events::log(Level::Info, SRC_UI, "net diag started");
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let mut fails = 0usize;
        for step in 0..=6 {
            {
                let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                g.diag_active_step = Some(step);
            }
            tray::wake_ui();
            let item = net::diag_step(step);
            if !item.2 {
                fails += 1;
            }
            {
                let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(ref mut list) = g.diag {
                    list.push(item);
                } else {
                    g.diag = Some(vec![item]);
                }
            }
            tray::wake_ui();
        }
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.diag_active_step = None;
        g.diag_running = false;
        events::log(
            if fails == 0 { Level::Ok } else { Level::Warn },
            SRC_UI,
            format!("net diag done: {} issue(s)", fails),
        );
        drop(g);
        tray::wake_ui();
    });
    tray::wake_ui();
}

pub fn select_speed_node(idx: usize, slow: &Arc<Mutex<Slow>>) {
    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
    let running = matches!(
        g.speedtest.phase,
        net::SpeedPhase::Latency | net::SpeedPhase::Download | net::SpeedPhase::Upload
    );
    if !running && idx < net::SPEED_NODES.len() {
        g.speedtest.node_idx = idx;
    }
}

pub fn cancel_speedtest(slow: &Arc<Mutex<Slow>>) {
    let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(flag) = &g.speedtest.cancel {
        flag.store(true, std::sync::atomic::Ordering::Relaxed);
        g.speedtest.note = Some("正在取消测速…".into());
    }
    drop(g);
    tray::wake_ui();
}

pub fn start_speedtest(slow: &Arc<Mutex<Slow>>) {
    let (node_idx, cancel) = {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        let running = matches!(
            g.speedtest.phase,
            net::SpeedPhase::Latency | net::SpeedPhase::Download | net::SpeedPhase::Upload
        );
        if running {
            return;
        }
        let flag = Arc::new(std::sync::atomic::AtomicBool::new(false));
        g.speedtest.phase = net::SpeedPhase::Latency;
        g.speedtest.latency_ms = None;
        g.speedtest.jitter_ms = None;
        g.speedtest.down_mbps = None;
        g.speedtest.up_mbps = None;
        g.speedtest.down_samples.clear();
        g.speedtest.up_samples.clear();
        g.speedtest.error = None;
        g.speedtest.active_node.clear();
        g.speedtest.note = Some("准备开始测速…".into());
        g.speedtest.cancel = Some(flag.clone());
        (g.speedtest.node_idx, flag)
    };
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let res = net::run_speedtest(node_idx, &cancel, |upd| {
            let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
            g.speedtest.phase = upd.phase;
            if let Some(node) = upd.active_node {
                g.speedtest.active_node = node;
            }
            if upd.phase == net::SpeedPhase::Latency && upd.latency_ms.is_none() {
                g.speedtest.latency_ms = None;
                g.speedtest.jitter_ms = None;
                g.speedtest.down_mbps = None;
                g.speedtest.up_mbps = None;
                g.speedtest.down_samples.clear();
                g.speedtest.up_samples.clear();
            }
            if upd.latency_ms.is_some() {
                g.speedtest.latency_ms = upd.latency_ms;
            }
            if upd.jitter_ms.is_some() {
                g.speedtest.jitter_ms = upd.jitter_ms;
            }
            if upd.down_mbps.is_some() {
                g.speedtest.down_mbps = upd.down_mbps;
            }
            if upd.up_mbps.is_some() {
                g.speedtest.up_mbps = upd.up_mbps;
            }
            if let Some(s) = upd.sample_mbps {
                if upd.is_upload_sample {
                    g.speedtest.up_samples.push(s as f32);
                } else {
                    g.speedtest.down_samples.push(s as f32);
                }
            }
            if upd.note.is_some() {
                g.speedtest.note = upd.note;
            }
            drop(g);
            tray::wake_ui();
        });
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.speedtest.cancel = None;
        match res {
            Ok(rec) => {
                g.speedtest.phase = net::SpeedPhase::Done;
                g.speedtest.active_node = rec.node_label.clone();
                g.speedtest.down_mbps = rec.down_mbps;
                g.speedtest.up_mbps = rec.up_mbps;
                g.speedtest.latency_ms = rec.latency_ms;
                g.speedtest.jitter_ms = rec.jitter_ms;
                g.speedtest.error = None;
                g.speedtest.note = None;
                let d = rec.down_mbps.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into());
                let u = rec.up_mbps.map(|v| format!("{v:.1}")).unwrap_or_else(|| "—".into());
                let l = rec.latency_ms.map(|v| format!("{v:.0}")).unwrap_or_else(|| "—".into());
                events::log(Level::Ok, SRC_UI, format!("speedtest ({}): ↓{d} ↑{u} Mbps · {l} ms", rec.node_label));
                g.speedtest.history.insert(0, rec);
                g.speedtest.history.truncate(20);
                net::save_speed_history(&g.speedtest.history);
            }
            Err(e) => {
                if cancel.load(std::sync::atomic::Ordering::Relaxed) || e == "已取消" {
                    g.speedtest.phase = net::SpeedPhase::Cancelled;
                    g.speedtest.note = Some("测速已取消".into());
                    events::log(Level::Info, SRC_UI, "speedtest cancelled");
                } else {
                    g.speedtest.phase = net::SpeedPhase::Error;
                    g.speedtest.down_mbps = None;
                    g.speedtest.up_mbps = None;
                    g.speedtest.error = Some(e.clone());
                    g.speedtest.note = None;
                    events::log(Level::Warn, SRC_UI, format!("speedtest failed: {e}"));
                }
            }
        }
        drop(g);
        tray::wake_ui();
    });
    tray::wake_ui();
}

pub fn full_once(prev_charge: &str, slow: &Arc<Mutex<Slow>>) {
    if !need_admin(slow) || !begin_pending(slow, "full_once", "开启临时充满", None, Some(true)) {
        return;
    }
    tray::wake_ui();
    let prev = prev_charge.to_string();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = saver::full_once_start(&prev);
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "full_once");
        match r {
            Ok(()) => {
                events::log(Level::Acc, SRC_UI, format!("battery: charge to 100% once (restore {prev})"));
                toast(&mut g, "临时充满已开始，充满后自动恢复上限", false);
            }
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("full-once failed: {e}"));
                toast(&mut g, format!("临时充满失败：{e}"), true);
            }
        }
        drop(g);
        SNAP_REV.fetch_add(1, Ordering::Relaxed);
        tray::wake_ui();
    });
}

pub fn refresh_display_info(slow: &Arc<Mutex<Slow>>) {
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let info = crate::display::probe_display();
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.display_info = Some(info);
        drop(g);
        tray::wake_ui();
    });
}

pub fn set_display_hz(hz: u32, slow: &Arc<Mutex<Slow>>) {
    if !begin_pending(slow, "display_hz", "切换刷新率", Some(format!("{hz}")), None) {
        return;
    }
    tray::wake_ui();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = crate::daemon_ipc::execute_in_daemon(&format!("display_hz {hz}"));
        let info = crate::display::probe_display();
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "display_hz");
        g.display_info = Some(info.clone());
        match r {
            Ok(()) => {
                events::log(Level::Ok, SRC_UI, format!("display_hz = {} Hz", info.current_hz));
                crate::barq::osd_state::show(
                    format!("{} Hz", info.current_hz),
                    format!("{}×{} 刷新率已切换", info.width, info.height),
                    "刷",
                );
            }
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("display_hz failed: {e}"));
                toast(&mut g, format!("刷新率切换失败：{e}"), true);
            }
        }
        drop(g);
        tray::wake_ui();
    });
}

pub fn cycle_display_hz(slow: &Arc<Mutex<Slow>>) {
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let pool = crate::display::fnr_cycle_rates(&[]);
        let r = crate::display::cycle_refresh_hz(&pool);
        let info = crate::display::probe_display();
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.display_info = Some(info.clone());
        match r {
            Ok(hz) => {
                events::log(Level::Ok, SRC_UI, format!("Fn+R cycle display_hz -> {hz} Hz"));
                crate::barq::osd_state::show(
                    format!("{hz} Hz"),
                    format!("{}×{} 刷新率", info.width, info.height),
                    "刷",
                );
            }
            Err(e) => {
                events::log(Level::Warn, SRC_UI, format!("cycle display_hz failed: {e}"));
                toast(&mut g, format!("刷新率轮换失败：{e}"), true);
            }
        }
        drop(g);
        tray::wake_ui();
    });
}

pub fn set_eyecare(
    mode: crate::display::EyeCareMode,
    custom_k: Option<u32>,
    slow: &Arc<Mutex<Slow>>,
) {
    if !begin_pending(slow, "eyecare", "调节护眼色温", Some(mode.as_str().into()), None) {
        return;
    }
    tray::wake_ui();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let cmd = match custom_k {
            Some(k) => format!("eyecare {} {k}", mode.as_str()),
            None => format!("eyecare {}", mode.as_str()),
        };
        let r = crate::daemon_ipc::execute_in_daemon(&cmd);
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        finish_pending(&mut g, "eyecare");
        match r {
            Ok(()) => {
                events::log(Level::Ok, SRC_UI, format!("eyecare = {}", mode.label()));
            }
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("eyecare failed: {e}"));
                toast(&mut g, format!("色温调节失败：{e}"), true);
            }
        }
        drop(g);
        tray::wake_ui();
    });
}

pub fn scan_driver_catalog(slow: &Arc<Mutex<Slow>>) {
    {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        if g.driver_scanning {
            return;
        }
        g.driver_scanning = true;
        g.driver_error = None;
    }
    tray::wake_ui();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let res = crate::driver_catalog::scan_catalog();
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.driver_scanning = false;
        match res {
            Ok(scan) => {
                events::log(
                    Level::Ok,
                    SRC_UI,
                    format!(
                        "driver catalog ({}): {} entries",
                        scan.mtm,
                        scan.entries.len()
                    ),
                );
                g.driver_scan = Some(scan);
                g.driver_error = None;
            }
            Err(e) => {
                events::log(Level::Warn, SRC_UI, format!("driver catalog failed: {e}"));
                g.driver_error = Some(e);
            }
        }
        drop(g);
        tray::wake_ui();
    });
}

pub fn install_driver_package(
    pkg: crate::driver_catalog::CatalogEntry,
    slow: &Arc<Mutex<Slow>>,
) {
    {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        if g.driver_busy_id.is_some() {
            return;
        }
        g.driver_busy_id = Some(pkg.id.clone());
        g.driver_confirm_bios = None;
    }
    tray::wake_ui();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let res = crate::driver_catalog::download_verify_and_launch(&pkg);
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.driver_busy_id = None;
        match res {
            Ok(path) => {
                let msg = format!("已完成校验并启动：{}", path.display());
                events::log(Level::Ok, SRC_UI, format!("driver launch {}: {msg}", pkg.id));
                toast(&mut g, msg, false);
            }
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("driver install {}: {e}", pkg.id));
                toast(&mut g, format!("驱动安装中止：{e}"), true);
            }
        }
        drop(g);
        tray::wake_ui();
    });
}
