# A workspace build unifies Cargo features and can hide missing dependencies.
[CmdletBinding()]
param()
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
Push-Location (Join-Path $PSScriptRoot '../..')
try {
    $metadata = cargo metadata --locked --no-deps --format-version 1 | ConvertFrom-Json
    $kit = $metadata.packages | Where-Object name -eq 'tauri-desktop-kit'
    $features = @($kit.features.PSObject.Properties.Name | Where-Object { $_ -ne 'default' } | Sort-Object)
    if (!$features.Count) { throw 'Could not find library features.' }
    cargo check --locked --lib -p tauri-desktop-kit --no-default-features
    foreach ($feature in $features) {
        Write-Host "Checking $feature in isolation"
        cargo check --locked --lib -p tauri-desktop-kit --no-default-features --features $feature
    }
    Write-Host "Checked the minimal library and $($features.Count) isolated features."
} finally {
    Pop-Location
}
