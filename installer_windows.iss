; ============================================================================
; ATLAS HUD - Script Installer Windows (Inno Setup 6)
; Produce `Atlas-Windows-v<version>-Setup.exe` con compressione LZMA2,
; supporto lingua italiana/inglese e collegamenti Start/Desktop opzionali.
; ============================================================================

; === 1. Parametri Preprocessore (sovrascrivibili da CLI con /D) ===
#ifndef AppVersion
  #define AppVersion "1.0.0"
#endif
#ifndef SourceDir
  #define SourceDir "dists\windows\Atlas-v1.0.0"
#endif

; === 2. Configurazione Generale Installer & Compressione ===
[Setup]
AppId={{A71A5C0E-4B8F-4F29-9C7A-8B5D2E3F1A90}
AppName=ATLAS
AppVersion={#AppVersion}
AppVerName=ATLAS v{#AppVersion}
AppPublisher=ATLAS
DefaultDirName={autopf}\ATLAS
DefaultGroupName=ATLAS
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
DisableProgramGroupPage=yes
OutputBaseFilename=Atlas-Windows-v{#AppVersion}-Setup
SetupIconFile=static\atlas.ico
UninstallDisplayIcon={app}\static\atlas.ico
UninstallDisplayName=ATLAS
Compression=lzma2/normal
SolidCompression=yes
WizardStyle=modern

; === 3. Lingue, Task Utente, File & Collegamenti ===
[Languages]
Name: "italian"; MessagesFile: "compiler:Languages\Italian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "Crea un'icona sul desktop"; GroupDescription: "Collegamenti aggiuntivi:"; Flags: checkedonce

[Files]
Source: "{#SourceDir}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs

[Icons]
Name: "{autoprograms}\ATLAS"; Filename: "{app}\Avvia_ATLAS.bat"; WorkingDir: "{app}"; IconFilename: "{app}\static\atlas.ico"
Name: "{autodesktop}\ATLAS"; Filename: "{app}\Avvia_ATLAS.bat"; WorkingDir: "{app}"; IconFilename: "{app}\static\atlas.ico"; Tasks: desktopicon

[Run]
Filename: "{app}\Avvia_ATLAS.bat"; WorkingDir: "{app}"; Description: "Avvia ATLAS"; Flags: nowait postinstall skipifsilent shellexec
