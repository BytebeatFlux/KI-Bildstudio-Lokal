#ifndef AppVersion
  #define AppVersion "0.7.8"
#endif

#define AppName "KI-Bildstudio Lokal"
#define AppExe "ki-bild-studio.exe"
#define AppPublisher "Bytebeat Flux Software"

[Setup]
AppId={{7A73C5A9-5A96-4B54-90E9-0A4E8D47C8B2}}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL=https://github.com/BytebeatFlux/KI-Bildstudio-Lokal
AppSupportURL=https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/issues
AppUpdatesURL=https://github.com/BytebeatFlux/KI-Bildstudio-Lokal/releases
DefaultDirName={autopf}\BytebeatFlux\KI-Bildstudio-Lokal
DefaultGroupName={#AppName}
DisableProgramGroupPage=yes
DisableDirPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64
ArchitecturesInstallIn64BitMode=x64
LicenseFile=..\LICENSE
SetupIconFile=..\app_icon.ico
UninstallDisplayIcon={app}\app_icon.ico
OutputDir=..\dist
OutputBaseFilename=KI-Bildstudio-Lokal-Setup-{#AppVersion}-x64
WizardStyle=modern dynamic
Compression=lzma2/ultra64
SolidCompression=yes
ShowLanguageDialog=no
CloseApplications=yes
RestartApplications=no
Uninstallable=yes

[Languages]
Name: "german"; MessagesFile: "compiler:Languages\German.isl"

[Tasks]
Name: "desktopicon"; Description: "Desktop-Symbol erstellen"; GroupDescription: "Zusätzliche Symbole:"; Flags: checkedonce

[Files]
Source: "..\target\release\ki-bild-studio.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\app_icon.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\LICENSE"; DestDir: "{app}\Docs"; Flags: ignoreversion
Source: "..\NOTICE"; DestDir: "{app}\Docs"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}\Docs"; DestName: "README-DE.md"; Flags: ignoreversion
Source: "..\README.en.md"; DestDir: "{app}\Docs"; DestName: "README-EN.md"; Flags: ignoreversion
Source: "..\docs\FUNKTIONEN.md"; DestDir: "{app}\Docs"; Flags: ignoreversion
Source: "..\docs\CHANGELOG.md"; DestDir: "{app}\Docs"; Flags: ignoreversion
Source: "..\installer\payload\stable-diffusion.cpp-LICENSE.txt"; DestDir: "{app}\Docs\Third-Party"; Flags: ignoreversion
Source: "..\installer\payload\ENGINE-BUILD-INFO.txt"; DestDir: "{app}\Docs\Third-Party"; Flags: ignoreversion
Source: "..\installer\THIRD-PARTY-NOTICES.md"; DestDir: "{app}\Docs\Third-Party"; Flags: ignoreversion
Source: "..\installer\payload\engine-vulkan\*"; DestDir: "{app}\engine-vulkan"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\installer\payload\engine-cpu\*"; DestDir: "{app}\engine-cpu"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "..\installer\payload\vc_redist.x64.exe"; Flags: dontcopy

[Icons]
Name: "{autoprograms}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\app_icon.ico"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExe}"; IconFilename: "{app}\app_icon.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\{#AppExe}"; Description: "KI-Bildstudio Lokal starten"; Flags: nowait postinstall skipifsilent runasoriginaluser

[Code]
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  RedistPath: String;
  ResultCode: Integer;
begin
  Result := '';
  WizardForm.StatusLabel.Caption := 'Microsoft Visual C++ Laufzeit wird geprüft und bei Bedarf aktualisiert ...';
  try
    ExtractTemporaryFile('vc_redist.x64.exe');
    RedistPath := ExpandConstant('{tmp}\vc_redist.x64.exe');
    if not FileExists(RedistPath) then begin
      Result := 'Die eingebettete Microsoft Visual C++ Laufzeitdatei wurde nicht gefunden.';
      Exit;
    end;

    if not Exec(RedistPath, '/install /quiet /norestart', '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then begin
      Result := 'Microsoft Visual C++ Redistributable konnte nicht gestartet werden. Fehlercode: ' + IntToStr(ResultCode);
      Exit;
    end;

    if (ResultCode <> 0) and (ResultCode <> 1638) and (ResultCode <> 3010) then begin
      Result := 'Microsoft Visual C++ Redistributable konnte nicht installiert werden. Exitcode: ' + IntToStr(ResultCode);
      Exit;
    end;

    if ResultCode = 3010 then
      NeedsRestart := True;
  except
    Result := 'Die Microsoft Visual C++ Laufzeit konnte nicht vorbereitet werden: ' + GetExceptionMessage;
  end;
end;
