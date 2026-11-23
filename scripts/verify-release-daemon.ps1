# Verify the *release* daemon: start, pipeline EOF, heartbeat and stop.
#
# The independent review found that the release build's daemon could not start at all
# (`exit 1`, `0x80070057`) while the debug build worked and the `detached_stdio`
# harness still reported success. This script is the product-level check that would
# have caught it:
#
# 1. `daemon start` is run with its stdout **and** stderr redirected to pipes. The
#    command may only return once those pipes reach end-of-file — the property that
#    fails when the daemon inherits them.
# 2. The daemon must then be running with a fresh heartbeat.
# 3. `daemon stop` must stop it, and `status` must agree.
#
# Run it against a release build. Every child has a deadline, and the `finally` block
# stops any sensor and deletes its temporary data directory whatever happened.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify-release-daemon.ps1 `
#       -Exe target\release\screensense.exe [-TimeoutSec 120]
param(
    [Parameter(Mandatory = $false)][string]$Exe = "target\release\screensense.exe",
    [int]$TimeoutSec = 120
)

$ErrorActionPreference = "Stop"
$exePath = (Resolve-Path -LiteralPath $Exe).Path
$data = Join-Path $env:TEMP ("screensense-release-" + [guid]::NewGuid().ToString("N"))
$config = $data + ".toml"
$deadline = (Get-Date).AddSeconds($TimeoutSec)
$failed = 0
$report = Join-Path $env:TEMP "screensense-release-daemon.log"
Set-Content -Path $report -Value "release daemon verification $(Get-Date -Format o)" -Encoding utf8

function Write-Report {
    param([string]$Line)
    Add-Content -Path $report -Value $Line -Encoding utf8
    Write-Host $Line
}

function Assert-Time {
    if ((Get-Date) -gt $deadline) { throw "the run exceeded its ${TimeoutSec}s budget" }
}

# Run one command with both streams captured, and fail unless they reach EOF.
function Invoke-Piped {
    param([string[]]$Arguments, [int]$StepSeconds = 30)
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $exePath
    $psi.Arguments = ($Arguments | ForEach-Object { '"' + ($_ -replace '"', '\"') + '"' }) -join ' '
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    [void]$proc.Start()
    $outTask = $proc.StandardOutput.ReadToEndAsync()
    $errTask = $proc.StandardError.ReadToEndAsync()
    $exited = $proc.WaitForExit($StepSeconds * 1000)
    if (-not $exited) {
        try { $proc.Kill() } catch { }
        throw "a screensense command did not exit within ${StepSeconds}s: $($Arguments -join ' ')"
    }
    # The exit status alone is not enough: the pipes must close without the daemon
    # holding them. This is the check the release build failed.
    if (-not $outTask.Wait(3000)) { throw "stdout did not reach end-of-file: $($Arguments -join ' ')" }
    if (-not $errTask.Wait(3000)) { throw "stderr did not reach end-of-file: $($Arguments -join ' ')" }
    return @{ Code = $proc.ExitCode; Out = $outTask.Result; Err = $errTask.Result }
}

try {
    Assert-Time
    Write-Report "binary: $exePath"
    $version = (Invoke-Piped @("--version")).Out.Trim()
    Write-Report "version: $version"

    $started = Get-Date
    $start = Invoke-Piped @("--data-dir", $data, "--config", $config, "daemon", "start")
    $startMs = [int]((Get-Date) - $started).TotalMilliseconds
    Write-Report ("daemon start: exit {0} in {1} ms, stdout [{2}]" -f $start.Code, $startMs, $start.Out.Trim())
    if ($start.Code -ne 0) {
        Write-Report ("[!!] daemon start failed: {0}" -f $start.Err.Trim())
        $failed = 1
        throw "the release daemon did not start"
    }

    Assert-Time
    $status = Invoke-Piped @("--data-dir", $data, "--config", $config, "status")
    $line = (($status.Out -split "`n") | Select-String "Sensor:").Line
    Write-Report ("status: {0}" -f $line.Trim())
    if ($line -notmatch "Sensor: running") {
        Write-Report "[!!] the daemon is not reported as running after start"
        $failed = 1
    }
    if (-not (Test-Path -LiteralPath (Join-Path $data "screensense.db"))) {
        Write-Report "[!!] the daemon created no database"
        $failed = 1
    }

    # Let it beat at least once, so "running" is not just the start-up heartbeat.
    Start-Sleep -Seconds 2
    Assert-Time
    $stop = Invoke-Piped @("--data-dir", $data, "--config", $config, "daemon", "stop")
    Write-Report ("daemon stop: exit {0}, {1}" -f $stop.Code, $stop.Out.Trim())
    if ($stop.Code -ne 0) {
        Write-Report "[!!] daemon stop failed"
        $failed = 1
    }

    Start-Sleep -Milliseconds 700
    Assert-Time
    $after = Invoke-Piped @("--data-dir", $data, "--config", $config, "status")
    $afterLine = (($after.Out -split "`n") | Select-String "Sensor:").Line
    Write-Report ("status after stop: {0}" -f $afterLine.Trim())
    # A stopped daemon leaves a pid-0 heartbeat; it must read as not running.
    if ($afterLine -match "Sensor: running") {
        Write-Report "[!!] status still reports a running sensor after stop"
        $failed = 1
    }

    if ($failed -eq 0) {
        Write-Report "release daemon: start, pipe EOF, heartbeat and stop verified"
    }
} catch {
    Write-Report ("[!!] " + $_.Exception.Message)
    $failed = 1
} finally {
    # Whatever happened, no sensor of this build may survive the script.
    try {
        $stop = Invoke-Piped @("--data-dir", $data, "--config", $config, "daemon", "stop") -ErrorAction SilentlyContinue
    } catch { }
    Get-Process screensense -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $exePath } |
        ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
    Start-Sleep -Milliseconds 300
    Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
    Remove-Item -Force $config -ErrorAction SilentlyContinue
    Write-Report ("temporary data removed: {0}" -f (-not (Test-Path -LiteralPath $data)))
    Write-Report ("exit code: {0}" -f $failed)
}

exit $failed