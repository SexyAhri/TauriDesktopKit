# Run from an interactive Windows session after npm ci in qa and examples/control-center.
[CmdletBinding()]
param([string] $Results)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (!$IsWindows) { throw 'Use pwsh on an interactive Windows desktop.' }
$original = $env:TAURI_CONFIG
Push-Location (Join-Path $PSScriptRoot '..')
try {
    $profileId = 'kit-qa-' + [guid]::NewGuid().ToString('N')
    $target = (cargo metadata --no-deps --locked --format-version 1 | ConvertFrom-Json).target_directory
    if (!$Results) { $Results = Join-Path $target "qa/$profileId" }
    $env:TAURI_CONFIG = @{
        identifier = 'dev.kit.qa.center'
        app = @{ appDirectoriesOverride = $profileId; withGlobalTauri = $true }
    } | ConvertTo-Json -Depth 4 -Compress
    npm.cmd run build --prefix examples/control-center
    cargo build --locked -p desktop-kit-demo
    node qa/layout.mjs $Results $profileId
    node qa/visibility.mjs $Results $profileId
    node qa/center.mjs $Results $profileId
    Write-Host "QA results in $Results. The isolated profile is in $target/debug/$profileId."
} finally {
    $env:TAURI_CONFIG = $original
    Pop-Location
}
