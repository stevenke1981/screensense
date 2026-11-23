#ifndef PayloadDir
  #error PayloadDir is required
#endif
#ifndef OutputDir
  #error OutputDir is required
#endif
#ifndef AppVersion
  #define AppVersion "0.3.0"
#endif
#ifndef VersionNumber
  #define VersionNumber "0.3.0.0"
#endif
#ifndef AppIdentifier
  #define AppIdentifier "ScreenSense.917fbe92-1d22-4f87-af47-e143e7eca3dd"
#endif
#ifndef InstallerStem
  #define InstallerStem "ScreenSense-0.3.0-windows-x64-setup"
#endif

[Setup]
AppId={#AppIdentifier}
AppName=ScreenSense
AppVersion={#AppVersion}
AppVerName=ScreenSense {#AppVersion}
AppPublisher=ScreenSense contributors
AppPublisherURL=https://github.com/stevenke1981/screensense
AppSupportURL=https://github.com/stevenke1981/screensense/issues
DefaultDirName={localappdata}\Programs\ScreenSense
DefaultGroupName=ScreenSense
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible and not arm64
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
OutputDir={#OutputDir}
OutputBaseFilename={#InstallerStem}
VersionInfoVersion={#VersionNumber}
VersionInfoProductName=ScreenSense
VersionInfoProductVersion={#VersionNumber}
VersionInfoProductTextVersion={#AppVersion}
UninstallDisplayIcon={app}\screensense-gui.exe
UninstallDisplayName=ScreenSense {#AppVersion}
LicenseFile={#PayloadDir}\LICENSE-GUI-GPL-3.0.txt
InfoBeforeFile={#PayloadDir}\INSTALL-README.txt
Compression=lzma2
SolidCompression=yes
WizardStyle=modern
DisableProgramGroupPage=no
AllowNoIcons=yes
CloseApplications=no
; The GUI keeps a named mutex while it runs (it lives in the notification
; area). Setup and uninstall ask the user to close it; nothing is force-closed.
AppMutex=ScreenSenseGui-917fbe92-1d22-4f87-af47-e143e7eca3dd
SetupIconFile={#PayloadDir}\screensense.ico
RestartApplications=no
SignedUninstaller=no
SetupLogging=yes

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"; Flags: unchecked
Name: "startgui"; Description: "Start ScreenSense in the notification area when I sign in (window and tray only; does not start recording)"; Flags: unchecked

[Files]
Source: "{#PayloadDir}\screensense.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\screensense-gui.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\LICENSE-GUI-GPL-3.0.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#PayloadDir}\LICENSE-CORE-MIT.txt"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#PayloadDir}\THIRD-PARTY-NOTICES.md"; DestDir: "{app}\licenses"; Flags: ignoreversion
Source: "{#PayloadDir}\screensense.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\INSTALL-README.txt"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\BUILD-INFO.json"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\GUI.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#PayloadDir}\README.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#PayloadDir}\README.zh-TW.md"; DestDir: "{app}\docs"; Flags: ignoreversion
Source: "{#PayloadDir}\source.tar"; DestDir: "{app}\source"; Flags: ignoreversion
Source: "{#PayloadDir}\dependency-sources.zip"; DestDir: "{app}\source"; Flags: ignoreversion
Source: "{#PayloadDir}\LICENSES\*"; DestDir: "{app}\licenses\dependencies"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{group}\ScreenSense"; Filename: "{app}\screensense-gui.exe"; IconFilename: "{app}\screensense.ico"
Name: "{group}\ScreenSense usage"; Filename: "{app}\INSTALL-README.txt"
Name: "{autodesktop}\ScreenSense"; Filename: "{app}\screensense-gui.exe"; IconFilename: "{app}\screensense.ico"; Tasks: desktopicon

[Registry]
; Only when the optional "startgui" task is selected. This starts the GUI
; (tray icon only), never the recording daemon.
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "ScreenSenseGui"; ValueData: """{app}\screensense-gui.exe"" --minimized"; Flags: uninsdeletevalue; Tasks: startgui

[Run]
; Opening the GUI does not start recording.
Filename: "{app}\screensense-gui.exe"; Description: "Launch ScreenSense"; Flags: nowait postinstall skipifsilent

[Code]
// Where ScreenSense keeps history, configuration and logs. The same paths the
// program itself uses (`paths::data_dir` / `paths::config_path`).
function HistoryDir: String;
begin
  Result := ExpandConstant('{localappdata}\screensense');
end;

function ConfigDir: String;
begin
  Result := ExpandConstant('{appdata}\screensense');
end;

// Uninstall asks what to do with the recorded history. Three rules:
//
//  * A silent uninstall never shows a message box: it would block, and a caller that
//    asked for silence cannot answer it. Silent means keep (the safe default), and
//    the erase can still be requested explicitly.
//  * The default is to keep, so an uninstall followed by a reinstall does not
//    silently lose data.
//  * If deletion was chosen and a removal fails, say so and leave the folder: a
//    silent "success" that left the history on disk would be worse than an error.
procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  Erase: Integer;
  Failures: String;
begin
  if CurUninstallStep <> usPostUninstall then
    exit;
  if not DirExists(HistoryDir) and not DirExists(ConfigDir) then
    exit;

  if UninstallSilent then
    // No question is possible; keep the data.
    exit;

  Erase := MsgBox(
    'Keep your ScreenSense history, configuration and logs?' + #13#10 + #13#10 +
    'Yes  - keep them (default). A later install will use them again.' + #13#10 +
    'No   - permanently delete the recorded history, masked images, logs,' + #13#10 +
    '       configuration file and sensitive-window marks.' + #13#10 + #13#10 +
    'Either way the programs and shortcuts are removed. Deletion is not a' + #13#10 +
    'forensic erase: backups and storage media are not covered.',
    mbConfirmation, MB_YESNO or MB_DEFBUTTON1);
  if Erase <> IDNO then
    exit;

  Failures := '';
  // DelTree returns False when anything could not be removed (a locked file, a
  // permission problem). Report it instead of claiming the data is gone.
  if DirExists(HistoryDir) and (not DelTree(HistoryDir, True, True, True)) then
    Failures := Failures + HistoryDir + #13#10;
  if DirExists(ConfigDir) and (not DelTree(ConfigDir, True, True, True)) then
    Failures := Failures + ConfigDir + #13#10;
  if Failures <> '' then
    MsgBox('Some ScreenSense data could not be deleted:' + #13#10 + #13#10 +
      Failures + #13#10 +
      'Close any program that is using it (a running sensor or a terminal in that' + #13#10 +
      'folder), then delete the folder by hand.',
      mbError, MB_OK);
end;

// What setup manages, exactly:
//  - program files under {app}, shortcuts, and Inno's standard per-user
//    uninstall registration;
//  - one optional HKCU Run value (ScreenSenseGui), only if the "startgui" task
//    is chosen; it launches the GUI with --minimized (tray only) and is removed
//    on uninstall;
//  - an optional post-install launch of the GUI (skipped when silent).
// Never managed: PATH, shell profiles, services, a recording daemon or its
// autostart, MCP configuration, user config, databases, images or hooks.
// There is no [UninstallRun] or [UninstallDelete]: the only deletion is the
// confirmed `CurUninstallStepChanged` above, and it defaults to keeping the data.

end.