//! Network diagnostics (6 connectivity & security checks + auto-repair status), repair, speed test, auto-recovery monitor.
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

/// In-process ICMP echo returning RTT in milliseconds (IcmpSendEcho).
pub fn ping_rtt(host: &str) -> Option<u32> {
    let addr = ipv4_to_u32(host)?;
    const PAYLOAD: u16 = 8;
    let payload = [0u8; PAYLOAD as usize];
    // u64-typed buffer keeps the ICMP_ECHO_REPLY cast aligned
    let bytes = std::mem::size_of::<ICMP_ECHO_REPLY>() + PAYLOAD as usize + 64;
    let mut buf = vec![0u64; (bytes + 7) / 8];
    unsafe {
        let h = IcmpCreateFile();
        if h == INVALID_HANDLE_VALUE || h.is_null() { return None; }
        let n = IcmpSendEcho(
            h, addr,
            payload.as_ptr() as *const c_void, PAYLOAD,
            std::ptr::null_mut(),
            buf.as_mut_ptr() as *mut c_void, (buf.len() * 8) as u32,
            1500,
        );
        let rtt = if n > 0 {
            let rep = &*(buf.as_ptr() as *const ICMP_ECHO_REPLY);
            if rep.Status == 0 { Some(rep.RoundTripTime) } else { None }
        } else {
            None
        };
        IcmpCloseHandle(h);
        rtt
    }
}

/// In-process ICMP echo (IcmpSendEcho) — replaces the ping.exe subprocess the
/// monitor spawned every 30s (perf #8-3). `host` must be dotted IPv4, which is
/// what every caller passes (gateway / probe IPs).
pub fn ping(host: &str) -> bool {
    ping_rtt(host).is_some()
}

/// Live network topology snapshot for the Network page hero.
#[derive(Clone, Debug, Default)]
pub struct NetTopoInfo {
    pub ssid: Option<String>,
    pub signal_pct: Option<u8>,
    pub is_wifi: bool,
    pub gw_ip: Option<String>,
    pub gw_ms: Option<u32>,
    pub ext_ms: Option<u32>,
    pub gw_ok: bool,
    pub ext_ok: bool,
    pub probed: bool,
}

fn parse_wlan_info() -> (Option<String>, Option<u8>) {
    let Ok(out) = cmd("netsh", &["wlan", "show", "interfaces"]) else {
        return (None, None);
    };
    if !out.status.success() {
        return (None, None);
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut ssid: Option<String> = None;
    let mut sig: Option<u8> = None;
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        if let Some((k, v)) = line.split_once(':') {
            let key = k.trim();
            let val = v.trim();
            if ssid.is_none()
                && key.eq_ignore_ascii_case("SSID")
                && !val.is_empty()
            {
                ssid = Some(val.to_string());
            } else if sig.is_none()
                && (key.eq_ignore_ascii_case("Signal") || key.contains("信号"))
            {
                if let Some(num) = val.trim_end_matches('%').trim().parse::<u8>().ok() {
                    sig = Some(num.min(100));
                }
            }
        }
    }
    (ssid, sig)
}

fn probe_topo_now() -> NetTopoInfo {
    let (ssid, signal_pct) = parse_wlan_info();
    let is_wifi = ssid.is_some();
    let gw_ip = gateway();
    let gw_ms = gw_ip.as_deref().and_then(ping_rtt);
    let gw_ok = gw_ms.is_some();
    let ext_ms = PUBLIC_PROBES.iter().find_map(|ip| ping_rtt(ip));
    let ext_ok = ext_ms.is_some();
    NetTopoInfo {
        ssid,
        signal_pct,
        is_wifi,
        gw_ip,
        gw_ms,
        ext_ms,
        gw_ok,
        ext_ok,
        probed: true,
    }
}

