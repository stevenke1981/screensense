# End-to-end check of the Windows backend: one fixture window, a short daemon run.
#
# The window belongs to this script and shows constant fixture text. The script
# keeps that window in the foreground while the sensor runs, so the only window
# the sensor can look at is this fixture. It is not top-most and it is no larger
# than the fixture needs.
#
# Every child process writes to a file or to nothing, never to this script's
# stdout: a background process that inherits a pipe keeps it open and the caller
# waits forever. results land in `<temp>/screensense-verify-daemon.log`.
# The daemon is stopped in a `finally` block, and a foreign window in the
# recorded spans is reported as a failure.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify-daemon.ps1 [-Exe PATH] [-Jiggle]
#
# `-Jiggle` sends one 1-pixel mouse move (and puts the pointer back) before the run.
# The sensor treats two minutes without keyboard or mouse input as idle and then
# records nothing, so an unattended machine needs one input event to be "present".
# Without the switch the script reports that the machine is idle instead of failing.
param(
    [string]$Exe = ".\target\debug\screensense.exe",
    [switch]$Jiggle,
    [int]$TimeoutSec = 120
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing

Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Fg {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool fAttach);
    [DllImport("user32.dll")] public static extern IntPtr SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr SetFocus(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr hWnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("user32.dll", SetLastError = true)] public static extern uint SendInput(uint n, INPUT[] inputs, int size);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [StructLayout(LayoutKind.Sequential)]
    public struct MOUSEINPUT { public int dx; public int dy; public uint mouseData; public uint dwFlags; public uint time; public IntPtr dwExtraInfo; }
    [StructLayout(LayoutKind.Sequential)]
    public struct INPUT { public uint type; public MOUSEINPUT mi; }
    /// One relative pointer move of one pixel and back. Only SendInput updates the
    /// timestamp GetLastInputInfo reports, which is what the sensor's idle check reads.
    public static void Jiggle() {
        // MOUSEEVENTF_MOVE = 0x0001; INPUT_MOUSE = 0
        INPUT[] moves = new INPUT[2];
        moves[0].type = 0;
        moves[0].mi.dx = 1;
        moves[0].mi.dy = 0;
        moves[0].mi.dwFlags = 0x0001;
        moves[1].type = 0;
        moves[1].mi.dx = -1;
        moves[1].mi.dy = 0;
        moves[1].mi.dwFlags = 0x0001;
        SendInput(2, moves, Marshal.SizeOf(typeof(INPUT)));
    }
    public static bool Claim(IntPtr hwnd) {
        uint pid;
        uint owner = GetWindowThreadProcessId(GetForegroundWindow(), out pid);
        uint self = GetCurrentThreadId();
        AttachThreadInput(self, owner, true);
        // WM_ACTIVATE = 0x0006, WA_ACTIVE = 1
        SendMessage(hwnd, 0x0006, (IntPtr)1, IntPtr.Zero);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        AttachThreadInput(self, owner, false);
        uint fg;
        GetWindowThreadProcessId(GetForegroundWindow(), out fg);
        return fg == (uint)System.Diagnostics.Process.GetCurrentProcess().Id;
    }
}
"@

$exePath = (Resolve-Path $Exe).Path
$log = Join-Path $env:TEMP "screensense-verify-daemon.log"
Set-Content -Path $log -Value "ScreenSense Windows daemon verification $(Get-Date -Format o)"

function Write-Log {
    param([string]$Line)
    Add-Content -Path $log -Value $Line
    Write-Host $Line
}

$script:deadline = (Get-Date).AddSeconds($TimeoutSec)

function Assert-Time {
    if ((Get-Date) -gt $script:deadline) {
        throw "the run exceeded its ${TimeoutSec}s budget"
    }
}

function Invoke-ScreenSense {
    param([string[]]$Arguments, [int]$StepTimeoutSec = 30)
    # A child that never exits must not hang the script: run it with a deadline,
    # and capture its streams through .NET rather than through our own pipes, so
    # nothing of a child's output can reach this script's stdout.
    # `Start-Process -PassThru` does not reliably fill in `ExitCode` here, so the
    # process object is built directly.
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $exePath
    $quoted = $Arguments | ForEach-Object { '"' + ($_ -replace '"', '\"') + '"' }
    $psi.Arguments = $quoted -join ' '
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    [void]$proc.Start()
    # Drain both pipes while waiting: a full pipe would block the child.
    $outTask = $proc.StandardOutput.ReadToEndAsync()
    $errTask = $proc.StandardError.ReadToEndAsync()
    $finished = $proc.WaitForExit($StepTimeoutSec * 1000)
    if (-not $finished) {
        try { $proc.Kill() } catch { }
        Write-Log "[!!] a screensense command did not finish within ${StepTimeoutSec}s: $($Arguments -join ' ')"
        return @{ Text = ""; Code = 124 }
    }
    $text = $outTask.Result + $errTask.Result
    return @{ Text = $text; Code = $proc.ExitCode }
}

