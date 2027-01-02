// Copyright (C) 2026 Barq Contributors
// Adapted from Ray-lea/Argus (https://github.com/Ray-lea/Argus)
// Source commit: 71c9b3f3629536c971ca74f35474febe82596bb8
// Source file: crates/argus-core/src/hardware/net.rs
// Adaptations (2026-12-31): Ported 64-bit GetIfTable2 per-adapter enumeration,
// wanted() interface filtering, and per-NIC Rx/Tx rate tracking (separating
// WLAN, Tailscale, FlClash/Wintun, and Ethernet) to Barq's hand-written FFI.
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Per-adapter 64-bit network telemetry via `GetIfTable2`.

use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::time::Instant;

const CAP: usize = 60;
const IF_TYPE_ETHERNET: u32 = 6;
const IF_TYPE_LOOPBACK: u32 = 24;
const IF_TYPE_WIFI: u32 = 71;
const IF_OPER_STATUS_UP: u32 = 1;

#[derive(Clone, Debug)]
pub struct NicSnapshot {
    pub luid: u64,
    pub alias: String,
    pub description: String,
    /// "wifi", "ethernet", or "virtual"
    pub kind: &'static str,
    pub link_speed_bps: u64,
    pub mac: String,
    pub rx_bps: f32,
    pub tx_bps: f32,
    pub rx_hist: Vec<f32>,
    pub tx_hist: Vec<f32>,
    pub total_hist: Vec<f32>,
}

#[repr(C)]
struct MibIfRow2 {
    interface_luid: u64,
    interface_index: u32,
    interface_guid: [u8; 16],
    alias: [u16; 257],
    description: [u16; 257],
    physical_address_length: u32,
    physical_address: [u8; 32],
    permanent_physical_address: [u8; 32],
    mtu: u32,
    if_type: u32,
    tunnel_type: u32,
    media_type: u32,
    physical_medium_type: u32,
    access_type: u32,
    direction_type: u32,
    flags: u8,
    oper_status: u32,
    admin_status: u32,
    media_connect_state: u32,
    network_guid: [u8; 16],
    connection_type: u32,
    transmit_link_speed: u64,
    receive_link_speed: u64,
    in_octets: u64,
    in_ucast_pkts: u64,
    in_nucast_pkts: u64,
    in_discards: u64,
    in_errors: u64,
    in_unknown_protos: u64,
    in_ucast_octets: u64,
    in_multicast_octets: u64,
    in_broadcast_octets: u64,
    out_octets: u64,
    out_ucast_pkts: u64,
    out_nucast_pkts: u64,
    out_discards: u64,
    out_errors: u64,
    out_ucast_octets: u64,
    out_multicast_octets: u64,
    out_broadcast_octets: u64,
    out_qlen: u64,
}

#[repr(C)]
struct MibIfTable2 {
    num_entries: u32,
    table: [MibIfRow2; 1],
}

#[link(name = "iphlpapi")]
extern "system" {
    fn GetIfTable2(table: *mut *mut MibIfTable2) -> u32;
    fn FreeMibTable(memory: *mut c_void);
}

struct NicState {
    alias: String,
    description: String,
    kind: &'static str,
    link_speed_bps: u64,
    mac: String,
    prev_in: u64,
    prev_out: u64,
    rx_bps: f32,
    tx_bps: f32,
    rx_hist: VecDeque<f32>,
    tx_hist: VecDeque<f32>,
    total_hist: VecDeque<f32>,
}

pub struct NetTracker {
    nics: HashMap<u64, NicState>,
    order: Vec<u64>,
    last: Option<Instant>,
}

impl NetTracker {
    pub fn new() -> Self {
        Self {
            nics: HashMap::new(),
            order: Vec::new(),
            last: None,
        }
    }

