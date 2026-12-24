; ReChord PC Windows Installer (Inno Setup 6)
; Packages rechord.exe + bundled bin\ tools (ffmpeg, ffprobe, yt-dlp, deno)
; Preserves user config, Media Library, and DPAPI vault in %APPDATA%\ReChord across upgrades.

#ifndef MyAppVersion
  #define MyAppVersion "1.18.0"
#endif
#ifndef MyAppTag
  #define MyAppTag "v1.18"
#endif
#ifndef StageDir
  #define StageDir "..\dist\installer_stage"
#endif
#ifndef OutDir
  #define OutDir "..\dist"
#endif

[Setup]
AppId={{8D6B4F3A-5C2E-4A91-9D37-4B8F1E2A7C18}
AppName=ReChord PC
AppVersion={#MyAppVersion}
AppVerName=ReChord PC {#MyAppTag}
AppPublisher=ReChord
DefaultDirName={autopf}\ReChord PC
DefaultGroupName=ReChord PC
AllowNoIcons=yes
LicenseFile=..\LICENSE
SetupIconFile=..\assets\rechord_icon.ico
UninstallDisplayIcon={app}\rechord.exe
OutputDir={#OutDir}
OutputBaseFilename=ReChord-PC-{#MyAppTag}-Windows-Setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#StageDir}\rechord.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#StageDir}\bin\*"; DestDir: "{app}\bin"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\ReChord PC"; Filename: "{app}\rechord.exe"
Name: "{group}\{cm:UninstallProgram,ReChord PC}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\ReChord PC"; Filename: "{app}\rechord.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\rechord.exe"; Description: "{cm:LaunchProgram,ReChord PC}"; Flags: nowait postinstall skipifsilent
