; Pet Cursor Windows Installer Script (Inno Setup 6)
#define MyAppName "Pet Cursor"
#define MyAppVersion "0.2.0"
#define MyAppPublisher "Pet Cursor"
#define MyAppExeName "pet-cursor.exe"

[Setup]
AppId={{8E92C4B1-6A5F-4A2F-9A41-3C8F7D61B204}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
DefaultDirName={autopf}\PetCursor
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog
OutputDir=..\dist
OutputBaseFilename=PetCursor-Setup-{#MyAppVersion}
SetupIconFile=..\assets\pet-cursor.ico
UninstallDisplayIcon={app}\pet-cursor.ico
Compression=lzma2/max
SolidCompression=yes
WizardStyle=modern
CloseApplications=yes
CloseApplicationsFilter=pet-cursor.exe
RestartApplications=no
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "创建桌面快捷方式 (Create Desktop shortcut)"; GroupDescription: "附加选项:"
Name: "autostart"; Description: "开机自动启动 Pet Cursor (Launch on Windows startup)"; GroupDescription: "附加选项:"; Flags: unchecked

[Files]
Source: "..\dist\pet-cursor.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\assets\pet-cursor.ico"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\dist\pet-cursor-demo.gif"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\Pet Cursor"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\pet-cursor.ico"
Name: "{group}\恢复 Windows 默认指针"; Filename: "{app}\{#MyAppExeName}"; Parameters: "--restore-cursor"; IconFilename: "{app}\pet-cursor.ico"
Name: "{group}\使用说明 (README)"; Filename: "{app}\README.md"
Name: "{group}\卸载 Pet Cursor"; Filename: "{uninstallexe}"
Name: "{autodesktop}\Pet Cursor"; Filename: "{app}\{#MyAppExeName}"; IconFilename: "{app}\pet-cursor.ico"; Tasks: desktopicon

[Registry]
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "PetCursor"; ValueData: """{app}\{#MyAppExeName}"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "立即启动 Pet Cursor"; Flags: nowait postinstall skipifsilent

[UninstallRun]
Filename: "{app}\{#MyAppExeName}"; Parameters: "--restore-cursor"; Flags: runhidden; RunOnceId: "RestoreNativeCursors"