    /// Sample all active adapters. Returns `(total_rx, total_tx, per_nic_snapshots)`.
    pub fn sample(&mut self) -> (f32, f32, Vec<NicSnapshot>) {
        let now = Instant::now();
        let secs = self
            .last
            .map(|t| now.saturating_duration_since(t).as_secs_f64())
            .filter(|&s| s > 0.05 && s <= 35.0);
        self.last = Some(now);

        let mut table: *mut MibIfTable2 = std::ptr::null_mut();
        let rc = unsafe { GetIfTable2(&mut table) };
        if rc != 0 || table.is_null() {
            return (f32::NAN, f32::NAN, self.snapshot());
        }

        let rows = unsafe {
            std::slice::from_raw_parts((*table).table.as_ptr(), (*table).num_entries as usize)
        };

        let mut seen = Vec::new();
        let mut sum_rx = 0.0f64;
        let mut sum_tx = 0.0f64;
        let mut any_rate = false;

        for row in rows {
            if !wanted(row) {
                continue;
            }
            let luid = row.interface_luid;
            seen.push(luid);

            let alias = utf16z(&row.alias);
            let desc = utf16z(&row.description);
            let kind = classify_kind(row, &alias, &desc);
            let link = known_speed(row.receive_link_speed).max(known_speed(row.transmit_link_speed));
            let mac = fmt_mac(&row.physical_address, row.physical_address_length as usize);

            if let Some(st) = self.nics.get_mut(&luid) {
                st.alias = alias;
                st.description = desc;
                st.kind = kind;
                st.link_speed_bps = link;
                st.mac = mac;
                let (rx, tx) = match secs {
                    Some(s) => (
                        (row.in_octets.saturating_sub(st.prev_in) as f64 / s) as f32,
                        (row.out_octets.saturating_sub(st.prev_out) as f64 / s) as f32,
                    ),
                    None => (f32::NAN, f32::NAN),
                };
                st.prev_in = row.in_octets;
                st.prev_out = row.out_octets;
                st.rx_bps = rx;
                st.tx_bps = tx;
                push_cap(&mut st.rx_hist, rx);
                push_cap(&mut st.tx_hist, tx);
                push_cap(
                    &mut st.total_hist,
                    if rx.is_finite() && tx.is_finite() { rx + tx } else { f32::NAN },
                );
                if rx.is_finite() && tx.is_finite() {
                    // Only count physical adapters in aggregate total to avoid double-counting VPN tunnel traffic
                    if kind != "virtual" {
                        sum_rx += rx as f64;
                        sum_tx += tx as f64;
                        any_rate = true;
                    }
                }
            } else {
                let mut st = NicState {
                    alias,
                    description: desc,
                    kind,
                    link_speed_bps: link,
                    mac,
                    prev_in: row.in_octets,
                    prev_out: row.out_octets,
                    rx_bps: f32::NAN,
                    tx_bps: f32::NAN,
                    rx_hist: VecDeque::new(),
                    tx_hist: VecDeque::new(),
                    total_hist: VecDeque::new(),
                };
                push_cap(&mut st.rx_hist, f32::NAN);
                push_cap(&mut st.tx_hist, f32::NAN);
                push_cap(&mut st.total_hist, f32::NAN);
                self.nics.insert(luid, st);
            }
        }
        unsafe { FreeMibTable(table as *mut c_void) };

        // If no physical adapters reported traffic, fall back to summing all active adapters.
        if !any_rate {
            for &luid in &seen {
                if let Some(st) = self.nics.get(&luid) {
                    if st.rx_bps.is_finite() && st.tx_bps.is_finite() {
                        sum_rx += st.rx_bps as f64;
                        sum_tx += st.tx_bps as f64;
                        any_rate = true;
                    }
                }
            }
        }

        // Remove vanished adapters; preserve stable ordering for existing ones
        self.nics.retain(|k, _| seen.contains(k));
        self.order.retain(|k| self.nics.contains_key(k));
        let mut new_luids: Vec<u64> = seen
            .into_iter()
            .filter(|k| !self.order.contains(k))
            .collect();
        new_luids.sort_by_key(|luid| {
            let st = &self.nics[luid];
            let rank = match st.kind {
                "wifi" => 0u8,
                "ethernet" => 1,
                _ => 2,
            };
            (rank, std::cmp::Reverse(st.link_speed_bps), st.alias.clone())
        });
        // Keep physical adapters ahead of virtual ones when inserting new items
        self.order.extend(new_luids);
        self.order.sort_by_key(|luid| {
            let st = &self.nics[luid];
            let rank = match st.kind {
                "wifi" => 0u8,
                "ethernet" => 1,
                _ => 2,
            };
            (rank, st.alias.clone())
        });

        let (rx_out, tx_out) = if any_rate {
            (sum_rx as f32, sum_tx as f32)
        } else {
            (f32::NAN, f32::NAN)
        };
        (rx_out, tx_out, self.snapshot())
    }

