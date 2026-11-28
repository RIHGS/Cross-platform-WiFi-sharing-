$binaryPath = "$env:LOCALAPPDATA\HotspotLink\hotspotlinkd.exe"
$binaryDir = Split-Path $binaryPath

if (-not (Test-Path $binaryDir)) {
    New-Item -ItemType Directory -Path $binaryDir -Force | Out-Null
}

Copy-Item -Path ".\hotspotlinkd.exe" -Destination $binaryPath -Force

$taskName = "HotspotLink"
$action = New-ScheduledTaskAction -Execute $binaryPath
$trigger = New-ScheduledTaskTrigger -AtLogOn
$settings = New-ScheduledTaskSettingsSet -Hidden

Unregister-ScheduledTask -TaskName $taskName -Force -ErrorAction SilentlyContinue
Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Settings $settings

$firewallRule = "HotspotLink Web"
Remove-NetFirewallRule -DisplayName $firewallRule -ErrorAction SilentlyContinue
New-NetFirewallRule -DisplayName $firewallRule -Direction Inbound -Action Allow -Protocol TCP -LocalPort 8787 -ErrorAction SilentlyContinue | Out-Null

Write-Host "HotspotLink daemon installed as hidden Task Scheduler task"
Write-Host "Binary copied to: $binaryPath"
Write-Host "Firewall rule opened for TCP port 8787 (phone web UI)"