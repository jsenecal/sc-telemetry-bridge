; Inno Setup script for the Windows installer (no line may start with #: ISPP reads it as a
; directive): installs sc-bridge.exe into the service's home,
; %ProgramData%\sc-bridge, asks for the broker and the game passphrase, tests the broker, and
; runs `sc-bridge setup --unattended --service`, which writes the locked-down .env and installs
; and starts the service. The answers reach it in SCB_SETUP_* variables, never on its command
; line. CI builds it with:
;   ISCC.exe /DAppVersion=0.1.4 /DSourceDir=<folder holding sc-bridge.exe> /DOutputName=<name>

#ifndef AppVersion
  #define AppVersion "0.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "..\target\x86_64-pc-windows-msvc\release"
#endif
#ifndef OutputName
  #define OutputName "sc-bridge-setup"
#endif

[Setup]
AppId={{6F1E3B52-9C4A-4E0B-8B7D-2D5C1A9E4F70}
AppName=SC Telemetry Bridge
AppVersion={#AppVersion}
AppVerName=SC Telemetry Bridge {#AppVersion}
AppPublisher=jsenecal
AppPublisherURL=https://github.com/jsenecal/sc-telemetry-bridge
AppSupportURL=https://github.com/jsenecal/sc-telemetry-bridge/issues
VersionInfoVersion={#AppVersion}
; The service's home: the executable, the .env and logs\ live together (see src/service.rs).
DefaultDirName={commonappdata}\sc-bridge
DisableDirPage=yes
DefaultGroupName=SC Telemetry Bridge
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputDir=.
OutputBaseFilename={#OutputName}
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
UninstallDisplayIcon={app}\sc-bridge.exe
UninstallDisplayName=SC Telemetry Bridge

[Files]
Source: "{#SourceDir}\sc-bridge.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
; The settings are admin-only, so the shortcut asks for elevation.
Name: "{group}\Configure SC Telemetry Bridge"; Filename: "{sys}\WindowsPowerShell\v1.0\powershell.exe"; \
  Parameters: "-NoProfile -WindowStyle Hidden -Command ""Start-Process -Verb RunAs -FilePath '{app}\sc-bridge.exe' -ArgumentList 'setup','--service','--pause'"""; \
  IconFilename: "{app}\sc-bridge.exe"
Name: "{group}\SC Telemetry Bridge logs"; Filename: "{app}\logs"
Name: "{group}\Uninstall SC Telemetry Bridge"; Filename: "{uninstallexe}"

[UninstallRun]
Filename: "{app}\sc-bridge.exe"; Parameters: "service uninstall"; Flags: runhidden waituntilterminated; RunOnceId: "RemoveService"

[Code]
const
  ServiceName = 'sc-bridge';

var
  ModePage: TInputOptionWizardPage;
  BrokerPage: TInputQueryWizardPage;
  GamePage: TInputQueryWizardPage;
  CommandsBox: TNewCheckBox;
  HasSettings: Boolean;

function SetEnvironmentVariable(lpName: String; lpValue: String): BOOL;
  external 'SetEnvironmentVariableW@kernel32.dll stdcall';

function EnvPath: String;
begin
  Result := ExpandConstant('{commonappdata}\sc-bridge\.env');
end;

{ The value of Key in the current .env, without its quotes and escapes, or Default. }
function CurrentValue(const Key, Default: String): String;
var
  Lines: TArrayOfString;
  I, J: Integer;
  Line, Raw: String;
begin
  Result := Default;
  if not LoadStringsFromFile(EnvPath, Lines) then
    Exit;
  for I := 0 to GetArrayLength(Lines) - 1 do
  begin
    Line := Trim(Lines[I]);
    if Pos(Key + '=', Line) = 1 then
    begin
      Raw := Copy(Line, Length(Key) + 2, MaxInt);
      if (Length(Raw) >= 2) and ((Raw[1] = '"') or (Raw[1] = '''')) then
        Raw := Copy(Raw, 2, Length(Raw) - 2);
      Result := '';
      J := 1;
      while J <= Length(Raw) do
      begin
        if (Raw[J] = '\') and (J < Length(Raw)) then
          J := J + 1;
        Result := Result + Raw[J];
        J := J + 1;
      end;
      if Result = '' then
        Result := Default;
      Exit;
    end;
  end;
end;

function KeepSettings: Boolean;
begin
  Result := HasSettings and ModePage.Values[0];
end;

procedure InitializeWizard;
var
  Hint: String;
begin
  HasSettings := FileExists(EnvPath);
  if HasSettings then
    Hint := ' Leave a field empty to keep its current value.'
  else
    Hint := '';

  ModePage := CreateInputOptionPage(wpWelcome, 'Settings',
    'Keep the current settings?',
    'The bridge is already set up on this computer.', True, False);
  ModePage.Add('Keep the current settings and update the bridge');
  ModePage.Add('Change the settings');
  ModePage.Values[0] := True;

  BrokerPage := CreateInputQueryPage(ModePage.ID, 'MQTT broker',
    'Where the bridge publishes the telemetry.',
    'Give the bridge its own broker user. The broker is tested when you click Next.' + Hint);
  BrokerPage.Add('Host:', False);
  BrokerPage.Add('Port:', False);
  BrokerPage.Add('Username (empty for none):', False);
  BrokerPage.Add('Password:', True);
  BrokerPage.Add('Base topic:', False);
  BrokerPage.Values[0] := CurrentValue('SCB_MQTT_HOST', 'localhost');
  BrokerPage.Values[1] := CurrentValue('SCB_MQTT_PORT', '1883');
  BrokerPage.Values[2] := CurrentValue('SCB_MQTT_USERNAME', '');
  BrokerPage.Values[4] := CurrentValue('SCB_MQTT_BASE_TOPIC', 'sc');

  GamePage := CreateInputQueryPage(BrokerPage.ID, 'Star Citizen',
    'The game telemetry passphrase.',
    'Set it in the game under Options > Comms, FOIP, VR & Head Tracking > ' +
    'Game Telemetry Passphrase, then enter the same one here.' + Hint);
  GamePage.Add('Passphrase:', True);

  CommandsBox := TNewCheckBox.Create(GamePage);
  CommandsBox.Parent := GamePage.Surface;
  CommandsBox.Top := GamePage.Edits[0].Top + GamePage.Edits[0].Height + ScaleY(20);
  CommandsBox.Width := GamePage.SurfaceWidth;
  CommandsBox.Height := ScaleY(17);
  CommandsBox.Caption := 'Accept commands from MQTT (display and Home Assistant buttons)';
  CommandsBox.Checked := CompareText(CurrentValue('SCB_ENABLE_COMMANDS', 'false'), 'true') = 0;
end;

function ShouldSkipPage(PageID: Integer): Boolean;
begin
  Result := False;
  if PageID = ModePage.ID then
    Result := not HasSettings
  else if (PageID = BrokerPage.ID) or (PageID = GamePage.ID) then
    Result := KeepSettings;
end;

procedure SetAnswer(const Name, Value: String);
begin
  SetEnvironmentVariable('SCB_SETUP_' + Name, Value);
end;

{ Hands the answers to sc-bridge.exe. An empty field keeps the current value. }
procedure SetAnswers;
begin
  SetEnvironmentVariable('NO_COLOR', '1');
  SetAnswer('MQTT_HOST', Trim(BrokerPage.Values[0]));
  SetAnswer('MQTT_PORT', Trim(BrokerPage.Values[1]));
  SetAnswer('MQTT_USERNAME', Trim(BrokerPage.Values[2]));
  SetAnswer('MQTT_PASSWORD', BrokerPage.Values[3]);
  SetAnswer('MQTT_BASE_TOPIC', Trim(BrokerPage.Values[4]));
  SetAnswer('PASSPHRASE', GamePage.Values[0]);
  if CommandsBox.Checked then
    SetAnswer('ENABLE_COMMANDS', 'true')
  else
    SetAnswer('ENABLE_COMMANDS', 'false');
end;

procedure ClearAnswers;
begin
  SetAnswer('MQTT_PASSWORD', '');
  SetAnswer('PASSPHRASE', '');
end;

function Joined(const Lines: TArrayOfString): String;
var
  I: Integer;
begin
  Result := '';
  for I := 0 to GetArrayLength(Lines) - 1 do
    if Trim(Lines[I]) <> '' then
      Result := Result + Trim(Lines[I]) + #13#10;
end;

{ Runs sc-bridge.exe; returns its exit code and what it printed. }
function RunBridge(const Exe, Params: String; var Output: String): Integer;
var
  ResultCode: Integer;
  Captured: TExecOutput;
begin
  if ExecAndCaptureOutput(Exe, Params, ExtractFileDir(Exe), SW_HIDE,
    ewWaitUntilTerminated, ResultCode, Captured) then
  begin
    Result := ResultCode;
    Output := Joined(Captured.StdOut) + Joined(Captured.StdErr);
  end else
  begin
    Result := -1;
    Output := SysErrorMessage(ResultCode);
  end;
end;

function TestBroker: Boolean;
var
  Exe, Output: String;
begin
  ExtractTemporaryFile('sc-bridge.exe');
  Exe := ExpandConstant('{tmp}\sc-bridge.exe');
  SetAnswers;
  WizardForm.NextButton.Enabled := False;
  try
    Result := RunBridge(Exe, 'setup --unattended --test-only --env "' + EnvPath + '"',
      Output) = 0;
  finally
    WizardForm.NextButton.Enabled := True;
    ClearAnswers;
  end;
  if not Result then
    Result := MsgBox('The broker test failed:' + #13#10#13#10 + Output + #13#10 +
      'Continue anyway?', mbError, MB_YESNO) = IDYES;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if CurPageID = BrokerPage.ID then
  begin
    if Trim(BrokerPage.Values[0]) = '' then
      BrokerPage.Values[0] := CurrentValue('SCB_MQTT_HOST', 'localhost');
    Result := TestBroker;
  end
  else if (CurPageID = GamePage.ID) and (GamePage.Values[0] = '')
    and (CurrentValue('SCB_PASSPHRASE', '') = '') then
    Result := MsgBox('Without the passphrase the game refuses the bridge. ' +
      'You can add it later with "Configure SC Telemetry Bridge" in the Start menu.' + #13#10#13#10 +
      'Continue without it?', mbConfirmation, MB_YESNO) = IDYES;
end;

{ Stops the running service so its executable can be replaced. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  ResultCode: Integer;
begin
  Exec(ExpandConstant('{sys}\net.exe'), 'stop ' + ServiceName, '', SW_HIDE,
    ewWaitUntilTerminated, ResultCode);
  Result := '';
end;

procedure CurStepChanged(CurStep: TSetupStep);
var
  Params, Output: String;
begin
  if CurStep <> ssPostInstall then
    Exit;
  if KeepSettings then
    Params := 'service install'
  else
  begin
    SetAnswers;
    Params := 'setup --unattended --service';
  end;
  WizardForm.StatusLabel.Caption := 'Setting up and starting the service...';
  try
    if RunBridge(ExpandConstant('{app}\sc-bridge.exe'), Params, Output) <> 0 then
      SuppressibleMsgBox('The service could not be set up:' + #13#10#13#10 + Output + #13#10 +
        'Run "Configure SC Telemetry Bridge" from the Start menu to try again.',
        mbError, MB_OK, IDOK);
  finally
    ClearAnswers;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if (CurUninstallStep = usPostUninstall) and DirExists(ExpandConstant('{app}')) then
    if SuppressibleMsgBox('Also delete the settings (with the passphrase and broker ' +
      'password) and the logs?', mbConfirmation, MB_YESNO, IDNO) = IDYES then
      DelTree(ExpandConstant('{app}'), True, True, True);
end;
