; The installer of Lazuli (the browser; Nexus is its engine), for Inno Setup 6. Called by build.ps1:
;   ISCC /DVersion=1.2.3 /DProgram=<nexus.exe> /DRuntime=<folder with the vcruntime140*.dll> /O<output folder> lazuli.iss
; It installs for the current user alone and needs no administrator. An update is the same installer run again with
; /SILENT (see apps/nexus/src/update.rs). The profile (%APPDATA%\Nexus, after the engine) is never touched, not even when uninstalling.
; The program was installed as "Nexus" before: that one is removed first, see [Code].

[Setup]
AppId={{B7A1E5D2-3C84-4F6E-A9D1-5E2C8F40B913}
AppName=Lazuli
AppVersion={#Version}
VersionInfoVersion={#Version}
AppPublisher=Lazuli
DefaultDirName={autopf}\Lazuli
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
UninstallDisplayName=Lazuli
UninstallDisplayIcon={app}\lazuli.exe
OutputBaseFilename=Lazuli-Setup
SetupIconFile=..\..\apps\nexus\assets\lazuli.ico
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Program}"; DestDir: "{app}"; DestName: "lazuli.exe"; Flags: ignoreversion
Source: "{#Runtime}\vcruntime140.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Runtime}\vcruntime140_1.dll"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Lazuli"; Filename: "{app}\lazuli.exe"
Name: "{autodesktop}\Lazuli"; Filename: "{app}\lazuli.exe"; Tasks: desktopicon

[Run]
; Also after a silent update, which closed the window.
Filename: "{app}\lazuli.exe"; Description: "{cm:LaunchProgram,Lazuli}"; Flags: nowait postinstall

[Code]
const
  OldEntry = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{6F0C4C0B-6B55-4B0B-9C58-0E3B0B0F2A71}_is1';

// Removes the program installed as "Nexus", with its own uninstaller, which leaves the profile alone. A running one is
// not ended: the user is asked to close it.
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Uninstall, Folder, Program_: String;
  Stream: TFileStream;
  Code, Tries: Integer;
begin
  Result := '';
  if not RegQueryStringValue(HKA, OldEntry, 'UninstallString', Uninstall) then exit;
  Uninstall := RemoveQuotes(Uninstall);
  Folder := ExtractFilePath(Uninstall);
  Program_ := Folder + 'nexus.exe';
  if FileExists(Program_) then
    try
      // A program that runs cannot be opened for writing.
      Stream := TFileStream.Create(Program_, fmOpenReadWrite or fmShareDenyNone);
      Stream.Free;
    except
      Result := 'Die alte Version (Nexus) läuft noch. Bitte schließe alle ihre Fenster und starte das Setup erneut.';
      exit;
    end;
  if not Exec(Uninstall, '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART', '', SW_HIDE, ewWaitUntilTerminated, Code) or (Code <> 0) then
  begin
    Result := 'Die alte Version (Nexus) ließ sich nicht entfernen. Bitte deinstalliere sie unter „Installierte Apps“.';
    exit;
  end;
  // The uninstaller goes on in a copy of itself.
  for Tries := 1 to 60 do
  begin
    if not RegKeyExists(HKA, OldEntry) and not FileExists(Program_) then exit;
    Sleep(500);
  end;
end;