    pub fn snapshot(&self) -> Vec<NicSnapshot> {
        self.order
            .iter()
            .filter_map(|luid| {
                let st = self.nics.get(luid)?;
                Some(NicSnapshot {
                    luid: *luid,
                    alias: st.alias.clone(),
                    description: st.description.clone(),
                    kind: st.kind,
                    link_speed_bps: st.link_speed_bps,
                    mac: st.mac.clone(),
                    rx_bps: st.rx_bps,
                    tx_bps: st.tx_bps,
                    rx_hist: st.rx_hist.iter().copied().collect(),
                    tx_hist: st.tx_hist.iter().copied().collect(),
                    total_hist: st.total_hist.iter().copied().collect(),
                })
            })
            .collect()
    }
}

fn push_cap(dq: &mut VecDeque<f32>, v: f32) {
    if dq.len() == CAP {
        dq.pop_front();
    }
    dq.push_back(v);
}

fn wanted(row: &MibIfRow2) -> bool {
    let hardware = (row.flags & 0x01) != 0;
    let filter = (row.flags & 0x02) != 0;
    if filter || row.if_type == IF_TYPE_LOOPBACK || row.oper_status != IF_OPER_STATUS_UP {
        return false;
    }
    hardware || row.in_octets.saturating_add(row.out_octets) > 0
}

fn known_speed(bps: u64) -> u64 {
    if bps == u64::MAX { 0 } else { bps }
}

/// Return the first operational physical (non-virtual) network adapter name via
/// in-process `GetIfTable2` (<0.3 ms, replaces cold PowerShell `Get-NetAdapter`).
pub fn first_up_physical_adapter() -> Option<String> {
    let mut table: *mut MibIfTable2 = std::ptr::null_mut();
    let rc = unsafe { GetIfTable2(&mut table) };
    if rc != 0 || table.is_null() {
        return None;
    }
    let rows = unsafe {
        std::slice::from_raw_parts((*table).table.as_ptr(), (*table).num_entries as usize)
    };
    let mut best: Option<(u8, u64, String)> = None;
    for row in rows {
        if !wanted(row) {
            continue;
        }
        let alias = utf16z(&row.alias);
        let desc = utf16z(&row.description);
        let kind = classify_kind(row, &alias, &desc);
        if kind == "virtual" {
            continue;
        }
        let rank = if kind == "wifi" { 0u8 } else { 1u8 };
        let speed = known_speed(row.receive_link_speed).max(known_speed(row.transmit_link_speed));
        let label = if !alias.is_empty() { alias } else { desc };
        if label.is_empty() {
            continue;
        }
        let replace = match &best {
            None => true,
            Some((br, bs, _)) => (rank, std::cmp::Reverse(speed)) < (*br, std::cmp::Reverse(*bs)),
        };
        if replace {
            best = Some((rank, speed, label));
        }
    }
    unsafe { FreeMibTable(table as *mut c_void) };
    best.map(|(_, _, name)| name)
}

