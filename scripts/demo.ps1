<#
.SYNOPSIS
Runs the Invariant local demo: healthy mock, then regression mock.

.DESCRIPTION
Builds both binaries with the locked dependencies (unless -NoBuild), starts
invariant-mock on a free loopback port in each mode, runs
examples/invoice.contract.json against it, prints the outcomes and stops the
mock. Exits 0 only when healthy exits 0 and regression exits 1.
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
$contract = Join-Path $root 'examples/invoice.contract.json'

Push-Location $root
try {
    if (-not $NoBuild) {
        cargo build --locked -p invariant -p invariant-mock
        if ($LASTEXITCODE -ne 0) { throw "cargo build failed with exit code $LASTEXITCODE" }
    }
    foreach ($path in @($cli, $mock)) {
        if (-not (Test-Path -LiteralPath $path -PathType Leaf)) { throw "missing binary: $path" }
    }

    $results = @()
    foreach ($case in @(@{ Mode = 'healthy'; Expected = 0 }, @{ Mode = 'regression'; Expected = 1 })) {
        $start = New-Object System.Diagnostics.ProcessStartInfo
        $start.FileName = $mock
        $start.Arguments = "--mode $($case.Mode) --port 0"
        $start.UseShellExecute = $false
        $start.RedirectStandardOutput = $true
        $server = [System.Diagnostics.Process]::Start($start)
        try {
            # The mock prints its origin only after it has bound the port.
            $ready = $server.StandardOutput.ReadLineAsync()
            if (-not $ready.Wait(10000) -or $null -eq $ready.Result) {
                throw "invariant-mock ($($case.Mode)) did not report readiness within 10 s"
            }
            $origin = $ready.Result.Trim()
            if ($origin -notmatch '^http://127\.0\.0\.1:[0-9]+$') {
                throw "invariant-mock printed an unexpected readiness line"
            }
            Write-Host ""
            Write-Host "== $($case.Mode): invariant-mock at $origin"
            Write-Host "> invariant run examples/invoice.contract.json --base-url $origin"
            & $cli run $contract --base-url $origin
            $code = $LASTEXITCODE
            Write-Host "exit code: $code"
            $results += [pscustomobject]@{ Mode = $case.Mode; Exit = $code; Expected = $case.Expected }
        }
        finally {
            if (-not $server.HasExited) {
                $server.Kill()
                [void]$server.WaitForExit(10000)
            }
            $server.Dispose()
        }
    }

    Write-Host ""
    Write-Host "== outcomes"
    $failed = 0
    foreach ($r in $results) {
        $verdict = if ($r.Exit -eq $r.Expected) { 'as expected' } else { $failed++; 'UNEXPECTED' }
        Write-Host ("{0,-10} exit {1} (expected {2}) {3}" -f $r.Mode, $r.Exit, $r.Expected, $verdict)
    }
    if ($failed -gt 0) { exit 1 }
    Write-Host "demo passed: healthy exit 0, regression exit 1 (1000 created, 1001 retrieved)"
    exit 0
}
finally {
    Pop-Location
}
