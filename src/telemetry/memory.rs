// Copyright (C) 2026 Barq Contributors
// Adapted from Ray-lea/Argus (https://github.com/Ray-lea/Argus)
// Source commit: 71c9b3f3629536c971ca74f35474febe82596bb8
// Source file: crates/argus-core/src/hardware/memory.rs
// Adaptations (2026-12-31): Ported SMBIOS Type 17 firmware table parsing
// (GetSystemFirmwareTable RSMB) to Barq's hand-written Win32 FFI.
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Physical memory hardware specification via SMBIOS Type 17.

use std::sync::OnceLock;

#[derive(Clone, Debug, Default)]
pub struct MemorySlot {
    pub locator: Option<String>,
    pub manufacturer: Option<String>,
    pub capacity_bytes: Option<u64>,
    pub speed_mts: Option<u32>,
    pub configured_speed_mts: Option<u32>,
    pub populated: bool,
}

#[derive(Clone, Debug, Default)]
pub struct MemorySpec {
    pub installed_bytes: u64,
    pub kind: Option<String>,
    pub form_factor: Option<String>,
    pub speed_mts: Option<u32>,
    pub slots_used: u32,
    pub slots_total: u32,
    pub slots: Vec<MemorySlot>,
}

impl MemorySpec {
    /// Compact specification string like `16 GB LPDDR5 · 4800 MT/s` or empty if unreadable.
    pub fn spec_line(&self) -> String {
        let mut parts = Vec::new();
        if self.installed_bytes > 0 {
            let gb = (self.installed_bytes as f64 / 1_073_741_824.0).round() as u64;
            match &self.kind {
                Some(k) => parts.push(format!("{gb} GB {k}")),
                None => parts.push(format!("{gb} GB")),
            }
        } else if let Some(k) = &self.kind {
            parts.push(k.clone());
        }
        if let Some(spd) = self.speed_mts {
            parts.push(format!("{spd} MT/s"));
        }
        if let Some(ff) = &self.form_factor {
            let cn = match ff.as_str() {
                "onboard" => "板载",
                other => other,
            };
            parts.push(cn.to_string());
        }
        parts.join(" · ")
    }
}

pub fn memory_spec() -> &'static MemorySpec {
    static SPEC: OnceLock<MemorySpec> = OnceLock::new();
    SPEC.get_or_init(probe_memory_spec)
}

fn probe_memory_spec() -> MemorySpec {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetPhysicallyInstalledSystemMemory(total_kb: *mut u64) -> i32;
        fn GetSystemFirmwareTable(
            provider_signature: u32,
            table_id: u32,
            buffer: *mut u8,
            buffer_size: u32,
        ) -> u32;
    }
    const RSMB: u32 = u32::from_be_bytes(*b"RSMB");

    let mut info = MemorySpec::default();
    let mut kb = 0u64;
    if unsafe { GetPhysicallyInstalledSystemMemory(&mut kb) } != 0 {
        info.installed_bytes = kb.saturating_mul(1024);
    }

    let size = unsafe { GetSystemFirmwareTable(RSMB, 0, std::ptr::null_mut(), 0) };
    if size == 0 || size > 16 * 1024 * 1024 {
        return info;
    }
    let mut raw = vec![0u8; size as usize];
    let read = unsafe { GetSystemFirmwareTable(RSMB, 0, raw.as_mut_ptr(), size) } as usize;
    if !(8..=raw.len()).contains(&read) {
        return info;
    }
    parse_smbios_table(&raw[..read], &mut info);
    info
}

pub fn parse_smbios_table(raw: &[u8], info: &mut MemorySpec) {
    if raw.len() < 8 {
        return;
    }
    let table_len = u32::from_le_bytes([raw[4], raw[5], raw[6], raw[7]]) as usize;
    let table = &raw[8..][..table_len.min(raw.len() - 8)];

    let mut pos = 0usize;
    while pos + 4 <= table.len() {
        let kind = table[pos];
        let len = table[pos + 1] as usize;
        if len < 4 || pos + len > table.len() {
            break;
        }
        let formatted = &table[pos..pos + len];
        let mut end = pos + len;
        while end + 1 < table.len() && !(table[end] == 0 && table[end + 1] == 0) {
            end += 1;
        }
        if kind == 17 && len >= 0x15 {
            read_memory_device(formatted, &table[pos + len..end], info);
        }
        if kind == 127 {
            break;
        }
        pos = end + 2;
    }
    if info.speed_mts.is_none() {
        info.speed_mts = info.slots.iter().filter_map(|s| s.speed_mts).min();
    }
}

