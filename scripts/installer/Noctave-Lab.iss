#ifndef AppVersion
  #error AppVersion is required
#endif
#ifndef PayloadRoot
  #error PayloadRoot is required
#endif
#ifndef OutputRoot
  #error OutputRoot is required
#endif

[Setup]
AppId={{8F788F0A-6183-4982-B6F2-BA63EE534D03}
AppName=Noctave Lab
AppVersion={#AppVersion}
AppPublisher=Noctave Lab
DefaultDirName={autopf}\Noctave Lab
DefaultGroupName=Noctave Lab
DisableProgramGroupPage=yes
UninstallDisplayIcon={app}\Noctave Lab.exe
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
PrivilegesRequired=admin
PrivilegesRequiredOverridesAllowed=dialog commandline
WizardStyle=modern
CloseApplications=yes
RestartApplications=no
Compression=lzma2/fast
SolidCompression=yes
DiskSpanning=yes
DiskSliceSize=1800000000
SlicesPerDisk=1
OutputBaseFilename=Noctave-Lab-{#AppVersion}-Windows-x64-Setup
OutputDir={#OutputRoot}

[Tasks]
Name: "desktopicon"; Description: "Create a desktop shortcut"

[Files]
Source: "{#PayloadRoot}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs createallsubdirs
Source: "installed.marker"; DestDir: "{app}"; DestName: ".noctave-installed"; Flags: ignoreversion

[Icons]
Name: "{autoprograms}\Noctave Lab Isolated"; Filename: "{app}\Noctave Lab.exe"; Parameters: "--isolated-vst"; WorkingDir: "{app}"
Name: "{autoprograms}\Noctave Lab MCP"; Filename: "{app}\Noctave Lab.exe"; Parameters: "--mcp"; WorkingDir: "{app}"
Name: "{autoprograms}\Noctave Lab"; Filename: "{app}\Noctave Lab.exe"; WorkingDir: "{app}"
Name: "{autodesktop}\Noctave Lab"; Filename: "{app}\Noctave Lab.exe"; WorkingDir: "{app}"; Tasks: desktopicon
