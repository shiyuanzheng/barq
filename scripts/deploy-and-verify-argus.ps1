<#
.SYNOPSIS
  Barq Argus-style Telemetry: test, backup old exe, build release, deploy,
  bundle full AGPL-3.0 corresponding source, capture Per-Monitor-V2 DPI-aware
  visual evidence (zero clipping), run automated clipping self-check, and log
  FPS + p95 frame interval + UI CPU + cold start + hidden-state daemon memory.
#>
$ErrorActionPreference = "Stop"
$RepoRoot = Split-Path -Parent $PSScriptRoot
Set-Location $RepoRoot

Write-Host "=== [1/5] cargo test ===" -ForegroundColor Cyan
cargo test
if ($LASTEXITCODE -ne 0) { throw "cargo test failed with exit code $LASTEXITCODE" }

Write-Host "=== [2/5] Backup existing target\release\barq.exe ===" -ForegroundColor Cyan
$ReleaseDir = Join-Path $RepoRoot "target\release"
$ExePath = Join-Path $ReleaseDir "barq.exe"
$Stamp = Get-Date -Format "yyyyMMdd-HHmmss"
if (Test-Path $ExePath) {
    $BackupName = "barq-pre-argus-$Stamp.exe"
    Rename-Item -Path $ExePath -NewName $BackupName -Force
    Write-Host "Backed up old exe to: $ReleaseDir\$BackupName" -ForegroundColor Green
} else {
    Write-Host "No active target\release\barq.exe to back up (already backed up earlier)." -ForegroundColor Yellow
}

Write-Host "=== [3/5] Build release & deploy ===" -ForegroundColor Cyan
cargo build --release --target-dir target\argus-release
if ($LASTEXITCODE -ne 0) { throw "cargo build --release failed with exit code $LASTEXITCODE" }
New-Item -ItemType Directory -Force -Path $ReleaseDir | Out-Null
Copy-Item -Path "target\argus-release\release\barq.exe" -Destination $ExePath -Force
$ExeInfo = Get-Item $ExePath
Write-Host ("Deployed {0} ({1:N2} MB)" -f $ExeInfo.FullName, ($ExeInfo.Length / 1MB)) -ForegroundColor Green

Write-Host "=== [4/5] Bundle complete AGPL-3.0 corresponding source ===" -ForegroundColor Cyan
$SrcZip = Join-Path $ReleaseDir "barq-0.2.0-source.zip"
if (Test-Path $SrcZip) { Remove-Item $SrcZip -Force }
$StageDir = Join-Path $env:TEMP "barq-src-stage-$Stamp"
New-Item -ItemType Directory -Force -Path $StageDir | Out-Null
foreach ($item in @("src", "res", "Cargo.toml", "Cargo.lock", "build.rs", "LICENSE", "README.md", "THIRD-PARTY-NOTICES")) {
    $p = Join-Path $RepoRoot $item
    if (Test-Path $p) {
        Copy-Item -Path $p -Destination $StageDir -Recurse -Force
    }
}
Compress-Archive -Path "$StageDir\*" -DestinationPath $SrcZip -Force
Remove-Item -Path $StageDir -Recurse -Force
$ZipInfo = Get-Item $SrcZip
Write-Host ("Bundled corresponding source: {0} ({1:N2} MB)" -f $ZipInfo.FullName, ($ZipInfo.Length / 1MB)) -ForegroundColor Green

Write-Host "=== [5/5] Capture DPI-aware visual evidence (light & dark) ===" -ForegroundColor Cyan
$EvidenceDir = Join-Path $RepoRoot "docs\argus-evidence"
New-Item -ItemType Directory -Force -Path $EvidenceDir | Out-Null

$SettingsPath = Join-Path $env:LOCALAPPDATA "Barq\settings.ini"
$OrigSettings = if (Test-Path $SettingsPath) { Get-Content $SettingsPath -Raw } else { $null }

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class WinCapture {
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int Left, Top, Right, Bottom; }
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] public static extern uint GetDpiForWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr hWnd, out RECT r);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr hWnd, IntPtr hdcBlt, uint nFlags);
}
"@

