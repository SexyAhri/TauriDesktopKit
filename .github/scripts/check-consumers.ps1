# Build three real, independent applications using the release archive.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Distribution,
    [Parameter(Mandatory)] [string] $Destination
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
$packages = @(Get-ChildItem -LiteralPath $Distribution -File -Filter 'create-tauri-desktop-kit-*.tgz')
if ($packages.Count -ne 1) { throw 'Expected one scaffold archive.' }
$dir = (New-Item -ItemType Directory -Path $Destination).FullName
$previousTarget = $env:CARGO_TARGET_DIR
$previousConfig = $env:TAURI_CONFIG
$target = if ($previousTarget) { [IO.Path]::GetFullPath($previousTarget) }
    else { [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../../target')) }
foreach ($preset in 'desktop', 'tray', 'widget') {
    $app = Join-Path $dir "kit-$preset"
    $options = @('--template', $preset, '--identifier', "dev.kit.check.$preset")
    if ($preset -eq 'tray') { $options += @('--window', 'native') }
    if ($preset -eq 'widget') { $options += @('--features', 'window-state') }
    npx.cmd --offline --yes --package $packages[0].FullName create-tauri-desktop-kit $app --yes @options
    $cli = @('--offline', '--yes', '--package', $packages[0].FullName, 'create-tauri-desktop-kit')
    npx.cmd @cli add events,plugins --project $app
    npx.cmd @cli doctor $app
    npx.cmd @cli rollback $app
    $diff = npx.cmd @cli diff $app --json | ConvertFrom-Json
    if ($diff.changes.Count -or $diff.conflicts.Count) { throw "Rollback mismatch for $preset." }
    Push-Location $app
    try {
        $env:CARGO_TARGET_DIR = $target
        $env:TAURI_CONFIG = @{app=@{appDirectoriesOverride=(Join-Path $app 'qa-profile')}} | ConvertTo-Json -Compress
        npm.cmd install --prefer-offline --no-audit --no-fund
        npm.cmd run build
        cargo generate-lockfile --manifest-path src-tauri/Cargo.toml
        cargo build --locked --manifest-path src-tauri/Cargo.toml
        npx.cmd @cli doctor $app
    } finally {
        $env:CARGO_TARGET_DIR = $previousTarget
        $env:TAURI_CONFIG = $previousConfig
        Pop-Location
    }
}
