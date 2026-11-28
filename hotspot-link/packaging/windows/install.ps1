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

if (-not (Test-Path $binaryDir)) {
    New-Item -ItemType Directory -Path $binaryDir -Force | Out-Null
}

Copy-Item -Path $binarySource -Destination $binaryPath -Force

$taskName = "HotspotLink"
$action = New-ScheduledTaskAction -Execute $binaryPath
$trigger = New-ScheduledTaskTrigger -AtLogOn
$settings = New-ScheduledTaskSettingsSet -Hidden

Unregister-ScheduledTask -TaskName $taskName -Force -ErrorAction SilentlyContinue
Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Settings $settings

$firewallRule = "HotspotLink Web"
Remove-NetFirewallRule -DisplayName $firewallRule -ErrorAction SilentlyContinue
New-NetFirewallRule -DisplayName $firewallRule -Direction Inbound -Action Allow -Protocol TCP -LocalPort 8787 -Profile Private -ErrorAction SilentlyContinue | Out-Null

Write-Host "HotspotLink daemon installed as hidden Task Scheduler task"
Write-Host "Binary copied to: $binaryPath"
Write-Host "Firewall rule opened for TCP port 8787 (phone web UI)"