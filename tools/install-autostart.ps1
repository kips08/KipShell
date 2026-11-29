# Registers KipShell to start at logon, elevated, through Task Scheduler.
# Run from an elevated PowerShell.
#   tools/install-autostart.ps1 -ExePath C:\path\to\kipshell-watchdog.exe
#   tools/install-autostart.ps1 -Uninstall
param(
    [string]$ExePath,
    [switch]$Uninstall
)
$taskName = 'KipShell'
# The task's name before the rename: removed so the old copy never starts next to the new one.
Unregister-ScheduledTask -TaskName 'IslandDock' -Confirm:$false -ErrorAction SilentlyContinue

if ($Uninstall) {
    Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
    "Removed scheduled task '$taskName'."
    return
}

if (-not $ExePath -or -not (Test-Path $ExePath)) {
    throw "Give -ExePath pointing to kipshell-watchdog.exe (kipshell.exe must sit next to it)."
}
$ExePath = (Resolve-Path $ExePath).Path
$user = [Security.Principal.WindowsIdentity]::GetCurrent().Name

$action = New-ScheduledTaskAction -Execute $ExePath -WorkingDirectory (Split-Path $ExePath)
$trigger = New-ScheduledTaskTrigger -AtLogOn -User $user
$principal = New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
$settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero) -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -MultipleInstances IgnoreNew

Register-ScheduledTask -TaskName $taskName -Action $action -Trigger $trigger -Principal $principal -Settings $settings -Force | Out-Null
"Registered scheduled task '$taskName' -> $ExePath"
