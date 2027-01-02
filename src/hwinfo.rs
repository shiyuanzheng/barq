//! Hardware inventory for the 硬件信息 page: one-shot WMI snapshot on a
//! background thread at startup (powershell child process, cached to disk
//! so subsequent launches are instant), plus battery statics that the
//! sampler refreshes at a slow cadence. Unreadable fields stay empty and
//! the UI renders "—" — nothing is fabricated.
use std::sync::Mutex;

#[derive(Clone, Default)]
pub struct HwInfo {
    pub cpu: String,
    pub cpu_spec: String,
    pub mem_model: String,
    pub mem_spec: String,
    pub disks: Vec<(String, String)>, // (model, spec)
    pub gpu: String,
    pub gpu_spec: String,
    pub display: String,
    pub display_spec: String,
    pub board: String,
    pub board_spec: String,
    pub audio: String,
    pub audio_spec: String,
    pub wifi: String,
    pub wifi_spec: String,
    pub eth: String,
    pub eth_spec: String,
    pub machine: String,
    pub bios: String,
    pub serial: String,
    pub ready: bool,
}

#[derive(Clone, Default)]
pub struct BattInfo {
    pub model: String,
    pub manufacturer: String,
    pub hardware_id: String,
    pub full_mwh: Option<u32>,
    pub design_mwh: Option<u32>,
    pub cycles: Option<u32>,
}

static HW: Mutex<HwInfo> = Mutex::new(HwInfo {
    cpu: String::new(), cpu_spec: String::new(), mem_model: String::new(), mem_spec: String::new(),
    disks: Vec::new(), gpu: String::new(), gpu_spec: String::new(), display: String::new(),
    display_spec: String::new(), board: String::new(), board_spec: String::new(), audio: String::new(),
    audio_spec: String::new(), wifi: String::new(), wifi_spec: String::new(), eth: String::new(),
    eth_spec: String::new(), machine: String::new(), bios: String::new(), serial: String::new(),
    ready: false,
});
static BATT: Mutex<BattInfo> = Mutex::new(BattInfo {
    model: String::new(), manufacturer: String::new(), hardware_id: String::new(),
    full_mwh: None, design_mwh: None, cycles: None,
});

pub fn hw() -> HwInfo {
    HW.lock().unwrap_or_else(|e| e.into_inner()).clone()
}
pub fn battery() -> BattInfo {
    BATT.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

fn cache_path() -> std::path::PathBuf {
    let base = std::env::var("LOCALAPPDATA").unwrap_or_else(|_| r"C:\Users\Public".into());
    let dir = std::path::Path::new(&base).join("Barq");
    let _ = std::fs::create_dir_all(&dir);
    dir.join("hwinfo.txt")
}

/// Field layout in the cache / PS output: one `key=value` per line; disks
/// repeat `disk=model|spec`.
fn parse(s: &str) -> HwInfo {
    let mut h = HwInfo::default();
    for line in s.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim().to_string();
        match k {
            "cpu" => h.cpu = v,
            "cpu_spec" => {
                // ASCII transport: "12 cores / 16 threads / base 2.5 GHz"
                let parts: Vec<&str> = v.split('/').map(|p| p.trim()).collect();
                h.cpu_spec = if parts.len() == 3 {
                    let cores = parts[0].trim_end_matches(" cores");
                    let threads = parts[1].trim_end_matches(" threads");
                    let base = parts[2].trim_start_matches("base ");
                    format!("{cores} 核 · {threads} 线程 · 基准 {base}")
                } else {
                    v
                };
            }
            "mem_model" => h.mem_model = v,
            "mem_spec" => h.mem_spec = v.replace(" / ", " · ").replace(" x ", " × "),
            "disk" => {
                if let Some((m, sp)) = v.split_once('|') {
                    h.disks.push((m.to_string(), sp.to_string()));
                }
            }
            "gpu" => h.gpu = v,
            "gpu_spec" => h.gpu_spec = v.replace("driver ", "驱动 "),
            "display" => h.display = v,
            "display_spec" => h.display_spec = v.replace('x', " × ").replace(" @ ", " · "),
            "board" => h.board = v,
            "board_spec" => h.board_spec = v,
            "audio" => h.audio = v,
            "audio_spec" => {
                h.audio_spec = if let Some((mfr, rest)) = v.split_once(" / ") {
                    let n = rest.trim_end_matches(" devices").trim();
                    if mfr.is_empty() {
                        format!("共 {n} 个音频设备")
                    } else {
                        format!("{mfr} · 共 {n} 个音频设备")
                    }
                } else {
                    v
                };
            }
            "wifi" => h.wifi = v,
            "wifi_spec" => h.wifi_spec = v,
            "eth" => h.eth = v,
            "eth_spec" => h.eth_spec = match v.as_str() {
                "connected" => "有线网卡 · 已连接".into(),
                "disconnected" => "有线网卡 · 未连接".into(),
                _ => v,
            },
            "machine" => h.machine = v,
            "bios" => h.bios = v,
            "serial" => h.serial = v,
            _ => {}
        }
    }
    let ms = crate::telemetry::memory::memory_spec();
    if let Some(ref kind) = ms.kind {
        if ms.installed_bytes > 0 {
            let gb = (ms.installed_bytes as f64 / 1_073_741_824.0).round() as u64;
            h.mem_model = format!("{gb} GB {kind}");
        } else if h.mem_model.contains("DDR5") && !h.mem_model.contains("LPDDR5") {
            h.mem_model = h.mem_model.replace("DDR5", kind);
        }
    }
    h.ready = true;
    h
}

