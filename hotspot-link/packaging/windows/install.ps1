$scriptDir = $PSScriptRoot
$repoRoot = Split-Path (Split-Path (Split-Path $scriptDir -Parent) -Parent) -Parent
$binarySource = Join-Path $scriptDir "hotspotlinkd.exe"
if (-not (Test-Path $binarySource)) {
    $binarySource = Join-Path $repoRoot "hotspot-link\daemon\target\release\hotspotlinkd.exe"
}
if (-not (Test-Path $binarySource)) {
    throw "hotspotlinkd.exe not found; build it first with: cargo build --release (in hotspot-link\daemon)"
}

$binaryPath = "$env:LOCALAPPDATA\HotspotLink\hotspotlinkd.exe"
$binaryDir = Split-Path $binaryPath
$taskName = "HotspotLink"

$isAdmin = ([Security.Principal.WindowsPrincipal] [Security.Principal.WindowsIdentity]::GetCurrent()).IsInRole(
    [Security.Principal.WindowsBuiltInRole]::Administrator
)
if (-not $isAdmin) {
    throw "Run this script from an elevated PowerShell window (Run as administrator)."
}

if (-not (Test-Path $binaryDir)) {
    New-Item -ItemType Directory -Path $binaryDir -Force | Out-Null
}

Stop-ScheduledTask -TaskName $taskName -ErrorAction SilentlyContinue
Get-Process -Name hotspotlinkd -ErrorAction SilentlyContinue |
    Where-Object { $_.Path -eq $binaryPath } |
    Stop-Process -Force
Start-Sleep -Milliseconds 500

$copied = $false
$lastCopyError = $null
for ($attempt = 0; $attempt -lt 10; $attempt++) {
    try {
        Copy-Item -Path $binarySource -Destination $binaryPath -Force -ErrorAction Stop
        $copied = $true
        break
    } catch {
        $lastCopyError = $_
        Start-Sleep -Milliseconds 300
    }
}
if (-not $copied) {
    throw "Could not replace $binaryPath; stop hotspotlinkd and retry. $($lastCopyError.Exception.Message)"
}

$launcherPath = Join-Path $binaryDir "hotspotlinkd-hidden.vbs"
$launcher = @'
Option Explicit
Dim shell, exitCode
If WScript.Arguments.Count = 0 Then WScript.Quit 2
Set shell = CreateObject("WScript.Shell")
exitCode = shell.Run(Chr(34) & WScript.Arguments(0) & Chr(34), 0, True)
WScript.Quit exitCode
'@
Set-Content -LiteralPath $launcherPath -Value $launcher -Encoding ASCII

$wscript = Join-Path $env:SystemRoot "System32\wscript.exe"
if (-not (Test-Path $wscript)) {
    throw "wscript.exe was not found; cannot create the hidden launcher."
}

$action = New-ScheduledTaskAction -Execute $wscript -Argument "`"$launcherPath`" `"$binaryPath`""
$trigger = New-ScheduledTaskTrigger -AtLogOn
$settings = New-ScheduledTaskSettingsSet `
    -Hidden `
    -AllowStartIfOnBatteries `
    -DontStopIfGoingOnBatteries `
    -DontStopOnIdleEnd `
    -ExecutionTimeLimit ([TimeSpan]::Zero) `
    -MultipleInstances IgnoreNew `
    -RestartCount 3 `
    -RestartInterval (New-TimeSpan -Minutes 1)

Unregister-ScheduledTask -TaskName $taskName -Force -ErrorAction SilentlyContinue
Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Settings $settings | Out-Null
Start-ScheduledTask -TaskName $taskName

$firewallRule = "HotspotLink Web"
Remove-NetFirewallRule -DisplayName $firewallRule -ErrorAction SilentlyContinue
try {
    New-NetFirewallRule -DisplayName $firewallRule -Direction Inbound -Action Allow -Protocol TCP -LocalPort 8787 -Profile Private,Domain -ErrorAction Stop | Out-Null
} catch {
    Write-Warning "Could not open TCP port 8787 in Windows Firewall: $($_.Exception.Message)"
}

Write-Host "HotspotLink daemon installed as hidden Task Scheduler task"
Write-Host "Binary copied to: $binaryPath"
Write-Host "Hidden launcher: $launcherPath"
Write-Host "Firewall rule opened for TCP port 8787 (phone web UI, Private/Domain networks)"