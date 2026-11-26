# Enable full page heap + full crash dumps for windhawk.exe (run as admin).
$ifeo = 'HKLM:\SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\windhawk.exe'
New-Item $ifeo -Force | Out-Null
Set-ItemProperty $ifeo GlobalFlag 0x02000000 -Type DWord   # FLG_HEAP_PAGE_ALLOCS
Set-ItemProperty $ifeo PageHeapFlags 0x3 -Type DWord       # full page heap

$dumps = 'C:\Users\Rizky - Set. BSKJI\AppData\Local\CrashDumps\windhawk-pageheap'
New-Item $dumps -ItemType Directory -Force | Out-Null
$ld = 'HKLM:\SOFTWARE\Microsoft\Windows\Windows Error Reporting\LocalDumps\windhawk.exe'
New-Item $ld -Force | Out-Null
Set-ItemProperty $ld DumpFolder $dumps -Type ExpandString
Set-ItemProperty $ld DumpType 2 -Type DWord   # full dump
Set-ItemProperty $ld DumpCount 5 -Type DWord

# Restart only the island process; Windhawk starts it again with page heap on.
Get-CimInstance Win32_Process -Filter "Name='windhawk.exe'" |
    Where-Object CommandLine -match 'tool-mod "local@mac-island-dock-fork"' |
    ForEach-Object { Stop-Process -Id $_.ProcessId -Force }
"done" | Set-Content "$dumps\enabled.txt"
