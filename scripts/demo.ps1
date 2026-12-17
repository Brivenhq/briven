<#
.SYNOPSIS
Runs every Invariant demo scenario against a healthy and a regressed mock.

.DESCRIPTION
Builds both binaries with the locked dependencies (unless -NoBuild). For each
scenario, starts invariant-mock on a free loopback port in healthy mode and in
the mode that breaks that scenario, runs the scenario's example contract
against each, stops the mock and prints the outcomes side by side. Exits 0 only
when every healthy run exits 0 and every regressed run exits 1.
Verified with Windows PowerShell 5.1 on Windows. Written to also run in
PowerShell 7 on Windows, macOS and Linux, but that has not been verified.
#>
param([switch]$NoBuild)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$PSNativeCommandUseErrorActionPreference = $false

$root = Split-Path -Parent $PSScriptRoot
$exe = if ($env:OS -eq 'Windows_NT') { '.exe' } else { '' }
$cli = Join-Path $root "target/debug/invariant$exe"
$mock = Join-Path $root "target/debug/invariant-mock$exe"

$scenarios = @(
    @{ Name = 'amount changes on read'; Contract = 'examples/invoice.contract.json'; Regressed = 'regression' },
    @{ Name = 'idempotent replay'; Contract = 'examples/payment-idempotency.contract.json'; Regressed = 'duplicate-replay' }
)

# Starts the mock in $Mode, runs $Contract against it, stops the mock and
# returns the CLI exit code.
function Invoke-Scenario([string]$Mode, [string]$Contract) {
    $start = New-Object System.Diagnostics.ProcessStartInfo
    $start.FileName = $mock
    $start.Arguments = "--mode $Mode --port 0"
    $start.UseShellExecute = $false
    $start.RedirectStandardOutput = $true
    $server = [System.Diagnostics.Process]::Start($start)
    try {
        # The mock prints its origin only after it has bound the port.
        $ready = $server.StandardOutput.ReadLineAsync()
        if (-not $ready.Wait(10000) -or $null -eq $ready.Result) {
            throw "invariant-mock ($Mode) did not report readiness within 10 s"
        }
        $origin = $ready.Result.Trim()
        if ($origin -notmatch '^http://127\.0\.0\.1:[0-9]+$') {
            throw "invariant-mock printed an unexpected readiness line"
        }
        Write-Host ""
        Write-Host "== $($Mode): invariant-mock at $origin"
        Write-Host "> invariant run $Contract --base-url $origin"
        & $cli run (Join-Path $root $Contract) --base-url $origin | Out-Host
        $code = $LASTEXITCODE
        Write-Host "exit code: $code"
        return $code
    }
    finally {
        if (-not $server.HasExited) {
            $server.Kill()
            [void]$server.WaitForExit(10000)
        }
        $server.Dispose()
    }
}

Push-Location $root
try {
    if (-not $NoBuild) {
        cargo build --locked -p invariant -p invariant-mock
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
    }
    foreach ($path in @($cli, $mock)) {
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "missing binary: $path" }
    }

    $rows = @()
    foreach ($s in $scenarios) {
        Write-Host ""
        Write-Host "#### scenario: $($s.Name) ($($s.Contract))"
        $healthy = Invoke-Scenario 'healthy' $s.Contract
        $regressed = Invoke-Scenario $s.Regressed $s.Contract
        $rows += [pscustomobject]@{ Scenario = $s.Name; Mode = $s.Regressed; Healthy = $healthy; Regressed = $regressed }
    }

    Write-Host ""
    Write-Host "== side by side (expected: healthy exit 0, regressed exit 1)"
    Write-Host ("{0,-24} {1,-9} {2,-32} {3}" -f 'scenario', 'healthy', 'regressed (mock mode)', 'verdict')
    $failed = 0
    foreach ($r in $rows) {
        $ok = ($r.Healthy -eq 0) -and ($r.Regressed -eq 1)
        if (-not $ok) { $failed++ }
        $verdict = if ($ok) { 'as expected' } else { 'UNEXPECTED' }
        $regressedCell = "exit $($r.Regressed) ($($r.Mode))"
        Write-Host ("{0,-24} {1,-9} {2,-32} {3}" -f $r.Scenario, "exit $($r.Healthy)", $regressedCell, $verdict)
    }
    if ($failed -gt 0) { exit 1 }
    Write-Host "demo passed: every scenario passes when healthy and is caught when regressed"
    exit 0
}
finally {
    Pop-Location
}
