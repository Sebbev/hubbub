; Made into an installer by bundle-windows.ps1, which passes Version.
; Installs for one user, so it never needs an administrator.

#define Name "Hubbub"

[Setup]
; Names the installation, so a newer version replaces an older one. Never change it.
AppId={{6E0B1B0C-7C5B-4E0E-9C1B-3B6B0F5C2D41}
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
DefaultDirName={autopf}\{#Name}
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
DisableProgramGroupPage=yes
DisableDirPage=auto
SetupIconFile=..\crates\app\assets\logo\hubbub.ico
UninstallDisplayIcon={app}\hubbub.exe
UninstallDisplayName={#Name}
OutputDir=..\target
OutputBaseFilename=HubbubSetup-{#Version}
SolidCompression=yes
WizardStyle=modern
; CloseHubbub below does this. Windows' own way only reaches open windows, and
; Hubbub can be running with none.
CloseApplications=no

[Tasks]
Name: desktop; Description: "Put a shortcut on the desktop"; Flags: unchecked

[Files]
Source: "..\target\release\hubbub.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\target\release\player.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion
Source: "..\target\LICENSES-OTHERS.txt"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
; The ID is APP_ID in crates/core/src/lib.rs. It ties notifications and the
; taskbar button to this shortcut.
Name: "{autoprograms}\{#Name}"; Filename: "{app}\hubbub.exe"; AppUserModelID: "hubbub"
Name: "{autodesktop}\{#Name}"; Filename: "{app}\hubbub.exe"; AppUserModelID: "hubbub"; Tasks: desktop

[Registry]
; Hubbub makes this key itself, to send notifications.
Root: HKCU; Subkey: "Software\Classes\AppUserModelId\hubbub"; Flags: dontcreatekey uninsdeletekey

[Run]
Filename: "{app}\hubbub.exe"; Description: "Start {#Name}"; Flags: nowait postinstall skipifsilent
; After an update that was started from Hubbub.
Filename: "{app}\hubbub.exe"; Flags: nowait; Check: IsUpdate

[Code]
{ Hubbub passes this when it updates itself, right before it closes. }
function IsUpdate: Boolean;
begin
  Result := ExpandConstant('{param:update|0}') = '1';
end;

{ Stops the installed copy only, not one running from another folder. The player
  stops by itself when Hubbub does, but its files are in use until then. }
function CloseHubbub: Boolean;
var
  Processes, Found: Variant;
  Folder: String;
  I, Round: Integer;
begin
  Result := False;
  Folder := ExpandConstant('{app}');
  StringChangeEx(Folder, '\', '\\', True);
  StringChangeEx(Folder, '''', '\''', True);
  try
    Processes := CreateOleObject('WbemScripting.SWbemLocator');
    Processes := Processes.ConnectServer('.', 'root\cimv2');
    for Round := 1 to 20 do
    begin
      Found := Processes.ExecQuery(
        'SELECT * FROM Win32_Process WHERE ExecutablePath = ''' + Folder + '\\hubbub.exe''' +
        ' OR ExecutablePath = ''' + Folder + '\\player.exe''');
      if Found.Count = 0 then
      begin
        Result := True;
        Exit;
      end;
      { Hubbub saves its logs on the way out, so it gets time to finish. }
      if not IsUpdate or (Round > 12) then
      for I := 0 to Found.Count - 1 do
        { It may have stopped by itself in the meantime. }
        try
          Found.ItemIndex(I).Terminate(0);
        except
        end;
      Sleep(250);
    end;
  except
    Log('Could not look for a running copy: ' + GetExceptionMessage);
    Result := True;
  end;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  if not CloseHubbub then
    Result := '{#Name} is still running. Quit it from its icon near the clock, then try again.';
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then
    CloseHubbub;
end;

function HasWebView: Boolean;
var
  Version, Key: String;
begin
  Key := 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  Result :=
    (RegQueryStringValue(HKLM32, 'SOFTWARE\' + Key, 'pv', Version) or
     RegQueryStringValue(HKCU, 'Software\' + Key, 'pv', Version)) and
    (Version <> '') and (Version <> '0.0.0.0');
end;

procedure CurStepChanged(Step: TSetupStep);
begin
  if (Step = ssPostInstall) and not HasWebView then
    SuppressibleMsgBox(
      'Chats work, but watching streams needs Microsoft''s WebView2, which this PC lacks. ' +
      'Get the "Evergreen Bootstrapper" from https://developer.microsoft.com/microsoft-edge/webview2',
      mbInformation, MB_OK, IDOK);
end;