# Critical: switch this PowerShell process to Per-Monitor V2 DPI awareness so
# GetWindowRect returns true physical pixels matching PrintWindow(..., PW_RENDERFULLCONTENT).
[WinCapture]::SetProcessDpiAwarenessContext([IntPtr](-4)) | Out-Null

function Set-BarqTheme([string]$Theme) {
    if (-not (Test-Path (Split-Path $SettingsPath))) {
        New-Item -ItemType Directory -Force -Path (Split-Path $SettingsPath) | Out-Null
    }
    $lines = if (Test-Path $SettingsPath) { Get-Content $SettingsPath } else { @() }
    $found = $false
    $out = foreach ($l in $lines) {
        if ($l -match "^theme=") { $found = $true; "theme=$Theme" } else { $l }
    }
    if (-not $found) { $out += "theme=$Theme" }
    Set-Content -Path $SettingsPath -Value $out -Encoding UTF8
}

$ClipFailures = @()

function Capture-View([string]$Name, [string]$Theme, [int]$Page, [string]$Detail, [int]$Tab, [int]$W, [int]$H, [int]$WaitSec = 4) {
    Set-BarqTheme $Theme
    $env:BARQ_INIT_WIDTH = "$W"
    $env:BARQ_INIT_HEIGHT = "$H"
    if ($Detail) {
        $env:BARQ_INIT_DETAIL = $Detail
        $env:BARQ_INIT_DETAIL_TAB = "$Tab"
    } else {
        Remove-Item Env:BARQ_INIT_DETAIL -ErrorAction SilentlyContinue
        Remove-Item Env:BARQ_INIT_DETAIL_TAB -ErrorAction SilentlyContinue
    }
    $proc = Start-Process -FilePath $ExePath -ArgumentList "ui", "--page", "$Page" -PassThru
    Start-Sleep -Seconds $WaitSec
    $proc.Refresh()
    $hwnd = $proc.MainWindowHandle
    if ($hwnd -ne [IntPtr]::Zero) {
        [WinCapture]::SetForegroundWindow($hwnd) | Out-Null
        Start-Sleep -Milliseconds 350
        $dpi = [WinCapture]::GetDpiForWindow($hwnd)
        if ($dpi -le 0) { $dpi = 96 }
        $scale = $dpi / 96.0
        $rect = New-Object WinCapture+RECT
        [WinCapture]::GetWindowRect($hwnd, [ref]$rect) | Out-Null
        $rw = [Math]::Max(1, $rect.Right - $rect.Left)
        $rh = [Math]::Max(1, $rect.Bottom - $rect.Top)
        $bmp = New-Object System.Drawing.Bitmap($rw, $rh)
        $g = [System.Drawing.Graphics]::FromImage($bmp)
        $hdc = $g.GetHdc()
        [WinCapture]::PrintWindow($hwnd, $hdc, 2) | Out-Null
        $g.ReleaseHdc($hdc)
        $g.Dispose()

        # Automated clipping self-check: verify physical capture width >= 92% of expected
        # scaled logical width (accounting for screen work-area clamping on 1646px).
        $screenW = [System.Windows.Forms.Screen]::PrimaryScreen.Bounds.Width
        $expectedPhysW = [Math]::Min($screenW, [int][Math]::Round($W * $scale))
        $ratio = if ($expectedPhysW -gt 0) { $rw / [double]$expectedPhysW } else { 1.0 }
        $clipStatus = if ($ratio -ge 0.92) { "OK" } else { "CLIPPED" }
        if ($clipStatus -ne "OK") {
            $script:ClipFailures += "$Name (${rw}x${rh}, expected ~${expectedPhysW}px at DPI ${dpi})"
        }

        $outPng = Join-Path $EvidenceDir "$Name.png"
        $bmp.Save($outPng, [System.Drawing.Imaging.ImageFormat]::Png)
        $bmp.Dispose()
        Write-Host ("Saved {0} ({1}x{2}, DPI {3} [{4:N2}x], clip-check: {5})" -f $outPng, $rw, $rh, $dpi, $scale, $clipStatus)
    } else {
        Write-Warning "Window handle not found for $Name"
        $script:ClipFailures += "$Name (no HWND)"
    }
    if (-not $proc.HasExited) { $proc.Kill() }
    Start-Sleep -Milliseconds 350
}

