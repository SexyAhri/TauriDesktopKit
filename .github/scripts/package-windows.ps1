# Run after package-release.ps1 and npm ci --prefix examples/control-center.
# No signing material is needed for a standalone installer. Signed updates are opt-in.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Destination,
    [string] $Tag,
    [string] $UpdateRepository
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (!$IsWindows) { throw 'Windows with PowerShell 7 is required.' }
$dir = (Get-Item -LiteralPath $Destination).FullName
$checksums = Join-Path $dir 'SHA256SUMS.txt'
if (!(Test-Path -LiteralPath $checksums -PathType Leaf)) { throw 'Pack and verify the scaffold first.' }
$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '../..'))
$target = if ($env:CARGO_TARGET_DIR) { [IO.Path]::GetFullPath($env:CARGO_TARGET_DIR) }
    else { Join-Path $root 'target' }
$manifest = Get-Content -Raw -LiteralPath "$root/examples/control-center/src-tauri/tauri.conf.json" | ConvertFrom-Json
$version = $manifest.version
if ($version -cnotmatch '^\d+\.\d+\.\d+$' -or ($Tag -and $Tag -cne "v$version")) {
    throw "Unexpected installer version $version for $Tag."
}
$prefix = "DesktopKit-v$version-windows-x64"
$exe = Join-Path $dir "$prefix.exe"
$installer = Join-Path $dir "$prefix-setup.exe"
$signature = "$installer.sig"
$feed = Join-Path $dir 'latest.json'
foreach ($file in $exe, $installer, $signature, $feed) {
    if (Test-Path -LiteralPath $file) { throw "Start with a clean distribution. Already exists: $file" }
}
if ($env:TAURI_SIGNING_PRIVATE_KEY -or $env:TAURI_SIGNING_PRIVATE_KEY_PATH -or $env:TAURI_SIGNING_PRIVATE_KEY_PASSWORD) {
    throw 'Only provide signing secrets to the signing step.'
}
$arguments = @('build', '--ci', '--no-sign', '--bundles', 'nsis')
if ($UpdateRepository) {
    if (!$Tag -or $UpdateRepository -cnotmatch '^[\w-]+/[\w.-]+$' -or !$env:DESKTOP_KIT_UPDATE_PUBLIC_KEY) {
        throw 'Signed updates require a release tag, repository and public key during build.'
    }
    $releases = "https://github.com/$UpdateRepository/releases"
    $config = @{
        plugins = @{ updater = @{
            endpoints = @("$releases/latest/download/latest.json")
            pubkey = $env:DESKTOP_KIT_UPDATE_PUBLIC_KEY.Trim()
            requireSignedVersion = $true
            allowDowngrades = $false
        } }
    }
    $arguments += @('--config', ($config | ConvertTo-Json -Depth 5 -Compress))
}
$previousConfig = $env:TAURI_CONFIG
$previousTarget = $env:CARGO_TARGET_DIR
Push-Location "$root/examples/control-center"
try {
    $env:TAURI_CONFIG = $null
    $env:CARGO_TARGET_DIR = $target
    node .\node_modules\@tauri-apps\cli\tauri.js @arguments '--' '--locked'
} finally {
    $env:TAURI_CONFIG = $previousConfig
    $env:CARGO_TARGET_DIR = $previousTarget
    Pop-Location
}
$source = Join-Path $target 'release/desktop-kit-demo.exe'
$bundle = Join-Path $target "release/bundle/nsis/$($manifest.productName)_$($version)_x64-setup.exe"
$script = Get-Content -Raw -LiteralPath "$target/release/nsis/x64/installer.nsi"
foreach ($expected in @(
    '!define ARCH "x64"', '!define INSTALLMODE "currentUser"', '!define ALLOWDOWNGRADES "false"',
    '!insertmacro MUI_LANGUAGE "SimpChinese"', '!insertmacro MUI_LANGUAGE "English"',
    '!insertmacro MUI_LANGDLL_DISPLAY',
    ('!define VERSION "' + $version + '"'), ('!define BUNDLEID "' + $manifest.identifier + '"')
)) {
    if (!$script.Contains($expected)) { throw "Installer configuration mismatch $expected" }
}
foreach ($file in $source, $bundle) {
    $stream = [IO.File]::OpenRead($file)
    try {
        if ($stream.Length -lt 1MB -or $stream.ReadByte() -ne 77 -or $stream.ReadByte() -ne 90) {
            throw "Expected a Windows executable $file"
        }
    } finally { $stream.Dispose() }
}
if ((Get-Item -LiteralPath $source).VersionInfo.ProductVersion -cne $version) { throw 'Application version mismatch.' }
if ($UpdateRepository) {
    $binary = [Text.Encoding]::ASCII.GetString([IO.File]::ReadAllBytes($source))
    foreach ($value in $config.plugins.updater.endpoints[0], $config.plugins.updater.pubkey) {
        if (!$binary.Contains($value)) { throw 'The configured updater was not embedded in this build.' }
    }
}
Copy-Item -LiteralPath $source -Destination $exe
Copy-Item -LiteralPath $bundle -Destination $installer
$lines = foreach ($file in $exe, $installer) {
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash.ToLowerInvariant()
    "$hash  $([IO.Path]::GetFileName($file))"
}
[IO.File]::AppendAllText($checksums, ($lines -join "`n") + "`n")
Write-Host "Verified current-user NSIS build for $version (x64). No installation was run."
