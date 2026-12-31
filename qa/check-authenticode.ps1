$ErrorActionPreference = 'Stop'
if (!$IsWindows) { throw 'Use PowerShell 7 on Windows to check the signing guards.' }

$sign = Join-Path $PSScriptRoot '../.github/scripts/sign-authenticode.ps1'
$tag = 'v2.0.1'
$prefix = "DesktopKit-$tag-windows-x64"
$appName = "$prefix.exe"
$installerName = "$prefix-setup.exe"
$inputValues = @{
    DESKTOP_KIT_AUTHENTICODE_THUMBPRINT = 'A' * 40
    DESKTOP_KIT_AUTHENTICODE_TIMESTAMP_URL = 'https://timestamp.example.invalid'
    DESKTOP_KIT_AUTHENTICODE_PFX_BASE64 = 'not-base64'
    DESKTOP_KIT_AUTHENTICODE_PFX_PASSWORD = 'test-only'
}
foreach ($name in $inputValues.Keys) {
    if (Test-Path -LiteralPath "Env:$name") {
        throw 'Run the guard checks without Authenticode configuration or credentials.'
    }
}

$fixture = [IO.Directory]::CreateTempSubdirectory('kit-authenticode-qa-')
$destination = $fixture.FullName
$app = Join-Path $destination $appName
$installer = Join-Path $destination $installerName
$checksums = Join-Path $destination 'SHA256SUMS.txt'
$feed = Join-Path $destination 'latest.json'
$signature = "$installer.sig"
$previousRunner = $env:RUNNER_ENVIRONMENT

function Get-KitFixtureState {
    Get-ChildItem -LiteralPath $destination -File | Sort-Object Name | ForEach-Object {
        "$($_.Name) $((Get-FileHash -LiteralPath $_.FullName).Hash)"
    }
}

try {
    [IO.File]::WriteAllText($app, 'fixture executable filename, no PE content')
    [IO.File]::WriteAllText($installer, 'fixture installer filename, no PE content')
    $appHash = (Get-FileHash -LiteralPath $app).Hash.ToLowerInvariant()
    $installerHash = (Get-FileHash -LiteralPath $installer).Hash.ToLowerInvariant()
    $appEntry = "$appHash  $appName"
    $installerEntry = "$installerHash  $installerName"
    $manifest = "$appEntry`n$installerEntry`n"

    $cases = @(
        @{ name = 'self-hosted signing'; runner = 'self-hosted'; error = 'requires a GitHub-hosted Windows runner.' },
        @{ name = 'non-release tag'; tag = 'preview'; error = 'Expected a stable release tag.' },
        @{ name = 'missing certificate thumbprint'; field = 'THUMBPRINT'; value = ''; error = 'Expected the code-signing certificate thumbprint.' },
        @{ name = 'relative timestamp URL'; field = 'TIMESTAMP_URL'; value = '/timestamp'; error = 'timestamp server.' },
        @{ name = 'HTTP timestamp URL'; field = 'TIMESTAMP_URL'; value = 'http://timestamp.example.invalid'; error = 'timestamp server.' },
        @{ name = 'timestamp URL with user info'; field = 'TIMESTAMP_URL'; value = 'https://user@timestamp.example.invalid'; error = 'timestamp server.' },
        @{ name = 'missing PFX'; field = 'PFX_BASE64'; value = ''; error = 'protected PFX credentials are missing.' },
        @{ name = 'missing password'; field = 'PFX_PASSWORD'; value = ''; error = 'protected PFX credentials are missing.' },
        @{ name = 'installer no longer matches'; manifest = "$appEntry`n"; error = "The build checksum is missing or duplicated for $installerName." },
        @{ name = 'duplicate app checksum'; manifest = "$appEntry`n$manifest"; error = "The build checksum is missing or duplicated for $appName." },
        @{ name = 'updater feed already emitted'; sidecar = $feed; error = 'Sign the Windows files before generating the updater signature.' },
        @{ name = 'updater signature already emitted'; sidecar = $signature; error = 'Sign the Windows files before generating the updater signature.' },
        @{ name = 'malformed PFX base64'; exception = [FormatException] },
        @{
            name = 'decoded bytes are not a PFX'; field = 'PFX_BASE64'; value = 'bm90IGEgcGZ4'
            exception = [Security.Cryptography.CryptographicException]
        }
    )

    foreach ($case in $cases) {
        $env:RUNNER_ENVIRONMENT = $case.runner ?? 'github-hosted'
        foreach ($name in $inputValues.Keys) {
            Set-Item -LiteralPath "Env:$name" -Value $inputValues[$name]
        }
        if ($case.field) {
            Set-Item -LiteralPath "Env:DESKTOP_KIT_AUTHENTICODE_$($case.field)" -Value $case.value
        }
        [IO.File]::WriteAllText($checksums, ($case.manifest ?? $manifest))
        if ($case.sidecar) { [IO.File]::WriteAllText($case.sidecar, 'updater fixture') }

        $before = @(Get-KitFixtureState)
        $failure = $null
        try {
            & $sign -Destination $destination -Tag ($case.tag ?? $tag)
        } catch {
            $failure = $_.Exception
        }
        if (!$failure) { throw "$($case.name) was accepted." }
        if ($case.exception) {
            while ($failure -and !$case.exception.IsInstanceOfType($failure)) { $failure = $failure.InnerException }
            if (!$failure) { throw "Unexpected exception type for $($case.name)." }
            if ((Test-Path Env:DESKTOP_KIT_AUTHENTICODE_PFX_BASE64) -or (Test-Path Env:DESKTOP_KIT_AUTHENTICODE_PFX_PASSWORD)) {
                throw "$($case.name) left signing credentials in the process environment."
            }
        } elseif (!$failure.Message.Contains($case.error)) {
            throw "Unexpected error for $($case.name). $($failure.Message)"
        }
        $after = @(Get-KitFixtureState)
        if (Compare-Object -ReferenceObject $before -DifferenceObject $after) {
            throw "$($case.name) modified the fixture distribution."
        }
        if ($case.sidecar) { Remove-Item -LiteralPath $case.sidecar }
    }
    Write-Host "Verified $($cases.Count) Authenticode failure cases. No certificate store or real signing key was used."
} finally {
    $env:RUNNER_ENVIRONMENT = $previousRunner
    foreach ($name in $inputValues.Keys) {
        Remove-Item -LiteralPath "Env:$name" -ErrorAction SilentlyContinue
    }
    foreach ($file in @($app, $installer, $checksums, $feed, $signature)) {
        if (Test-Path -LiteralPath $file -PathType Leaf) { Remove-Item -LiteralPath $file }
    }
    [IO.Directory]::Delete($destination)
}
