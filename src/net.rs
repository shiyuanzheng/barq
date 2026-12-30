//! Network diagnostics (6 PCManager-style checks + auto-repair status), repair, speed test, auto-recovery monitor.
use std::ffi::c_void;
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use crate::ffi::{
    GetBestRoute, GetTickCount64, IcmpCloseHandle, IcmpCreateFile, IcmpSendEcho,
    ICMP_ECHO_REPLY, INVALID_HANDLE_VALUE, MIB_IPFORWARDROW,
};

static MONITOR_ON: AtomicBool = AtomicBool::new(false);
static REPAIR_COUNT: AtomicU64 = AtomicU64::new(0);
static LAST_REPAIR: AtomicU64 = AtomicU64::new(0);
/// Raised when auto repair gave up after repeated failures; surfaced as
/// diag() row 7 via monitor_notice() (kept private per coordinator decision).
static REPAIR_STALLED: AtomicBool = AtomicBool::new(false);

/// Dual public probes: only when BOTH fail is the internet considered down.
const PUBLIC_PROBES: [&str; 2] = ["223.5.5.5", "114.114.114.114"];

fn cmd(prog: &str, args: &[&str]) -> Result<std::process::Output, String> {
    use std::os::windows::process::CommandExt;
    Command::new(prog).args(args).creation_flags(0x0800_0000).output()
        .map_err(|e| format!("{prog}: {e}"))
}

fn cmd_ok(prog: &str, args: &[&str]) -> bool {
    cmd(prog, args).map(|o| o.status.success()).unwrap_or(false)
}

pub fn speedtest(url: &str) -> Result<f64, String> {
    let out = Command::new("curl")
        .args(["-s", "-o", "NUL", "-w", "%{speed_download}", "--max-time", "30", url])
        .output().map_err(|e| format!("无法启动 curl: {e}"))?;
    if !out.status.success() {
        return Err(format!("curl 退出码 {}，测速失败", out.status.code().unwrap_or(-1)));
    }
    let s = String::from_utf8_lossy(&out.stdout);
    let bps: f64 = s.trim().parse().map_err(|_| format!("curl 输出异常: {s}"))?;
    if !(bps > 0.0) {
        return Err("下载速率为 0，测速失败".into());
    }
    Ok(bps / 1_000_000.0 * 8.0)
}

fn ipv4_to_u32(s: &str) -> Option<u32> {
    let parts: Vec<&str> = s.split('.').collect();
    if parts.len() != 4 { return None; }
    let mut o = [0u32; 4];
    for (i, p) in parts.iter().enumerate() {
        o[i] = p.trim().parse().ok()?;
        if o[i] > 255 { return None; }
    }
    Some(o[0] | o[1] << 8 | o[2] << 16 | o[3] << 24)
}

fn is_intranet_ipv4(ip: &str) -> bool {
    let Some(v) = ipv4_to_u32(ip) else { return false };
    let a = v & 0xFF;        // first octet (network byte order: low byte first)
    let b = (v >> 8) & 0xFF; // second octet
    a == 10
        || a == 127
        || (a == 192 && b == 168)
        || (a == 172 && (16..=31).contains(&b))
        || (a == 100 && (64..=127).contains(&b)) // RFC 6598 CGNAT (Tailscale)
}

/// In-process ICMP echo (IcmpSendEcho) — replaces the ping.exe subprocess the
/// monitor spawned every 30s (perf #8-3). `host` must be dotted IPv4, which is
/// what every caller passes (gateway / probe IPs).
pub fn ping(host: &str) -> bool {
    let Some(addr) = ipv4_to_u32(host) else { return false };
    const PAYLOAD: u16 = 8;
    let payload = [0u8; PAYLOAD as usize];
    // u64-typed buffer keeps the ICMP_ECHO_REPLY cast aligned
    let bytes = std::mem::size_of::<ICMP_ECHO_REPLY>() + PAYLOAD as usize + 64;
    let mut buf = vec![0u64; (bytes + 7) / 8];
    unsafe {
        let h = IcmpCreateFile();
        if h == INVALID_HANDLE_VALUE || h.is_null() { return false; }
        let n = IcmpSendEcho(
            h, addr,
            payload.as_ptr() as *const c_void, PAYLOAD,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut c_void, (buf.len() * 8) as u32,
            1500,
        );
        let ok = n > 0 && (*(buf.as_ptr() as *const ICMP_ECHO_REPLY)).Status == 0;
        IcmpCloseHandle(h);
        ok
    }
}

