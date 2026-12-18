<#
.SYNOPSIS
Runs every Briven demo scenario against a healthy and a regressed mock.

.DESCRIPTION
Builds both binaries with the locked dependencies (unless -NoBuild). For each
scenario, starts briven-mock on a free loopback port in the scenario's healthy
mode and in the mode that breaks that scenario, runs the scenario's contract
against each, stops the mock and prints the outcomes side by side. Exits 0 only
when every healthy run exits 0 and every regressed run exits 1.
The Stripe scenarios run the contracts/stripe-test pack against the local
Stripe-shaped mock. Nothing here contacts Stripe or any other remote host.
The binaries are taken from Cargo's target directory: CARGO_TARGET_DIR when it
is set, target/ in the repository otherwise.
Verified with Windows PowerShell 5.1 on Windows. Written to also run in
PowerShell 7 on Windows, macOS and Linux, but that has not been verified.
#>
param([switch]$NoBuild)

$ErrorActionPreference = 'Stop'
Set-StrictMode -Version Latest
$PSNativeCommandUseErrorActionPreference = $false

$root = Split-Path -Parent $PSScriptRoot
$exe = if ($env:OS -eq 'Windows_NT') { '.exe' } else { '' }
# Cargo reads a relative CARGO_TARGET_DIR from where it runs, which is $root.
$targetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { 'target' }
if (-not [System.IO.Path]::IsPathRooted($targetDir)) { $targetDir = Join-Path $root $targetDir }
$cli = Join-Path $targetDir "debug/briven$exe"
$mock = Join-Path $targetDir "debug/briven-mock$exe"

$scenarios = @(
    @{ Name = 'amount changes on read'; Contract = 'examples/invoice.contract.json'; Healthy = 'healthy'; Regressed = 'regression'; Variable = '' },
    @{ Name = 'idempotent replay'; Contract = 'examples/payment-idempotency.contract.json'; Healthy = 'healthy'; Regressed = 'duplicate-replay'; Variable = '' },
    @{ Name = 'stripe amount integrity'; Contract = 'contracts/stripe-test/payment-intent-amount.contract.json'; Healthy = 'stripe'; Regressed = 'stripe-amount-drift'; Variable = 'STRIPE_TEST_KEY' },
    @{ Name = 'stripe idempotent replay'; Contract = 'contracts/stripe-test/payment-intent-idempotency.contract.json'; Healthy = 'stripe'; Regressed = 'stripe-replay-duplicates'; Variable = 'STRIPE_TEST_KEY' },
    @{ Name = 'stripe list uniqueness'; Contract = 'contracts/stripe-test/invoice-item-pagination.contract.json'; Healthy = 'stripe'; Regressed = 'stripe-page-overlap'; Variable = 'STRIPE_TEST_KEY' },
    @{ Name = 'stripe list completeness'; Contract = 'contracts/stripe-test/invoice-item-pagination.contract.json'; Healthy = 'stripe'; Regressed = 'stripe-page-gap'; Variable = 'STRIPE_TEST_KEY' },
    @{ Name = 'stripe invoice total'; Contract = 'contracts/stripe-test/invoice-total.contract.json'; Healthy = 'stripe'; Regressed = 'stripe-invoice-total-drift'; Variable = 'STRIPE_TEST_KEY' }
)

# A fake key that only the local mock accepts. It replaces the variable for the
# briven process alone and the previous value is restored afterwards, so a real
# key in your environment is never read or sent by this script.
$demoKey = 'sk_test_mock_briven_local_only'

# Starts the mock in $Mode, runs $Contract against it, stops the mock and
# returns the CLI exit code.
function Invoke-Scenario([string]$Mode, [string]$Contract, [string]$Variable) {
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
            throw "briven-mock ($Mode) did not report readiness within 10 s"
        }
        $origin = $ready.Result.Trim()
        if ($origin -notmatch '^http://127\.0\.0\.1:[0-9]+$') {
            throw "briven-mock printed an unexpected readiness line"
        }
        $arguments = @('run', (Join-Path $root $Contract), '--base-url', $origin)
        $shown = "briven run $Contract --base-url $origin"
        if ($Variable) {
            $arguments += @('--allow-env', $Variable)
            $shown += " --allow-env $Variable"
        }
        Write-Host ""
        Write-Host "== $($Mode): briven-mock at $origin"
        Write-Host "> $shown"
        $previous = $null
        if ($Variable) {
            $previous = [Environment]::GetEnvironmentVariable($Variable, 'Process')
            [Environment]::SetEnvironmentVariable($Variable, $demoKey, 'Process')
        }
        try {
            & $cli @arguments | Out-Host
            $code = $LASTEXITCODE
        }
        finally {
            if ($Variable) {
                [Environment]::SetEnvironmentVariable($Variable, $previous, 'Process')
            }
        }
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
        cargo build --locked -p briven -p briven-mock
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
    }
    foreach ($path in @($cli, $mock)) {
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "missing binary: $path" }
    }

    $rows = @()
    foreach ($s in $scenarios) {
        Write-Host ""
        Write-Host "#### scenario: $($s.Name) ($($s.Contract))"
        $healthy = Invoke-Scenario $s.Healthy $s.Contract $s.Variable
        $regressed = Invoke-Scenario $s.Regressed $s.Contract $s.Variable
        $rows += [pscustomobject]@{ Scenario = $s.Name; Mode = $s.Regressed; Healthy = $healthy; Regressed = $regressed }
    }

    Write-Host ""
    Write-Host "== side by side (expected: healthy exit 0, regressed exit 1)"
    Write-Host ("{0,-25} {1,-9} {2,-38} {3}" -f 'scenario', 'healthy', 'regressed (mock mode)', 'verdict')
    $failed = 0
    foreach ($r in $rows) {
        $ok = ($r.Healthy -eq 0) -and ($r.Regressed -eq 1)
        if (-not $ok) { $failed++ }
        $verdict = if ($ok) { 'as expected' } else { 'UNEXPECTED' }
        $regressedCell = "exit $($r.Regressed) ($($r.Mode))"
        Write-Host ("{0,-25} {1,-9} {2,-38} {3}" -f $r.Scenario, "exit $($r.Healthy)", $regressedCell, $verdict)
    }
    if ($failed -gt 0) { exit 1 }
    Write-Host "demo passed: every scenario passes when healthy and is caught when regressed"
    exit 0
}
finally {
    Pop-Location
}
