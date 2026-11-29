# Emergency: shows the Windows taskbar again and puts back its auto-hide setting
# as KipShell recorded it (%APPDATA%\KipShell\taskbar-state.json, or IslandDock before the rename).
# With no record, auto-hide is turned off.
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
public static class IslandTaskbar {
    [StructLayout(LayoutKind.Sequential)]
    public struct APPBARDATA { public int cbSize; public IntPtr hWnd; public uint uCallbackMessage; public uint uEdge; public int left, top, right, bottom; public IntPtr lParam; }
    [DllImport("shell32.dll")] public static extern UIntPtr SHAppBarMessage(uint msg, ref APPBARDATA data);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr FindWindowEx(IntPtr parent, IntPtr after, string cls, string name);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr hwnd, int cmd);
}
'@

$stateFile = Join-Path $env:APPDATA 'KipShell\taskbar-state.json'
if (-not (Test-Path $stateFile)) { $stateFile = Join-Path $env:APPDATA 'IslandDock\taskbar-state.json' }
$wasAutohide = $false
if (Test-Path $stateFile) {
    try { $wasAutohide = [bool](Get-Content $stateFile -Raw | ConvertFrom-Json).was_autohide } catch {}
}

$main = [IslandTaskbar]::FindWindowEx([IntPtr]::Zero, [IntPtr]::Zero, 'Shell_TrayWnd', [NullString]::Value)
$windows = @($main)
$after = [IntPtr]::Zero
while (($after = [IslandTaskbar]::FindWindowEx([IntPtr]::Zero, $after, 'Shell_SecondaryTrayWnd', [NullString]::Value)) -ne [IntPtr]::Zero) { $windows += $after }
foreach ($w in $windows) { if ($w -ne [IntPtr]::Zero) { [void][IslandTaskbar]::ShowWindow($w, 8) } } # SW_SHOWNA

$data = New-Object IslandTaskbar+APPBARDATA
$data.cbSize = [Runtime.InteropServices.Marshal]::SizeOf($data)
$data.hWnd = $main
$data.lParam = [IntPtr]$(if ($wasAutohide) { 1 } else { 0 })
[void][IslandTaskbar]::SHAppBarMessage(0xA, [ref]$data) # ABM_SETSTATE

if (Test-Path $stateFile) {
    @{ was_autohide = $wasAutohide; hidden_by_us = $false } | ConvertTo-Json -Compress | Set-Content $stateFile -Encoding utf8
}
"Taskbar restored (auto-hide: $wasAutohide)."
