[Setup]
AppId=ShoppiPC
AppName=Shoppi
AppVersion={#Version}
DefaultDirName={localappdata}\Programs\Shoppi
PrivilegesRequired=lowest
DisableDirPage=yes
DisableProgramGroupPage=yes
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
OutputBaseFilename=Shoppi-{#Version}
Compression=lzma2/fast
UninstallDisplayIcon={app}\shoppi.exe
[Files]
Source: "{#Binary}"; DestDir: "{app}"; Flags: ignoreversion
[Icons]
Name: "{userprograms}\Shoppi"; Filename: "{app}\shoppi.exe"
