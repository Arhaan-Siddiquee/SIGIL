; Build parameters supplied by release.py. No machine-wide registry changes.
[Setup]
AppId=ArhaanSiddiquee.SIGIL
AppName=SIGIL
AppPublisher=Arhaan Siddiquee
AppPublisherURL=https://github.com/Arhaan-Siddiquee/SIGIL
AppVersion={#SigilVersion}
VersionInfoVersion={#NumericVersion}
DefaultDirName={localappdata}\Programs\SIGIL
PrivilegesRequired=lowest
ArchitecturesAllowed={#SigilArchitecture}
ArchitecturesInstallIn64BitMode={#SigilArchitecture}
DisableProgramGroupPage=yes
OutputDir={#Destination}
OutputBaseFilename={#PackageName}
SetupIconFile={#Stage}\sigil.ico
UninstallDisplayIcon={app}\sigil.ico
ChangesAssociations=yes
ChangesEnvironment=yes
WizardStyle=modern
Compression=lzma2/fast
SolidCompression=yes
LicenseFile={#Stage}\LICENSE.txt
CloseApplications=yes
RestartApplications=no

[Tasks]
Name: "context"; Description: "Show Open with SIGIL for files and folders"; Flags: unchecked
Name: "path"; Description: "Add SIGIL to the current user's PATH"; Flags: unchecked
Name: "associate"; Description: "Offer SIGIL for common source files in Open With"; Flags: unchecked

[Files]
Source: "{#Stage}\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{userprograms}\SIGIL"; Filename: "{app}\sigil-editor.exe"; IconFilename: "{app}\sigil.ico"
Name: "{userprograms}\Uninstall SIGIL"; Filename: "{uninstallexe}"

[Registry]
Root: HKCU; Subkey: "Software\Classes\Applications\sigil-editor.exe"; ValueName: "FriendlyAppName"; ValueType: string; ValueData: "SIGIL"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\Applications\sigil-editor.exe\shell\open\command"; ValueType: string; ValueData: """{app}\sigil-editor.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\SIGIL.Source"; ValueType: string; ValueData: "Source file"; Flags: uninsdeletekey
Root: HKCU; Subkey: "Software\Classes\SIGIL.Source\DefaultIcon"; ValueType: string; ValueData: "{app}\sigil.ico"
Root: HKCU; Subkey: "Software\Classes\SIGIL.Source\shell\open\command"; ValueType: string; ValueData: """{app}\sigil-editor.exe"" ""%1"""
Root: HKCU; Subkey: "Software\Classes\*\shell\SIGIL"; ValueType: string; ValueData: "Open with SIGIL"; Flags: uninsdeletekey; Tasks: context
Root: HKCU; Subkey: "Software\Classes\*\shell\SIGIL"; ValueName: "Icon"; ValueType: string; ValueData: "{app}\sigil.ico"; Tasks: context
Root: HKCU; Subkey: "Software\Classes\*\shell\SIGIL\command"; ValueType: string; ValueData: """{app}\sigil-editor.exe"" ""%1"""; Tasks: context
Root: HKCU; Subkey: "Software\Classes\Directory\shell\SIGIL"; ValueType: string; ValueData: "Open with SIGIL"; Flags: uninsdeletekey; Tasks: context
Root: HKCU; Subkey: "Software\Classes\Directory\shell\SIGIL"; ValueName: "Icon"; ValueType: string; ValueData: "{app}\sigil.ico"; Tasks: context
Root: HKCU; Subkey: "Software\Classes\Directory\shell\SIGIL\command"; ValueType: string; ValueData: """{app}\sigil-editor.exe"" ""%1"""; Tasks: context
#include "associations.iss"

[Run]
Filename: "{app}\sigil-editor.exe"; Description: "Launch SIGIL"; Flags: postinstall nowait skipifsilent

[Code]
const Marker = 'Software\SIGIL\Installer';

procedure CurStepChanged(Current: TSetupStep);
var Dir, OldPath, NewPath: String;
begin
  if (Current = ssPostInstall) and WizardIsTaskSelected('path') then begin
    Dir := ExpandConstant('{app}');
    OldPath := '';
    if RegValueExists(HKCU, 'Environment', 'Path') and
       not RegQueryStringValue(HKCU, 'Environment', 'Path', OldPath) then
      RaiseException('Could not read user PATH');
    if Pos(';' + Lowercase(Dir) + ';', ';' + Lowercase(OldPath) + ';') = 0 then begin
      NewPath := OldPath;
      if (NewPath <> '') and (Copy(NewPath, Length(NewPath), 1) <> ';') then
        NewPath := NewPath + ';';
      if not RegWriteExpandStringValue(HKCU, 'Environment', 'Path', NewPath + Dir) then
        RaiseException('Could not update user PATH');
      RegWriteStringValue(HKCU, Marker, 'AddedDir', Dir);
    end;
  end;
end;

procedure CurUninstallStepChanged(Current: TUninstallStep);
var Dir, OldPath, NewPath: String; Offset: Integer;
begin
  if (Current = usUninstall) and RegQueryStringValue(HKCU, Marker, 'AddedDir', Dir)
      and (Dir = ExpandConstant('{app}')) and RegQueryStringValue(HKCU, 'Environment', 'Path', OldPath) then begin
    NewPath := ';' + OldPath + ';';
    Offset := Pos(';' + Lowercase(Dir) + ';', Lowercase(NewPath));
    if Offset > 0 then begin
      Delete(NewPath, Offset, Length(Dir) + 1);
      NewPath := Copy(NewPath, 2, Length(NewPath) - 2);
      RegWriteExpandStringValue(HKCU, 'Environment', 'Path', NewPath);
    end;
    RegDeleteValue(HKCU, Marker, 'AddedDir');
    RegDeleteKeyIfEmpty(HKCU, Marker);
  end;
end;
