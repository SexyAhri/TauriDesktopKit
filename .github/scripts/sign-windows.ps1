# Only this step receives the updater signing key. No builds or installation here.
[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Destination,
    [Parameter(Mandatory)] [string] $Tag,
    [Parameter(Mandatory)] [string] $UpdateRepository
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if ($Tag -cnotmatch '^v\d+\.\d+\.\d+$' -or $UpdateRepository -cnotmatch '^[\w-]+/[\w.-]+$' -or
    !($env:TAURI_SIGNING_PRIVATE_KEY -or $env:TAURI_SIGNING_PRIVATE_KEY_PATH)) {
    throw 'Expected a release tag, repository and a Tauri updater signing key.'
}
$version = $Tag.Substring(1)
$dir = (Get-Item -LiteralPath $Destination).FullName
$name = "DesktopKit-$Tag-windows-x64-setup.exe"
$installer = Join-Path $dir $name
$checksums = Join-Path $dir 'SHA256SUMS.txt'
$signature = "$installer.sig"
$feed = Join-Path $dir 'latest.json'
if ((Test-Path -LiteralPath $signature) -or (Test-Path -LiteralPath $feed)) {
    throw 'Start with an unsigned build.'
}
$hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $installer).Hash.ToLowerInvariant()
if ((Get-Content -LiteralPath $checksums) -cnotcontains "$hash  $name") {
    throw 'The installer does not match the verified build.'
}
$cli = Join-Path $PSScriptRoot '../../examples/control-center/node_modules/@tauri-apps/cli/tauri.js'
node $cli signer sign --app-version $version $installer | Out-Null
$latest = @{
    version = $version
    pub_date = [DateTime]::UtcNow.ToString("yyyy-MM-ddTHH:mm:ssZ")
    platforms = @{ 'windows-x86_64' = @{
        signature = [IO.File]::ReadAllText($signature).Trim()
        url = "https://github.com/$UpdateRepository/releases/download/$Tag/$name"
    } }
}
[IO.File]::WriteAllText($feed, ($latest | ConvertTo-Json -Depth 5) + "`n")
$lines = foreach ($file in $signature, $feed) {
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash.ToLowerInvariant()
    "$hash  $([IO.Path]::GetFileName($file))"
}
[IO.File]::AppendAllText($checksums, ($lines -join "`n") + "`n")
