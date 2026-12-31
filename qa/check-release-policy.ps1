$ErrorActionPreference = 'Stop'
$policy = Join-Path $PSScriptRoot '../.github/scripts/release-policy.ps1'
$key = (Get-Content -LiteralPath (Join-Path $PSScriptRoot '../.github/control-center-update.pub') -Raw).Trim()
$official = 'SexyAhri/TauriDesktopKit'
$fork = 'example/TauriDesktopKit'

$cases = @(
    @{ repo = $official; event = 'push'; ref = 'branch'; protected = 'false'; key = ''; expected = 'false' },
    @{ repo = $official; event = 'workflow_dispatch'; ref = 'tag'; protected = 'true'; key = $key; expected = 'false' },
    @{ repo = $official; event = 'push'; ref = 'tag'; protected = 'true'; key = ''; error = 'official release requires' },
    @{ repo = $official.ToLowerInvariant(); event = 'push'; ref = 'tag'; protected = 'true'; key = ' '; error = 'official release requires' },
    @{ repo = $official; event = 'push'; ref = 'tag'; protected = 'true'; key = 'replacement'; error = 'differs from' },
    @{ repo = $official; event = 'push'; ref = 'tag'; protected = 'false'; key = $key; error = 'protected release tag' },
    @{ repo = $official; event = 'push'; ref = 'tag'; protected = 'true'; key = " $key "; expected = 'true' },
    @{ repo = $fork; event = 'push'; ref = 'tag'; protected = 'false'; key = ''; expected = 'false' },
    @{ repo = $fork; event = 'push'; ref = 'tag'; protected = 'true'; key = 'fork-key'; expected = 'true' },
    @{ repo = $fork; event = 'push'; ref = 'tag'; protected = 'false'; key = 'fork-key'; error = 'protected release tag' }
)
foreach ($case in $cases) {
    $actual = $failure = $null
    try {
        $actual = & $policy -Repository $case.repo -EventName $case.event -RefType $case.ref `
            -RefProtected $case.protected -PublicKey $case.key
    } catch {
        $failure = $_.Exception.Message
    }
    if ($case.error) {
        if ($failure -notlike "*$($case.error)*") { throw "Unexpected rejection for $($case.repo): $failure" }
    } elseif ($null -ne $failure -or $actual -cne $case.expected) {
        throw "Unexpected policy result for $($case.repo) $($case.ref): $actual $failure"
    }
}
Write-Host "Checked $($cases.Count) release policy cases."
