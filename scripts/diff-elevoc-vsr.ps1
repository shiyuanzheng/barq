# Before/After registry & file snapshot diff for Elevoc (Mic/Speaker Denoise) and Intel VSR
# Usage (Administrator PowerShell):
#   powershell -ExecutionPolicy Bypass -File scripts\diff-elevoc-vsr.ps1
# 1. Script captures BEFORE snapshot.
# 2. You toggle ONE setting in Lenovo Vantage (Elevoc) or Intel Graphics Software (VSR).
# 3. Press Enter -> Script captures AFTER snapshot and prints exact changed keys/files.

$ErrorActionPreference = 'SilentlyContinue'

function Capture-State {
    $regMap = @{}
    $roots = @(
        'HKLM:\SOFTWARE\Elevoc',
        'HKCU:\SOFTWARE\Elevoc',
        'HKLM:\SOFTWARE\Lenovo\SmartAudio',
        'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Capture',
        'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render',
        'HKLM:\SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}',
        'HKCU:\SOFTWARE\Intel'
    )
    foreach ($root in $roots) {
        if (-not (Test-Path $root)) { continue }
        Get-ChildItem $root -Recurse -Depth 3 | ForEach-Object {
            $path = $_.PSPath
            $props = Get-ItemProperty $path
            foreach ($p in $_.Property) {
                $val = $props.$p
                if ($val -is [byte[]]) { $val = ($val | ForEach-Object { $_.ToString('X2') }) -join '' }
                $regMap["$path :: $p"] = "$val"
            }
        }
    }

    $fileMap = @{}
    $dirs = @(
        "$env:ProgramData\Elevoc",
        "$env:LOCALAPPDATA\Elevoc",
        "$env:APPDATA\Elevoc"
    )
    foreach ($d in $dirs) {
        if (-not (Test-Path $d)) { continue }
        Get-ChildItem $d -Recurse -File | ForEach-Object {
            $fileMap[$_.FullName] = "$($_.LastWriteTimeUtc.Ticks)|$($_.Length)"
        }
    }
    return @{ Reg = $regMap; Files = $fileMap }
}

Write-Host "Capturing BEFORE snapshot (Elevoc + MMDevices + Intel Graphics)..." -ForegroundColor Cyan
$before = Capture-State
Write-Host "Captured $($before.Reg.Count) registry values and $($before.Files.Count) files." -ForegroundColor Green
Read-Host "Now toggle ONE switch in Lenovo Vantage or Intel Graphics Software, then press Enter"

Write-Host "Capturing AFTER snapshot..." -ForegroundColor Cyan
$after = Capture-State

Write-Host "`n=== Registry Diff ===" -ForegroundColor Yellow
$allRegKeys = ($before.Reg.Keys + $after.Reg.Keys) | Sort-Object -Unique
$regChanges = 0
foreach ($k in $allRegKeys) {
    $b = $before.Reg[$k]
    $a = $after.Reg[$k]
    if ($b -ne $a) {
        Write-Host "CHANGED: $k" -ForegroundColor Green
        Write-Host "  BEFORE: $b"
        Write-Host "  AFTER : $a"
        $regChanges++
    }
}
if ($regChanges -eq 0) { Write-Host "(No registry changes detected)" -ForegroundColor DarkGray }

Write-Host "`n=== File Diff ===" -ForegroundColor Yellow
$allFiles = ($before.Files.Keys + $after.Files.Keys) | Sort-Object -Unique
$fileChanges = 0
foreach ($f in $allFiles) {
    $b = $before.Files[$f]
    $a = $after.Files[$f]
    if ($b -ne $a) {
        Write-Host "CHANGED FILE: $f  ($b -> $a)" -ForegroundColor Green
        $fileChanges++
    }
}
if ($fileChanges -eq 0) { Write-Host "(No Elevoc config file changes detected)" -ForegroundColor DarkGray }
