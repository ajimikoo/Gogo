; GogoIsland Per-User Windows Installer (Inno Setup 6)
; Installs into %LOCALAPPDATA%\GogoIsland without UAC so the built-in
; native self-updater (WinHTTP + SHA-256) can swap GogoIsland.exe cleanly.

#ifndef AppVersion
  #define AppVersion "0.3.1"
#endif
#ifndef ExePath
  #define ExePath "..\build\GogoIsland.exe"
#endif
#ifndef OutputDir
  #define OutputDir "..\dist"
#endif

[Setup]
AppId={{8F6E2A41-9B3C-4D7E-A12F-6C5D8E9F0A1B}
AppName=GogoIsland
AppVersion={#AppVersion}
AppVerName=GogoIsland v{#AppVersion}
AppPublisher=ajimikoo
DefaultDirName={localappdata}\GogoIsland
DefaultGroupName=GogoIsland
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
AppMutex=Local\GogoIsland.SingleInstance
CloseApplications=yes
RestartApplications=no
OutputDir={#OutputDir}
OutputBaseFilename=GogoIsland-v{#AppVersion}-Setup
SetupIconFile=..\assets\gogoisland.ico
UninstallDisplayIcon={app}\GogoIsland.exe
UninstallDisplayName=GogoIsland
LicenseFile=..\LICENSE
Compression=lzma2/ultra64
SolidCompression=yes
WizardStyle=modern
DisableWelcomePage=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "autostart"; Description: "Start GogoIsland automatically with Windows"; GroupDescription: "Startup:"; Flags: unchecked

[Files]
Source: "{#ExePath}"; DestDir: "{app}"; DestName: "GogoIsland.exe"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\CHANGELOG.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\GogoIsland"; Filename: "{app}\GogoIsland.exe"
Name: "{autodesktop}\GogoIsland"; Filename: "{app}\GogoIsland.exe"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "GogoIsland"; ValueData: """{app}\GogoIsland.exe"""; Flags: uninsdeletevalue; Tasks: autostart

[UninstallDelete]
Type: files; Name: "{app}\GogoIsland.exe.old"
Type: files; Name: "{app}\GogoIsland.exe.new"

[Run]
Filename: "{app}\GogoIsland.exe"; Description: "Launch GogoIsland"; Flags: nowait postinstall skipifsilent
