param(
    [ValidateSet("Release", "Debug")]
    [string]$Configuration = "Release",
    [string]$OutputDirectory = "",
    [switch]$NoBuild
)

$ErrorActionPreference = "Stop"

$scriptDir = $PSScriptRoot
$repoRoot = Split-Path (Split-Path (Split-Path $scriptDir -Parent) -Parent) -Parent
$daemonDir = Join-Path $repoRoot "hotspot-link\daemon"
$targetDir = if ($Configuration -eq "Release") { "release" } else { "debug" }
$binary = Join-Path $daemonDir "target\$targetDir\hotspotlinkd.exe"

if (-not $OutputDirectory) {
    $OutputDirectory = Join-Path $repoRoot "dist\windows"
}
$OutputDirectory = [System.IO.Path]::GetFullPath($OutputDirectory)

if (-not $NoBuild) {
    $cargoArgs = @("build", "--manifest-path", (Join-Path $daemonDir "Cargo.toml"))
    if ($Configuration -eq "Release") {
        $cargoArgs += "--release"
    }
    & cargo @cargoArgs
    if ($LASTEXITCODE -ne 0) {
        throw "cargo build failed with exit code $LASTEXITCODE"
    }
}

if (-not (Test-Path $binary)) {
    throw "hotspotlinkd.exe not found at $binary; run without -NoBuild first."
}

$stage = Join-Path $OutputDirectory "HotspotLink"
if (Test-Path $stage) {
    Remove-Item -LiteralPath $stage -Recurse -Force
}
New-Item -ItemType Directory -Path $stage -Force | Out-Null

Copy-Item -LiteralPath $binary -Destination (Join-Path $stage "hotspotlinkd.exe")
Copy-Item -LiteralPath (Join-Path $scriptDir "install.ps1") -Destination $stage
Copy-Item -LiteralPath (Join-Path $repoRoot "README.md") -Destination $stage

$zip = Join-Path $OutputDirectory ("HotspotLink-windows-" + $Configuration.ToLowerInvariant() + ".zip")
if (Test-Path $zip) {
    Remove-Item -LiteralPath $zip -Force
}
Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip -CompressionLevel Optimal

Write-Host "Packaged $Configuration build:"
Write-Host "  $zip"
Write-Host "Extract the zip, then run install.ps1 from an elevated PowerShell window."
