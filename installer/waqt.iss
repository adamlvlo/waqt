; Waqt installer, Inno Setup 6. build.ps1 runs it as:
;   ISCC.exe /DAppVersion=<version> /DOutDir=<folder> installer\waqt.iss

#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
#ifndef OutDir
  #define OutDir "..\dist"
#endif

[Setup]
AppId={{50E04344-8819-439B-B34F-79BCFABCA0CC}
AppName=Waqt
AppVersion={#AppVersion}
AppVerName=Waqt {#AppVersion}
AppPublisher=adamlvlo
AppPublisherURL=https://github.com/adamlvlo/waqt
AppSupportURL=https://github.com/adamlvlo/waqt/issues
AppUpdatesURL=https://github.com/adamlvlo/waqt/releases
AppCopyright=Copyright (C) 2026 Adam Mohammed. All rights reserved.
AppMutex=Local\Waqt.SingleInstance
CloseApplications=yes
DefaultDirName={autopf}\Waqt
DefaultGroupName=Waqt
; Per-user install, no questions about folders.
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
DisableDirPage=yes
ArchitecturesInstallIn64BitMode=x64compatible
ArchitecturesAllowed=x64compatible
LicenseFile=..\LICENSE
InfoBeforeFile=privacy.txt
SetupIconFile=..\assets\branding\Waqt.ico
UninstallDisplayIcon={app}\waqt.exe
UninstallDisplayName=Waqt
OutputDir={#OutDir}
OutputBaseFilename=WaqtSetup-{#AppVersion}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
VersionInfoCompany=adamlvlo
VersionInfoDescription=Waqt Setup
VersionInfoProductName=Waqt
VersionInfoProductVersion={#AppVersion}
VersionInfoVersion={#AppVersion}
VersionInfoCopyright=Copyright (C) 2026 Adam Mohammed. All rights reserved.

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"

[CustomMessages]
en.StartupTask=Open Waqt when I sign in to Windows
en.RemoveData=Also delete your Waqt settings and water log?

[Tasks]
Name: "startup"; Description: "{cm:StartupTask}"
Name: "desktop"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "..\target\release\waqt.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\THIRD_PARTY_NOTICES.txt"; DestDir: "{app}"; Flags: ignoreversion

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Waqt"; ValueData: """{app}\waqt.exe"""; Tasks: startup; Flags: uninsdeletevalue

[Icons]
Name: "{autoprograms}\Waqt"; Filename: "{app}\waqt.exe"
Name: "{autodesktop}\Waqt"; Filename: "{app}\waqt.exe"; Tasks: desktop

[Run]
Filename: "{app}\waqt.exe"; Description: "{cm:LaunchProgram,Waqt}"; Flags: postinstall nowait

[UninstallRun]
; Close a running Waqt and take it out of startup before files are removed.
Filename: "{app}\waqt.exe"; Parameters: "--cleanup"; RunOnceId: "WaqtCleanup"; Flags: runhidden waituntilterminated

[UninstallDelete]
Type: filesandordirs; Name: "{app}"

[Code]
// After the files are gone, offer to remove the settings and water log too.
// "No" is the default, so a reinstall keeps everything.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  DataDir: String;
begin
  if CurUninstallStep <> usPostUninstall then
    exit;
  DataDir := ExpandConstant('{userappdata}\Waqt');
  if DirExists(DataDir) and
     (MsgBox(CustomMessage('RemoveData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES) then
    DelTree(DataDir, True, True, True);
end;
