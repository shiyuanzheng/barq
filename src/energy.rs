//! Lenovo EnergyDrv (\\.\EnergyDrv) IOCTL controls for ACPI VPC2004:
//! battery charge mode (GBMD/SBMC), USB always-on & FnLock (HALS/SALS),
//! geek full-speed overlay, and read-only VPC/KBLR diagnostics.
use crate::ffi::*;

#[allow(dead_code)]
pub const IOCTL_CONTROL: u32 = 0x8310_20C0;
pub const IOCTL_INFO: u32 = 0x8310_20C4;
pub const IOCTL_ENERGY_SETTINGS: u32 = 0x8310_20E8; // AlsControl (HALS / SALS)
pub const IOCTL_CHARGE_MODE: u32 = 0x8310_20F8; // GBMD / SBMC
pub const IOCTL_FULLSPEED: u32 = 0x8310_213C;
pub const IOCTL_KBLC_CONTROL: u32 = 0x8310_2144;
#[allow(dead_code)]
pub const IOCTL_KBLR: u32 = 0x8310_2154;
#[allow(dead_code)]
pub const IOCTL_KBLA: u32 = 0x8310_2158;

const FS_ENABLE: u32 = 0x001F_100B;
const FS_DISABLE: u32 = 0x000F_100B;

/// HALS raw bit 10 = FnLock state (confirmed on ACPI VPC2004).
const HALS_FNLOCK_BIT: u32 = 1 << 10;
/// SALS command codes for FnLock (0x0E = on, 0x0F = off).
const SALS_FNLOCK_ON: u32 = 0x0E;
const SALS_FNLOCK_OFF: u32 = 0x0F;

pub struct Energy(HANDLE);

impl Energy {
    pub fn open() -> Result<Self, String> {
        let h = unsafe {
            CreateFileW(
                wide("\\\\.\\EnergyDrv").as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                std::ptr::null_mut(),
                OPEN_EXISTING,
                0x80,
                std::ptr::null_mut(),
            )
        };
        if h == INVALID_HANDLE_VALUE || h.is_null() {
            return Err(format!("EnergyDrv 不可用 (err={}). 需管理员且已装联想电源驱动。", last_err()));
        }
        Ok(Energy(h))
    }

    pub fn call(&self, ioctl: u32, input: u32) -> Result<u32, String> {
        let mut inp = input;
        let mut out: u32 = 0;
        let mut ret: u32 = 0;
        let ok = unsafe {
            DeviceIoControl(
                self.0, ioctl,
                &mut inp as *mut u32 as *mut _, 4,
                &mut out as *mut u32 as *mut _, 4,
                &mut ret, std::ptr::null_mut(),
            )
        };
        if ok == 0 { return Err(format!("IOCTL 0x{ioctl:08X} 失败 err={}", last_err())); }
        Ok(out)
    }

