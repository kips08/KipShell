# Registers Island Dock to start at logon, elevated, through Task Scheduler.
# Run from an elevated PowerShell.
#   tools/install-autostart.ps1 -ExePath C:\path\to\island-watchdog.exe
#   tools/install-autostart.ps1 -Uninstall
param(
    [string]$ExePath,
    [switch]$Uninstall
)
$taskName = 'IslandDock'

if ($Uninstall) {
    Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
    "Removed scheduled task '$taskName'."
    return
}

if (-not $ExePath -or -not (Test-Path $ExePath)) {
    throw "Give -ExePath pointing to island-watchdog.exe (island-dock.exe must sit next to it)."
}
$ExePath = (Resolve-Path $ExePath).Path
$user = [Security.Principal.WindowsIdentity]::GetCurrent().Name

$action = New-ScheduledTaskAction -Execute $ExePath -WorkingDirectory (Split-Path $ExePath)
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew

Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null
"Registered scheduled task '$taskName' -> $ExePath"
