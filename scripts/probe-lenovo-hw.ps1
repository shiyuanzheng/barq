# Read-only hardware interface probe for ThinkBook 14+ (21CX)
# Checks real WMI / Registry / Audio APO endpoints for:
#   1. Keyboard Backlight (ACPI WMI / EnergyDrv / LenovoFnAndFunctionKeys)
#   2. FnLock mode (ACPI BIOS WMI / LenovoFnAndFunctionKeys / LenovoHotkeyService)
#   3. Microphone Denoise & Speaker Denoise (MMDevices Capture/Render APO FxProperties)
#   4. Fan RPM & Thermal WMI interfaces (Win32_Fan / root\WMI)
#
# Usage (PowerShell, read-only, makes ZERO system changes):
#   powershell -ExecutionPolicy Bypass -File scripts\probe-lenovo-hw.ps1

$ErrorActionPreference = 'SilentlyContinue'

Write-Host "=== 1. Lenovo Services & Drivers ===" -ForegroundColor Cyan
Get-Service LITSSVC, LenovoFnAndFunctionKeys, LenovoHotkeyService, DolbyDAXAPI, RtkAudioUniversalService, IntelAudioService |
    Format-Table Name, Status, StartType -AutoSize

Write-Host "=== 2. Lenovo WMI Classes (root\WMI) ===" -ForegroundColor Cyan
Get-CimClass -Namespace root\WMI |
    Where-Object { $_.CimClassName -match 'Lenovo|GameZone|Lighting|Kbd|Fn|Hotkey' } |
    Select-Object -ExpandProperty CimClassName |
    Sort-Object

Write-Host "`n=== 3. Lenovo_BiosSetting (Fn / Keyboard / Hotkey entries) ===" -ForegroundColor Cyan
Get-CimInstance -Namespace root\WMI -ClassName Lenovo_BiosSetting |
    Where-Object { $_.CurrentSetting -match 'Fn|Hotkey|Backlight|Keyboard|Fool|TopRow' } |
    Select-Object -ExpandProperty CurrentSetting

Write-Host "`n=== 4. LenovoFnAndFunctionKeys / Hotkey Registry ===" -ForegroundColor Cyan
@(
    'HKLM:\SOFTWARE\Lenovo\ShortcutKey',
    'HKLM:\SOFTWARE\Lenovo\SmartKey',
    'HKLM:\SOFTWARE\Lenovo\ImController',
    'HKCU:\SOFTWARE\Lenovo\ShortcutKey',
    'HKCU:\SOFTWARE\Lenovo\PCManager'
) | ForEach-Object {
    if (Test-Path $_) {
        Write-Host "Found: $_" -ForegroundColor Green
        Get-ChildItem $_ -Recurse -Depth 2 | Select-Object -ExpandProperty Name
    }
}

Write-Host "`n=== 5. Audio Capture (Mic) Endpoints & APO FxProperties ===" -ForegroundColor Cyan
$capRoot = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Capture'
Get-ChildItem $capRoot | ForEach-Object {
    $state = (Get-ItemProperty $_.PSPath).DeviceState
    if ($state -eq 1) {
        $props = Get-ItemProperty (Join-Path $_.PSPath 'Properties')
        $name = $props.'{a45c254e-df1c-4efd-8020-67d146a850e0},2'
        Write-Host "Active Capture Endpoint: $($_.PSChildName)  [$name]" -ForegroundColor Yellow
        $fx = Join-Path $_.PSPath 'FxProperties'
        if (Test-Path $fx) {
            (Get-Item $fx).Property | Sort-Object | ForEach-Object {
                $val = (Get-ItemProperty $fx).$_
                Write-Host "  $_ = $val"
            }
        }
    }
}

Write-Host "`n=== 6. Audio Render (Speaker) Endpoints & APO FxProperties ===" -ForegroundColor Cyan
$renRoot = 'HKLM:\SOFTWARE\Microsoft\Windows\CurrentVersion\MMDevices\Audio\Render'
Get-ChildItem $renRoot | ForEach-Object {
    $state = (Get-ItemProperty $_.PSPath).DeviceState
    if ($state -eq 1) {
        $props = Get-ItemProperty (Join-Path $_.PSPath 'Properties')
        $name = $props.'{a45c254e-df1c-4efd-8020-67d146a850e0},2'
        Write-Host "Active Render Endpoint: $($_.PSChildName)  [$name]" -ForegroundColor Yellow
        $fx = Join-Path $_.PSPath 'FxProperties'
        if (Test-Path $fx) {
            (Get-Item $fx).Property | Sort-Object | ForEach-Object {
                $val = (Get-ItemProperty $fx).$_
                Write-Host "  $_ = $val"
            }
        }
    }
}

Write-Host "`n=== 7. Fan & Thermal WMI Interfaces (Read-Only) ===" -ForegroundColor Cyan
Get-CimInstance -Namespace root\CIMV2 -ClassName Win32_Fan |
    Format-Table Name, DeviceID, DesiredSpeed, Status -AutoSize
Get-CimClass -Namespace root\WMI |
    Where-Object { $_.CimClassName -match 'Fan|Thermal|Cooling|GameZone|EC' } |
    Select-Object -ExpandProperty CimClassName |
    Sort-Object
