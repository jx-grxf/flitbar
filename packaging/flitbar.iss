; Builds the installer: ISCC.exe /DVersion=0.1.0 packaging\flitbar.iss
#ifndef Version
  #error Pass the version with /DVersion=x.y.z
#endif

; Windows only knows numbers here, so `-beta.1` goes.
#define Numbers Pos("-", Version) > 0 ? Copy(Version, 1, Pos("-", Version) - 1) : Version

[Setup]
; Identifies Flitbar for updates and uninstalling. Never change it.
AppId={{6E0B0C5B-6C0E-4F0B-9E57-3D2B8A4C71F5}
AppName=Flitbar
AppVersion={#Version}
AppPublisher=Johannes Grof
AppPublisherURL=https://github.com/jx-grxf/flitbar
AppSupportURL=https://github.com/jx-grxf/flitbar/issues
VersionInfoVersion={#Numbers}
PrivilegesRequired=lowest
DefaultDirName={autopf}\Flitbar
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
MinVersion=10.0.22000
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
SetupIconFile=..\assets\flitbar.ico
UninstallDisplayIcon={app}\flitbar.exe
WizardStyle=modern dynamic
OutputDir=..\target\installer
OutputBaseFilename=flitbar-{#Version}-setup
Compression=lzma2/max
SolidCompression=yes
; Flitbar is asked to quit below, before its file is replaced.
CloseApplications=no

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[CustomMessages]
en.Autostart=Start Flitbar with Windows
de.Autostart=Flitbar mit Windows starten
en.RemoveData=Also remove your settings and what Flitbar learned?
de.RemoveData=Auch deine Einstellungen und das Gelernte entfernen?

[Tasks]
Name: "autostart"; Description: "{cm:Autostart}"; Check: IsFirstInstall

[Files]
Source: "..\target\release\flitbar.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Flitbar"; Filename: "{app}\flitbar.exe"

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "Flitbar"; ValueData: """{app}\flitbar.exe"""; Tasks: autostart

[Run]
Filename: "{app}\flitbar.exe"; Flags: nowait

[Code]
var
  FirstInstall: Boolean;

function InitializeSetup: Boolean;
begin
  FirstInstall := not RegKeyExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{6E0B0C5B-6C0E-4F0B-9E57-3D2B8A4C71F5}_is1');
  Result := True;
end;

// An update leaves the choice alone, it can be changed inside Flitbar in the meantime.
function IsFirstInstall: Boolean;
begin
  Result := FirstInstall;
end;

procedure QuitFlitbar;
var
  Code: Integer;
begin
  if FileExists(ExpandConstant('{app}\flitbar.exe')) then
    Exec(ExpandConstant('{app}\flitbar.exe'), '--quit', '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  QuitFlitbar;
  Result := '';
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var
  Code: Integer;
begin
  if Step = usUninstall then
  begin
    QuitFlitbar;
    // The Windows search gets its button and Win+S back.
    Exec(ExpandConstant('{app}\flitbar.exe'), '--restore', '', SW_HIDE, ewWaitUntilTerminated, Code);
    RegDeleteValue(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Run', 'Flitbar');
  end;
  if (Step = usPostUninstall) and not UninstallSilent then
    if MsgBox(CustomMessage('RemoveData'), mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
    begin
      DelTree(ExpandConstant('{userappdata}\Flitbar'), True, True, True);
      DelTree(ExpandConstant('{localappdata}\Flitbar'), True, True, True);
    end;
end;
