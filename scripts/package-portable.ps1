# Build the portable (no-install) Windows ZIP.
#
# The archive holds both programs plus a `portable` marker. `paths::portable_root`
# sees the marker next to the executable, so the database, images, logs and
# configuration are created *in the extracted folder* instead of the user's
# profile: nothing is written to %LOCALAPPDATA%, %APPDATA% or the registry, and
# deleting the folder removes everything.
#
# The script proves that before it writes the archive: it extracts nothing, but it
# runs the freshly built CLI with the marker present and checks where the paths
# point, so a broken marker cannot ship silently.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\package-portable.ps1 `
#       -BinaryDir target\release -OutputDir dist
#
# `-BinaryDir` must already contain release builds of `screensense.exe` and
# `screensense-gui.exe` (see the release workflow).
param(
    [Parameter(Mandatory = $true)][string]$BinaryDir,
    [Parameter(Mandatory = $true)][string]$OutputDir,
    [ValidatePattern('^[0-9]+\.[0-9]+\.[0-9]+(?:[-+][A-Za-z0-9.-]+)?$')][string]$Version = '',
    [switch]$SkipVerification
)

$ErrorActionPreference = "Stop"
$repo = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot ".."))
$binaries = (Resolve-Path -LiteralPath $BinaryDir).Path
$output = [System.IO.Path]::GetFullPath($OutputDir)

$cli = Join-Path $binaries "screensense.exe"
$gui = Join-Path $binaries "screensense-gui.exe"
foreach ($file in @($cli, $gui)) {
    if (-not (Test-Path -LiteralPath $file -PathType Leaf)) {
        throw "missing release build: $file"
    }
}

if (-not $Version) {
    $Version = (& $cli --version) -replace '^screensense\s+', ''
    if ($LASTEXITCODE -ne 0 -or -not $Version) { throw "cannot read the binary version" }
}

$name = "ScreenSense-$Version-windows-x64-portable"
$stage = Join-Path $output $name
if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force }
New-Item -ItemType Directory -Path $stage -Force | Out-Null

Copy-Item -LiteralPath $cli, $gui -Destination $stage
Copy-Item -LiteralPath (Join-Path $repo "crates/gui/LICENSE") -Destination (Join-Path $stage "LICENSE-GUI-GPL-3.0.txt")
Copy-Item -LiteralPath (Join-Path $repo "LICENSE") -Destination (Join-Path $stage "LICENSE-CORE-MIT.txt")
Copy-Item -LiteralPath (Join-Path $repo "THIRD-PARTY-NOTICES.md"),
    (Join-Path $repo "README.md"),
    (Join-Path $repo "README.zh-TW.md"),
    (Join-Path $repo "docs/GUI.md"),
    (Join-Path $repo "packaging/windows/PORTABLE-README.txt") -Destination $stage

# The marker is what makes `paths::portable_root` return this directory. Its
# contents are irrelevant; the README explains it to whoever looks.
Set-Content -LiteralPath (Join-Path $stage "portable") -Value "ScreenSense portable copy. Delete this file to use the normal per-user locations instead." -Encoding ASCII

$commit = (& git -C $repo rev-parse HEAD).Trim()
if ($LASTEXITCODE -ne 0) { throw "git rev-parse failed" }
@"
commit=$commit
version=$Version
target=windows-x64-portable
signature=unsigned
layout=portable
"@ | Set-Content -LiteralPath (Join-Path $stage "BUILD-INFO.txt") -Encoding utf8

if (-not $SkipVerification) {
    # Run the real binary from the staged folder: with the marker next to it, its
    # data must land inside that folder and nothing may appear in the profile.
    $probe = Join-Path $env:TEMP ("screensense-portable-probe-" + [guid]::NewGuid().ToString("N"))
    $profileData = Join-Path $env:LOCALAPPDATA "screensense"
    $profileExisted = Test-Path -LiteralPath $profileData
    New-Item -ItemType Directory -Path $probe | Out-Null
    try {
        # `config path` prints "config: <path>" plus, sometimes, a note in
        # parentheses; the path is what comes after the label.
        $reported = (& (Join-Path $stage "screensense.exe") config path 2>&1 | Out-String)
        if ($LASTEXITCODE -ne 0) { throw "the portable copy cannot report its config path: $reported" }
        $match = [regex]::Match($reported, 'config:\s*(.+?)(?:\s{2,}\(|\r?\n|$)')
        if (-not $match.Success) { throw "cannot read the config path from: $reported" }
        $configPath = $match.Groups[1].Value.Trim()
        $expected = Join-Path $stage "config.toml"
        if ([System.IO.Path]::GetFullPath($configPath) -ne [System.IO.Path]::GetFullPath($expected)) {
            throw "the portable marker did not take effect: config path is '$configPath', expected '$expected'"
        }
        # A read-only command that creates the data directory if it is missing.
        $null = & (Join-Path $stage "screensense.exe") doctor 2>&1
        $portableData = Join-Path $stage "data"
        if (-not (Test-Path -LiteralPath $portableData)) {
            throw "the portable copy did not create its data directory beside the programs"
        }
        $profileNow = Test-Path -LiteralPath $profileData
        if (-not $profileExisted -and $profileNow) {
            throw "the portable copy wrote to $profileData; it must stay inside its own folder"
        }
        Write-Host "portable paths verified: data and configuration stay beside the programs"
    } finally {
        # The probe never needs to keep the folder; the staged archive is clean.
        Remove-Item -LiteralPath (Join-Path $stage "data") -Recurse -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath (Join-Path $stage "config.toml") -Force -ErrorAction SilentlyContinue
        Remove-Item -LiteralPath $probe -Recurse -Force -ErrorAction SilentlyContinue
    }
}

$zip = Join-Path $output ("$name.zip")
if (Test-Path -LiteralPath $zip) { Remove-Item -LiteralPath $zip -Force }
Compress-Archive -Path (Join-Path $stage "*") -DestinationPath $zip -CompressionLevel Optimal

$hash = (Get-FileHash -LiteralPath $zip -Algorithm SHA256).Hash.ToLowerInvariant()
Set-Content -LiteralPath ($zip + ".sha256") -Value "$hash  $name.zip" -Encoding ASCII

Remove-Item -LiteralPath $stage -Recurse -Force

Write-Host "wrote $zip"
Write-Host "sha256 $hash"
Write-Host "The archive holds both programs and the 'portable' marker, so the extracted folder keeps its own data and configuration."