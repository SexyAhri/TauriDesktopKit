[CmdletBinding()]
param(
    [Parameter(Mandatory)] [string] $Destination,
    [Parameter(Mandatory)] [string] $Tag
)
$ErrorActionPreference = 'Stop'
$PSNativeCommandUseErrorActionPreference = $true
if (!$IsWindows) { throw 'Authenticode signing requires Windows.' }
if ($env:RUNNER_ENVIRONMENT -cne 'github-hosted') {
    throw 'Authenticode certificate import requires a GitHub-hosted Windows runner.'
}
if ($Tag -cnotmatch '^v[0-9]+\.[0-9]+\.[0-9]+$') { throw 'Expected a stable release tag.' }
$thumbprint = ([string] $env:DESKTOP_KIT_AUTHENTICODE_THUMBPRINT).Trim().ToUpperInvariant()
if ($thumbprint -cnotmatch '^[0-9A-F]{40}$') { throw 'Expected the code-signing certificate thumbprint.' }
$timestamp = $null
if (![Uri]::TryCreate($env:DESKTOP_KIT_AUTHENTICODE_TIMESTAMP_URL, [UriKind]::Absolute, [ref] $timestamp) -or
    $timestamp.Scheme -cne 'https' -or $timestamp.UserInfo -or !$timestamp.Host) {
    throw 'Expected an HTTPS Authenticode timestamp server.'
}
if (!$env:DESKTOP_KIT_AUTHENTICODE_PFX_BASE64 -or !$env:DESKTOP_KIT_AUTHENTICODE_PFX_PASSWORD) {
    throw 'Authenticode is enabled and its protected PFX credentials are missing.'
}

$dir = (Get-Item -LiteralPath $Destination).FullName
$prefix = "DesktopKit-$Tag-windows-x64"
$files = @("$prefix.exe", "$prefix-setup.exe")
$manifest = Join-Path $dir 'SHA256SUMS.txt'
$lines = @(Get-Content -LiteralPath $manifest)
if ((Test-Path -LiteralPath "$dir/latest.json") -or (Test-Path -LiteralPath "$dir/$prefix-setup.exe.sig")) {
    throw 'Sign the Windows files before generating the updater signature.'
}
$original = @{}
foreach ($name in $files) {
    $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath (Join-Path $dir $name)).Hash.ToLowerInvariant()
    $original[$name] = "$hash  $name"
    if (@($lines | Where-Object { $_ -ceq $original[$name] }).Count -ne 1) {
        throw "The build checksum is missing or duplicated for $name."
    }
}

$encodedPfx = $env:DESKTOP_KIT_AUTHENTICODE_PFX_BASE64
$password = $env:DESKTOP_KIT_AUTHENTICODE_PFX_PASSWORD
$env:DESKTOP_KIT_AUTHENTICODE_PFX_BASE64 = $null
$env:DESKTOP_KIT_AUTHENTICODE_PFX_PASSWORD = $null
$pfxBytes = $null
$certificate = $null
$store = $null
$imported = $false
try {
    $pfxBytes = [Convert]::FromBase64String($encodedPfx)
    $encodedPfx = $null
    if ([Security.Cryptography.X509Certificates.X509Certificate2]::GetCertContentType($pfxBytes) -ne 'Pfx') {
        throw 'Expected a PKCS12 code-signing certificate.'
    }
    $sdk = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Windows Kits/10/bin'
    $signTool = Get-ChildItem -LiteralPath $sdk -Directory -ErrorAction SilentlyContinue |
        Where-Object { $_.Name -cmatch '^\d+\.\d+\.\d+\.\d+$' } |
        Sort-Object { [version] $_.Name } -Descending |
        ForEach-Object { Join-Path $_.FullName 'x64/signtool.exe' } |
        Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } |
        Select-Object -First 1
    if (!$signTool) { throw 'The Windows SDK SignTool was not found.' }

    $store = [Security.Cryptography.X509Certificates.X509Store]::new('My', 'CurrentUser')
    $store.Open([Security.Cryptography.X509Certificates.OpenFlags]::ReadWrite)
    if ($store.Certificates.Find('FindByThumbprint', $thumbprint, $false).Count) {
        throw 'A certificate with this thumbprint already exists in the runner personal store.'
    }
    # UserKeySet without PersistKeySet lets SignTool access the temporary key
    # until the certificate is disposed. The PFX password stays in this process.
    $certificate = [Security.Cryptography.X509Certificates.X509Certificate2]::new(
        $pfxBytes, $password,
        [Security.Cryptography.X509Certificates.X509KeyStorageFlags]::UserKeySet
    )
    $password = $null
    [Array]::Clear($pfxBytes)
    $pfxBytes = $null
    if (!$certificate.HasPrivateKey -or $certificate.Thumbprint -cne $thumbprint) {
        throw 'The signing certificate does not match the configured thumbprint.'
    }
    $store.Add($certificate)
    $imported = $true
    $updated = @{}
    foreach ($name in $files) {
        $file = Join-Path $dir $name
        & $signTool sign /s My /sha1 $thumbprint /fd SHA256 /tr $timestamp.AbsoluteUri /td SHA256 $file | Out-Null
        $signature = Get-AuthenticodeSignature -LiteralPath $file
        if ($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Thumbprint -cne $thumbprint -or
            !$signature.TimeStamperCertificate) {
            throw "Windows rejected the Authenticode signature or timestamp for $name."
        }
        $hash = (Get-FileHash -Algorithm SHA256 -LiteralPath $file).Hash.ToLowerInvariant()
        $updated[$original[$name]] = "$hash  $name"
    }
    $next = foreach ($line in $lines) {
        if ($updated.ContainsKey($line)) { $updated[$line] } else { $line }
    }
    [IO.File]::WriteAllText($manifest, ($next -join "`n") + "`n")
    Write-Host 'Windows verified trusted and timestamped signatures on both release executables.'
} finally {
    try {
        if ($imported) { $store.Remove($certificate) }
    } finally {
        if ($store) { $store.Dispose() }
        if ($certificate) { $certificate.Dispose() }
        $encodedPfx = $password = $null
        if ($pfxBytes) { [Array]::Clear($pfxBytes) }
    }
}
