; The installer for one user. installer\build.ps1 gives Version, Numbers, Files and Output.
; Without windows: Spyglass-Capture-Setup.exe /VERYSILENT /STARTUP=yes (or no)
#define Name "Spyglass Capture"
#define Suite "Nautic Administration Tools"
#define Project "https://github.com/Nautic-Administration-Tools/spyglass-capture"

[Setup]
; Windows recognizes an update by this. Never change it.
AppId={{5D3C1B7E-92A4-4F6D-8E17-C04B6A9F2D31}
AppName={#Name}
AppVersion={#Version}
AppVerName={#Name} {#Version}
AppPublisher={#Suite}
AppPublisherURL={#Project}
AppSupportURL={#Project}/issues
AppUpdatesURL={#Project}/releases
VersionInfoVersion={#Numbers}
VersionInfoProductName={#Name}
VersionInfoCompany={#Suite}
VersionInfoCopyright=GNU General Public License, version 3
; Everything stays in the profile of this user, so there is no question for an administrator.
PrivilegesRequired=lowest
DefaultDirName={localappdata}\Programs\{#Name}
DefaultGroupName={#Suite}
DisableProgramGroupPage=yes
DisableDirPage=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
InfoBeforeFile=alpha.txt
SetupIconFile=..\assets\spyglass.ico
UninstallDisplayIcon={app}\spyglass.exe
UninstallDisplayName={#Name}
WizardStyle=modern
Compression=lzma2/max
SolidCompression=yes
; The program in the tray ends by our own request, see PrepareToInstall. This is for open windows.
CloseApplications=yes
RestartApplications=no
OutputDir={#Output}
OutputBaseFilename=Spyglass-Capture-Setup

[Tasks]
Name: desktop; Description: "Put a link on the desktop"; Flags: unchecked

[Files]
Source: "{#Files}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\{#Name}"; Filename: "{app}\spyglass.exe"; WorkingDir: "{app}"
Name: "{group}\Spyglass Editor"; Filename: "{app}\spyglass-studio.exe"; Parameters: "editor"; WorkingDir: "{app}"
Name: "{userdesktop}\{#Name}"; Filename: "{app}\spyglass.exe"; WorkingDir: "{app}"; Tasks: desktop

[Run]
Filename: "{app}\spyglass.exe"; Description: "Start {#Name}"; Flags: nowait postinstall skipifsilent

[Code]
const
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  ApprovedKey = 'Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run';
var
  Startup: TInputOptionWizardPage;

{ Asks an installed program. See crates\spyglass-resident\src\setup.rs. }
function Ask(Folder, Action: String): Boolean;
var
  Code: Integer;
begin
  Result := Exec(AddBackslash(Folder) + 'spyglass.exe', '--installer ' + Action, Folder, SW_HIDE,
    ewWaitUntilTerminated, Code) and (Code = 0);
end;

function IsUpdate: Boolean;
begin
  Result := RegKeyExists(HKCU, 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{5D3C1B7E-92A4-4F6D-8E17-C04B6A9F2D31}_is1');
end;

{ Task Manager marks a start that the user switched off there with an odd number. }
function StartsNow: Boolean;
var
  Command: String;
  Mark: AnsiString;
begin
  Result := RegQueryStringValue(HKCU, RunKey, '{#Name}', Command);
  if Result and RegQueryBinaryValue(HKCU, ApprovedKey, '{#Name}', Mark) and (Length(Mark) > 0) then
    Result := Ord(Mark[1]) mod 2 = 0;
end;

procedure InitializeWizard;
var
  Answer: String;
begin
  Startup := CreateInputOptionPage(wpSelectDir, 'Start with Windows',
    'Do you want {#Name} to start when Windows starts?',
    'It then waits in the tray, next to the clock, without opening a window. Your capture keys work at once. You can change this later in the settings or in the tray menu.',
    True, False);
  Startup.Add('Yes, start {#Name} when Windows starts');
  Startup.Add('No, I start it myself');
  { An update shows the choice of now. Without windows nobody was asked, so a first setup says no. }
  Answer := Lowercase(ExpandConstant('{param:STARTUP|}'));
  if (Answer = 'yes') or (Answer <> 'no') and (StartsNow or not IsUpdate and not WizardSilent) then
    Startup.SelectedValueIndex := 0
  else
    Startup.SelectedValueIndex := 1;
end;

function UpdateReadyMemo(Space, NewLine, UserInfo, Dir, TypeInfo, Components, Group, Tasks: String): String;
begin
  Result := Dir + NewLine + NewLine + 'Start with Windows:' + NewLine + Space;
  if Startup.SelectedValueIndex = 0 then Result := Result + 'Yes' else Result := Result + 'No';
  if Tasks <> '' then Result := Result + NewLine + NewLine + Tasks;
end;

{ The worker in the background has no window that Setup could close. It and its engines end
  together; only the copy in this folder is meant. }
procedure StopWork(Folder: String);
var
  Locator, Services, Found, Item: Variant;
  Path: String;
  I: Integer;
begin
  try
    Locator := CreateOleObject('WbemScripting.SWbemLocator');
    Services := Locator.ConnectServer('.', 'root\CIMV2');
    Found := Services.ExecQuery('SELECT * FROM Win32_Process WHERE Name = "spyglass-ai.exe"');
    for I := 0 to Found.Count - 1 do begin
      Item := Found.ItemIndex(I);
      if not VarIsNull(Item.ExecutablePath) then begin
        Path := Item.ExecutablePath;
        if CompareText(Path, AddBackslash(Folder) + 'spyglass-ai.exe') = 0 then Item.Terminate;
      end;
    end;
  except
    Log('The work in the background could not be stopped: ' + GetExceptionMessage);
  end;
end;

{ A recording is saved first, so this can take a while. Setup then asks to close open windows. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if FileExists(ExpandConstant('{app}\spyglass.exe')) then
    Ask(ExpandConstant('{app}'), 'quit');
  StopWork(ExpandConstant('{app}'));
end;

procedure CurStepChanged(Step: TSetupStep);
var
  Action: String;
begin
  if Step <> ssPostInstall then Exit;
  if Startup.SelectedValueIndex = 0 then Action := 'start-on' else Action := 'start-off';
  if not Ask(ExpandConstant('{app}'), Action) then
    SuppressibleMsgBox('{#Name} is installed, but its start with Windows could not be changed. Change it in the settings of {#Name}.',
      mbError, MB_OK, IDOK);
end;

function InitializeUninstall: Boolean;
begin
  Result := True;
  while not Ask(ExpandConstant('{app}'), 'quit') do
    if not FileExists(ExpandConstant('{app}\spyglass.exe')) then
      Break
    else if SuppressibleMsgBox('{#Name} is still open. Close its windows and finish any recording, then choose Retry.',
      mbError, MB_RETRYCANCEL, IDCANCEL) = IDCANCEL then begin
      Result := False;
      Break;
    end;
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step = usUninstall then begin
    { Also takes the menu of the file manager away. }
    Ask(ExpandConstant('{app}'), 'remove');
    StopWork(ExpandConstant('{app}'));
    { Downloaded programs and models: gigabytes that can be downloaded again. }
    DelTree(ExpandConstant('{localappdata}\{#Name}\ai\engines'), True, True, True);
  end;
  if Step = usPostUninstall then
    SuppressibleMsgBox('{#Name} is removed. Your captures are still in the folder Spyglass in your pictures.' + #13#10#13#10 +
      'Your settings and history are still in this folder:' + #13#10 + ExpandConstant('{localappdata}\{#Name}') + #13#10#13#10 +
      'A new installation finds them there. Delete them yourself if you do not need them.',
      mbInformation, MB_OK, IDOK);
end;
