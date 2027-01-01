# Read-only Lenovo Vantage / ACPI VPC2004 / WMI probe for ThinkBook 14 G4+ IAP (21CX)
# Run in Administrator PowerShell. Makes ZERO persistent changes to hardware settings.
#
# Usage:
#   powershell -ExecutionPolicy Bypass -File scripts\probe-lenovo-vantage.ps1

$ErrorActionPreference = 'Continue'

Write-Host "=== 1. Barq hw-probe ===" -ForegroundColor Cyan
$candidates = @()
if ($env:CARGO_TARGET_DIR) { $candidates += (Join-Path $env:CARGO_TARGET_DIR "release\barq.exe") }
$candidates += @(
    ".\target\verify\release\barq.exe",
    ".\target\release\barq.exe",
    ".\target\debug\barq.exe"
)
$exeItem = $candidates | Where-Object { Test-Path $_ } | ForEach-Object { Get-Item $_ } |
    Sort-Object LastWriteTime -Descending | Select-Object -First 1
if ($exeItem) {
    Write-Host "Using: $($exeItem.FullName) ($($exeItem.LastWriteTime))"
    $tmp = Join-Path $env:TEMP "barq-hw-probe.txt"
    Remove-Item $tmp -Force -ErrorAction SilentlyContinue
    Start-Process -FilePath $exeItem.FullName -ArgumentList @("hw-probe", "--out", $tmp) -Wait -NoNewWindow
    if (Test-Path $tmp) { Get-Content $tmp } else { Write-Host "(hw-probe output missing)" -ForegroundColor Yellow }
} else {
    Write-Host "barq.exe not built yet" -ForegroundColor Yellow
}

Write-Host "`n=== 2. LENOVO_SR_DATA GetDataValue (Read-Only) ===" -ForegroundColor Cyan
$srInst = Get-CimInstance -Namespace root\WMI -ClassName LENOVO_SR_DATA -ErrorAction SilentlyContinue
if ($srInst) {
    $directVals = @()
    foreach ($dt in 0..15) {
        try {
            $v = Invoke-CimMethod -InputObject $srInst -MethodName GetDataValue -Arguments @{ datatype = [uint32]$dt } -ErrorAction Stop
            if ($null -ne $v.Data) { $directVals += "dt=$dt=>$($v.Data)" }
        } catch {}
    }
    Write-Host "  Direct GetDataValue: $(if($directVals){$directVals -join ', '}else{'(all failed)'})"

    $started = $false
    try {
        $st = Invoke-CimMethod -InputObject $srInst -MethodName StartECMonitor -Arguments @{ datatype = [uint32]0; value = [uint32]0 } -ErrorAction Stop
        $started = $true
        Write-Host "  StartECMonitor(0,0) => ret=$($st.ret)"
        Start-Sleep -Milliseconds 300
        $monVals = @()
        foreach ($dt in 0..15) {
            try {
                $v = Invoke-CimMethod -InputObject $srInst -MethodName GetDataValue -Arguments @{ datatype = [uint32]$dt } -ErrorAction Stop
                if ($null -ne $v.Data) { $monVals += "dt=$dt=>$($v.Data)" }
            } catch {}
        }
        Write-Host "  After StartECMonitor: $(if($monVals){$monVals -join ', '}else{'(all failed)'})"
    } catch {
        Write-Host "  StartECMonitor(0,0) err: $($_.Exception.Message)" -ForegroundColor Yellow
    } finally {
        if ($started) {
            try { $null = Invoke-CimMethod -InputObject $srInst -MethodName StopECMonitor -Arguments @{ datatype = [uint32]0; value = [uint32]0 } -ErrorAction Stop } catch {}
        }
    }
} else { Write-Host "not found" }

Write-Host "`n=== 3. BatteryStaticData (Real Manufacturer / ID) ===" -ForegroundColor Cyan
$bsd = Get-WmiObject -Namespace root\wmi -Class BatteryStaticData -ErrorAction SilentlyContinue | Select-Object -First 1
if ($bsd) {
    Write-Host "  DeviceName=$($bsd.DeviceName) | ManufactureName=$($bsd.ManufactureName) | UniqueID=$($bsd.UniqueID) | SerialNumber=$($bsd.SerialNumber) | DesignedCapacity=$($bsd.DesignedCapacity)"
} else {
    Write-Host "  BatteryStaticData unavailable"
}

Write-Host "`n=== 4. Touchpad Status ===" -ForegroundColor Cyan
$ptp = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\PrecisionTouchPad\Status' -ErrorAction SilentlyContinue
Write-Host "  PrecisionTouchPad\Status.Enabled = $(if($ptp){$ptp.Enabled}else{'(missing)'})"
