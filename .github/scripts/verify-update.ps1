# Parse the generated feed and verify the actual installer with the app's updater.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Destination,
    [Parameter(Mandatory)] [string] $Tag,
    [Parameter(Mandatory)] [string] $UpdateRepository
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (!$env:DESKTOP_KIT_UPDATE_PUBLIC_KEY -or $env:TAURI_SIGNING_PRIVATE_KEY -or
    $env:TAURI_SIGNING_PRIVATE_KEY_PATH -or $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) {
    throw 'Only the public key should be available to the verifier.'
}
$dir = (Get-Item -LiteralPath $Destination).FullName
$name = "DesktopKit-$Tag-windows-x64-setup.exe"
$feed = Get-Content -Raw -LiteralPath "$dir/latest.json" | ConvertFrom-Json
$entry = $feed.platforms.'windows-x86_64'
if ("v$($feed.version)" -cne $Tag -or
    $entry.url -cne "https://github.com/$UpdateRepository/releases/download/$Tag/$name" -or
    $entry.signature -cne [IO.File]::ReadAllText("$dir/$name.sig").Trim()) {
    throw 'Updater manifest does not match this release.'
}
$previous = $env:DESKTOP_KIT_UPDATE_DIST
try {
    $env:DESKTOP_KIT_UPDATE_DIST = $dir
    $verified = cargo test --locked --features updater --lib updater::tests::release_bundle -- --ignored --exact
    $verified | Write-Host
    if (!($verified -match '^test result: ok\. 1 passed;')) { throw 'Signed installer verification did not run.' }
} finally {
    $env:DESKTOP_KIT_UPDATE_DIST = $previous
}
