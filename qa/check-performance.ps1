# Run on an interactive Windows desktop. Use a new output directory for every run.
[CmdletBinding()]
param(
    [string] $Results,
    [ValidateRange(1, 20)] [int] $Starts = 5,
    [ValidateRange(2, 200)] [int] $Cycles = 12,
    [ValidateRange(0, 1440)] [int] $Minutes = 0,
    [ValidateRange(0, 100)] [int] $Rebuilds = 0
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (!$IsWindows) { throw 'Use pwsh on an interactive Windows desktop.' }
$original = $env:TAURI_CONFIG
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $profileId = 'kit-qa-' + [guid]::NewGuid().ToString('N')
    $target = (cargo metadata --no-deps --locked --format-version 1 | ConvertFrom-Json).target_directory
    if (!$Results) { $Results = Join-Path $target "qa/$profileId" }
    $dir = (New-Item -ItemType Directory -Path $Results).FullName
    $env:TAURI_CONFIG = @{
        identifier = if ($Rebuilds) { 'dev.kit.qa.rebuild' } else { 'dev.kit.qa.performance' }
        app = @{ appDirectoriesOverride = $profileId; withGlobalTauri = $true }
    } | ConvertTo-Json -Depth 4 -Compress
    npm.cmd run build --prefix examples/control-center
    cargo build --locked --release -p desktop-kit-demo
    Copy-Item -LiteralPath "$target/release/desktop-kit-demo.exe" -Destination $dir
    Write-Host "Isolated run in $dir ($profileId)"
    node qa/performance.mjs $dir $profileId $Starts $Cycles $Minutes $Rebuilds
} finally {
    $env:TAURI_CONFIG = $original
    Pop-Location
}