/// Non-blocking cached topology snapshot (refreshes every 6s in background).
pub fn topo_snapshot() -> NetTopoInfo {
    use std::sync::{Mutex, OnceLock};
    use std::time::Instant;
    struct Cache {
        info: NetTopoInfo,
        updated_at: Option<Instant>,
        in_flight: bool,
    }
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let m = CACHE.get_or_init(|| {
        Mutex::new(Cache {
            info: NetTopoInfo::default(),
            updated_at: None,
            in_flight: false,
        })
    });
    let mut g = m.lock().unwrap_or_else(|e| e.into_inner());
    let stale = g
        .updated_at
        .map(|t| t.elapsed() >= Duration::from_secs(6))
        .unwrap_or(true);
    if stale && !g.in_flight {
        g.in_flight = true;
        std::thread::spawn(move || {
            let fresh = probe_topo_now();
            if let Some(cell) = CACHE.get() {
                let mut c = cell.lock().unwrap_or_else(|e| e.into_inner());
                c.info = fresh;
                c.updated_at = Some(Instant::now());
                c.in_flight = false;
            }
            crate::tray::wake_ui();
        });
    }
    g.info.clone()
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

/// Single diagnostic step (`0..=6`): `(name, detail, ok)`.
pub fn diag_step(step: usize) -> (&'static str, String, bool) {
    match step {
        // 0. network hardware: any Up physical adapter (native GetIfTable2, zero PowerShell)
        0 => {
            let name = crate::telemetry::net::first_up_physical_adapter().unwrap_or_default();
            let hw_ok = !name.is_empty();
            (
                "网络硬件",
                if hw_ok { format!("{name} 正常") } else { "未发现在线物理网卡".into() },
                hw_ok,
            )
        }
        // 1. router: ping gateway
        1 => {
            let gw = gateway();
            let (r_detail, r_ok) = match &gw {
                Some(g) => {
                    let ok = ping(g);
                    (format!("网关 {g} {}", if ok { "可达" } else { "不可达" }), ok)
                }
                None => ("未获取到默认网关".to_string(), false),
            };
            ("路由器", r_detail, r_ok)
        }
        // 2. IP address: not APIPA / missing
        2 => {
            let text = cmd("ipconfig", &[])
                .map(|o| String::from_utf8_lossy(&o.stdout).to_string())
                .unwrap_or_default();
            let has_v4 = text.lines().any(|l| l.contains("IPv4") && l.contains(':'));
            let apipa = text.contains("169.254.");
            let ip_ok = has_v4 && !apipa;
            (
                "IP地址",
                if ip_ok {
                    "IPv4 地址正常".into()
                } else if apipa {
                    "IP 为 169.254.x（DHCP 失败）".into()
                } else {
                    "未获取到 IPv4 地址".into()
                },
                ip_ok,
            )
        }
        // 3. hosts safety: only public-IP mappings are suspicious; normal intranet
        //    mappings (10.x / 192.168.x / 172.16-31.x / 100.64-127.x RFC 6598) are excluded (#9-21, P1-7)
        3 => {
            let hosts = std::fs::read_to_string(r"C:\Windows\System32\drivers\etc\hosts").unwrap_or_default();
            let suspicious = hosts
                .lines()
                .filter(|l| {
                    let t = l.trim();
                    if t.is_empty() || t.starts_with('#') {
                        return false;
                    }
                    let ip = t.split_whitespace().next().unwrap_or("");
                    if ip.starts_with("127.") || ip == "::1" || ip == "0.0.0.0" {
                        return false;
                    }
                    if is_intranet_ipv4(ip) {
                        return false;
                    }
                    if ip.starts_with("fe80:") || ip.starts_with("fc") || ip.starts_with("fd") {
                        return false;
                    }
                    true
                })
                .count();
            (
                "本地配置安全",
                if suspicious == 0 {
                    "hosts 文件未见异常".into()
                } else {
                    format!("hosts 有 {suspicious} 条可疑映射")
                },
                suspicious == 0,
            )
        }
        // 4. proxy & active TUN adapters
        4 => {
            let proxy = proxy_enabled();
            let tuns = crate::telemetry::net::active_tun_adapters();
            let tun_list = tuns.join("、");
            match (proxy, tuns.is_empty()) {
                (true, false) => (
                    "网络代理",
                    format!("已启用系统代理，且检测到 TUN 代理/VPN 网卡（{tun_list}）"),
                    false,
                ),
                (true, true) => (
                    "网络代理",
                    "已配置系统代理（如非本人设置请检查）".into(),
                    false,
                ),
                (false, false) => (
                    "网络代理",
                    format!("未启用系统代理，但检测到 TUN 代理/VPN 网卡（{tun_list}）运行中"),
                    false,
                ),
                (false, true) => ("网络代理", "未启用系统代理或 TUN 代理网卡".into(), true),
            }
        }
        // 5. internet reachability with real RTT
        5 => {
            let rtt = PUBLIC_PROBES.iter().find_map(|ip| ping_rtt(ip));
            match rtt {
                Some(ms) => ("上网流畅度", format!("外网连通正常（延迟 {ms} ms）"), true),
                None => ("上网流畅度", "无法访问外网（公共节点无响应）".into(), false),
            }
        }
        // 6. auto-repair status: existing UI channel for the manual-intervention
        //    hint when auto repair gave up (#9-3c)
        6 => {
            let (detail, ok) = if REPAIR_STALLED.load(Ordering::Relaxed) {
                (monitor_notice().to_string(), false)
            } else if monitor_on() {
                ("自动断网监测运行中".into(), true)
            } else {
                ("自动断网监测未开启".into(), true)
            };
            ("自动修复", detail, ok)
        }
        _ => ("未知项", "无效诊断步骤".into(), false),
    }
}

/// Full diagnostic check sequence: (name, detail, ok)
pub fn diag() -> Vec<(&'static str, String, bool)> {
    (0..=6).map(diag_step).collect()
}

fn proxy_enabled() -> bool {
    cmd("reg", &["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings", "/v", "ProxyEnable"])
        .map(|o| String::from_utf8_lossy(&o.stdout).contains("0x1"))
        .unwrap_or(false)
}

/// Lightweight repair (safe anytime, used by auto monitor).
/// Targets the active physical adapter when known so disconnected/virtual NICs
/// don't cause spurious non-zero exit codes from `ipconfig /renew`.
pub fn light_repair() -> bool {
    let a = cmd_ok("ipconfig", &["/flushdns"]);
    let b = match crate::telemetry::net::first_up_physical_adapter() {
        Some(alias) if !alias.is_empty() => cmd_ok("ipconfig", &["/renew", &alias]),
        _ => cmd_ok("ipconfig", &["/renew"]),
    };
    a || b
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

pub fn set_repair_count(n: u64) { REPAIR_COUNT.store(n, Ordering::Relaxed); }
pub fn monitor_on() -> bool { crate::settings::get_bool("net_monitor", true) }

/// Manual-intervention hint when auto repair gave up after repeated failures
/// (#9-3c), rendered as the 7th diag() row. Checks both in-process atomic and
/// persisted settings flag so the UI process sees daemon-side stalls.
fn monitor_notice() -> &'static str {
    if REPAIR_STALLED.load(Ordering::Relaxed)
        || crate::settings::get_bool("net_repair_stalled", false)
    {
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
    if !enabled {
        REPAIR_STALLED.store(false, Ordering::Relaxed);
        if crate::settings::get_bool("net_repair_stalled", false) {
            crate::settings::set_bool("net_repair_stalled", false);
        }
    }
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| { std::thread::spawn(monitor_loop); });
}

fn set_repair_stalled(stalled: bool) {
    let prev = REPAIR_STALLED.swap(stalled, Ordering::Relaxed);
    if prev != stalled || crate::settings::get_bool("net_repair_stalled", false) != stalled {
        crate::settings::set_bool("net_repair_stalled", stalled);
    }
}

fn monitor_loop() {
    let mut saw_tick = false;
    let mut last_tick = 0u64;
    let mut fail_streak: u32 = 0;
    let mut repair_fails: u32 = 0;
    loop {
        std::thread::sleep(Duration::from_secs(30));
        // Sync from settings.ini so toggles made in the UI process take effect
        // in the headless daemon without spawning a competing monitor thread.
        let enabled = crate::settings::get_bool("net_monitor", true);
        MONITOR_ON.store(enabled, Ordering::Relaxed);
        if !enabled {
            fail_streak = 0;
            repair_fails = 0;
            set_repair_stalled(false);
            continue;
        }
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
            set_repair_stalled(false);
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
        crate::events::log(
            crate::events::Level::Warn,
            "net",
            format!("公网连续 3 次不可达（网关 {gw} 可达），触发自动恢复"),
        );
        let _ = light_repair();
        std::thread::sleep(Duration::from_secs(8));
        if PUBLIC_PROBES.iter().any(|ip| ping(ip)) {
            repair_fails = 0;
            fail_streak = 0;
            set_repair_stalled(false);
            let count = REPAIR_COUNT.fetch_add(1, Ordering::Relaxed) + 1;
            crate::settings::set_u64("net_repair_count", count);
            crate::events::log(
                crate::events::Level::Ok,
                "net",
                format!("断网自动恢复成功（累计第 {count} 次）"),
            );
        } else {
            repair_fails += 1;
            if repair_fails >= 3 {
                set_repair_stalled(true);
                crate::events::log(
                    crate::events::Level::Err,
                    "net",
                    "断网自动恢复连续失败 3 次，已暂停重试，请手动执行「网络修复」",
                );
            } else {
                crate::events::log(
                    crate::events::Level::Warn,
                    "net",
                    format!("断网自动恢复未生效（第 {repair_fails}/3 次尝试）"),
                );
            }
        }
    }
}

// ---- Real multi-stage speedtest engine ----

#[derive(Clone, Copy)]
pub struct SpeedNode {
    pub id: &'static str,
    pub label: &'static str,
    pub city_isp: &'static str,
    pub host: &'static str,
    pub probe_path: &'static str,
    pub down_path: &'static str,
    pub up_path: Option<&'static str>,
    pub down_conns: usize,
    pub up_conns: usize,
}

pub const SPEED_NODES: [SpeedNode; 6] = [
    SpeedNode {
        id: "auto",
        label: "自动选优（国内高速节点）",
        city_isp: "自动匹配低延迟高速节点",
        host: "",
        probe_path: "",
        down_path: "",
        up_path: None,
        down_conns: 6,
        up_conns: 2,
    },
    SpeedNode {
        id: "aliyun",
        label: "阿里云镜像 CDN（国内）",
        city_isp: "阿里云 BGP · 多线高速",
        host: "mirrors.aliyun.com",
        probe_path: "/debian/ls-lR.gz",
        down_path: "/debian/ls-lR.gz",
        up_path: None,
        down_conns: 6,
        up_conns: 0,
    },
    SpeedNode {
        id: "tencent",
        label: "腾讯云镜像 CDN（国内）",
        city_isp: "腾讯云 BGP · 多线高速",
        host: "mirrors.cloud.tencent.com",
        probe_path: "/debian/ls-lR.gz",
        down_path: "/debian/ls-lR.gz",
        up_path: None,
        down_conns: 6,
        up_conns: 0,
    },
    SpeedNode {
        id: "huawei",
        label: "华为云镜像 CDN（国内）",
        city_isp: "华为云 BGP · 多线高速",
        host: "mirrors.huaweicloud.com",
        probe_path: "/debian/ls-lR.gz",
        down_path: "/debian/ls-lR.gz",
        up_path: None,
        down_conns: 6,
        up_conns: 0,
    },
    SpeedNode {
        id: "ustc",
        label: "中科大镜像（国内）",
        city_isp: "合肥 · 教育网/多线",
        host: "mirrors.ustc.edu.cn",
        probe_path: "/debian/ls-lR.gz",
        down_path: "/debian/ls-lR.gz",
        up_path: None,
        down_conns: 6,
        up_conns: 0,
    },
    SpeedNode {
        id: "cf_intl",
        label: "Cloudflare（国际备用）",
        city_isp: "Anycast · 国际节点",
        host: "speed.cloudflare.com",
        probe_path: "/__down?bytes=0",
        down_path: "/__down?bytes=50000000",
        up_path: Some("/__up"),
        down_conns: 6,
        up_conns: 2,
    },
];

/// Fallback upload endpoints when the fastest download node is a read-only mirror CDN.
const UPLOAD_FALLBACK_NODES: [(&str, &str, &str); 3] = [
    ("中科大上传节点", "test.ustc.edu.cn", "/backend/empty.php"),
    ("南京大学上传节点", "test.nju.edu.cn", "/backend/empty.php"),
    ("Cloudflare 上传节点", "speed.cloudflare.com", "/__up"),
];

const CURL_UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const MIN_VALID_DOWN_BYTES: u64 = 1024 * 1024; // >= 1 MB real payload required
const MIN_VALID_MBPS: f64 = 0.5;               // reject bogus 0.x Mbps throttled/error results

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SpeedPhase {
    #[default]
    Idle,
    Latency,
    Download,
    Upload,
    Done,
    Cancelled,
    Error,
}

#[derive(Clone, Debug)]
pub struct SpeedRecord {
    pub timestamp: String,
    pub node_label: String,
    pub down_mbps: Option<f64>,
    pub up_mbps: Option<f64>,
    pub latency_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct SpeedUpdate {
    pub phase: SpeedPhase,
    pub active_node: Option<String>,
    pub latency_ms: Option<f64>,
    pub jitter_ms: Option<f64>,
    pub down_mbps: Option<f64>,
    pub up_mbps: Option<f64>,
    /// Real-time 200ms throughput sample (Mbps) for the active phase curve.
    pub sample_mbps: Option<f64>,
    pub is_upload_sample: bool,
    pub note: Option<String>,
}

fn speed_history_path() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".into());
    std::path::Path::new(&base).join("Barq").join("speedtest_history.tsv")
}

pub fn load_speed_history() -> Vec<SpeedRecord> {
    let Ok(txt) = std::fs::read_to_string(speed_history_path()) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for line in txt.lines() {
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.len() < 6 {
            continue;
        }
        out.push(SpeedRecord {
            timestamp: parts[0].to_string(),
            node_label: parts[1].to_string(),
            down_mbps: parts[2].parse::<f64>().ok(),
            up_mbps: parts[3].parse::<f64>().ok(),
            latency_ms: parts[4].parse::<f64>().ok(),
            jitter_ms: parts[5].parse::<f64>().ok(),
        });
    }
    out
}

pub fn save_speed_history(records: &[SpeedRecord]) {
    let p = speed_history_path();
    if let Some(dir) = p.parent() {
        let _ = std::fs::create_dir_all(dir);
    }
    let mut buf = String::new();
    for r in records.iter().take(20) {
        let fmt = |v: Option<f64>| v.map(|x| format!("{x:.2}")).unwrap_or_default();
        buf.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\n",
            r.timestamp.replace('\t', " "),
            r.node_label.replace('\t', " "),
            fmt(r.down_mbps),
            fmt(r.up_mbps),
            fmt(r.latency_ms),
            fmt(r.jitter_ms),
        ));
    }
    let tmp = p.with_extension("tmp");
    if std::fs::write(&tmp, buf).is_ok() {
        let _ = std::fs::rename(&tmp, &p);
    }
}