const PS_HW: &str = r#"
$ErrorActionPreference='SilentlyContinue'
[Console]::OutputEncoding=[Text.Encoding]::UTF8
$c=Get-CimInstance Win32_Processor|Select-Object -First 1
"cpu=$($c.Name.Trim())"
$ghz=$c.MaxClockSpeed/1000
"cpu_spec=$($c.NumberOfCores) cores / $($c.NumberOfLogicalProcessors) threads / base $ghz GHz"
$m=Get-CimInstance Win32_PhysicalMemory
$gb=[math]::Round(($m|Measure-Object Capacity -Sum).Sum/1GB)
$spd=($m|Select-Object -First 1).ConfiguredClockSpeed
$mf=($m|Select-Object -First 1).Manufacturer
"mem_model=$gb GB DDR5"
"mem_spec=$spd MT/s / $($m.Count) x $([math]::Round(($m|Select-Object -First 1).Capacity/1GB)) GB / $mf"
Get-CimInstance Win32_DiskDrive|ForEach-Object{
  $sz=[math]::Round($_.Size/1GB)
  "disk=$($_.Model.Trim())|$sz GB"
}
$vcs=@(Get-CimInstance Win32_VideoController|Where-Object{$_.Name -notmatch 'Virtual'})
$vcs|ForEach-Object{
  "gpu=$($_.Name.Trim())"
  "gpu_spec=driver $($_.DriverVersion)"
}
function Decode-WmiStr($arr){
  if(-not $arr){return ''}
  -join ($arr|Where-Object{$_ -gt 0}|ForEach-Object{[char]$_})
}
$mons=@(Get-CimInstance -Namespace root\wmi -ClassName WmiMonitorID)
$mon=$mons|Where-Object{$_.Active}|Select-Object -First 1
if(-not $mon){$mon=$mons|Select-Object -First 1}
if($mon){
  $uf=(Decode-WmiStr $mon.UserFriendlyName).Trim()
  if(-not $uf){
    $mf=(Decode-WmiStr $mon.ManufacturerName).Trim()
    $pc=(Decode-WmiStr $mon.ProductCodeID).Trim()
    $uf="$mf$pc".Trim()
  }
  if($uf){"display=$uf"}
}
$mode=$vcs|Where-Object{$_.CurrentHorizontalResolution -gt 0}|Select-Object -First 1
if($mode){
  $w=$mode.CurrentHorizontalResolution;$h=$mode.CurrentVerticalResolution;$hz=$mode.CurrentRefreshRate
  if($hz -and $hz -gt 0){"display_spec=$($w)x$($h) @ $($hz) Hz"}else{"display_spec=$($w)x$($h)"}
}
$bb=Get-CimInstance Win32_BaseBoard|Select-Object -First 1
if($bb){
  $bn=("$($bb.Manufacturer) $($bb.Product)").Trim()
  if($bn){"board=$bn"}
  $bv=("$($bb.Version)").Trim()
  if($bv -and $bv -notmatch '^(Default string|To Be Filled By O\.E\.M\.|None)$'){"board_spec=$bv"}
}
$snds=@(Get-CimInstance Win32_SoundDevice|Where-Object{$_.Status -eq 'OK' -and $_.Name})
if($snds.Count -gt 0){
  $snd=$snds|Where-Object{$_.Name -match 'Realtek|Conexant|Dolby|High Definition Audio'}|Select-Object -First 1
  if(-not $snd){$snd=$snds|Select-Object -First 1}
  "audio=$($snd.Name.Trim())"
  $sm=("$($snd.Manufacturer)").Trim()
  if($snds.Count -gt 1){"audio_spec=$sm / $($snds.Count) devices"}elseif($sm){"audio_spec=$sm"}
}
$w=Get-CimInstance Win32_NetworkAdapter|Where-Object{$_.PhysicalAdapter -and $_.Name -match 'Wi-Fi|Wireless'}|Select-Object -First 1
if($w){"wifi=$($w.Name.Trim())";"wifi_spec=WLAN"}
$e=Get-CimInstance Win32_NetworkAdapter|Where-Object{$_.PhysicalAdapter -and $_.Name -notmatch 'Wi-Fi|Wireless|Virtual|Bluetooth|Loopback|Wintun|TAP|Tailscale'}|Select-Object -First 1
if($e){"eth=$($e.Name.Trim())";"eth_spec=$(if($e.NetConnectionStatus -eq 2){'connected'}elseif($e.NetConnectionStatus -eq 7){'disconnected'}else{'Ethernet'})"}
$cs=Get-CimInstance Win32_ComputerSystem
"machine=$($cs.SystemFamily) ($($cs.Model))"
$b=Get-CimInstance Win32_BIOS
"bios=$($b.SMBIOSBIOSVersion)"
$sn=("$($b.SerialNumber)").Trim()
if($sn -and $sn -notmatch '^(Default string|To Be Filled By O\.E\.M\.|0|None|System Serial Number)$'){"serial=$sn"}
"#;