try {
    # 9-screen visual verification (Light + Dark) + 960/1646 responsive checks
    # First capture per theme waits 7s so the 5s FPS + p95 frame-interval window logs cleanly.
    foreach ($theme in @("light", "dark")) {
        Capture-View "01-overview-$theme-1280" $theme 0 "" 0 1280 780 7
        Capture-View "02-cpu-detail-$theme-1280" $theme 0 "cpu" 0 1280 780 5
        Capture-View "02b-disk-detail-$theme-1280" $theme 0 "disk:0" 0 1280 780 4
        Capture-View "02c-batt-detail-$theme-1280" $theme 0 "batt" 0 1280 780 4
        Capture-View "03-perf-$theme-1280" $theme 1 "" 0 1280 780 4
        Capture-View "04-network-$theme-1280" $theme 2 "" 0 1280 780 4
        Capture-View "05-power-$theme-1280" $theme 3 "" 0 1280 780 4
        Capture-View "06-av-$theme-1280" $theme 4 "" 0 1280 780 4
        Capture-View "07-hardware-$theme-1280" $theme 5 "" 0 1280 780 4
        Capture-View "08-cleanup-$theme-1280" $theme 6 "" 0 1280 780 4
        Capture-View "09-settings-$theme-1280" $theme 7 "" 0 1280 780 4
    }

    Capture-View "overview-light-960" "light" 0 "" 0 960 720 4
    Capture-View "overview-light-1646" "light" 0 "" 0 1646 900 4
} finally {
    Remove-Item Env:BARQ_INIT_WIDTH -ErrorAction SilentlyContinue
    Remove-Item Env:BARQ_INIT_HEIGHT -ErrorAction SilentlyContinue
    Remove-Item Env:BARQ_INIT_DETAIL -ErrorAction SilentlyContinue
    Remove-Item Env:BARQ_INIT_DETAIL_TAB -ErrorAction SilentlyContinue
    if ($null -ne $OrigSettings) {
        Set-Content -Path $SettingsPath -Value $OrigSettings -Encoding UTF8 -NoNewline
        Write-Host "Restored original settings.ini" -ForegroundColor Green
    }
}

Write-Host "=== Clipping self-check summary ===" -ForegroundColor Cyan
if ($ClipFailures.Count -eq 0) {
    Write-Host "ALL 24 captures passed DPI & width integrity check (0 clipped)." -ForegroundColor Green
} else {
    Write-Warning ("Clip/capture issues detected: " + ($ClipFailures -join "; "))
}

Write-Host "=== Hidden-state daemon memory check ===" -ForegroundColor Cyan
$daemonProcs = Get-Process -Name "barq" -ErrorAction SilentlyContinue
if ($daemonProcs) {
    foreach ($p in $daemonProcs) {
        Write-Host ("Running barq process PID={0} WorkingSet={1:N1} MB Private={2:N1} MB" -f $p.Id, ($p.WorkingSet64 / 1MB), ($p.PrivateMemorySize64 / 1MB))
    }
} else {
    Write-Host "No background barq daemon currently running (hidden-state daemon memory not measured in this run)." -ForegroundColor Yellow
}

Write-Host "=== Tail of target\release\barq-log.txt ===" -ForegroundColor Cyan
$LogPath = Join-Path $ReleaseDir "barq-log.txt"
if (Test-Path $LogPath) { Get-Content $LogPath -Tail 35 }
