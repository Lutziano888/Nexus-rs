; The installer of Nexus, for Inno Setup 6. Called by build.ps1:
;   ISCC /DVersion=1.2.3 /DProgram=<nexus.exe> /DRuntime=<folder with the vcruntime140*.dll> /O<output folder> nexus.iss
; It installs for the current user alone and needs no administrator. An update is the same installer run again with
; /SILENT (see apps/nexus/src/update.rs). The profile (%APPDATA%\Nexus) is never touched, not even when uninstalling.

[Setup]
AppId={{6F0C4C0B-6B55-4B0B-9C58-0E3B0B0F2A71}
AppName=Nexus
AppVersion={#Version}
VersionInfoVersion={#Version}
AppPublisher=Nexus
DefaultDirName={autopf}\Nexus
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
CloseApplications=yes
UninstallDisplayName=Nexus
UninstallDisplayIcon={app}\nexus.exe
OutputBaseFilename=Nexus-Setup
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern

[Languages]
Name: "de"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Flags: unchecked

[Files]
Source: "{#Program}"; DestDir: "{app}"; DestName: "nexus.exe"; Flags: ignoreversion
Source: "{#Runtime}\vcruntime140.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#Runtime}\vcruntime140_1.dll"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Nexus"; Filename: "{app}\nexus.exe"
Name: "{autodesktop}\Nexus"; Filename: "{app}\nexus.exe"; Tasks: desktopicon

[Run]
; Also after a silent update, which closed the window.
Filename: "{app}\nexus.exe"; Description: "{cm:LaunchProgram,Nexus}"; Flags: nowait postinstall