/// Kick off the one-shot inventory (background thread). Cache first.
pub fn start() {
    if let Ok(s) = std::fs::read_to_string(cache_path()) {
        if s.contains("cpu=") {
            *HW.lock().unwrap_or_else(|e| e.into_inner()) = parse(&s);
            // still refresh in background (hardware may have changed)
        }
    }
    std::thread::spawn(|| {
        if let Some(s) = run_ps(PS_HW) {
            if s.contains("cpu=") {
                let _ = std::fs::write(cache_path(), &s);
                *HW.lock().unwrap_or_else(|e| e.into_inner()) = parse(&s);
            }
        }
        refresh_battery();
    });
}

const PS_BATT: &str = r#"
$ErrorActionPreference='SilentlyContinue'
[Console]::OutputEncoding=[Text.Encoding]::UTF8
$b=Get-CimInstance Win32_Battery|Select-Object -First 1
"model=$($b.Name)"
$f=Get-CimInstance -Namespace root/wmi -ClassName BatteryFullChargedCapacity|Select-Object -First 1
$full=$f.FullChargedCapacity
$c=Get-CimInstance -Namespace root/wmi -ClassName BatteryCycleCount|Select-Object -First 1
$cycles=$c.CycleCount
# Get-WmiObject succeeds on ThinkBook where Get-CimInstance BatteryStaticData throws 0x80041001.
$dw=Get-WmiObject -Namespace root\wmi -Class BatteryStaticData|Select-Object -First 1
$design=$dw.DesignedCapacity
if(-not $design -or $design -le 0){
  $d=Get-CimInstance -Namespace root/wmi -ClassName BatteryStaticData|Select-Object -First 1
  if($d -and $d.DesignedCapacity -gt 0){$design=$d.DesignedCapacity}
}
if((-not $design -or $design -le 0) -or (-not $full -or $full -le 0)){
  $tmp=Join-Path $env:TEMP ("barq-br-{0}.xml" -f $PID)
  & powercfg /batteryreport /xml /output $tmp | Out-Null
  if(Test-Path $tmp){
    [xml]$x=Get-Content $tmp -Raw
    $bat=$x.BatteryReport.Batteries.Battery|Select-Object -First 1
    if($bat){
      if((-not $design -or $design -le 0) -and $bat.DesignCapacity){$design=[int]$bat.DesignCapacity}
      if((-not $full -or $full -le 0) -and $bat.FullChargeCapacity){$full=[int]$bat.FullChargeCapacity}
      if(($null -eq $cycles) -and $bat.CycleCount){$cycles=[int]$bat.CycleCount}
    }
    Remove-Item $tmp -Force -ErrorAction SilentlyContinue
  }
}
$mfr=''; $hwid=''
if($dw){
  if($dw.ManufactureName -and "$($dw.ManufactureName)".Trim()){$mfr="$($dw.ManufactureName)".Trim()}
  if($dw.UniqueID -and "$($dw.UniqueID)".Trim()){$hwid="$($dw.UniqueID)".Trim()}
  elseif($dw.SerialNumber -and "$($dw.SerialNumber)".Trim()){$hwid="$($dw.SerialNumber)".Trim()}
}
if(-not $mfr -or -not $hwid){
  $lbs=@(Get-CimInstance -Namespace root\wmi -ClassName Lenovo_BatteryInformation)
  foreach($lb in $lbs){
    $cs="$($lb.CurrentSetting)"
    if($cs -match '^BAT0\s+BatMaker\s*,\s*(.+)$'){
      $val=$Matches[1].Trim()
      if(-not $mfr -and $val -and $val -notmatch '^(000\d|X+S+Y+|None)$'){$mfr=$val}
    }
    if($cs -match '^BAT0\s+HwId\s*,\s*(.+)$'){
      $val=$Matches[1].Trim()
      if(-not $hwid -and $val -and $val -notmatch '^(000\d|X+S+Y+|None)$'){$hwid=$val}
    }
  }
}
"manufacturer=$mfr"
"hardware_id=$hwid"
"full=$full"
"cycles=$cycles"
"design=$design"
"#;