$id = [guid]::NewGuid().ToString("N")
$data = Join-Path $env:TEMP ("screensense-daemon-$id")
$config = Join-Path $env:TEMP ("screensense-daemon-$id.toml")
$form = $null
$failed = 0
try {
    $form = New-Object System.Windows.Forms.Form
    $form.Text = "ScreenSense verification fixture"
    $form.Width = 900
    $form.Height = 300
    $form.StartPosition = "CenterScreen"
    $form.BackColor = [System.Drawing.Color]::White
    $label = New-Object System.Windows.Forms.Label
    $label.Text = "HELLO SCREENSENSE`r`nBUILD COMPLETE NO ERRORS`r`nOCR FIXTURE LINE"
    $label.Font = New-Object System.Drawing.Font("Consolas", 22, [System.Drawing.FontStyle]::Bold)
    $label.ForeColor = [System.Drawing.Color]::Black
    $label.AutoSize = $false
    $label.Dock = "Fill"
    $label.TextAlign = "MiddleCenter"
    $form.Controls.Add($label)
    $form.Show()
    [System.Windows.Forms.Application]::DoEvents()

    # Two consecutive wins: a single success can be stolen back immediately.
    $won = 0
    for ($i = 0; $i -lt 40 -and $won -lt 2; $i++) {
        if ([Fg]::Claim($form.Handle)) { $won++ } else { $won = 0 }
        [System.Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 150
    }
    if ($won -lt 2) {
        Write-Log "[skip] the fixture could not hold the foreground; no daemon run attempted"
        exit 2
    }
    if ($Jiggle) { [Fg]::Jiggle() }

    @"
language = "en"

[capture]
min_interval_s = 1.0
max_interval_s = 2.0
dwell_s = 0.5
refresh_s = 1.0

[retention]
images_hours = 1.0
"@ | Set-Content -Encoding ASCII $config

    $started = Invoke-ScreenSense @("--data-dir", $data, "--config", $config, "daemon", "start")
    Write-Log $started.Text.Trim()
    if ($started.Code -ne 0) { throw "daemon start failed" }

    # Longer than digest.min_span_s (8 s), so the visit is a timeline entry and not
    # a "brief switch".
    $holdUntil = (Get-Date).AddSeconds(14)
    while ((Get-Date) -lt $holdUntil) {
        Assert-Time
        [void][Fg]::Claim($form.Handle)
        if ($Jiggle) { [Fg]::Jiggle() }
        [System.Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 200
    }

    Assert-Time
    $status = Invoke-ScreenSense @("--data-dir", $data, "--config", $config, "status")
    Write-Log $status.Text.Trim()
    if ($status.Text -notmatch "running") { Write-Log "[!!] status does not report a running sensor"; $failed = 1 }

    $recent = Invoke-ScreenSense @("--data-dir", $data, "--config", $config, "recent", "5")
    Write-Log $recent.Text.Trim()

    if (Test-Path (Join-Path $data "screensense.db")) {
        Write-Log "[ok] the sensor created a database"
    } else {
        Write-Log "[!!] no database was created"
        $failed = 1
    }
    $images = Join-Path $data "images"
    if (Test-Path $images) {
        Write-Log ("[ok] redacted images stored: " + (Get-ChildItem -Recurse -File $images).Count)
    } else {
        Write-Log "[!!] no image directory"
        $failed = 1
    }
    if ($recent.Text -match "User idle|idle for") {
        Write-Log "[skip] the machine reports no recent input, so the sensor recorded nothing; rerun with -Jiggle to send one synthetic pointer move"
        # Nothing was recorded because the user is idle, which is correct behaviour.
    } elseif ($recent.Text -match "ScreenSense verification fixture") {
        Write-Log "[ok] the fixture's own window title was recorded"
    } else {
        Write-Log "[!!] the fixture's title is missing from the timeline"
        $failed = 1
    }
    # Only this fixture may appear: any other app means the guard above failed.
    $foreignLines = ($recent.Text -split "`n") | Where-Object {
        $_ -match "^· " -and $_ -notmatch "ScreenSense verification fixture"
    }
    if ($foreignLines) {
        Write-Log "[!!] a foreign window was observed; results discarded:"
        $foreignLines | ForEach-Object { Write-Log "       $_" }
        $failed = 1
    }
} catch {
    Write-Log "[!!] $($_.Exception.Message)"
    $failed = 1
} finally {
    if (Test-Path (Join-Path $data "screensense.db")) {
        $stopped = Invoke-ScreenSense @("--data-dir", $data, "--config", $config, "daemon", "stop")
        Write-Log $stopped.Text.Trim()
    }
    Get-Process screensense -ErrorAction SilentlyContinue |
        Where-Object { $_.Path -eq $exePath } |
        ForEach-Object { Stop-Process -Id $_.Id -Force -ErrorAction SilentlyContinue }
    if ($form) { $form.Close() }
    Start-Sleep -Milliseconds 500
    Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
    Remove-Item -Force $config -ErrorAction SilentlyContinue
    Write-Log ("temporary data directory removed: " + (-not (Test-Path $data)))
    Write-Log "exit code: $failed"
}
exit $failed