fn classify_kind(row: &MibIfRow2, alias: &str, desc: &str) -> &'static str {
    let hardware = (row.flags & 0x01) != 0;
    let lower_a = alias.to_ascii_lowercase();
    let lower_d = desc.to_ascii_lowercase();
    if !hardware
        || lower_a.contains("tailscale")
        || lower_a.contains("flclash")
        || lower_a.contains("clash")
        || lower_a.contains("wintun")
        || lower_d.contains("wintun")
        || lower_d.contains("wireguard")
        || lower_d.contains("virtual")
        || lower_d.contains("tap-")
    {
        return "virtual";
    }
    if row.if_type == IF_TYPE_WIFI || lower_a.contains("wlan") || lower_a.contains("wi-fi") {
        "wifi"
    } else if row.if_type == IF_TYPE_ETHERNET {
        "ethernet"
    } else {
        "virtual"
    }
}

fn utf16z(buf: &[u16]) -> String {
    let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..end]).trim().to_string()
}

/// Return the alias of the first Up physical adapter via `GetIfTable2`.
pub fn first_up_physical_adapter() -> Option<String> {
    let mut table: *mut MibIfTable2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) } != 0 || table.is_null() {
        return None;
    }
    let count = unsafe { (*table).num_entries as usize };
    let rows = unsafe { std::slice::from_raw_parts((*table).table.as_ptr(), count) };
    let mut best: Option<String> = None;
    for row in rows {
        if !wanted(row) {
            continue;
        }
        let alias = utf16z(&row.alias);
        let desc = utf16z(&row.description);
        let kind = classify_kind(row, &alias, &desc);
        if kind == "wifi" || kind == "ethernet" {
            let name = if alias.is_empty() { desc } else { alias };
            if !name.is_empty() {
                best = Some(name);
                if kind == "wifi" {
                    break;
                }
            }
        }
    }
    unsafe { FreeMibTable(table as *mut c_void) };
    best
}

/// Return active (Up) TUN / proxy / VPN virtual adapter names (e.g. FlClash, Clash, Wintun, Tailscale).
pub fn active_tun_adapters() -> Vec<String> {
    let mut table: *mut MibIfTable2 = std::ptr::null_mut();
    if unsafe { GetIfTable2(&mut table) } != 0 || table.is_null() {
        return Vec::new();
    }
    let count = unsafe { (*table).num_entries as usize };
    let rows = unsafe { std::slice::from_raw_parts((*table).table.as_ptr(), count) };
    let mut out = Vec::new();
    for row in rows {
        let filter = (row.flags & 0x02) != 0;
        if filter || row.if_type == IF_TYPE_LOOPBACK || row.oper_status != IF_OPER_STATUS_UP {
            continue;
        }
        let alias = utf16z(&row.alias);
        let desc = utf16z(&row.description);
        let la = alias.to_ascii_lowercase();
        let ld = desc.to_ascii_lowercase();
        let is_tun = la.contains("flclash")
            || la.contains("clash")
            || la.contains("mihomo")
            || la.contains("meta")
            || la.contains("sing-box")
            || la.contains("wintun")
            || la.contains("tailscale")
            || la.contains("wireguard")
            || la.contains("utun")
            || ld.contains("wintun")
            || ld.contains("wireguard")
            || ld.contains("sing-box")
            || ld.contains("clash");
        if is_tun {
            let label = if !alias.is_empty() { alias } else { desc };
            if !label.is_empty() && !out.contains(&label) {
                out.push(label);
            }
        }
    }
    unsafe { FreeMibTable(table as *mut c_void) };
    out
}

fn fmt_mac(bytes: &[u8], len: usize) -> String {
    let n = len.min(bytes.len()).min(8);
    if n == 0 {
        return String::new();
    }
    bytes[..n]
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::size_of;

    #[test]
    fn mib_if_row2_size_matches_windows_x64_abi() {
        assert_eq!(size_of::<MibIfRow2>(), 1352);
    }
}
