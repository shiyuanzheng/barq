// Copyright (C) 2026 Barq Contributors
// Adapted from Ray-lea/Argus (https://github.com/Ray-lea/Argus)
// Source commit: 71c9b3f3629536c971ca74f35474febe82596bb8
// Source files:
//   - crates/argus-core/src/hardware/cpu.rs
//   - crates/argus-core/src/hardware/cpu/caches.rs
// Adaptations (2026-12-31): Ported CPUID vendor/family/model/stepping/instruction
// detection, registry microcode revision lookup, and cache topology probing to
// Barq's hand-written Win32 FFI with zero extra crate dependencies.
//
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Static processor identity, instruction set, microcode, and cache topology.

use crate::ffi::{HANDLE, KEY_READ, RegCloseKey, RegOpenKeyExW, RegQueryValueExW, wide};
use std::sync::OnceLock;

#[derive(Clone, Debug, Default)]
pub struct CpuIdentity {
    pub name: String,
    pub vendor: String,
    pub family: u32,
    pub model: u32,
    pub stepping: u32,
    pub microcode: Option<u32>,
    pub base_mhz: u32,
    pub physical_cores: usize,
    pub logical_cores: usize,
    pub hybrid: bool,
    pub virtualization: bool,
    pub instructions: Vec<&'static str>,
    pub l1_kb: u32,
    pub l2_kb: u32,
    pub l3_kb: u32,
}

impl CpuIdentity {
    pub fn family_model_stepping(&self) -> String {
        if self.family == 0 && self.model == 0 && self.stepping == 0 {
            "—".into()
        } else {
            format!("家族 {} · 型号 {:#X} · 步进 {}", self.family, self.model, self.stepping)
        }
    }

    pub fn microcode_str(&self) -> String {
        match self.microcode {
            Some(v) => format!("{v:#X}"),
            None => "—".into(),
        }
    }

    pub fn cache_summary(&self) -> String {
        let fmt = |kb: u32| -> String {
            if kb >= 1024 {
                if kb % 1024 == 0 {
                    format!("{} MB", kb / 1024)
                } else {
                    format!("{:.1} MB", kb as f64 / 1024.0)
                }
            } else {
                format!("{kb} KB")
            }
        };
        let mut parts = Vec::new();
        if self.l1_kb > 0 { parts.push(format!("L1 {}", fmt(self.l1_kb))); }
        if self.l2_kb > 0 { parts.push(format!("L2 {}", fmt(self.l2_kb))); }
        if self.l3_kb > 0 { parts.push(format!("L3 {}", fmt(self.l3_kb))); }
        if parts.is_empty() { "—".into() } else { parts.join(" · ") }
    }
}

pub fn cpu_identity() -> &'static CpuIdentity {
    static INFO: OnceLock<CpuIdentity> = OnceLock::new();
    INFO.get_or_init(probe_cpu_identity)
}

fn probe_cpu_identity() -> CpuIdentity {
    let mut info = CpuIdentity {
        logical_cores: std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1),
        ..Default::default()
    };
    probe_cpuid(&mut info);
    probe_registry(&mut info);
    probe_topology(&mut info);
    if info.physical_cores == 0 {
        info.physical_cores = info.logical_cores;
    }
    info
}

