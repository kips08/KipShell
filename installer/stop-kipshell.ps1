# Stops a running KipShell (or an older Island Dock) cleanly so its files can be replaced or removed.
# The watchdog goes first so it cannot restart the shell; the bar then gets WM_CLOSE, which makes
# KipShell put the Windows taskbar back itself. A shell that hangs is killed and the taskbar is
# restored by restore-taskbar.ps1 (next to this script).
#   -RemoveLegacy: also deletes the copy that older manual deploys left in %LOCALAPPDATA%\Programs\KipShell.
param([switch]$RemoveLegacy)

Add-Type -Name U -Namespace KipStop -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode)] public static extern System.IntPtr FindWindowW(string c, string t);
[DllImport("user32.dll")] public static extern System.IntPtr SendMessageTimeoutW(System.IntPtr h, uint m, System.IntPtr w, System.IntPtr l, uint f, uint t, out System.IntPtr r);
'@

Stop-Process -Name kipshell-watchdog, island-watchdog -Force -ErrorAction SilentlyContinue
foreach ($cls in 'KipShellBar', 'IslandDockBar') {
    $h = [KipStop.U]::FindWindowW($cls, [NullString]::Value)
    $r = [IntPtr]::Zero
    # WM_CLOSE, SMTO_ABORTIFHUNG, 5 s.
    if ($h -ne [IntPtr]::Zero) { [void][KipStop.U]::SendMessageTimeoutW($h, 0x10, [IntPtr]::Zero, [IntPtr]::Zero, 2, 5000, [ref]$r) }
}
$restore = $false
foreach ($p in @(Get-Process kipshell, island-dock -ErrorAction SilentlyContinue)) {
    if (-not $p.WaitForExit(6000)) {
        Stop-Process -Id $p.Id -Force -ErrorAction SilentlyContinue
        $restore = $true
    }
}
if ($restore) { & (Join-Path $PSScriptRoot 'restore-taskbar.ps1') }

if ($RemoveLegacy) {
    $old = Join-Path $env:LOCALAPPDATA 'Programs\KipShell'
    foreach ($exe in 'kipshell.exe', 'kipshell-watchdog.exe') {
        Remove-Item (Join-Path $old $exe) -Force -ErrorAction SilentlyContinue
    }
    if ((Test-Path $old) -and -not (Get-ChildItem $old -Force)) { Remove-Item $old -Force }
}
exit 0