/// Compute median and RFC 3550-style mean inter-sample jitter (ms) from raw
/// probe latencies, discarding the first cold handshake sample when >= 2 exist.
pub fn latency_stats(raw_ms: &[f64]) -> Option<(f64, f64)> {
    let valid: Vec<f64> = raw_ms.iter().copied().filter(|x| x.is_finite() && *x > 0.0).collect();
    if valid.is_empty() {
        return None;
    }
    let slice = if valid.len() >= 2 { &valid[1..] } else { &valid[..] };
    let mut sorted = slice.to_vec();
    sorted.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mid = sorted.len() / 2;
    let median = if sorted.len() % 2 == 1 {
        sorted[mid]
    } else {
        (sorted[mid - 1] + sorted[mid]) * 0.5
    };
    let jitter = if slice.len() >= 2 {
        let diffs: f64 = slice.windows(2).map(|w| (w[1] - w[0]).abs()).sum();
        diffs / (slice.len() - 1) as f64
    } else {
        0.0
    };
    Some((median, jitter))
}

/// Compute steady-state Mbps from cumulative byte counter delta over `elapsed_secs`.
pub fn steady_mbps(bytes: u64, elapsed_secs: f64) -> Option<f64> {
    if bytes == 0 || !elapsed_secs.is_finite() || elapsed_secs <= 0.05 {
        return None;
    }
    Some((bytes as f64 * 8.0) / (elapsed_secs * 1_000_000.0))
}