/// Default gateway via GetBestRoute — locale-independent, no PowerShell and no
/// GBK ipconfig parsing (#9-16, perf #8-11). IPs are in network byte order.
fn gateway() -> Option<String> {
    let mut row: MIB_IPFORWARDROW = unsafe { std::mem::zeroed() };
    if unsafe { GetBestRoute(0, 0, &mut row) } != 0 { return None; }
    let n = row.dwNextHop;
    if n == 0 { return None; } // on-link default (VPN/hotspot): no gateway to ping
    Some(format!("{}.{}.{}.{}", n & 0xFF, (n >> 8) & 0xFF, (n >> 16) & 0xFF, (n >> 24) & 0xFF))
}

/// One diagnostic check: (name, detail, ok)
pub fn diag() -> Vec<(&'static str, String, bool)> {
    let mut res = Vec::new();

    // 1. network hardware: any Up physical adapter
    let ps = "Get-NetAdapter | Where-Object {$_.Status -eq 'Up' -and $_.Virtual -eq $false} | Select-Object -First 1 -ExpandProperty Name";
    let name = cmd("powershell", &["-NoProfile", "-Command", ps])
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default();
    let hw_ok = !name.is_empty();
    res.push(("网络硬件", if hw_ok { format!("{name} 正常") } else { "未发现在线物理网卡".into() }, hw_ok));

    // 2. router: ping gateway
    let gw = gateway();
    let (r_detail, r_ok) = match &gw {
        Some(g) => { let ok = ping(g); (format!("网关 {g} {}", if ok { "可达" } else { "不可达" }), ok) }
        None => ("未获取到默认网关".to_string(), false),
    };
    res.push(("路由器", r_detail, r_ok));

    // 3. IP address: not APIPA / missing
    let text = cmd("ipconfig", &[])
        .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
        .unwrap_or_default();
    let has_v4 = text.lines().any(|l| l.contains("IPv4") && l.contains(':'));
    let apipa = text.contains("169.254.");
    let ip_ok = has_v4 && !apipa;
    res.push(("IP地址", if ip_ok { "IPv4 地址正常".into() } else if apipa { "IP 为 169.254.x（DHCP 失败）".into() } else { "未获取到 IPv4 地址".into() }, ip_ok));

    // 4. hosts safety: only public-IP mappings are suspicious; normal intranet
    //    mappings (10.x / 192.168.x / 172.16-31.x / 100.64-127.x RFC 6598) are excluded (#9-21, P1-7)
    let hosts = std::fs::read_to_string(r"C:\Windows\System32\drivers\etc\hosts").unwrap_or_default();
    let suspicious = hosts.lines().filter(|l| {
        let t = l.trim();
        if t.is_empty() || t.starts_with('#') { return false; }
        let ip = t.split_whitespace().next().unwrap_or("");
        if ip.starts_with("127.") || ip == "::1" || ip == "0.0.0.0" { return false; }
        if is_intranet_ipv4(ip) { return false; }
        if ip.starts_with("fe80:") || ip.starts_with("fc") || ip.starts_with("fd") { return false; }
        true
    }).count();
    res.push(("本地配置安全", if suspicious == 0 { "hosts 文件未见异常".into() } else { format!("hosts 有 {suspicious} 条可疑映射") }, suspicious == 0));

    // 5. proxy
    let proxy = proxy_enabled();
    res.push(("网络代理", if proxy { "已配置系统代理（如非本人设置请检查）".into() } else { "未启用系统代理".into() }, !proxy));

    // 6. internet reachability
    let net_ok = PUBLIC_PROBES.iter().any(|ip| ping(ip));
    res.push(("上网流畅度", if net_ok { "外网连通正常".into() } else { "无法访问外网".into() }, net_ok));

    // 7. auto-repair status: existing UI channel for the manual-intervention
    //    hint when auto repair gave up (#9-3c)
    let (detail, ok) = if REPAIR_STALLED.load(Ordering::Relaxed) {
        (monitor_notice().to_string(), false)
    } else if monitor_on() {
        ("自动断网监测运行中".into(), true)
    } else {
        ("自动断网监测未开启".into(), true)
    };
    res.push(("自动修复", detail, ok));
    res
}

fn proxy_enabled() -> bool {
    cmd("reg", &["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings", "/v", "ProxyEnable"])
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("0x1"))
        .unwrap_or(false)
}

/// Lightweight repair (safe anytime, used by auto monitor).
pub fn light_repair() -> bool {
    let a = cmd_ok("ipconfig", &["/flushdns"]);
    let b = cmd_ok("ipconfig", &["/renew"]);
    a && b
}

/// Full repair incl. winsock/ip reset (manual button; needs reboot afterwards).
pub fn repair() -> Vec<(&'static str, bool)> {
    vec![
        ("刷新 DNS 缓存", cmd_ok("ipconfig", &["/flushdns"])),
        ("重新获取 IP", cmd_ok("ipconfig", &["/renew"])),
        ("重置 Winsock", cmd_ok("netsh", &["winsock", "reset"])),
        ("重置 TCP/IP", cmd_ok("netsh", &["int", "ip", "reset"])),
    ]
}

