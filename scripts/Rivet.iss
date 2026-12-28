; SPDX-License-Identifier: MPL-2.0
; Compile with Rivet-Installer.ps1 after verifying the release payload.
#define Logo "..\docs\images\rivet.png"

[Setup]
#ifdef SignWindows
SignTool=RivetPublisher
SignedUninstaller=yes
#endif
AppName=Rivet
AppVersion={#Version}
AppPublisher=Project Rivet
AppPublisherURL=https://github.com/c8h10n4o2-b/Rivet
VersionInfoVersion={#Version}.0
VersionInfoProductName=Rivet
VersionInfoDescription=Rivet Setup
SetupArchitecture=x64
ArchitecturesAllowed=x64os
MinVersion=10.0.22000
PrivilegesRequired=lowest
SetupIconFile={#IconFile}
WizardStyle=modern dynamic
WizardSmallImageFile={#Logo}
WizardSmallImageFileDynamicDark={#Logo}
DisableWelcomePage=yes
DisableDirPage=yes
DisableProgramGroupPage=yes
DisableReadyPage=yes
DisableFinishedPage=yes
UsePreviousAppDir=no
; Never re-enable an option a user has since turned off in Preferences.
UsePreviousTasks=no
UninstallDisplayIcon={app}\Rivet.exe
RestartApplications=no
Compression=lzma2
#ifdef SmokeTest
AppId=Rivet-SmokeTest
DefaultDirName={src}\Programs\Rivet
CreateUninstallRegKey=no
OutputBaseFilename=TestSetup
#define StartMenu "{src}\Start"
#define Desktop "{src}\Desktop"
#else
AppId=ProjectRivet.Rivet
ChangesAssociations=yes
DefaultDirName={localappdata}\Programs\Rivet
OutputBaseFilename=RivetSetup
#define StartMenu "{userprograms}"
#define Desktop "{userdesktop}"
#endif

[Messages]
WizardSelectTasks=Install Rivet {#Version}
SelectTasksDesc=Rivet will be available from your Start menu.
SelectTasksLabel2=Select any options to enable for your account. You can change Windows integration later in User Preferences.
ButtonNext=&Install

[Tasks]
Name: "desktopicon"; Description: "Create a &desktop shortcut"; Flags: unchecked
Name: "launch"; Description: "&Open Rivet after installation"
Name: "folders"; Description: "Open &folders and drives in Rivet by default"; GroupDescription: "Windows integration"; Flags: unchecked
Name: "wine"; Description: "Open Rivet with &Win+E (run shortcut helper at sign-in)"; GroupDescription: "Windows integration"; Flags: unchecked

[Files]
Source: "{#Payload}"; DestDir: "{app}"; Flags: replacesameversion
; A second copy of the verified image keeps the installed app free for in-place updates.
Source: "{#Payload}"; DestDir: "{app}"; DestName: "RivetShortcut.exe"; Flags: replacesameversion

[Icons]
Name: "{#StartMenu}\Rivet"; Filename: "{app}\Rivet.exe"; WorkingDir: "{app}"
Name: "{#Desktop}\Rivet"; Filename: "{app}\Rivet.exe"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\Rivet.exe"; Flags: nowait skipifsilent; Tasks: launch

[Code]
#ifndef SmokeTest
const
  StartupKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
  StartupName = 'Rivet Win+E';
  StopEvent = 'Local\ProjectRivet.WinE.Stop.1';

function OpenEvent(Access: Cardinal; Inherit: Boolean; Name: String): THandle;
  external 'OpenEventW@kernel32.dll stdcall';
function SignalEvent(Event: THandle): Boolean;
  external 'SetEvent@kernel32.dll stdcall';
function ReleaseHandle(Handle: THandle): Boolean;
  external 'CloseHandle@kernel32.dll stdcall';

function StopHelper: Boolean;
var Handle: THandle; I: Integer;
begin
  Result := True;
  for I := 0 to 100 do begin
    Handle := OpenEvent(2, False, StopEvent);
    if Handle = 0 then Exit;
    SignalEvent(Handle);
    ReleaseHandle(Handle);
    Sleep(25);
  end;
  Result := False;
end;

function Matches(Key, Name, Expected: String): Boolean;
var Value: String;
begin
  Result := RegQueryStringValue(HKCU, Key, Name, Value) and (Value = Expected);
end;

function OwnsShortcut: Boolean;
begin
  Result := Matches(StartupKey, StartupName, '"' + ExpandConstant('{app}\RivetShortcut.exe') + '" --rivet-win-e');
end;

// The first private installer used Explorer's launch verb. Only remove our own override.
procedure RestoreLegacyShortcut;
var Key, Command: String;
begin
  Key := 'Software\Classes\CLSID\{52205fd8-5dfb-447d-801a-d0b52f2e83e1}';
  Command := Key + '\shell\opennewwindow\command';
  if Matches(Command, '', '"' + ExpandConstant('{app}\Rivet.exe') + '"') then begin
    if Matches(Command, 'DelegateExecute', '') then RegDeleteValue(HKCU, Command, 'DelegateExecute');
    RegDeleteValue(HKCU, Command, '');
    RegDeleteKeyIfEmpty(HKCU, Command);
    RegDeleteKeyIfEmpty(HKCU, Key + '\shell\opennewwindow');
    RegDeleteKeyIfEmpty(HKCU, Key + '\shell');
    RegDeleteKeyIfEmpty(HKCU, Key);
  end;
end;
#endif

procedure EnableAction(Action, Description: String);
var
  Code: Integer;
begin
  Log('Rivet integration request: ' + Action);
#ifndef SmokeTest
  if not Exec(ExpandConstant('{app}\Rivet.exe'), '--rivet-shell ' + Action,
      ExpandConstant('{app}'), SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
    SuppressibleMsgBox('Rivet was installed, but Windows integration failed for ' +
      Description + '. Check for another file manager or shortcut override, then try again in User Preferences.',
      mbError, MB_OK, IDOK);
#endif
end;

procedure CurStepChanged(CurStep: TSetupStep);
var WantShortcut: Boolean;
begin
  if CurStep = ssPostInstall then begin
    WantShortcut := WizardIsTaskSelected('wine');
#ifndef SmokeTest
    RestoreLegacyShortcut;
    WantShortcut := WantShortcut or OwnsShortcut;
#endif
    if WizardIsTaskSelected('folders') then EnableAction('folders', 'folders and drives');
    if WantShortcut then EnableAction('win-e', 'Win+E');
  end;
end;

#ifndef SmokeTest
// Cleanup must also work if the application has already been removed.
// Mirror the per-user values in src/integration.rs. Never delete a whole tree.
procedure RestoreFolders(Kind, Launch: String);
var Base, Verb, Command, Previous: String;
begin
  Base := 'Software\Classes\' + Kind + '\shell';
  Verb := Base + '\ProjectRivet.Open';
  Command := Verb + '\command';
  if not Matches(Command, '', Launch + ' "%1\."') then Exit;
  if Matches(Base, '', 'ProjectRivet.Open') then begin
    if RegQueryStringValue(HKCU, Verb, 'PreviousVerb', Previous) then
      RegWriteStringValue(HKCU, Base, '', Previous)
    else
      RegDeleteValue(HKCU, Base, '');
  end;
  RegDeleteValue(HKCU, Command, '');
  RegDeleteKeyIfEmpty(HKCU, Command);
  RegDeleteValue(HKCU, Verb, 'PreviousVerb');
  if Matches(Verb, '', 'Open in Rivet') then RegDeleteValue(HKCU, Verb, '');
  RegDeleteKeyIfEmpty(HKCU, Verb);
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
var Launch: String;
begin
  if Step <> usUninstall then Exit;
  if OwnsShortcut then RegDeleteValue(HKCU, StartupKey, StartupName);
  StopHelper;
  RestoreLegacyShortcut;
  Launch := '"' + ExpandConstant('{app}\Rivet.exe') + '"';
  RestoreFolders('Directory', Launch);
  RestoreFolders('Drive', Launch);
end;
#endif

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Exe: String;
  Existing, Incoming: Int64;
begin
  Result := '';
  Exe := ExpandConstant('{app}\Rivet.exe');
  if FileExists(ExpandConstant('{app}\Rivet.portable')) then
    Result := 'Move your portable Rivet folder to another location before installing.'
  else if FileExists(Exe) then begin
    if not GetPackedVersion(Exe, Existing) or not StrToVersion('{#Version}.0', Incoming) then
      Result := 'Setup cannot identify the existing Rivet.exe. Move it aside before installing.'
    else if Existing > Incoming then
      Result := 'A newer version of Rivet is already installed.';
  end;
#ifndef SmokeTest
  if (Result = '') and OwnsShortcut and not StopHelper then
    Result := 'Close RivetShortcut.exe before updating Rivet.';
#endif
end;