fn build_https(host: &str, path: &str) -> String {
    format!("https://{host}{path}")
}

fn measure_latency_stage(
    node: &SpeedNode,
    cancel: &AtomicBool,
) -> Result<(f64, f64), String> {
    use std::os::windows::process::CommandExt;
    let url = build_https(node.host, node.probe_path);
    let mut samples = Vec::with_capacity(5);
    let mut last_code: Option<i32> = None;
    for i in 0..5 {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消".into());
        }
        let mut cmd = Command::new("curl.exe");
        cmd.args([
            "-s",
            "-L",
            "--fail",
            "-A",
            CURL_UA,
            "-I",
            "-o",
            "NUL",
            "--connect-timeout",
            "3",
            "--max-time",
            "4",
            "-w",
            "%{time_connect} %{time_starttransfer}",
            &url,
        ])
        .creation_flags(0x0800_0000);
        if let Ok(out) = cmd.output() {
            if out.status.success() {
                let s = String::from_utf8_lossy(&out.stdout);
                let mut it = s.split_whitespace();
                let conn = it.next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                let ttfb = it.next().and_then(|v| v.parse::<f64>().ok()).unwrap_or(0.0);
                let chosen = if conn > 0.0 { conn * 1000.0 } else { ttfb * 1000.0 };
                if chosen > 0.0 && chosen < 10_000.0 {
                    samples.push(chosen);
                }
            } else {
                last_code = out.status.code();
                if i == 0 {
                    break;
                }
            }
        } else if i == 0 {
            break;
        }
    }
    latency_stats(&samples).ok_or_else(|| match last_code {
        Some(22) => format!("{} 探测路径返回 HTTP 错误", node.label),
        Some(28) => format!("{} 连接超时", node.label),
        Some(6) => format!("{} DNS 解析失败", node.label),
        _ => format!("{} 延迟探测不可达", node.label),
    })
}

