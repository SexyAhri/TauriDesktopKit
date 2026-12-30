# Run from the repository root in PowerShell 7 with Node, npm and Cargo installed.
param(
    [Parameter(Mandatory)] [string] $Destination,
    [string] $Tag
)

$ErrorActionPreference = 'Stop'
$version = (Get-Content -LiteralPath 'package.json' -Raw | ConvertFrom-Json).version
if ($Tag -and ($Tag -cnotmatch '^v[0-9]+\.[0-9]+\.[0-9]+$' -or $Tag -cne "v$version")) {
    throw "Expected tag v$version, received $Tag."
}

$dir = (New-Item -ItemType Directory -Path $Destination).FullName
$filename = npm.cmd pack --silent --pack-destination $dir
if ($LASTEXITCODE -or $filename -cne "create-tauri-desktop-kit-$version.tgz") {
    throw 'Unexpected scaffold package.'
}
$package = Join-Path $dir $filename
$export = Join-Path ([IO.Path]::GetTempPath()) ("kit-" + [guid]::NewGuid().ToString('N'))
npx.cmd --yes --offline --package $package create-tauri-desktop-kit $export --vendor-only
if ($LASTEXITCODE) { throw 'Could not export the kit from the packed CLI.' }

$vendor = Join-Path $export 'vendor'
$versions = Get-Content -LiteralPath "$vendor/versions.json" -Raw | ConvertFrom-Json
if ($versions.generator -cne $version) { throw 'The exported kit has a different version.' }
if ((Get-FileHash -LiteralPath "$vendor/LICENSE").Hash -ne (Get-FileHash -LiteralPath LICENSE).Hash) {
    throw 'The exported license does not match the repository.'
}
cargo metadata --no-deps --format-version 1 --manifest-path "$vendor/tauri-desktop-kit/Cargo.toml" | Out-Null
if ($LASTEXITCODE) { throw 'Invalid exported Cargo manifest.' }

$zip = Join-Path $dir "TauriDesktopKit-v$version-vendor.zip"
[IO.Compression.ZipFile]::CreateFromDirectory($export, $zip)
$lines = foreach ($path in @($package, $zip)) {
    $digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant()
    "$digest  $([IO.Path]::GetFileName($path))"
}
[IO.File]::WriteAllText((Join-Path $dir 'SHA256SUMS.txt'), ($lines -join "`n") + "`n")
