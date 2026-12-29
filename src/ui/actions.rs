//! Write actions shared by pages / tray / palette / policy. Every action:
/// admin gate → busy slot → background thread → event log with source →
/// settings persisted only on success. Backend modules are untouched.
use super::state::*;
use crate::events::{self, Level};
use crate::{energy, its, media, net, saver, settings, tray};
use eframe::egui;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};

pub const SRC_UI: &str = "ui";

/// Request a performance mode switch from any surface. `source` is the log
/// tag ("ui" / "tray" / "hotkey" / "policy" / "Fn+Q" observations are logged
/// by the sampler, not here).
pub fn switch_mode(
    mode: &'static str,
    source: &'static str,
    snap: &Arc<Mutex<Snapshot>>,
    slow: &Arc<Mutex<Slow>>,
    ctx: &egui::Context,
) {
    let cur = snap.lock().unwrap_or_else(|e| e.into_inner()).perf;
    if cur == mode {
        return;
    }
    if !need_admin(slow, ctx) || !claim_busy(slow, "正在切换性能模式…") {
        return;
    }
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let e = energy::Energy::open().ok();
        let r = its::set_mode(mode, e.as_ref());
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        g.busy_at = None;
        match r {
            Ok(()) => events::log(Level::Acc, source, format!("mode: {} → {}", cur, mode)),
            Err(err) => {
                events::log(Level::Err, source, format!("mode switch failed: {err}"));
                toast(&mut g, format!("切换失败：{err}"), true);
            }
        }
        drop(g);
        c2.request_repaint();
    });
}

pub fn set_charge(mode: &'static str, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    if !need_admin(slow, ctx) || !claim_busy(slow, "正在设置充电模式…") {
        return;
    }
    // manual charge change cancels a pending full-once policy
    saver::full_once_cancel();
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = energy::Energy::open().and_then(|en| en.set_charge_mode(mode));
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        g.busy_at = None;
        match r {
            Ok(()) => events::log(Level::Ok, SRC_UI, format!("charge mode = {mode}")),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("charge mode failed: {e}"));
                toast(&mut g, format!("充电设置失败：{e}"), true);
            }
        }
        drop(g);
        c2.request_repaint();
    });
}

pub fn set_usb(mode: &'static str, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    if !need_admin(slow, ctx) || !claim_busy(slow, "正在设置 USB 供电…") {
        return;
    }
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = energy::Energy::open().and_then(|en| en.set_usb_mode(mode));
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        g.busy_at = None;
        match r {
            Ok(()) => events::log(Level::Ok, SRC_UI, format!("usb power = {mode}")),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("usb power failed: {e}"));
                toast(&mut g, format!("USB 设置失败：{e}"), true);
            }
        }
        drop(g);
        c2.request_repaint();
    });
}

pub fn set_saver(on: bool, mode: Option<&'static str>, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    if !claim_busy(slow, "正在切换智能续航…") {
        return;
    }
    let mode = mode
        .map(|s| s.to_string())
        .unwrap_or_else(|| snap.lock().unwrap_or_else(|e| e.into_inner()).saver_mode.clone());
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        // Persist only after the action succeeded: a failed powercfg must
        // not leave the UI claiming a state that never applied.
        let r = if on {
            saver::apply(&mode).map(|()| {
                settings::set_bool("saver_on", true);
                settings::set("saver_mode", &mode);
            })
        } else {
            saver::restore().map(|()| settings::set_bool("saver_on", false))
        };
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        g.busy_at = None;
        match r {
            Ok(()) => events::log(
                Level::Ok,
                SRC_UI,
                if on { format!("saver = on ({mode})") } else { "saver = off".into() },
            ),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("saver failed: {e}"));
                toast(&mut g, e, true);
            }
        }
        drop(g);
        c2.request_repaint();
    });
}

pub fn toggle_net_monitor(on: bool, ctx: &egui::Context) {
    net::start_monitor(on);
    settings::set_bool("net_monitor", on);
    events::log(Level::Ok, SRC_UI, format!("net auto-recovery = {}", if on { "on" } else { "off" }));
    ctx.request_repaint();
}

pub fn set_flip(target: bool, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    if !need_admin(slow, ctx) || !claim_busy(slow, "正在设置开盖开机…") {
        return;
    }
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = crate::flip::set(target);
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        g.busy_at = None;
        match r {
            Ok(_) => events::log(Level::Ok, SRC_UI, format!("flip-to-boot = {}", if target { "on" } else { "off" })),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("flip-to-boot failed: {e}"));
                toast(&mut g, format!("设置失败：{e}"), true);
            }
        }
        drop(g);
        c2.request_repaint();
    });
}

