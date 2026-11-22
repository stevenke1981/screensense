# Measure the sensor's cost in three realistic situations.
#
# Every run uses a temporary data directory that is deleted afterwards, and the
# only window involved is this script's own fixture. Only the sensor process's
# CPU time and memory are counted (`TotalProcessorTime`, `WorkingSet64`,
# `PrivateMemorySize64`).
#
# 1. **Away** — the user gave no input, so the sensor counts them idle and tracks
#    nothing. This is what a machine left alone costs.
# 2. **Steady** — the user is present and reading a static window. The gate backs
#    off to `max_interval_s` and OCR runs only on `refresh_s`.
# 3. **Busy** — the window changes constantly at the fastest interval the
#    configuration allows. This is the worst case, not a normal one.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\measure-performance.ps1 [-Exe PATH] [-Seconds 20]
param(
    [string]$Exe = ".\target\debug\screensense.exe",
    [int]$Seconds = 20
)

$ErrorActionPreference = "Stop"
Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing

Add-Type @"
using System;
using System.Runtime.InteropServices;
public class PerfWindow {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool fAttach);
    [DllImport("user32.dll")] public static extern IntPtr SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr hWnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
    [DllImport("user32.dll", SetLastError = true)] public static extern uint SendInput(uint n, INPUT[] inputs, int size);

    [StructLayout(LayoutKind.Sequential)]
    public struct MOUSEINPUT {
        public int dx;
        public int dy;
        public uint mouseData;
        public uint dwFlags;
        public uint time;
        public IntPtr dwExtraInfo;
    }
    [StructLayout(LayoutKind.Sequential)]
    public struct INPUT {
        public uint type;
        public MOUSEINPUT mi;
    }

    // One relative pointer move and back. Only SendInput updates the timestamp the
    // sensor's idle check reads, so this is how the script says "the user is here".
    public static void Jiggle() {
        INPUT[] moves = new INPUT[2];
        moves[0].type = 0;
        moves[0].mi.dx = 1;
        moves[0].mi.dwFlags = 0x0001;
        moves[1].type = 0;
        moves[1].mi.dx = -1;
        moves[1].mi.dwFlags = 0x0001;
        SendInput(2, moves, Marshal.SizeOf(typeof(INPUT)));
    }

    // WM_ACTIVATE = 0x0006, WA_ACTIVE = 1
    public static bool Claim(IntPtr hwnd) {
        uint pid;
        uint owner = GetWindowThreadProcessId(GetForegroundWindow(), out pid);
        AttachThreadInput(GetCurrentThreadId(), owner, true);
        SendMessage(hwnd, 0x0006, (IntPtr)1, IntPtr.Zero);
        SetForegroundWindow(hwnd);
        AttachThreadInput(GetCurrentThreadId(), owner, false);
        uint fg;
        GetWindowThreadProcessId(GetForegroundWindow(), out fg);
        return fg == (uint)System.Diagnostics.Process.GetCurrentProcess().Id;
    }
}
"@

$exePath = (Resolve-Path $Exe).Path
$cores = [Environment]::ProcessorCount
$report = Join-Path $env:TEMP "screensense-performance.txt"
$os = (Get-CimInstance Win32_OperatingSystem).Caption
Set-Content -Path $report -Value "ScreenSense performance measurement $(Get-Date -Format o)"
Add-Content -Path $report -Value "host: $env:COMPUTERNAME | $os | logical processors: $cores"

function Add-Report {
    param([string]$Line)
    Add-Content -Path $report -Value $Line
    Write-Host $Line
}