/// Slow refresh (sampler calls every ~5 min).
pub fn refresh_battery() {
    let Some(s) = run_ps(PS_BATT) else { return };
    let mut b = BATT.lock().unwrap_or_else(|e| e.into_inner());
    for line in s.lines() {
        let Some((k, v)) = line.split_once('=') else { continue };
        let v = v.trim();
        match k {
            "model" => b.model = v.to_string(),
            "manufacturer" => b.manufacturer = v.to_string(),
            "hardware_id" => b.hardware_id = v.to_string(),
            "full" => b.full_mwh = v.parse().ok().filter(|&x| x > 0),
            "cycles" => b.cycles = v.parse().ok(),
            "design" => b.design_mwh = v.parse().ok().filter(|&x| x > 0),
            _ => {}
        }
    }
}

fn run_ps(script: &str) -> Option<String> {
    use std::os::windows::process::CommandExt;
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .creation_flags(0x0800_0000)
        .output()
        .ok()?;
    if !out.status.success() && out.stdout.is_empty() {
        return None;
    }
    Some(String::from_utf8_lossy(&out.stdout).to_string())
}

/// Clipboard copy (CF_UNICODETEXT), for 复制配置.
pub fn copy_text(text: &str) -> Result<(), String> {
    #[link(name = "user32")]
    extern "system" {
        fn OpenClipboard(hwnd: *mut std::ffi::c_void) -> i32;
        fn EmptyClipboard() -> i32;
        fn SetClipboardData(format: u32, mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn CloseClipboard() -> i32;
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GlobalAlloc(flags: u32, bytes: usize) -> *mut std::ffi::c_void;
        fn GlobalLock(mem: *mut std::ffi::c_void) -> *mut std::ffi::c_void;
        fn GlobalUnlock(mem: *mut std::ffi::c_void) -> i32;
    }
    const CF_UNICODETEXT: u32 = 13;
    const GMEM_MOVEABLE: u32 = 2;
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return Err("无法打开剪贴板".into());
        }
        let mem = GlobalAlloc(GMEM_MOVEABLE, wide.len() * 2);
        if mem.is_null() {
            CloseClipboard();
            return Err("剪贴板内存分配失败".into());
        }
        let ptr = GlobalLock(mem) as *mut u16;
        std::ptr::copy_nonoverlapping(wide.as_ptr(), ptr, wide.len());
        GlobalUnlock(mem);
        EmptyClipboard();
        let ok = !SetClipboardData(CF_UNICODETEXT, mem).is_null();
        CloseClipboard();
        if ok { Ok(()) } else { Err("写入剪贴板失败".into()) }
    }
}