//! Network diagnostics (6 checks like PCManager), repair, speed test, auto-recovery monitor.
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

static MONITOR_ON: AtomicBool = AtomicBool::new(false);
static REPAIR_COUNT: AtomicU64 = AtomicU64::new(0);
static LAST_REPAIR: AtomicU64 = AtomicU64::new(0);

fn cmd(prog: &str, args: &[&str]) -> std::process::Output {
    use std::os::windows::process::CommandExt;
    Command::new(prog).args(args).creation_flags(0x0800_0000).output()
        .unwrap_or_else(|_| std::process::Output {
            status: std::process::ExitStatus::default(),
            stdout: Vec::new(), stderr: Vec::new(),
        })
}

fn cmd_ok(prog: &str, args: &[&str]) -> bool {
    use std::os::windows::process::CommandExt;
    Command::new(prog).args(args).creation_flags(0x0800_0000).output()
        .map(|o| o.status.success()).unwrap_or(false)
}

pub fn speedtest(url: &str) -> Result<f64, String> {
    let out = Command::new("curl")
        .args(["-s", "-o", "NUL", "-w", "%{speed_download}", "--max-time", "30", url])
        .output().map_err(|e| format!("无法启动 curl: {e}"))?;
    let s = String::from_utf8_lossy(&out.stdout);
    let bps: f64 = s.trim().parse().map_err(|_| format!("curl 输出异常: {s}"))?;
    Ok(bps / 1_000_000.0 * 8.0)
}

pub fn ping(host: &str) -> bool { cmd_ok("ping", &["-n", "1", "-w", "1500", host]) }

fn gateway() -> Option<String> {
    // language-independent: ask PowerShell for the IPv4 default route next hop
    let ps = "Get-NetRoute -DestinationPrefix '0.0.0.0/0' -ErrorAction SilentlyContinue | Sort-Object RouteMetric | Select-Object -First 1 -ExpandProperty NextHop";
    let out = cmd("powershell", &["-NoProfile", "-Command", ps]);
    let v = String::from_utf8_lossy(&out.stdout).trim().to_string();
    if !v.is_empty() && v != "0.0.0.0" && v.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) {
        return Some(v);
    }
    // fallback: parse ipconfig (Chinese or English)
    let out = cmd("ipconfig", &[]);
    let text = String::from_utf8_lossy(&out.stdout);
    let mut gw = None;
    for line in text.lines() {
        if line.contains("默认网关") || line.to_lowercase().contains("default gateway") {
            if let Some(pos) = line.find(':') {
                let v = line[pos + 1..].trim();
                if !v.is_empty() && v.chars().next().map(|c| c.is_ascii_digit()).unwrap_or(false) && v.contains('.') {
                    gw = Some(v.to_string());
                }
            }
        }
    }
    gw
}

/// One diagnostic check: (name, detail, ok)
pub fn diag() -> Vec<(&'static str, String, bool)> {
    let mut res = Vec::new();

    // 1. network hardware: any Up physical adapter
    let ps = "Get-NetAdapter | Where-Object {$_.Status -eq 'Up' -and $_.Virtual -eq $false} | Select-Object -First 1 -ExpandProperty Name";
    let out = cmd("powershell", &["-NoProfile", "-Command", ps]);
    let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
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
    let out = cmd("ipconfig", &[]);
    let text = String::from_utf8_lossy(&out.stdout);
    let has_v4 = text.lines().any(|l| l.contains("IPv4") && l.contains(':'));
    let apipa = text.contains("169.254.");
    let ip_ok = has_v4 && !apipa;
    res.push(("IP地址", if ip_ok { "IPv4 地址正常".into() } else if apipa { "IP 为 169.254.x（DHCP 失败）".into() } else { "未获取到 IPv4 地址".into() }, ip_ok));

    // 4. hosts safety
    let hosts = std::fs::read_to_string(r"C:\Windows\System32\drivers\etc\hosts").unwrap_or_default();
    let suspicious = hosts.lines().filter(|l| {
        let t = l.trim();
        !t.is_empty() && !t.starts_with('#') && !t.starts_with("127.0.0.1") && !t.starts_with("::1") && !t.starts_with("0.0.0.0")
    }).count();
    res.push(("本地配置安全", if suspicious == 0 { "hosts 文件未见异常".into() } else { format!("hosts 有 {suspicious} 条可疑映射") }, suspicious == 0));

    // 5. proxy
    let proxy = proxy_enabled();
    res.push(("网络代理", if proxy { "已配置系统代理（如非本人设置请检查）".into() } else { "未启用系统代理".into() }, !proxy));

    // 6. internet reachability
    let net_ok = ping("223.5.5.5") || ping("114.114.114.114");
    res.push(("上网流畅度", if net_ok { "外网连通正常".into() } else { "无法访问外网".into() }, net_ok));
    res
}

fn proxy_enabled() -> bool {
    let out = cmd("reg", &["query", r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings", "/v", "ProxyEnable"]);
    String::from_utf8_lossy(&out.stdout).contains("0x1")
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

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Start background monitor thread (idempotent). Checks connectivity every 30s;
/// on confirmed failure runs light repair and counts successful recoveries.
pub fn start_monitor(enabled: bool) {
    MONITOR_ON.store(enabled, Ordering::Relaxed);
    use std::sync::Once;
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        std::thread::spawn(|| loop {
            std::thread::sleep(Duration::from_secs(30));
            if !MONITOR_ON.load(Ordering::Relaxed) { continue; }
            if ping("223.5.5.5") || ping("114.114.114.114") { continue; }
            std::thread::sleep(Duration::from_secs(5));
            if ping("223.5.5.5") { continue; }
            let t = now_secs();
            if t.saturating_sub(LAST_REPAIR.load(Ordering::Relaxed)) < 120 { continue; }
            LAST_REPAIR.store(t, Ordering::Relaxed);
            light_repair();
            std::thread::sleep(Duration::from_secs(8));
            if ping("223.5.5.5") || ping("114.114.114.114") {
                REPAIR_COUNT.fetch_add(1, Ordering::Relaxed);
                crate::settings::set_u64("net_repair_count", REPAIR_COUNT.load(Ordering::Relaxed));
            }
        });
    });
}