#[allow(unused_unsafe)]
fn probe_cpuid(info: &mut CpuIdentity) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        use std::arch::x86_64::{__cpuid, __cpuid_count};
        let leaf0 = __cpuid(0);
        let vendor_bytes: Vec<u8> = [leaf0.ebx, leaf0.edx, leaf0.ecx]
            .into_iter()
            .flat_map(u32::to_le_bytes)
            .collect();
        info.vendor = String::from_utf8_lossy(&vendor_bytes).trim().to_string();

        if leaf0.eax >= 1 {
            let id = __cpuid(1);
            let family = (id.eax >> 8) & 0xF;
            info.family = family + if family == 15 { (id.eax >> 20) & 0xFF } else { 0 };
            info.model = ((id.eax >> 4) & 0xF)
                | if matches!(family, 6 | 15) { (id.eax >> 12) & 0xF0 } else { 0 };
            info.stepping = id.eax & 0xF;
            info.virtualization = (id.ecx & (1 << 5)) != 0; // VMX

            let mut add = |bits: u32, items: &[(u8, &'static str)]| {
                for &(bit, name) in items {
                    if bits & (1u32 << bit) != 0 {
                        info.instructions.push(name);
                    }
                }
            };
            add(id.edx, &[(25, "SSE"), (26, "SSE2")]);
            add(
                id.ecx,
                &[
                    (0, "SSE3"),
                    (9, "SSSE3"),
                    (19, "SSE4.1"),
                    (20, "SSE4.2"),
                    (28, "AVX"),
                    (12, "FMA"),
                    (25, "AES"),
                    (29, "F16C"),
                    (23, "POPCNT"),
                    (1, "PCLMULQDQ"),
                ],
            );

            if leaf0.eax >= 7 {
                let l7 = __cpuid_count(7, 0);
                info.hybrid = (l7.edx & (1 << 15)) != 0;
                add(
                    l7.ebx,
                    &[
                        (5, "AVX2"),
                        (3, "BMI1"),
                        (8, "BMI2"),
                        (19, "ADX"),
                        (29, "SHA"),
                        (16, "AVX-512F"),
                        (17, "AVX-512DQ"),
                        (28, "AVX-512CD"),
                        (30, "AVX-512BW"),
                        (31, "AVX-512VL"),
                    ],
                );
                add(l7.ecx, &[(11, "AVX-512VNNI"), (9, "VAES"), (10, "VPCLMULQDQ")]);
                add(
                    l7.edx,
                    &[(23, "AVX-512FP16"), (24, "AMX-TILE"), (22, "AMX-BF16"), (25, "AMX-INT8")],
                );
                if l7.eax >= 1 {
                    add(__cpuid_count(7, 1).eax, &[(4, "AVX-VNNI"), (5, "AVX-512BF16")]);
                }
            }
            if leaf0.eax >= 0x16 {
                let base = __cpuid(0x16).eax & 0xFFFF;
                if (100..=12000).contains(&base) {
                    info.base_mhz = base;
                }
            }
        }

        let ext_max = __cpuid(0x8000_0000).eax;
        if ext_max >= 0x8000_0001 {
            let e1 = __cpuid(0x8000_0001);
            if e1.ecx & (1 << 2) != 0 {
                info.virtualization = true; // SVM
            }
            if e1.ecx & (1 << 5) != 0 {
                info.instructions.push("LZCNT");
            }
            if e1.ecx & (1 << 6) != 0 {
                info.instructions.push("SSE4a");
            }
        }
        if ext_max >= 0x8000_0004 {
            let mut brand = [0u8; 48];
            for (i, leaf) in [0x8000_0002u32, 0x8000_0003, 0x8000_0004].iter().enumerate() {
                let r = __cpuid(*leaf);
                let chunk = [r.eax, r.ebx, r.ecx, r.edx];
                for (j, reg) in chunk.iter().enumerate() {
                    brand[i * 16 + j * 4..i * 16 + (j + 1) * 4].copy_from_slice(&reg.to_le_bytes());
                }
            }
            let end = brand.iter().position(|&b| b == 0).unwrap_or(brand.len());
            let s = String::from_utf8_lossy(&brand[..end]).trim().to_string();
            if !s.is_empty() {
                // Collapse repeated whitespace as Intel brand strings pad with spaces.
                info.name = s.split_whitespace().collect::<Vec<_>>().join(" ");
            }
        }
    }
}