pub fn repair_count() -> u64 { REPAIR_COUNT.load(Ordering::Relaxed) }
pub fn set_repair_count(n: u64) { REPAIR_COUNT.store(n, Ordering::Relaxed); }
pub fn monitor_on() -> bool { MONITOR_ON.load(Ordering::Relaxed) }

/// Manual-intervention hint when auto repair gave up after repeated failures
/// (#9-3c), rendered as the 7th diag() row.
fn monitor_notice() -> &'static str {
    if REPAIR_STALLED.load(Ordering::Relaxed) {
        "自动断网修复连续失败，请手动执行「网络修复」（非管理员可能被拒绝）"
    } else {
        ""
    }
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

fn boot_age_secs() -> u64 { unsafe { GetTickCount64() / 1000 } }

/// Start background monitor thread (idempotent). Connectivity is evaluated
/// every 30s; a repair fires only for a sustained, fixable outage (#9-3):
/// - boot/wake grace: nothing in the first minutes after boot, and the first
///   round after a suspension gap (system sleep) is skipped;
/// - only "gateway reachable but public unreachable" is repaired — gateway
///   unreachable means a local link drop the OS is already handling;
/// - both public probes must fail (single-point jitter ignored) for 3
///   consecutive rounds before /renew;
/// - after 3 consecutive failed repairs it stops retrying and raises the
///   manual hint instead of spinning forever (e.g. non-admin /renew denial).
pub fn start_monitor(enabled: bool) {
    MONITOR_ON.store(enabled, Ordering::Relaxed);
    if !enabled { REPAIR_STALLED.store(false, Ordering::Relaxed); }
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| { std::thread::spawn(monitor_loop); });
}

fn monitor_loop() {
    let mut saw_tick = false;
    let mut last_tick = 0u64;
    let mut fail_streak: u32 = 0;
    let mut repair_fails: u32 = 0;
    loop {
        std::thread::sleep(Duration::from_secs(30));
        if !MONITOR_ON.load(Ordering::Relaxed) { fail_streak = 0; continue; }
        // monotonic gap detection (#31-N3): GetTickCount64 keeps counting
        // across suspend and ignores NTP clock steps; a gap far beyond the
        // 30s cadence = we were asleep — warm up instead of racing the reconnect
        let t = boot_age_secs();
        let gap = t.saturating_sub(last_tick);
        last_tick = t;
        if !saw_tick || gap > 120 { saw_tick = true; fail_streak = 0; continue; }
        // boot grace: never fight the OS right after boot
        if boot_age_secs() < 300 { continue; }

        // dual-point confirm: one flaky probe is not an outage
        let public_down = PUBLIC_PROBES.iter().all(|ip| !ping(ip));
        if !public_down {
            fail_streak = 0;
            repair_fails = 0;
            REPAIR_STALLED.store(false, Ordering::Relaxed);
            continue;
        }
        // fixable only when the gateway still answers; otherwise it is a local
        // link drop and repairing would fight the system's own recovery
        let Some(gw) = gateway() else { fail_streak = 0; continue; };
        if !ping(&gw) { fail_streak = 0; continue; }

        fail_streak += 1;
        if fail_streak < 3 { continue; }
        let now = now_secs();
        if now.saturating_sub(LAST_REPAIR.load(Ordering::Relaxed)) < 120 { continue; }
        LAST_REPAIR.store(now, Ordering::Relaxed);
        // stop the spin after repeated failed repairs (non-admin /renew etc.)
        if repair_fails >= 3 { continue; }
        let ran = light_repair();
        if ran { std::thread::sleep(Duration::from_secs(8)); }
        if PUBLIC_PROBES.iter().any(|ip| ping(ip)) {
            repair_fails = 0;
            REPAIR_STALLED.store(false, Ordering::Relaxed);
            REPAIR_COUNT.fetch_add(1, Ordering::Relaxed);
            crate::settings::set_u64("net_repair_count", REPAIR_COUNT.load(Ordering::Relaxed));
        } else {
            repair_fails += 1;
            if repair_fails >= 3 { REPAIR_STALLED.store(true, Ordering::Relaxed); }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::is_intranet_ipv4;

    #[test]
    fn intranet_and_cgnat_whitelist() {
        for ok in [
            "10.0.0.1",
            "127.0.0.1",
            "172.16.0.1",
            "172.31.255.254",
            "192.168.71.1",
            "100.64.0.0",
            "100.94.166.103",
            "100.112.230.116",
            "100.127.255.255",
        ] {
            assert!(is_intranet_ipv4(ok), "expected intranet/CGNAT for {ok}");
        }
        for bad in ["100.63.255.255", "100.128.0.0", "172.15.0.1", "172.32.0.1", "8.8.8.8", "1.1.1.1"] {
            assert!(!is_intranet_ipv4(bad), "expected public IP for {bad}");
        }
    }
}