/// Distinguish speedtest-node unreachability from local internet outage.
fn diagnose_speedtest_failure(
    node_label: &str,
    stage: &str,
    is_auto: bool,
    detail: &str,
) -> String {
    let domestic_ok = PUBLIC_PROBES.iter().any(|ip| ping(ip));
    if domestic_ok {
        if is_auto {
            if detail.is_empty() {
                "所有候选测速节点均不可用（本机国内网络正常，可能是节点限流或代理/防火墙拦截）".into()
            } else {
                format!("所有候选测速节点均不可用（本机国内网络正常）：{detail}")
            }
        } else if detail.is_empty() {
            format!("测速节点「{node_label}」{stage}不可达（本机国内网络正常，建议改用「自动选优」或切换其他节点）")
        } else {
            format!("测速节点「{node_label}」{stage}失败：{detail}（本机国内网络正常，建议改用「自动选优」）")
        }
    } else {
        "本机网络未连通外网（无法访问 223.5.5.5 / 114.114.114.114），请先执行网络诊断或检查路由器".into()
    }
}

fn measure_download_stage(
    node: &SpeedNode,
    cancel: &AtomicBool,
    on_sample: &mut impl FnMut(f64),
) -> Result<f64, String> {
    use std::io::Read;
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    use std::sync::Arc;

    let total_bytes = Arc::new(AtomicU64::new(0));
    let done_workers = Arc::new(AtomicU64::new(0));
    let stop_flag = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::with_capacity(node.down_conns);

    for _ in 0..node.down_conns {
        let url = build_https(node.host, node.down_path);
        let bytes = total_bytes.clone();
        let done = done_workers.clone();
        let stop = stop_flag.clone();
        handles.push(std::thread::spawn(move || {
            let mut empty_runs = 0u8;
            while !stop.load(Ordering::Relaxed) {
                let mut child = match Command::new("curl.exe")
                    .args([
                        "-L",
                        "--fail",
                        "--silent",
                        "-A",
                        CURL_UA,
                        "--connect-timeout",
                        "4",
                        "--max-time",
                        "10",
                        &url,
                    ])
                    .stdout(Stdio::piped())
                    .stderr(Stdio::null())
                    .creation_flags(0x0800_0000)
                    .spawn()
                {
                    Ok(c) => c,
                    Err(_) => break,
                };
                let mut run_bytes = 0u64;
                if let Some(mut out) = child.stdout.take() {
                    let mut buf = [0u8; 65536];
                    loop {
                        if stop.load(Ordering::Relaxed) {
                            let _ = child.kill();
                            break;
                        }
                        match out.read(&mut buf) {
                            Ok(0) => break,
                            Ok(n) => {
                                run_bytes += n as u64;
                                bytes.fetch_add(n as u64, Ordering::Relaxed);
                            }
                            Err(_) => break,
                        }
                    }
                }
                if stop.load(Ordering::Relaxed) {
                    let _ = child.kill();
                }
                let _ = child.wait();
                if run_bytes == 0 {
                    empty_runs += 1;
                    if empty_runs >= 2 {
                        break;
                    }
                } else {
                    empty_runs = 0;
                }
            }
            done.fetch_add(1, Ordering::Relaxed);
        }));
    }

    let start = std::time::Instant::now();
    let warmup = Duration::from_millis(2000);
    let max_dur = Duration::from_secs(10);
    let mut warmup_bytes: Option<(std::time::Instant, u64)> = None;
    let mut prev_t = start;
    let mut prev_b = 0u64;

    loop {
        std::thread::sleep(Duration::from_millis(200));
        let now = std::time::Instant::now();
        let b = total_bytes.load(Ordering::Relaxed);
        let dt = now.duration_since(prev_t).as_secs_f64();
        if dt >= 0.05 {
            let inst_mbps = ((b.saturating_sub(prev_b)) as f64 * 8.0) / (dt * 1_000_000.0);
            if inst_mbps > 0.0 || now.duration_since(start) >= warmup {
                on_sample(inst_mbps);
            }
            prev_t = now;
            prev_b = b;
        }
        if warmup_bytes.is_none() && now.duration_since(start) >= warmup {
            warmup_bytes = Some((now, b));
        }
        if cancel.load(Ordering::Relaxed) {
            stop_flag.store(true, Ordering::Relaxed);
            for h in handles {
                let _ = h.join();
            }
            return Err("已取消".into());
        }
        let finished = done_workers.load(Ordering::Relaxed) as usize >= node.down_conns;
        if finished || now.duration_since(start) >= max_dur {
            break;
        }
    }

    stop_flag.store(true, Ordering::Relaxed);
    let end_t = std::time::Instant::now();
    let end_b = total_bytes.load(Ordering::Relaxed);
    for h in handles {
        let _ = h.join();
    }

    if end_b < MIN_VALID_DOWN_BYTES {
        return Err(format!(
            "下载数据量过小（仅 {} KB），节点可能限流或返回异常页",
            end_b / 1024
        ));
    }
    let steady = if let Some((wt, wb)) = warmup_bytes {
        let delta = end_b.saturating_sub(wb);
        if delta >= MIN_VALID_DOWN_BYTES / 2 {
            steady_mbps(delta, end_t.duration_since(wt).as_secs_f64())
        } else {
            None
        }
    } else {
        None
    };
    let mbps = steady
        .or_else(|| steady_mbps(end_b, end_t.duration_since(start).as_secs_f64()))
        .ok_or_else(|| "下载测速未收到有效数据".to_string())?;
    if mbps < MIN_VALID_MBPS {
        return Err(format!("下载速率异常偏低（{mbps:.2} Mbps），已判为无效结果"));
    }
    Ok(mbps)
}

