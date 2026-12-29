//! Lenovo EnergyDrv (\\.\EnergyDrv) IOCTL controls: battery charge mode, USB, geek overlay.
use crate::ffi::*;

const IOCTL_CHARGE_MODE: u32 = 0x8310_20F8;
const IOCTL_ENERGY_SETTINGS: u32 = 0x8310_20E8;
const IOCTL_FULLSPEED: u32 = 0x8310_213C;
const FS_ENABLE: u32 = 0x001F_100B;
const FS_DISABLE: u32 = 0x000F_100B;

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

    pub fn set_charge_mode(&self, mode: &str) -> Result<(), String> {
        let cmds: &[u32] = match mode {
            "conservation" => &[0x08, 0x03],
            "normal" => &[0x05, 0x08],
            "rapid" => &[0x05, 0x07],
            _ => return Err(format!("未知充电模式: {mode}")),
        };
        for c in cmds { self.call(IOCTL_CHARGE_MODE, *c)?; }
        // confirm
        for _ in 0..10 {
            if self.charge_mode()? == mode { return Ok(()); }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        Err("充电模式写入后未确认".into())
    }

    pub fn set_geek_overlay(&self, enable: bool) -> Result<(), String> {
        self.call(IOCTL_FULLSPEED, if enable { FS_ENABLE } else { FS_DISABLE })?;
        Ok(())
    }

    /// Read the full-speed overlay state (same read command shape as the
    /// other settings IOCTLs). None when the driver rejects the read.
    pub fn geek_overlay(&self) -> Option<bool> {
        let s = self.call(IOCTL_FULLSPEED, 0xFF).ok()?;
        // enable writes 0x001F100B, disable 0x000F100B; bit 0x10 distinguishes
        Some(s & 0x0010_0000 != 0)
    }

    pub fn usb_mode(&self) -> Result<&'static str, String> {
        let s = self.call(IOCTL_ENERGY_SETTINGS, 0x02)?.swap_bytes();
        Ok(if s & 0x8000_0000 == 0 { "off" } else if s & 0x0080_0000 != 0 { "always" } else { "sleep" })
    }

    pub fn set_usb_mode(&self, mode: &str) -> Result<(), String> {
        let cmds: &[u32] = match mode {
            "off" => &[0x0B, 0x12],
            "sleep" => &[0x0A, 0x12],
            "always" => &[0x0A, 0x13],
            _ => return Err(format!("未知 USB 模式: {mode}")),
        };
        // every IOCTL checked, then read back to confirm — same pattern as
        // set_charge_mode (#9-2)
        for c in cmds { self.call(IOCTL_ENERGY_SETTINGS, *c)?; }
        for _ in 0..10 {
            if self.usb_mode()? == mode { return Ok(()); }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        Err("USB 模式写入后未确认".into())
    }
}

impl Drop for Energy {
    fn drop(&mut self) { unsafe { CloseHandle(self.0); } }
}