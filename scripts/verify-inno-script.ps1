# Compile the Inno Setup script and fail unless it produces an installer.
#
# This exists because the independent review found the script could not compile at
# all: the `[Code]` section ended with INI-style `;` comment lines inside a Pascal
# `begin … end.` block, which is not Pascal comment syntax. ISCC stopped with
# "'BEGIN' expected". The ROADMAP had claimed the script compiles in CI without a
# candidate run to show it.
#
# The payload here is deliberately minimal — the real binaries plus placeholder files
# for the licence and source assets — so this step only judges the script. The full
# `package-windows.ps1` adds the real notices and sources.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify-inno-script.ps1 `
#       [-BinaryDir target\release] [-InnoCompiler PATH] [-TimeoutSec 240]
param(
    [string]$BinaryDir = "target\release",
    [string]$InnoCompiler = "",
    [int]$TimeoutSec = 240
)

$ErrorActionPreference = "Stop"
$repo = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot ".."))

if (-not $InnoCompiler) {
    $candidates = @(
        "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe",
        "C:\Program Files (x86)\Inno Setup 6\ISCC.exe",
        "C:\Program Files\Inno Setup 6\ISCC.exe"
    )
    $InnoCompiler = $candidates | Where-Object { Test-Path -LiteralPath $_ } | Select-Object -First 1
}
if (-not $InnoCompiler -or -not (Test-Path -LiteralPath $InnoCompiler -PathType Leaf)) {
    Write-Host "[skip] no Inno Setup compiler found; install it to check the script"
    exit 2
}
$iscc = (Resolve-Path -LiteralPath $InnoCompiler).Path

$out = Join-Path $env:TEMP ("inno-check-" + [guid]::NewGuid().ToString("N"))
$payload = Join-Path $out "payload"
New-Item -ItemType Directory -Path $payload | Out-Null
$failed = 0
try {
    $binaries = (Resolve-Path -LiteralPath (Join-Path $repo $BinaryDir)).Path
    foreach ($name in @("screensense.exe", "screensense-gui.exe")) {
        $src = Join-Path $binaries $name
        if (-not (Test-Path -LiteralPath $src)) {
            throw "missing $name in ${binaries}; build with --release first"
        }
        Copy-Item -LiteralPath $src -Destination $payload
    }
    # Placeholders for everything else the script copies; the point here is syntax and
    # structure, not the licence payload.
    Copy-Item -LiteralPath (Join-Path $repo "crates\gui\LICENSE") -Destination (Join-Path $payload "LICENSE-GUI-GPL-3.0.txt")
    Copy-Item -LiteralPath (Join-Path $repo "LICENSE") -Destination (Join-Path $payload "LICENSE-CORE-MIT.txt")
    Copy-Item -LiteralPath (Join-Path $repo "THIRD-PARTY-NOTICES.md") -Destination $payload
    Copy-Item -LiteralPath (Join-Path $repo "README.md"), (Join-Path $repo "README.zh-TW.md") -Destination $payload
    Copy-Item -LiteralPath (Join-Path $repo "docs\GUI.md") -Destination $payload
    Copy-Item -LiteralPath (Join-Path $repo "packaging\windows\INSTALL-README.txt") -Destination $payload
    Copy-Item -LiteralPath (Join-Path $repo "packaging\windows\screensense.ico") -Destination $payload
    '{"commit":"deadbeef","signed":false,"version":"0.0.0-check"}' | Set-Content (Join-Path $payload "BUILD-INFO.json")
    New-Item -ItemType Directory -Path (Join-Path $payload "LICENSES") | Out-Null
    "placeholder" | Set-Content (Join-Path $payload "LICENSES\placeholder.txt")
    Set-Content -LiteralPath (Join-Path $payload "source.tar") -Value ""
    Set-Content -LiteralPath (Join-Path $payload "dependency-sources.zip") -Value ""

    $defines = @(
        "/DPayloadDir=$payload",
        "/DOutputDir=$out",
        "/DAppVersion=0.0.0",
        "/DVersionNumber=0.0.0.0",
        "/DAppIdentifier=ScreenSense.fixture.inno-check",
        "/DInstallerStem=ScreenSense-check"
    )
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $iscc
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    # The define values contain spaces (the temporary directory), so quote each one.
    $psi.Arguments = (($defines + @((Join-Path $repo "packaging\windows\screensense.iss"))) |
        ForEach-Object { '"' + $_ + '"' }) -join ' '
    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    [void]$proc.Start()
    $outTask = $proc.StandardOutput.ReadToEndAsync()
    $errTask = $proc.StandardError.ReadToEndAsync()
    if (-not $proc.WaitForExit($TimeoutSec * 1000)) {
        try { $proc.Kill() } catch { }
        throw "ISCC did not finish within ${TimeoutSec}s"
    }
    $text = $outTask.Result + $errTask.Result
    Write-Host "ISCC exit: $($proc.ExitCode)"
    if ($proc.ExitCode -ne 0) {
        # The compiler names the file and line; show them, they are the whole point.
        ($text -split "`n" | Where-Object { $_ -match 'Error|line' } | Select-Object -Last 10) |
            ForEach-Object { Write-Host ("  " + $_.TrimEnd()) }
        $failed = 1
    } else {
        $exe = Get-ChildItem -LiteralPath $out -Filter "*.exe" -File -ErrorAction SilentlyContinue
        if (-not $exe) {
            Write-Host "[!!] ISCC reported success but produced no installer"
            $failed = 1
        } else {
            Write-Host "produced: $($exe[0].Name) ($($exe[0].Length) bytes)"
        }
    }
} catch {
    Write-Host ("[!!] " + $_.Exception.Message)
    $failed = 1
} finally {
    Remove-Item -Recurse -Force $out -ErrorAction SilentlyContinue
}

exit $failed