fn measure_upload_url(
    host: &str,
    up_path: &str,
    conns: usize,
    cancel: &AtomicBool,
    on_sample: &mut impl FnMut(f64),
) -> Result<Option<f64>, String> {
    use std::io::Write;
    use std::os::windows::process::CommandExt;
    use std::process::Stdio;
    use std::sync::Arc;

    if conns == 0 {
        return Ok(None);
    }

    let total_bytes = Arc::new(AtomicU64::new(0));
    let done_workers = Arc::new(AtomicU64::new(0));
    let stop_flag = Arc::new(AtomicBool::new(false));
    let mut handles = Vec::with_capacity(conns);

    for _ in 0..conns {
        let url = build_https(host, up_path);
        let bytes = total_bytes.clone();
        let done = done_workers.clone();
        let stop = stop_flag.clone();
        handles.push(std::thread::spawn(move || {
            let mut empty_runs = 0u8;
            while !stop.load(Ordering::Relaxed) {
                let mut child = match Command::new("curl.exe")
                    .args([
                        "-L",
                        "--fail",
                        "--silent",
                        "-A",
                        CURL_UA,
                        "-X",
                        "POST",
                        "-H",
                        "Content-Type: application/octet-stream",
                        "--data-binary",
                        "@-",
                        "-o",
                        "NUL",
                        "--connect-timeout",
                        "4",
                        "--max-time",
                        "9",
                        &url,
                    ])
                    .stdin(Stdio::piped())
                    .stdout(Stdio::null())
                    .stderr(Stdio::null())
                    .creation_flags(0x0800_0000)
                    .spawn()
                {
                    Ok(c) => c,
                    Err(_) => break,
                };
                let mut sent = 0usize;
                if let Some(mut stdin) = child.stdin.take() {
                    let chunk = [0x55u8; 65536];
                    let cap = 8 * 1024 * 1024;
                    while sent < cap && !stop.load(Ordering::Relaxed) {
                        match stdin.write(&chunk) {
                            Ok(0) | Err(_) => break,
                            Ok(n) => {
                                sent += n;
                                bytes.fetch_add(n as u64, Ordering::Relaxed);
                            }
                        }
                    }
                    drop(stdin);
                }
                if stop.load(Ordering::Relaxed) {
                    let _ = child.kill();
                }
                let ok = child.wait().map(|s| s.success()).unwrap_or(false);
                if !ok || sent < 65536 {
                    empty_runs += 1;
                    if empty_runs >= 2 {
                        break;
                    }
                } else {
                    empty_runs = 0;
                }
            }
            done.fetch_add(1, Ordering::Relaxed);
        }));
    }

    let start = std::time::Instant::now();
    let warmup = Duration::from_millis(1200);
    let max_dur = Duration::from_secs(7);
    let mut warmup_bytes: Option<(std::time::Instant, u64)> = None;
    let mut prev_t = start;
    let mut prev_b = 0u64;

    loop {
        std::thread::sleep(Duration::from_millis(200));
        let now = std::time::Instant::now();
        let b = total_bytes.load(Ordering::Relaxed);
        let dt = now.duration_since(prev_t).as_secs_f64();
        if dt >= 0.05 {
            let inst_mbps = ((b.saturating_sub(prev_b)) as f64 * 8.0) / (dt * 1_000_000.0);
            if inst_mbps > 0.0 || now.duration_since(start) >= warmup {
                on_sample(inst_mbps);
            }
            prev_t = now;
            prev_b = b;
        }
        if warmup_bytes.is_none() && now.duration_since(start) >= warmup {
            warmup_bytes = Some((now, b));
        }
        if cancel.load(Ordering::Relaxed) {
            stop_flag.store(true, Ordering::Relaxed);
            for h in handles {
                let _ = h.join();
            }
            return Err("已取消".into());
        }
        let finished = done_workers.load(Ordering::Relaxed) as usize >= conns;
        if finished || now.duration_since(start) >= max_dur {
            break;
        }
    }

    stop_flag.store(true, Ordering::Relaxed);
    let end_t = std::time::Instant::now();
    let end_b = total_bytes.load(Ordering::Relaxed);
    for h in handles {
        let _ = h.join();
    }

    if end_b < 256 * 1024 {
        return Ok(None);
    }
    let steady = if let Some((wt, wb)) = warmup_bytes {
        let delta = end_b.saturating_sub(wb);
        if delta >= 128 * 1024 {
            steady_mbps(delta, end_t.duration_since(wt).as_secs_f64())
        } else {
            None
        }
    } else {
        None
    };
    let mbps = steady
        .or_else(|| steady_mbps(end_b, end_t.duration_since(start).as_secs_f64()))
        .filter(|v| *v >= 0.2);
    Ok(mbps)
}