fn read_smbios_string(strings: &[u8], idx: u8) -> Option<String> {
    let i = idx.checked_sub(1)? as usize;
    let bytes = strings.split(|&b| b == 0).nth(i)?;
    let s = std::str::from_utf8(bytes).ok()?.trim();
    if s.is_empty()
        || s.len() > 64
        || s.chars().any(char::is_control)
        || [
            "unknown",
            "not specified",
            "none",
            "default string",
            "to be filled by o.e.m.",
            "no dimm",
        ]
        .iter()
        .any(|x| s.eq_ignore_ascii_case(x))
    {
        return None;
    }
    Some(s.to_owned())
}

fn read_memory_device(d: &[u8], strings: &[u8], info: &mut MemorySpec) {
    let u16_at = |o: usize| d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    let u32_at = |o: usize| {
        d.get(o..o + 4)
            .map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    };
    let rate = |base, extended| match u16_at(base)? {
        0 => None,
        u16::MAX => u32_at(extended).filter(|v| (1..=0x7fff_ffff).contains(v)),
        v => Some(u32::from(v)),
    };

    info.slots_total += 1;
    let size = u16_at(0x0C).unwrap_or(0);
    let locator = d.get(0x10).copied().and_then(|i| read_smbios_string(strings, i));
    let manufacturer = d.get(0x17).copied().and_then(|i| read_smbios_string(strings, i));
    let mut slot = MemorySlot {
        locator,
        manufacturer,
        populated: size != 0,
        ..Default::default()
    };
    if !slot.populated {
        info.slots.push(slot);
        return;
    }
    info.slots_used += 1;
    slot.capacity_bytes = match size {
        0xffff | 0x8000 => None,
        0x7fff => u32_at(0x1c)
            .filter(|v| (1..=0x7fff_ffff).contains(v))
            .map(|v| u64::from(v) << 20),
        v if v & 0x8000 != 0 => Some(u64::from(v & 0x7fff) << 10),
        v => Some(u64::from(v) << 20),
    };
    slot.speed_mts = rate(0x15, 0x54);
    slot.configured_speed_mts = rate(0x20, 0x58);
    if let Some(v) = slot.configured_speed_mts {
        info.speed_mts = Some(info.speed_mts.map_or(v, |cur| cur.min(v)));
    }
    info.slots.push(slot);

    let form = match d[0x0e] {
        0x09 => Some("DIMM"),
        0x0b => Some("onboard"),
        0x0d => Some("SODIMM"),
        0x11 => Some("CAMM"),
        0x12 => Some("CUDIMM"),
        0x13 => Some("CSODIMM"),
        _ => None,
    };
    let kind = match d[0x12] {
        0x18 => Some("DDR3"),
        0x1a => Some("DDR4"),
        0x1d => Some("LPDDR3"),
        0x1e => Some("LPDDR4"),
        0x22 => Some("DDR5"),
        0x23 => Some("LPDDR5"),
        0x24 => Some("HBM3"),
        0x25 => Some("MRDIMM"),
        _ => None,
    };
    if let Some(new) = kind {
        if info.kind.is_none() {
            info.kind = Some(new.to_owned());
            info.form_factor = form.map(str::to_owned);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_synthetic_smbios_type17_lpddr5() {
        // 8-byte RawSMBIOSData header + 34-byte Type 17 + strings + Type 127
        let mut t17 = vec![0u8; 0x22];
        t17[0] = 17; // Type 17
        t17[1] = 0x22; // Length
        t17[0x0C..0x0E].copy_from_slice(&8192u16.to_le_bytes()); // 8192 MB = 8 GB
        t17[0x0E] = 0x0b; // onboard
        t17[0x10] = 1; // locator string 1
        t17[0x12] = 0x23; // LPDDR5
        t17[0x15..0x17].copy_from_slice(&4800u16.to_le_bytes()); // speed 4800
        t17[0x17] = 2; // manufacturer string 2
        t17[0x20..0x22].copy_from_slice(&4800u16.to_le_bytes()); // configured 4800
        let mut body = t17;
        body.extend_from_slice(b"ChannelA-DIMM0\0Micron\0\0");
        body.extend_from_slice(&[127, 4, 0, 0, 0, 0]); // End-of-table

        let mut raw = vec![0u8; 8];
        raw[4..8].copy_from_slice(&(body.len() as u32).to_le_bytes());
        raw.extend_from_slice(&body);

        let mut spec = MemorySpec {
            installed_bytes: 16 * 1024 * 1024 * 1024,
            ..Default::default()
        };
        parse_smbios_table(&raw, &mut spec);
        assert_eq!(spec.kind.as_deref(), Some("LPDDR5"));
        assert_eq!(spec.form_factor.as_deref(), Some("onboard"));
        assert_eq!(spec.speed_mts, Some(4800));
        assert_eq!(spec.slots_used, 1);
        assert_eq!(spec.spec_line(), "16 GB LPDDR5 · 4800 MT/s · 板载");
    }
}
