# Turn page heap and full dumps for windhawk.exe back off (run as admin).
Remove-Item 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\windhawk.exe' -Recurse -Force -ErrorAction SilentlyContinue
Remove-Item 'HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps\windhawk.exe' -Recurse -Force -ErrorAction SilentlyContinue
Get-CimInstance Win32_Process -Filter "Name='windhawk.exe'" |
    Where-Object CommandLine -match 'tool-mod "local@mac-island-dock-fork"' |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
