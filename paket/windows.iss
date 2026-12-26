; Installationsprogramm für Windows (Inno Setup 6), gebaut in .github/workflows/release.yml: iscc /DVersion=1.1.0 paket\windows.iss
; Es richtet nur für den angemeldeten Nutzer ein und braucht darum keine Administratorrechte.
[Setup]
AppId=ch.swissecho.SwissEcho
AppName=SwissEcho
AppVersion={#Version}
AppVerName=SwissEcho
AppPublisher=SwissEcho
AppPublisherURL=https://github.com/AlphaMiro9/swissecho
AppSupportURL=https://github.com/AlphaMiro9/swissecho/issues
VersionInfoVersion={#Version}
DefaultDirName={localappdata}\Programs\SwissEcho
PrivilegesRequired=lowest
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableReadyPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0.17763
SetupIconFile=..\crates\desktop\icons\app.ico
UninstallDisplayIcon={app}\swissecho.exe
UninstallDisplayName=SwissEcho
WizardStyle=modern
; Beim Aktualisieren läuft die App oft noch ohne Fenster.
CloseApplications=force
RestartApplications=no
Compression=lzma2/max
SolidCompression=yes
OutputDir=..\dist
OutputBaseFilename=SwissEcho-{#Version}-Windows

[Languages]
Name: "de"; MessagesFile: "compiler:Languages\German.isl"
Name: "fr"; MessagesFile: "compiler:Languages\French.isl"
Name: "it"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "en"; MessagesFile: "compiler:Default.isl"

[Files]
Source: "..\target\release\swissecho.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}"; DestName: "LICENSE.txt"; Flags: ignoreversion

[Icons]
Name: "{userprograms}\SwissEcho"; Filename: "{app}\swissecho.exe"

[Run]
Filename: "{app}\swissecho.exe"; Description: "{cm:LaunchProgram,SwissEcho}"; Flags: nowait postinstall skipifsilent

[UninstallRun]
; Sonst bliebe die Datei liegen, solange die App ohne Fenster spielt.
Filename: "{sys}\taskkill.exe"; Parameters: "/f /im swissecho.exe"; Flags: runhidden; RunOnceId: "Beenden"
