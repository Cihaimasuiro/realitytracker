; Inno Setup 6 installer script for Reality Tracker (Windows x86_64).
; Builds an offline-ready wizard installer with all 85 WebP PR:BF2 v1.9.0.1 maps,
; per-user default install (zero UAC prompt, optional all-users dialog),
; Start Menu & optional Desktop shortcuts, and `.PRdemo` file association.

#ifndef AppVersion
  #define AppVersion "0.1.0"
#endif
#ifndef BinPath
  #define BinPath "..\..\target\release\realitytracker.exe"
#endif
#ifndef MapsDir
  #define MapsDir "..\..\packed_maps"
#endif
#ifndef OutDir
  #define OutDir "..\..\dist"
#endif

[Setup]
AppId={{C7E4A912-6F38-4B9E-8D21-5A14F0C3E9B7}
AppName=Reality Tracker
AppVersion={#AppVersion}
AppVerName=Reality Tracker {#AppVersion}
AppPublisher=Reality Tracker Contributors (GPL-3.0)
AppPublisherURL=https://github.com/yossizap/realitytracker
AppSupportURL=https://github.com/Cihaimasuiro/realitytracker/issues
AppUpdatesURL=https://github.com/Cihaimasuiro/realitytracker/releases
DefaultDirName={autopf}\Reality Tracker
DefaultGroupName=Reality Tracker
AllowNoIcons=yes
LicenseFile=..\..\LICENSE
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\..\crates\prdemo-app\assets\icon.ico
UninstallDisplayIcon={app}\realitytracker.exe
UninstallDisplayName=Reality Tracker
ChangesAssociations=yes
OutputDir={#OutDir}
OutputBaseFilename=realitytracker-{#AppVersion}-windows-x86_64-setup
Compression=lzma2/fast
SolidCompression=no
WizardStyle=modern

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "associateprdemo"; Description: "Associate .PRdemo replay files with Reality Tracker"; GroupDescription: "File Associations:"

[Files]
Source: "{#BinPath}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
; WebP minimaps are already compressed; storing without recompression speeds up CI & install.
Source: "{#MapsDir}\*.webp"; DestDir: "{app}\packed_maps"; Flags: ignoreversion nocompression
Source: "{#MapsDir}\manifest.json"; DestDir: "{app}\packed_maps"; Flags: ignoreversion

[Registry]
; Per-user or per-machine (`HKA`) `.PRdemo` file association matching the selected install scope.
Root: HKA; Subkey: "Software\Classes\.PRdemo"; ValueType: string; ValueName: ""; ValueData: "RealityTracker.PRdemo"; Flags: uninsdeletevalue; Tasks: associateprdemo
Root: HKA; Subkey: "Software\Classes\RealityTracker.PRdemo"; ValueType: string; ValueName: ""; ValueData: "Project Reality Demo Replay"; Flags: uninsdeletekey; Tasks: associateprdemo
Root: HKA; Subkey: "Software\Classes\RealityTracker.PRdemo\DefaultIcon"; ValueType: string; ValueName: ""; ValueData: "{app}\realitytracker.exe,0"; Tasks: associateprdemo
Root: HKA; Subkey: "Software\Classes\RealityTracker.PRdemo\shell\open\command"; ValueType: string; ValueName: ""; ValueData: """{app}\realitytracker.exe"" ""%1"""; Tasks: associateprdemo

[Icons]
Name: "{group}\Reality Tracker"; Filename: "{app}\realitytracker.exe"
Name: "{group}\{cm:UninstallProgram,Reality Tracker}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Reality Tracker"; Filename: "{app}\realitytracker.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\realitytracker.exe"; Description: "{cm:LaunchProgram,Reality Tracker}"; Flags: nowait postinstall skipifsilent