# One sensor run with the given configuration body.
function Start-Sensor {
    param([string]$Body)
    $data = Join-Path $env:TEMP ("screensense-perf-" + [guid]::NewGuid().ToString("N"))
    $config = $data + ".toml"
    Set-Content -Encoding ASCII -Path $config -Value ("language = `"en`"`npoll_interval_s = 1.0`n`n" + $Body)
    $psi = New-Object System.Diagnostics.ProcessStartInfo
    $psi.FileName = $exePath
    $psi.Arguments = '--data-dir "' + $data + '" --config "' + $config + '" daemon run'
    $psi.UseShellExecute = $false
    $psi.RedirectStandardOutput = $true
    $psi.RedirectStandardError = $true
    $psi.CreateNoWindow = $true
    $proc = New-Object System.Diagnostics.Process
    $proc.StartInfo = $psi
    [void]$proc.Start()
    # Drain both pipes: a full pipe would block the child.
    [void]$proc.StandardOutput.ReadToEndAsync()
    [void]$proc.StandardError.ReadToEndAsync()
    return @{ Process = $proc; Data = $data; Config = $config }
}

function Stop-Sensor {
    param($Sensor)
    try { $Sensor.Process.Kill() } catch { }
    try { $Sensor.Process.WaitForExit(5000) | Out-Null } catch { }
    $images = 0
    $dir = Join-Path $Sensor.Data "images"
    if (Test-Path $dir) { $images = (Get-ChildItem -Recurse -File $dir).Count }
    Remove-Item -Recurse -Force $Sensor.Data -ErrorAction SilentlyContinue
    Remove-Item -Force $Sensor.Config -ErrorAction SilentlyContinue
    return $images
}

# Time `Seconds` of the sensor, calling `tick` every 250 ms.
function Measure-Phase {
    param($Sensor, [string]$Name, [string]$Note, [scriptblock]$tick)
    $Sensor.Process.Refresh()
    $before = $Sensor.Process.TotalProcessorTime.TotalMilliseconds
    $start = Get-Date
    $end = $start.AddSeconds($Seconds)
    while ((Get-Date) -lt $end) {
        if ($tick) { & $tick }
        [System.Windows.Forms.Application]::DoEvents()
        Start-Sleep -Milliseconds 250
    }
    $Sensor.Process.Refresh()
    $after = $Sensor.Process.TotalProcessorTime.TotalMilliseconds
    $elapsed = ((Get-Date) - $start).TotalSeconds
    $cpu = ($after - $before) / ($elapsed * 1000) * 100
    Add-Report ""
    Add-Report ("{0} — {1}" -f $Name, $Note)
    Add-Report ("      cpu: {0:N0} ms over {1:N1} s = {2:N2} % of one core, {3:N2} % of the whole machine" -f ($after - $before), $elapsed, $cpu, ($cpu / $cores))
    Add-Report ("      memory: working set {0:N1} MB, private {1:N1} MB, {2} threads" -f ($Sensor.Process.WorkingSet64 / 1MB), ($Sensor.Process.PrivateMemorySize64 / 1MB), $Sensor.Process.Threads.Count)
}

$form = $null
$sensor = $null
try {
    $form = New-Object System.Windows.Forms.Form
    $form.Text = "ScreenSense performance fixture"
    $form.Width = 900
    $form.Height = 300
    $form.StartPosition = "CenterScreen"
    $form.BackColor = [System.Drawing.Color]::White
    $label = New-Object System.Windows.Forms.Label
    $label.Text = "PERFORMANCE FIXTURE`r`nSCREENSENSE MEASUREMENT`r`nOWNED WINDOW ONLY"
    $label.Font = New-Object System.Drawing.Font("Consolas", 22, [System.Drawing.FontStyle]::Bold)
    $label.AutoSize = $false
    $label.Dock = "Fill"
    $label.TextAlign = "MiddleCenter"
    $form.Controls.Add($label)
    $form.Show()
    # Force handle creation: `Handle` is empty until the window exists.
    [void]$form.Handle
    [System.Windows.Forms.Application]::DoEvents()
    Start-Sleep -Milliseconds 300
    [System.Windows.Forms.Application]::DoEvents()
    if ($form.Handle -eq [IntPtr]::Zero) { throw "the fixture window has no handle" }
    if (-not [PerfWindow]::Claim($form.Handle)) {
        throw "the fixture could not take the foreground; refusing to measure another program's window"
    }
    [System.Windows.Forms.Application]::DoEvents()

    # ---- 1. away: the sensor treats the user as idle and tracks nothing -------
    $sensor = Start-Sensor -Body @"
idle_threshold_s = 3.0

[capture]
min_interval_s = 1.0
max_interval_s = 2.0
dwell_s = 0.5
refresh_s = 1.0

[analyzer]
enabled = false
"@
    Start-Sleep -Seconds 3
    Measure-Phase -Sensor $sensor -Name "AWAY" -Note "no input; the sensor reports the user idle and skips tracking and capture" -tick $null
    $imagesAway = Stop-Sensor -Sensor $sensor
    $sensor = $null
    Add-Report ("      stored: {0} image(s)" -f $imagesAway)

    # ---- 2. steady: present, static window, default back-off ------------------
    $sensor = Start-Sensor -Body @"
[capture]
dwell_s = 0.5

[analyzer]
enabled = false
"@
    Start-Sleep -Seconds 3
    Measure-Phase -Sensor $sensor -Name "STEADY" -Note "present and reading a static window; default 3 s -> 30 s back-off, OCR every 180 s" -tick {
        [void][PerfWindow]::Claim($form.Handle)
        [PerfWindow]::Jiggle()
    }
    $imagesSteady = Stop-Sensor -Sensor $sensor
    $sensor = $null
    Add-Report ("      stored: {0} image(s)" -f $imagesSteady)

    # ---- 3. busy: the screen changes constantly ------------------------------
    $sensor = Start-Sensor -Body @"
[capture]
min_interval_s = 1.0
max_interval_s = 1.0
dwell_s = 0.5
refresh_s = 1.0

[analyzer]
enabled = false
"@
    Start-Sleep -Seconds 3
    $script:tick = 0
    Measure-Phase -Sensor $sensor -Name "BUSY" -Note "a changing window at the fastest allowed interval: capture + OCR every second" -tick {
        [void][PerfWindow]::Claim($form.Handle)
        [PerfWindow]::Jiggle()
        $script:tick = $script:tick + 1
        $label.Text = "PERFORMANCE FIXTURE`r`nLINE " + $script:tick + " CHANGING`r`nOWNED WINDOW ONLY"
    }
    $imagesBusy = Stop-Sensor -Sensor $sensor
    $sensor = $null
    Add-Report ("      stored: {0} image(s)" -f $imagesBusy)

    Add-Report ""
    Add-Report "The report is also in $report"
} catch {
    Add-Report "[!!] $($_.Exception.Message)"
} finally {
    if ($sensor) { Stop-Sensor -Sensor $sensor | Out-Null }
    if ($form) { $form.Close() }
    Start-Sleep -Milliseconds 300
}