    pub fn charge_mode(&self) -> Result<&'static str, String> {
        let s = self.call(IOCTL_CHARGE_MODE, 0xFF)?;
        Ok(if s & 0x20 != 0 { "conservation" } else if s & 0x04 != 0 { "rapid" } else { "normal" })
    }

    fn charge_cmds(mode: &str) -> Result<&'static [u32], String> {
        match mode {
            "conservation" => Ok(&[0x08, 0x03]),
            "normal" => Ok(&[0x05, 0x08]),
            "rapid" => Ok(&[0x05, 0x07]),
            _ => Err(format!("未知充电模式: {mode}")),
        }
    }

    pub fn set_charge_mode(&self, mode: &str) -> Result<(), String> {
        let cmds = Self::charge_cmds(mode)?;
        let prev = self.charge_mode().ok();
        for c in cmds { self.call(IOCTL_CHARGE_MODE, *c)?; }
        for _ in 0..10 {
            if self.charge_mode()? == mode { return Ok(()); }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        // Roll back to previous verified mode if read-back failed.
        if let Some(p) = prev {
            if let Ok(rcmds) = Self::charge_cmds(p) {
                for c in rcmds { let _ = self.call(IOCTL_CHARGE_MODE, *c); }
            }
        }
        Err("充电模式写入后回读未确认（已尝试恢复原状态）".into())
    }

    pub fn set_geek_overlay(&self, enable: bool) -> Result<(), String> {
        self.call(IOCTL_FULLSPEED, if enable { FS_ENABLE } else { FS_DISABLE })?;
        Ok(())
    }

    /// Raw HALS register word from AlsControl (`0x8310_20E8`, input `0x02`).
    pub fn hals_raw(&self) -> Result<u32, String> {
        self.call(IOCTL_ENERGY_SETTINGS, 0x02)
    }

    pub fn usb_mode(&self) -> Result<&'static str, String> {
        let s = self.hals_raw()?.swap_bytes();
        Ok(decode_usb_mode_swapped(s))
    }

    fn usb_cmds(mode: &str) -> Result<&'static [u32], String> {
        match mode {
            "off" => Ok(&[0x0B, 0x12]),
            "sleep" => Ok(&[0x0A, 0x12]),
            "always" => Ok(&[0x0A, 0x13]),
            _ => Err(format!("未知 USB 模式: {mode}")),
        }
    }

    pub fn set_usb_mode(&self, mode: &str) -> Result<(), String> {
        let cmds = Self::usb_cmds(mode)?;
        let prev = self.usb_mode().ok();
        for c in cmds { self.call(IOCTL_ENERGY_SETTINGS, *c)?; }
        for _ in 0..10 {
            if self.usb_mode()? == mode { return Ok(()); }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if let Some(p) = prev {
            if let Ok(rcmds) = Self::usb_cmds(p) {
                for c in rcmds { let _ = self.call(IOCTL_ENERGY_SETTINGS, *c); }
            }
        }
        Err("USB 模式写入后回读未确认（已尝试恢复原状态）".into())
    }

    /// Read FnLock state from ACPI VPC2004 HALS bit 10.
    pub fn fn_lock(&self) -> Result<bool, String> {
        Ok(decode_fn_lock_raw(self.hals_raw()?))
    }

    /// Toggle FnLock via SALS (0x0E = on, 0x0F = off) with read-back verification
    /// and automatic rollback to the previous state on mismatch.
    pub fn set_fn_lock(&self, enable: bool) -> Result<(), String> {
        let prev = self.fn_lock()?;
        self.call(IOCTL_ENERGY_SETTINGS, if enable { SALS_FNLOCK_ON } else { SALS_FNLOCK_OFF })?;
        for _ in 0..10 {
            if self.fn_lock()? == enable {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        let _ = self.call(IOCTL_ENERGY_SETTINGS, if prev { SALS_FNLOCK_ON } else { SALS_FNLOCK_OFF });
        Err("FnLock 写入后回读不一致（已尝试恢复原状态）".into())
    }

    /// Read keyboard backlight level via verified `KBLC` (`0x8310_2144`) protocol.
    /// Returns `"off"`, `"low"`, `"high"`, or `"auto"`.
    pub fn kbd_backlight(&self) -> Result<&'static str, String> {
        let cap = self.call(IOCTL_KBLC_CONTROL, 0x01)?;
        let kbd_type = decode_kblc_cap(cap)
            .filter(|&t| (1..=3).contains(&t))
            .ok_or_else(|| format!("本机 KBLC 能力字不支持背光控制 (0x{cap:08X})"))?;
        let st = self.call(IOCTL_KBLC_CONTROL, (kbd_type << 4) | 0x02)?;
        let (_, lv) = decode_kblc_status(st)
            .ok_or_else(|| format!("KBLC 状态字无效 (0x{st:08X})"))?;
        Ok(kblc_level_name(lv))
    }

    /// Set keyboard backlight (`"off"` / `"low"` / `"high"`) via `KBLC` (`0x8310_2144`),
    /// with read-back verification and automatic rollback to the previous level on mismatch.
    pub fn set_kbd_backlight(&self, mode: &str) -> Result<(), String> {
        let level: u32 = match mode {
            "off" => 0,
            "low" => 1,
            "high" => 2,
            _ => return Err(format!("未知键盘背光档位: {mode}")),
        };
        let cap = self.call(IOCTL_KBLC_CONTROL, 0x01)?;
        let kbd_type = decode_kblc_cap(cap)
            .filter(|&t| (2..=3).contains(&t))
            .ok_or_else(|| format!("本机 KBLC 不支持三档背光写入 (cap=0x{cap:08X})"))?;
        let prev = self.kbd_backlight().ok();
        let cmd = encode_kblc_set(kbd_type, level);
        self.call(IOCTL_KBLC_CONTROL, cmd)?;
        for _ in 0..10 {
            if self.kbd_backlight().ok() == Some(mode) {
                return Ok(());
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        if let Some(p) = prev {
            let prev_lv = match p { "off" => Some(0u32), "low" => Some(1), "high" => Some(2), _ => None };
            if let Some(lv) = prev_lv {
                let _ = self.call(IOCTL_KBLC_CONTROL, encode_kblc_set(kbd_type, lv));
            }
        }
        Err("键盘背光写入后回读不一致（已尝试恢复原状态）".into())
    }

    /// Strictly read-only diagnostic dump of confirmed VPC2004 query IOCTLs.
    /// Sends zero write commands and zero unknown function codes.
    pub fn probe_vpc_readonly(&self) -> Vec<(String, String)> {
        let mut rows = Vec::new();
        rows.push((
            "Info (0x831020C4, in=0)".into(),
            match self.call(IOCTL_INFO, 0) {
                Ok(v) => format!("0x{v:08X}"),
                Err(e) => e,
            },
        ));
        match self.hals_raw() {
            Ok(raw) => {
                let swapped = raw.swap_bytes();
                let fn_lock = decode_fn_lock_raw(raw);
                let usb = decode_usb_mode_swapped(swapped);
                let legacy_kbl_bit5 = (raw & (1 << 5)) != 0;
                rows.push((
                    "HALS (0x831020E8, in=0x02)".into(),
                    format!(
                        "raw=0x{raw:08X} swapped=0x{swapped:08X} | FnLock(b10)={fn_lock} | LegacyKbl(b5)={legacy_kbl_bit5} | USB={usb} | b16={} b17={}",
                        (raw & (1 << 16)) != 0,
                        (raw & (1 << 17)) != 0,
                    ),
                ));
            }
            Err(e) => rows.push(("HALS (0x831020E8, in=0x02)".into(), e)),
        }
        rows.push((
            "GBMD (0x831020F8, in=0xFF)".into(),
            match self.call(IOCTL_CHARGE_MODE, 0xFF) {
                Ok(v) => format!("0x{v:08X} | charge={}", self.charge_mode().unwrap_or("?")),
                Err(e) => e,
            },
        ));
        match self.call(IOCTL_KBLC_CONTROL, 0x01) {
            Ok(cap) => {
                let kbd_type = decode_kblc_cap(cap);
                rows.push((
                    "KBLC cap (0x83102144, 0x01)".into(),
                    format!("0x{cap:08X} | kbd_type={kbd_type:?}"),
                ));
                if let Some(t) = kbd_type.filter(|&t| (1..=3).contains(&t)) {
                    let cmd = (t << 4) | 0x02;
                    let label = format!("KBLC stat (0x83102144, 0x{cmd:02X})");
                    match self.call(IOCTL_KBLC_CONTROL, cmd) {
                        Ok(st) => {
                            let decoded = decode_kblc_status(st);
                            rows.push((
                                label,
                                match decoded {
                                    Some((ctrl, lv)) => format!("0x{st:08X} | controllable={ctrl} | level={lv} ({})", kblc_level_name(lv)),
                                    None => format!("0x{st:08X} | decode=failed"),
                                },
                            ));
                        }
                        Err(e) => rows.push((label, e)),
                    }
                }
            }
            Err(e) => rows.push(("KBLC cap (0x83102144, 0x01)".into(), e)),
        }
        rows
    }
}

fn decode_fn_lock_raw(raw: u32) -> bool {
    (raw & HALS_FNLOCK_BIT) != 0
}

fn decode_usb_mode_swapped(swapped: u32) -> &'static str {
    if swapped & 0x8000_0000 == 0 {
        "off"
    } else if swapped & 0x0080_0000 != 0 {
        "always"
    } else {
        "sleep"
    }
}

/// Decode `KBLC` capability word (`IOCTL_KBLC_CONTROL`, in=`0x01`):
/// bit 0 = success, bits 1.. = keyboard backlight type (1=on/off, 2=2-level, 3=2-level+auto).
fn decode_kblc_cap(cap: u32) -> Option<u32> {
    if (cap & 1) == 1 {
        Some(cap >> 1)
    } else {
        None
    }
}

/// Decode `KBLC` status word (`IOCTL_KBLC_CONTROL`, in=`(kbd_type << 4) | 0x02`):
/// bit 0 = success; `(status >> 1) & 0x8000` = controllable; `(status >> 1) & 0x7FFF` = level.
fn decode_kblc_status(status: u32) -> Option<(bool, u32)> {
    if (status & 1) != 1 {
        return None;
    }
    let val = status >> 1;
    Some(((val & 0x8000) != 0, val & 0x7FFF))
}

fn kblc_level_name(level: u32) -> &'static str {
    match level {
        0 => "off",
        1 => "low",
        2 => "high",
        3 => "auto",
        _ => "unknown",
    }
}

fn encode_kblc_set(kbd_type: u32, level: u32) -> u32 {
    (level << 16) | (kbd_type << 4) | 0x03
}

impl Drop for Energy {
    fn drop(&mut self) { unsafe { CloseHandle(self.0); } }
}

#[cfg(test)]
mod tests {
    use super::{
        decode_fn_lock_raw, decode_kblc_cap, decode_kblc_status, decode_usb_mode_swapped,
        encode_kblc_set, HALS_FNLOCK_BIT,
    };

    #[test]
    fn hals_bit10_fnlock_and_usb_bits_are_consistent() {
        assert_eq!(HALS_FNLOCK_BIT, 0x0000_0400);
        assert!(decode_fn_lock_raw(0x0000_0400));
        assert!(!decode_fn_lock_raw(0x0000_0080));
        // Native bit 7 (0x80) -> swapped 0x8000_0000 (USB on); native bit 15 (0x8000) -> swapped 0x0080_0000 (always).
        assert_eq!(decode_usb_mode_swapped(0x0000_0000u32.swap_bytes()), "off");
        assert_eq!(decode_usb_mode_swapped(0x0000_0080u32.swap_bytes()), "sleep");
        assert_eq!(decode_usb_mode_swapped(0x0000_8080u32.swap_bytes()), "always");
    }

    #[test]
    fn kblc_cap_and_status_decode_matches_protocol() {
        assert_eq!(decode_kblc_cap(0x0000_0005), Some(2));
        assert_eq!(decode_kblc_cap(0x0000_0007), Some(3));
        assert_eq!(decode_kblc_cap(0x0000_0000), None);
        assert_eq!(decode_kblc_status(0x0000_0001), Some((false, 0)));
        assert_eq!(decode_kblc_status(0x0000_0005), Some((false, 2)));
        assert_eq!(decode_kblc_status(0x0001_0003), Some((true, 1)));
        assert_eq!(decode_kblc_status(0x0001_0002), None);
        assert_eq!(encode_kblc_set(2, 0), 0x00023);
        assert_eq!(encode_kblc_set(2, 1), 0x10023);
        assert_eq!(encode_kblc_set(2, 2), 0x20023);
        assert_eq!(encode_kblc_set(3, 2), 0x20033);
    }
}
