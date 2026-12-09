#ifndef BuildFolder
  #error BuildFolder must point to the staged Avacadooh install tree
#endif
#ifndef OutputFolder
  #error OutputFolder must point to the directory for the Windows installer
#endif
[Setup]
AppId=AvacadoohDesktop
AppName=Avacadooh
AppVersion=2.0.0
DefaultDirName={localappdata}\Programs\Avacadooh
DefaultGroupName=Avacadooh
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.19045
UninstallDisplayIcon={app}\bin\avacadooh.exe
SetupIconFile=..\static\favicon.ico
OutputDir={#OutputFolder}
OutputBaseFilename=Avacadooh-Setup-x64
Compression=lzma2
SolidCompression=yes
WizardStyle=modern

[Files]
Source: "{#BuildFolder}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts"; Flags: unchecked

[Icons]
Name: "{userprograms}\Avacadooh"; Filename: "{app}\bin\avacadooh.exe"
Name: "{userdesktop}\Avacadooh"; Filename: "{app}\bin\avacadooh.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\bin\avacadooh.exe"; Description: "Open Avacadooh"; Flags: nowait postinstall skipifsilent
