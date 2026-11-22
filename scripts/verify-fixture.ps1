# Capture verification fixture for `screensense doctor --capture` on Windows.
#
# It opens a ScreenSense-owned window with constant fixture text, brings it to
# the front, and only then runs `doctor --capture`. That command is skipped entirely
# unless this program's own window is the foreground window, so no other
# application's pixels are ever read on the developer's desktop.
#
#   powershell -NoProfile -ExecutionPolicy Bypass -File scripts\verify-fixture.ps1 [-Exe PATH]
param(
    [string]$Exe = ".\target\debug\screensense.exe"
)

Add-Type -AssemblyName System.Windows.Forms
Add-Type -AssemblyName System.Drawing

Add-Type @"
using System;
using System.Runtime.InteropServices;
public class Foreground {
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr hWnd, out uint pid);
    [DllImport("user32.dll")] public static extern bool AttachThreadInput(uint attach, uint attachTo, bool fAttach);
    [DllImport("user32.dll")] public static extern IntPtr SetForegroundWindow(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr SetFocus(IntPtr hWnd);
    [DllImport("user32.dll")] public static extern IntPtr SendMessage(IntPtr hWnd, uint msg, IntPtr w, IntPtr l);
    [DllImport("kernel32.dll")] public static extern uint GetCurrentThreadId();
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

$form = New-Object System.Windows.Forms.Form
$form.Text = "ScreenSense verification fixture"
$form.Width = 900
$form.Height = 300
$form.StartPosition = "CenterScreen"
$form.TopMost = $true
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
Start-Sleep -Milliseconds 300
[System.Windows.Forms.Application]::DoEvents()

$claimed = [Foreground]::Claim($form.Handle)
[System.Windows.Forms.Application]::DoEvents()
Start-Sleep -Milliseconds 500
[System.Windows.Forms.Application]::DoEvents()

if (-not $claimed) {
    Write-Host "[skip] this fixture could not take the foreground; no capture was attempted"
    $form.Close()
    exit 2
}

$data = Join-Path $env:TEMP ("screensense-fixture-" + [guid]::NewGuid().ToString("N"))
$config = Join-Path $env:TEMP ("screensense-fixture-" + [guid]::NewGuid().ToString("N") + ".toml")
& $Exe --data-dir $data --config $config doctor --capture
$code = $LASTEXITCODE
$form.Close()
Remove-Item -Recurse -Force $data -ErrorAction SilentlyContinue
Remove-Item -Force $config -ErrorAction SilentlyContinue
exit $code
