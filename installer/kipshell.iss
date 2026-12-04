; KipShell installer (Inno Setup 6). Built by tools/package.ps1, which stages the files and passes
;   /DAppVersion=x.y.z /DStage=<folder with the staged files> /DOutDir=<output folder>
; Installs per machine (the autostart task runs elevated, so registering it needs admin anyway).

#ifndef AppVersion
  #define AppVersion "0.0.0-dev"
#endif
#ifndef Stage
  #define Stage "..\dist\stage"
#endif
#ifndef OutDir
  #define OutDir "..\dist"
#endif

[Setup]
AppId={{550A21F3-3A59-4655-8F57-7F3D003E36DB}
AppName=KipShell
AppVersion={#AppVersion}
AppVerName=KipShell {#AppVersion}
AppPublisher=Rizky Permana
AppPublisherURL=https://github.com/kips08/KipShell
DefaultDirName={autopf}\KipShell
DefaultGroupName=KipShell
DisableProgramDirPage=auto
DisableReadyPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
; Windows 11 only.
MinVersion=10.0.22000
LicenseFile={#Stage}\LICENSE.txt
SetupIconFile=..\assets\logo\kipshell.ico
UninstallDisplayIcon={app}\kipshell.exe
UninstallDisplayName=KipShell
OutputDir={#OutDir}
OutputBaseFilename=KipShell-Setup-{#AppVersion}
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
; KipShell is stopped by stop-kipshell.ps1 (PrepareToInstall), never by Restart Manager, which
; would kill it without giving the taskbar back.
CloseApplications=no
RestartApplications=no

[Files]
Source: "{#Stage}\kipshell.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\kipshell-watchdog.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\LICENSE.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\THIRD_PARTY_NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Stage}\tools\*.ps1"; DestDir: "{app}\tools"; Flags: ignoreversion
; Extracted to {tmp} before any file is replaced, to stop the running shell.
Source: "{#Stage}\tools\stop-kipshell.ps1"; Flags: dontcopy
Source: "{#Stage}\tools\restore-taskbar.ps1"; Flags: dontcopy

[Icons]
Name: "{group}\Kembalikan taskbar Windows"; Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\tools\restore-taskbar.ps1"""; IconFilename: "{app}\kipshell.exe"
Name: "{group}\Uninstall KipShell"; Filename: "{uninstallexe}"

[Run]
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\tools\install-autostart.ps1"" -ExePath ""{app}\kipshell-watchdog.exe"""; StatusMsg: "Mendaftarkan autostart..."; Flags: runhidden waituntilterminated
Filename: "schtasks.exe"; Parameters: "/Run /TN KipShell"; Description: "Jalankan KipShell sekarang"; Flags: runhidden postinstall

[UninstallRun]
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\tools\stop-kipshell.ps1"""; RunOnceId: "StopKipShell"; Flags: runhidden waituntilterminated
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\tools\install-autostart.ps1"" -Uninstall"; RunOnceId: "RemoveTask"; Flags: runhidden waituntilterminated
Filename: "powershell.exe"; Parameters: "-NoProfile -ExecutionPolicy Bypass -File ""{app}\tools\restore-taskbar.ps1"""; RunOnceId: "RestoreTaskbar"; Flags: runhidden waituntilterminated

[Code]
// Over-the-shoulder UAC (a standard user typing an admin's password) would register the autostart
// task, clean up and restore the taskbar for the admin instead of the person at the screen.
function InitializeSetup(): Boolean;
var
  Code: Integer;
  F: String;
  S: AnsiString;
  Console: String;
  P: Integer;
begin
  Result := True;
  F := ExpandConstant('{tmp}\console-user.txt');
  if Exec('powershell.exe',
      '-NoProfile -Command "(Get-CimInstance Win32_ComputerSystem).UserName | Set-Content -Encoding ascii ''' + F + '''"',
      '', SW_HIDE, ewWaitUntilTerminated, Code) and LoadStringFromFile(F, S) then
  begin
    Console := Trim(String(S));
    P := Pos('\', Console);
    if P > 0 then
      Console := Copy(Console, P + 1, Length(Console));
    // Empty over Remote Desktop: no console user to compare with, so the check is skipped.
    if (Console <> '') and (CompareText(Console, GetUserNameString) <> 0) then
    begin
      MsgBox('Installer KipShell harus dijalankan oleh akun yang memakai KipShell (' + Console + '), ' +
        'bukan lewat kata sandi akun administrator lain. Masuk sebagai administrator itu, atau jadikan akun ini administrator.',
        mbCriticalError, MB_OK);
      Result := False;
    end;
  end;
end;

// Stops the running KipShell (and removes the copy older manual deploys left) before files change.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Code: Integer;
begin
  Result := '';
  ExtractTemporaryFile('stop-kipshell.ps1');
  ExtractTemporaryFile('restore-taskbar.ps1');
  if not Exec('powershell.exe',
      '-NoProfile -ExecutionPolicy Bypass -File "' + ExpandConstant('{tmp}\stop-kipshell.ps1') + '" -RemoveLegacy',
      '', SW_HIDE, ewWaitUntilTerminated, Code) then
    Result := 'KipShell yang sedang berjalan tidak bisa dihentikan (' + SysErrorMessage(Code) + ').';
end;