/// Run a real 3-stage speedtest (Latency/Jitter -> Multi-conn Download -> Upload)
/// with China-mainland-first auto-selection, failover, and explicit node-vs-local
/// failure diagnosis.
pub fn run_speedtest(
    node_idx: usize,
    cancel: &AtomicBool,
    mut on_update: impl FnMut(SpeedUpdate),
) -> Result<SpeedRecord, String> {
    let is_auto = node_idx == 0 || node_idx >= SPEED_NODES.len();
    let candidates: Vec<&SpeedNode> = if is_auto {
        SPEED_NODES.iter().skip(1).collect()
    } else {
        vec![&SPEED_NODES[node_idx]]
    };

    let mut chosen: Option<(&SpeedNode, f64, f64, f64)> = None;
    let mut node_errors: Vec<String> = Vec::new();
    for cand in &candidates {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消".into());
        }
        on_update(SpeedUpdate {
            phase: SpeedPhase::Latency,
            active_node: Some(cand.label.to_string()),
            latency_ms: None,
            jitter_ms: None,
            down_mbps: None,
            up_mbps: None,
            sample_mbps: None,
            is_upload_sample: false,
            note: Some(format!("正在探测 {} 延迟与抖动…", cand.label)),
        });
        let (lat, jit) = match measure_latency_stage(cand, cancel) {
            Ok(v) => v,
            Err(e) if e == "已取消" => return Err(e),
            Err(e) => {
                if is_auto {
                    node_errors.push(e);
                    continue;
                }
                return Err(diagnose_speedtest_failure(cand.label, "延迟探测", false, &e));
            }
        };

        on_update(SpeedUpdate {
            phase: SpeedPhase::Download,
            active_node: Some(cand.label.to_string()),
            latency_ms: Some(lat),
            jitter_ms: Some(jit),
            down_mbps: None,
            up_mbps: None,
            sample_mbps: None,
            is_upload_sample: false,
            note: Some(format!(
                "{} · {} 并发下载测速中（前 1.5s 预热不计入均值）…",
                cand.label, cand.down_conns
            )),
        });
        match measure_download_stage(cand, cancel, &mut |sample| {
            on_update(SpeedUpdate {
                phase: SpeedPhase::Download,
                active_node: Some(cand.label.to_string()),
                latency_ms: Some(lat),
                jitter_ms: Some(jit),
                down_mbps: Some(sample),
                up_mbps: None,
                sample_mbps: Some(sample),
                is_upload_sample: false,
                note: None,
            });
        }) {
            Ok(down) => {
                chosen = Some((cand, lat, jit, down));
                break;
            }
            Err(e) if e == "已取消" => return Err(e),
            Err(e) => {
                if is_auto {
                    node_errors.push(format!("{}: {e}", cand.label));
                    continue;
                }
                return Err(diagnose_speedtest_failure(cand.label, "下载通道", false, &e));
            }
        }
    }

    let Some((node, lat, jit, down)) = chosen else {
        let summary = node_errors
            .into_iter()
            .take(3)
            .collect::<Vec<_>>()
            .join("；");
        return Err(diagnose_speedtest_failure("", "", is_auto, &summary));
    };

    let mut up: Option<f64> = None;
    let mut upload_targets: Vec<(&str, &str, &str, usize)> = Vec::new();
    if let Some(up_path) = node.up_path {
        if node.up_conns > 0 {
            upload_targets.push((node.label, node.host, up_path, node.up_conns));
        }
    }
    for (label, host, path) in UPLOAD_FALLBACK_NODES {
        if !upload_targets.iter().any(|(_, h, p, _)| *h == host && *p == path) {
            upload_targets.push((label, host, path, 2));
        }
    }

    for (up_label, up_host, up_path, up_conns) in upload_targets {
        if cancel.load(Ordering::Relaxed) {
            return Err("已取消".into());
        }
        on_update(SpeedUpdate {
            phase: SpeedPhase::Upload,
            active_node: Some(node.label.to_string()),
            latency_ms: Some(lat),
            jitter_ms: Some(jit),
            down_mbps: Some(down),
            up_mbps: None,
            sample_mbps: None,
            is_upload_sample: true,
            note: Some(format!("{up_label} · {up_conns} 并发上传测速中…")),
        });
        match measure_upload_url(up_host, up_path, up_conns, cancel, &mut |sample| {
            on_update(SpeedUpdate {
                phase: SpeedPhase::Upload,
                active_node: Some(node.label.to_string()),
                latency_ms: Some(lat),
                jitter_ms: Some(jit),
                down_mbps: Some(down),
                up_mbps: Some(sample),
                sample_mbps: Some(sample),
                is_upload_sample: true,
                note: None,
            });
        }) {
            Ok(Some(v)) => {
                up = Some(v);
                break;
            }
            Ok(None) => continue,
            Err(e) if e == "已取消" => return Err(e),
            Err(_) => continue,
        }
    }

    let ts = crate::events::fmt_time(now_secs());
    let rec = SpeedRecord {
        timestamp: ts,
        node_label: node.label.to_string(),
        down_mbps: Some(down),
        up_mbps: up,
        latency_ms: Some(lat),
        jitter_ms: Some(jit),
    };
    on_update(SpeedUpdate {
        phase: SpeedPhase::Done,
        active_node: Some(node.label.to_string()),
        latency_ms: Some(lat),
        jitter_ms: Some(jit),
        down_mbps: Some(down),
        up_mbps: up,
        sample_mbps: None,
        is_upload_sample: false,
        note: None,
    });
    Ok(rec)
}

#[cfg(test)]
mod tests {
    use super::{is_intranet_ipv4, latency_stats, steady_mbps};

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

    #[test]
    fn latency_discards_cold_probe_and_computes_jitter() {
        let (med, jit) = latency_stats(&[200.0, 20.0, 24.0, 22.0, 26.0]).unwrap();
        assert!((med - 23.0).abs() < 1e-6);
        assert!((jit - 10.0 / 3.0).abs() < 1e-6);
        assert!(latency_stats(&[]).is_none());
    }

    #[test]
    fn steady_mbps_uses_decimal_megabits() {
        let m = steady_mbps(12_500_000, 1.0).unwrap();
        assert!((m - 100.0).abs() < 1e-6);
        assert!(steady_mbps(0, 1.0).is_none());
        assert!(steady_mbps(1000, 0.01).is_none());
    }
}