pub fn set_dolby(on: bool, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    if !need_admin(slow, ctx) || !claim_busy(slow, "正在切换杜比音效…") {
        return;
    }
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = media::dolby_set(on);
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        g.busy_at = None;
        match r {
            Ok(()) => events::log(Level::Ok, SRC_UI, format!("dolby = {}", if on { "on" } else { "off" })),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("dolby failed: {e}"));
                toast(&mut g, e, true);
            }
        }
        drop(g);
        c2.request_repaint();
    });
}

pub fn set_dolby_profile(profile: String, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    if !need_admin(slow, ctx) || !claim_busy(slow, "正在切换杜比模式…") {
        return;
    }
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = media::dolby_set_profile(&profile);
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        g.busy_at = None;
        match r {
            Ok(()) => {
                events::log(Level::Ok, SRC_UI, format!("dolby profile = {profile}"));
                toast(&mut g, "杜比模式已切换", false);
            }
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("dolby profile failed: {e}"));
                toast(&mut g, e, true);
            }
        }
        drop(g);
        c2.request_repaint();
    });
}

pub fn set_denoise(on: bool, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    if !need_admin(slow, ctx) || !claim_busy(slow, "正在切换扬声器降噪…") {
        return;
    }
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = media::denoise_set(on);
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        g.busy_at = None;
        match r {
            Ok(()) => events::log(Level::Ok, SRC_UI, format!("speaker denoise = {}", if on { "on" } else { "off" })),
            Err(e) => {
                events::log(Level::Err, SRC_UI, format!("denoise failed: {e}"));
                toast(&mut g, e, true);
            }
        }
        drop(g);
        c2.request_repaint();
    });
}

/// Full network repair (winsock / ip reset). Caller flow identical to the
/// legacy deep-repair button; requires admin.
pub fn start_deep_repair(ctx: &egui::Context, slow: &Arc<Mutex<Slow>>) {
    let c2 = ctx.clone();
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
        c2.request_repaint();
    });
    ctx.request_repaint();
}

pub fn start_diag(ctx: &egui::Context, slow: &Arc<Mutex<Slow>>) {
    {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        if g.diag_running {
            return;
        }
        g.diag_running = true;
    }
    tray::PAGE.store(tray::pages::NETWORK, Ordering::Relaxed);
    events::log(Level::Info, SRC_UI, "net diag started");
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = net::diag();
        let fails = r.iter().filter(|(_, _, ok)| !ok).count();
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.diag = Some(r);
        g.diag_running = false;
        events::log(
            if fails == 0 { Level::Ok } else { Level::Warn },
            SRC_UI,
            format!("net diag done: {} issue(s)", fails),
        );
        drop(g);
        c2.request_repaint();
    });
    ctx.request_repaint();
}

pub fn start_speedtest(ctx: &egui::Context, slow: &Arc<Mutex<Slow>>) {
    {
        let mut g = slow.lock().unwrap_or_else(|e| e.into_inner());
        if g.speed_running {
            return;
        }
        g.speed_running = true;
        g.speed = Some("测速中…".into());
    }
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = net::speedtest("https://speed.cloudflare.com/__down?bytes=10000000");
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.speed = Some(match &r {
            Ok(m) => format!("下载速度：{m:.1} Mbps"),
            Err(e) => format!("测速失败：{e}"),
        });
        g.speed_running = false;
        match r {
            Ok(m) => events::log(Level::Ok, SRC_UI, format!("speedtest: {m:.1} Mbps")),
            Err(e) => events::log(Level::Warn, SRC_UI, format!("speedtest failed: {e}")),
        }
        drop(g);
        c2.request_repaint();
    });
    ctx.request_repaint();
}

/// Charge-to-full-once: switch to normal, sampler restores the previous
/// limit when full (policy log line on completion).
pub fn full_once(prev_charge: &str, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    if !need_admin(slow, ctx) || !claim_busy(slow, "正在开启临时充满…") {
        return;
    }
    let prev = prev_charge.to_string();
    let c2 = ctx.clone();
    let s2 = slow.clone();
    std::thread::spawn(move || {
        let r = saver::full_once_start(&prev);
        let mut g = s2.lock().unwrap_or_else(|e| e.into_inner());
        g.busy = None;
        g.busy_at = None;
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
        c2.request_repaint();
    });
}

/// Geek overlay (野兽 + 全速散热). Kept as an extra switch on the perf page.
pub fn set_geek(on: bool, snap: &Arc<Mutex<Snapshot>>, slow: &Arc<Mutex<Slow>>, ctx: &egui::Context) {
    let target = if on { "geek" } else { "performance" };
    switch_mode(target, SRC_UI, snap, slow, ctx);
}