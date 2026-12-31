[CmdletBinding()]
param(
    [string] $Repository = $env:GITHUB_REPOSITORY,
    [string] $EventName = $env:GITHUB_EVENT_NAME,
    [string] $RefType = $env:GITHUB_REF_TYPE,
    [string] $RefProtected = $env:GITHUB_REF_PROTECTED,
    [string] $PublicKey = $env:DESKTOP_KIT_UPDATE_PUBLIC_KEY
)
$ErrorActionPreference = 'Stop'
if ($EventName -cne 'push' -or $RefType -cne 'tag') {
    return 'false'
}

$key = ([string] $PublicKey).Trim()
if ($Repository -ieq 'SexyAhri/TauriDesktopKit') {
    $publishedKey = (Get-Content -LiteralPath (Join-Path $PSScriptRoot '../control-center-update.pub') -Raw).Trim()
    if (!$key) { throw 'The official release requires DESKTOP_KIT_UPDATE_PUBLIC_KEY.' }
    if (!$publishedKey -or $key -cne $publishedKey) {
        throw 'The update key differs from the one trusted by installed Control Center clients.'
    }
}
if (!$key) { return 'false' }
if ($RefProtected -cne 'true') { throw 'Signed updates require a protected release tag.' }
return 'true'