fn probe_registry(info: &mut CpuIdentity) {
    const HKLM: isize = 0x8000_0002u32 as i32 as isize;
    unsafe {
        let mut key: HANDLE = std::ptr::null_mut();
        let sub = wide(r"HARDWARE\DESCRIPTION\System\CentralProcessor\0");
        if RegOpenKeyExW(HKLM as HANDLE, sub.as_ptr(), 0, KEY_READ, &mut key) != 0 {
            return;
        }
        // ProcessorNameString fallback
        if info.name.is_empty() {
            let mut buf = [0u16; 128];
            let mut ty = 0u32;
            let mut sz = (buf.len() * 2) as u32;
            if RegQueryValueExW(
                key,
                wide("ProcessorNameString").as_ptr(),
                std::ptr::null_mut(),
                &mut ty,
                buf.as_mut_ptr() as *mut u8,
                &mut sz,
            ) == 0
            {
                let len = (sz as usize / 2).min(buf.len());
                let end = buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
                info.name = String::from_utf16_lossy(&buf[..end])
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
            }
        }
        // ~MHz fallback
        if info.base_mhz == 0 {
            let mut mhz = 0u32;
            let mut ty = 0u32;
            let mut sz = 4u32;
            if RegQueryValueExW(
                key,
                wide("~MHz").as_ptr(),
                std::ptr::null_mut(),
                &mut ty,
                &mut mhz as *mut u32 as *mut u8,
                &mut sz,
            ) == 0
                && (100..=12000).contains(&mhz)
            {
                info.base_mhz = mhz;
            }
        }
        // Update Revision (REG_BINARY, 8 bytes: high DWORD is the active microcode revision)
        let mut rev = [0u8; 16];
        let mut ty = 0u32;
        let mut sz = rev.len() as u32;
        if RegQueryValueExW(
            key,
            wide("Update Revision").as_ptr(),
            std::ptr::null_mut(),
            &mut ty,
            rev.as_mut_ptr(),
            &mut sz,
        ) == 0
        {
            if sz >= 8 {
                let hi = u32::from_le_bytes([rev[4], rev[5], rev[6], rev[7]]);
                let lo = u32::from_le_bytes([rev[0], rev[1], rev[2], rev[3]]);
                let v = if hi != 0 { hi } else { lo };
                if v != 0 {
                    info.microcode = Some(v);
                }
            } else if sz >= 4 {
                let v = u32::from_le_bytes([rev[0], rev[1], rev[2], rev[3]]);
                if v != 0 {
                    info.microcode = Some(v);
                }
            }
        }
        RegCloseKey(key);
    }
}

/// Probe physical core count and L1/L2/L3 cache totals via GetLogicalProcessorInformationEx.
fn probe_topology(info: &mut CpuIdentity) {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLogicalProcessorInformationEx(
            relationship: u32,
            buf: *mut u8,
            len: *mut u32,
        ) -> i32;
    }
    const RELATION_ALL: u32 = 0xFFFF;
    const RELATION_PROCESSOR_CORE: u32 = 0;
    const RELATION_CACHE: u32 = 2;

    unsafe {
        let mut len = 0u32;
        GetLogicalProcessorInformationEx(RELATION_ALL, std::ptr::null_mut(), &mut len);
        if len == 0 || len > 4 * 1024 * 1024 {
            return;
        }
        let mut buf = vec![0u8; len as usize];
        if GetLogicalProcessorInformationEx(RELATION_ALL, buf.as_mut_ptr(), &mut len) == 0 {
            return;
        }
        let mut off = 0usize;
        let limit = (len as usize).min(buf.len());
        let mut cores = 0usize;
        let mut l1 = 0u64;
        let mut l2 = 0u64;
        let mut l3 = 0u64;
        while off + 8 <= limit {
            let rel = u32::from_le_bytes(buf[off..off + 4].try_into().unwrap());
            let sz = u32::from_le_bytes(buf[off + 4..off + 8].try_into().unwrap()) as usize;
            if sz < 8 || off + sz > limit {
                break;
            }
            if rel == RELATION_PROCESSOR_CORE {
                cores += 1;
            } else if rel == RELATION_CACHE && sz >= 8 + 12 {
                // CACHE_RELATIONSHIP starts at off + 8:
                // byte 0: Level (1/2/3), byte 1: Associativity, u16 LineSize, u32 CacheSize (at +4)
                let level = buf[off + 8];
                let cache_bytes = u32::from_le_bytes(buf[off + 12..off + 16].try_into().unwrap()) as u64;
                match level {
                    1 => l1 += cache_bytes,
                    2 => l2 += cache_bytes,
                    3 => l3 += cache_bytes,
                    _ => {}
                }
            }
            off += sz;
        }
        if cores > 0 {
            info.physical_cores = cores;
        }
        info.l1_kb = (l1 / 1024) as u32;
        info.l2_kb = (l2 / 1024) as u32;
        info.l3_kb = (l3 / 1024) as u32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cpu_identity_populates_real_fields() {
        let id = cpu_identity();
        assert!(!id.name.is_empty(), "CPU name should be detected");
        assert!(id.logical_cores >= 1);
        assert!(id.physical_cores >= 1);
        assert!(!id.vendor.is_empty());
    }
}
