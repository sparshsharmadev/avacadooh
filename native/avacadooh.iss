#ifndef BuildFolder
  #error BuildFolder must point to the staged Windows files
#endif
#ifndef OutputFolder
  #error OutputFolder must point to the installer output folder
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
Source: "{#BuildFolder}\avacadooh.exe"; DestDir: "{app}\bin"; Flags: ignoreversion
Source: "{#BuildFolder}\MicrosoftEdgeWebview2Setup.exe"; Flags: dontcopy

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; GroupDescription: "Shortcuts"; Flags: unchecked

[Icons]
Name: "{userprograms}\Avacadooh"; Filename: "{app}\bin\avacadooh.exe"
Name: "{userdesktop}\Avacadooh"; Filename: "{app}\bin\avacadooh.exe"; Tasks: desktopicon

[Run]
Filename: "{app}\bin\avacadooh.exe"; Description: "Open Avacadooh"; Flags: nowait postinstall skipifsilent

[Code]
const
  WebViewKey = 'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';

function HasRuntimeAt(Root: Integer): Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(Root, WebViewKey, 'pv', Version)
    and (Version <> '') and (Version <> '0.0.0.0');
end;

function HasWebViewRuntime: Boolean;
begin
  Result := HasRuntimeAt(HKLM32) or HasRuntimeAt(HKCU32) or HasRuntimeAt(HKCU64);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ExitCode: Integer;
begin
  Result := '';
  if HasWebViewRuntime then
    Exit;

  ExtractTemporaryFile('MicrosoftEdgeWebview2Setup.exe');
  if not Exec(ExpandConstant('{tmp}\MicrosoftEdgeWebview2Setup.exe'), '/silent /install',
      '', SW_HIDE, ewWaitUntilTerminated, ExitCode) or (ExitCode <> 0) or not HasWebViewRuntime then
    Result := 'WebView2 could not be installed. Check your internet connection and run Avacadooh Setup again.';
end;
