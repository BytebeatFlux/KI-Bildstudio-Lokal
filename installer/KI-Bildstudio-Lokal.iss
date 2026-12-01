#ifndef AppVersion
  #define AppVersion "0.7.8"
#endif

#define AppName "KI-Bildstudio Lokal"
#define AppExe "ki-bild-studio.exe"
#define AppPublisher "Bytebeat Flux Software"
#define AppId "{7A73C5A9-5A96-4B54-90E9-0A4E8D47C8B2}"

[Setup]
AppId={#AppId}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL=https://github.com/BytebeatFlux/KI-Bildstudio-Lokal
AppSupportURL=https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/issues
AppUpdatesURL=https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases
DefaultDirName={localappdata}\Programs\BytebeatFlux\KI-Bildstudio-Lokal
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
LicenseFile=..\LICENSE
SetupIconFile=..\app_icon.ico
UninstallDisplayIcon={app}\app_icon.ico
OutputDir=..\dist
OutputBaseFilename=KI-Bildstudio-Lokal-Setup-{#AppVersion}-x64
WizardStyle=modern
Compression=lzma2/ultra64
SolidCompression=yes
ShowLanguageDialog=no
CloseApplications=yes
RestartApplications=no
Uninstallable=yes

[Languages]
Name: "german"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "Desktop-Symbol erstellen"; GroupDescription: "Zusätzliche Symbole:"; Flags: unchecked

[Files]
Source: "..\target\release\ki-bild-studio.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\app_icon.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}\Docs"; Flags: ignoreversion
Source: "..\NOTICE"; DestDir: "{app}\Docs"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}\Docs"; DestName: "README-DE.md"; Flags: ignoreversion
Source: "..\README.en.md"; DestDir: "{app}\Docs"; DestName: "README-EN.md"; Flags: ignoreversion
Source: "..\docs\FUNKTIONEN.md"; DestDir: "{app}\Docs"; Flags: ignoreversion
Source: "..\docs\CHANGELOG.md"; DestDir: "{app}\Docs"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\app_icon.ico"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\app_icon.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "KI-Bildstudio Lokal starten"; Flags: nowait postinstall skipifsilent
