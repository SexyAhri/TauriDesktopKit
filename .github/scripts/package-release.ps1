# Run from the repository root in PowerShell 7 with Node, npm and Cargo installed.
param(
    [Parameter(Mandatory)] [string] $Destination,
    [string] $Tag
)

$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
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
$temp = [IO.Path]::GetFullPath([IO.Path]::GetTempPath())
$export = Join-Path $temp ("kit-" + [guid]::NewGuid().ToString('N'))
$created = $null
$zip = Join-Path $dir "TauriDesktopKit-v$version-vendor.zip"
try {
    $created = New-Item -ItemType Directory -Path $export
    npx.cmd --yes --offline --package $package create-tauri-desktop-kit $export --vendor-only
    node qa/check-release.mjs $export $package
    cargo metadata --no-deps --format-version 1 --manifest-path "$export/vendor/tauri-desktop-kit/Cargo.toml" | Out-Null
    [IO.Compression.ZipFile]::CreateFromDirectory($export, $zip)
} finally {
    if ($created -and (Test-Path -LiteralPath $export)) {
        $folder = Get-Item -LiteralPath $export -Force
        if ($folder.FullName -cne $created.FullName -or $folder.LinkType -or
            $folder.Parent.FullName -ne [IO.Path]::TrimEndingDirectorySeparator($temp) -or
            $folder.Name -cnotmatch '^kit-[a-f0-9]{32}$') {
            throw "Refusing to remove unexpected temporary folder $export."
        }
        Remove-Item -LiteralPath $folder.FullName -Recurse -Force
    }
}
$lines = foreach ($path in @($package, $zip)) {
    $digest = (Get-FileHash -Algorithm SHA256 -LiteralPath $path).Hash.ToLowerInvariant()
    "$digest  $([IO.Path]::GetFileName($path))"
}
[IO.File]::WriteAllText((Join-Path $dir 'SHA256SUMS.txt'), ($lines -join "`n") + "`n")
