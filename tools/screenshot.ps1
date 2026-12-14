# Скриншот клиентской области Markdowntown для визуальной проверки (и, при необходимости, ввод).
#   .\tools\screenshot.ps1 -Exe target\debug\markdowntown.exe -FileArg examples\showcase.md -Out shot.png
# -PrintWindow снимает только окно запущенного процесса без требования фокуса.
# Обычный захват и ввод требуют активного окна Markdowntown.

param(
    [Parameter(Mandatory)] [string] $Exe,
    [string] $FileArg = "",
    [Parameter(Mandatory)] [string] $Out,
    [int] $WaitMs = 5000,
    # Клик в координатах относительно левого верхнего угла окна (-1 — без клика).
    [int] $ClickX = -1,
    [int] $ClickY = -1,
    # Несколько кликов: "x1,y1;x2,y2" (относительно окна).
    [string] $Clicks = "",
    # Прокрутка колесом: "x,y,notches" (отрицательные — вниз).
    [string] $Wheel = "",
    # Текст для ввода после клика (формат SendKeys) и второй скриншот через $Out2DelayMs.
    [string] $TypeText = "",
    [string] $Out2 = "",
    [int] $Out2DelayMs = 1500,
    [switch] $PrintWindow
)
$ErrorActionPreference = 'Stop'
if ($PrintWindow -and ($ClickX -ge 0 -or $Clicks -or $Wheel -or $TypeText)) {
    throw "-PrintWindow is capture-only. Run without it for mouse or keyboard input."
}
Add-Type -AssemblyName System.Drawing
Add-Type @"
using System;
using System.Runtime.InteropServices;
public static class W {
    [StructLayout(LayoutKind.Sequential)] public struct RECT { public int L, T, R, B; }
    [StructLayout(LayoutKind.Sequential)] public struct POINT { public int X, Y; }
    [DllImport("user32.dll")] public static extern bool GetClientRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool ClientToScreen(IntPtr h, ref POINT p);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool PrintWindow(IntPtr h, IntPtr dc, uint flags);
    [DllImport("user32.dll")] public static extern bool SetForegroundWindow(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetProcessDPIAware();
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool SetCursorPos(int x, int y);
    [DllImport("user32.dll")] public static extern IntPtr GetForegroundWindow();
    [DllImport("user32.dll")] public static extern void mouse_event(uint f, uint x, uint y, uint d, IntPtr e);
    [DllImport("user32.dll", EntryPoint = "mouse_event")] public static extern void mouse_wheel(uint f, uint x, uint y, int d, IntPtr e);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out uint pid);
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc f, IntPtr l);
    public static IntPtr Largest(uint pid) {
        IntPtr best = IntPtr.Zero; long area = 0;
        EnumWindows((h, l) => {
            uint p; GetWindowThreadProcessId(h, out p);
            RECT r;
            if (p == pid && IsWindowVisible(h) && GetWindowRect(h, out r)) {
                long a = (long)(r.R - r.L) * (r.B - r.T);
                if (a > area) { area = a; best = h; }
            }
            return true;
        }, IntPtr.Zero);
        return best;
    }
}
"@
[W]::SetProcessDPIAware() | Out-Null
$p = if ($FileArg) { Start-Process $Exe -ArgumentList "`"$FileArg`"" -PassThru } else { Start-Process $Exe -PassThru }
function Assert-WindowOwner([IntPtr] $h) {
    [uint32] $owner = 0
    [W]::GetWindowThreadProcessId($h, [ref] $owner) | Out-Null
    if ($p.HasExited -or $owner -ne $p.Id) { throw "Markdowntown window is unavailable" }
}

function Assert-Foreground([IntPtr] $h) {
    Assert-WindowOwner $h
    if ([W]::GetForegroundWindow() -ne $h) {
        throw "Markdowntown window lost foreground"
    }
}

function Save-ClientScreenshot([IntPtr] $h, [string] $path) {
    Assert-WindowOwner $h
    $client = New-Object W+RECT
    if (![W]::GetClientRect($h, [ref] $client) -or $client.R -le 0 -or $client.B -le 0) {
        throw "Markdowntown client area is unavailable"
    }

    $bitmap = [System.Drawing.Bitmap]::new($client.R, $client.B)
    try {
        $graphics = [System.Drawing.Graphics]::FromImage($bitmap)
        try {
            if ($PrintWindow) {
                $dc = $graphics.GetHdc()
                try {
                    # PW_CLIENTONLY (1) | PW_RENDERFULLCONTENT (2)
                    if (![W]::PrintWindow($h, $dc, 3)) { throw "PrintWindow failed" }
                } finally {
                    $graphics.ReleaseHdc($dc)
                }
                Assert-WindowOwner $h
            } else {
                $origin = New-Object W+POINT
                if (![W]::ClientToScreen($h, [ref] $origin)) { throw "ClientToScreen failed" }
                Assert-Foreground $h
                $graphics.CopyFromScreen($origin.X, $origin.Y, 0, 0, $bitmap.Size)
                Assert-Foreground $h
            }
            $bitmap.Save($path, [System.Drawing.Imaging.ImageFormat]::Png)
        } finally {
            $graphics.Dispose()
        }
    } finally {
        $bitmap.Dispose()
    }
    "saved $path ($($client.R) x $($client.B))"
}

try {
    $deadline = (Get-Date).AddSeconds(20)
    $hwnd = [IntPtr]::Zero
    $r0 = New-Object W+RECT
    while ((Get-Date) -lt $deadline -and !$p.HasExited) {
        $candidate = [W]::Largest([uint32]$p.Id)
        if ($candidate -ne [IntPtr]::Zero -and [W]::GetClientRect($candidate, [ref]$r0) -and
            $r0.R -gt 200 -and $r0.B -gt 0) {
            $hwnd = $candidate
            break
        }
        Start-Sleep -Milliseconds 200
    }
    if ($hwnd -eq [IntPtr]::Zero) { throw "Markdowntown window not ready" }
    if (!$PrintWindow) { [W]::SetForegroundWindow($hwnd) | Out-Null }
    Start-Sleep -Milliseconds $WaitMs
    $r = New-Object W+RECT
    if (![W]::GetWindowRect($hwnd, [ref] $r)) { throw "Markdowntown window is unavailable" }
    if ($ClickX -ge 0) {
        Assert-Foreground $hwnd
        [W]::SetCursorPos($r.L + $ClickX, $r.T + $ClickY) | Out-Null
        Start-Sleep -Milliseconds 300
        Assert-Foreground $hwnd
        [W]::mouse_event(0x2, 0, 0, 0, [IntPtr]::Zero)
        try {
            Start-Sleep -Milliseconds 50
        } finally {
            [W]::mouse_event(0x4, 0, 0, 0, [IntPtr]::Zero)
        }
        Start-Sleep -Milliseconds 800
    }
    foreach ($c in ($Clicks -split ';' | Where-Object { $_ })) {
        $xy = $c -split ','
        Assert-Foreground $hwnd
        [W]::SetCursorPos($r.L + [int]$xy[0], $r.T + [int]$xy[1]) | Out-Null
        Start-Sleep -Milliseconds 250
        Assert-Foreground $hwnd
        [W]::mouse_event(0x2, 0, 0, 0, [IntPtr]::Zero)
        try {
            Start-Sleep -Milliseconds 50
        } finally {
            [W]::mouse_event(0x4, 0, 0, 0, [IntPtr]::Zero)
        }
        Start-Sleep -Milliseconds 700
    }
    if ($Wheel) {
        $w = $Wheel -split ','
        Assert-Foreground $hwnd
        [W]::SetCursorPos($r.L + [int]$w[0], $r.T + [int]$w[1]) | Out-Null
        Start-Sleep -Milliseconds 200
        for ($k = 0; $k -lt [Math]::Abs([int]$w[2]); $k++) {
            $d = if ([int]$w[2] -lt 0) { -120 } else { 120 }
            Assert-Foreground $hwnd
            [W]::mouse_wheel(0x0800, 0, 0, $d, [IntPtr]::Zero)
            Start-Sleep -Milliseconds 60
        }
        Start-Sleep -Milliseconds 1200
    }
    if ($TypeText) {
        Add-Type -AssemblyName System.Windows.Forms
        Assert-Foreground $hwnd
        [System.Windows.Forms.SendKeys]::SendWait($TypeText)
        Start-Sleep -Milliseconds 150
    }
    Save-ClientScreenshot $hwnd $Out
    if ($Out2) {
        Start-Sleep -Milliseconds $Out2DelayMs
        Save-ClientScreenshot $hwnd $Out2
    }
} finally {
    if (!$p.HasExited) { Stop-Process $p -Force }
}
