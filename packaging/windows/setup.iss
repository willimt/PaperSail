; Compile with scripts/build-installer.ps1 from a built Windows distribution.
#ifndef NumericVersion
  #define NumericVersion AppVersion
#endif
[Setup]
AppId={{1B3F31BE-3689-41AC-9BD4-59590382803A}
AppName={cm:ProductName}
AppVersion={#AppVersion}
AppPublisher=willimt
AppPublisherURL=https://github.com/willimt/PaperSail
AppSupportURL=https://github.com/willimt/PaperSail/issues
DefaultDirName={code:DefaultInstallDirectory}
DisableDirPage=no
DisableReadyPage=no
DefaultGroupName=PaperSail
UsePreviousGroup=no
DisableProgramGroupPage=yes
AllowNoIcons=yes
PrivilegesRequired=lowest
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
MinVersion=10.0
WizardStyle=modern
SetupIconFile=..\..\assets\icons\PaperSail.ico
UninstallDisplayIcon={app}\PaperSail.exe
CreateUninstallRegKey=CanRegisterUninstall
Compression=lzma2
SolidCompression=yes
OutputBaseFilename=PaperSail-windows-x64-setup
VersionInfoVersion={#NumericVersion}.0
VersionInfoCompany=willimt
VersionInfoProductName=PaperSail
VersionInfoDescription=PaperSail Setup
ChangesAssociations=yes

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "zh"; MessagesFile: "ChineseSimplified.isl"

[CustomMessages]
en.ProductName=PaperSail
zh.ProductName=PaperSail
en.ChooseWritableDir=Setup cannot write to this folder:%n%n%1%n%nChoose a different installation folder.
zh.ChooseWritableDir=安装程序无法写入这个文件夹：%n%n%1%n%n请另外选择一个可写的安装位置。
en.LocalUninstall=Windows does not allow an Installed apps entry here. To uninstall, run the uninstaller (unins*.exe) in the installation folder.
zh.LocalUninstall=当前权限无法添加「已安装的应用」条目。卸载时请打开安装目录中的卸载程序（unins*.exe）。
en.LocalLaunch=The Start menu is read-only. Open PaperSail.exe in the installation folder to launch the reader.
zh.LocalLaunch=开始菜单不可写。以后可在安装目录中双击 PaperSail.exe 启动 PaperSail。

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked; Check: CanWriteInstallDirectory(ExpandConstant('{userdesktop}'))

[Files]
Source: "{#PayloadDir}\PaperSail.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\pdfium.dll"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\vcruntime140.dll"; DestDir: "{app}"; Flags: ignoreversion
; This marker enables the reader's existing per-user incremental updater.
Source: "{#PayloadDir}\PaperSail.portable"; DestDir: "{app}"; Flags: ignoreversion
Source: "{#PayloadDir}\dictionaries\sumatra-text-v1.pack.gz"; DestDir: "{app}\dictionaries"; Flags: ignoreversion
Source: "{#PayloadDir}\tools\mermaid.min.js.gz"; DestDir: "{app}\tools"; Flags: ignoreversion
Source: "{#PayloadDir}\licenses\*"; DestDir: "{app}\licenses"; Flags: ignoreversion recursesubdirs

[Icons]
Name: "{group}\{cm:ProductName}"; Filename: "{app}\PaperSail.exe"; AppUserModelID: "willimt.PaperSail"; Check: CanCreateStartMenuShortcut
Name: "{userdesktop}\{cm:ProductName}"; Filename: "{app}\PaperSail.exe"; AppUserModelID: "willimt.PaperSail"; Tasks: desktopicon

[Run]
Filename: "{app}\PaperSail.exe"; Description: "{cm:LaunchProgram,{cm:ProductName}}"; Flags: nowait postinstall skipifsilent runascurrentuser; BeforeInstall: RestoreReaderTemp; AfterInstall: RestoreSetupTemp

[INI]
Filename: "{app}\PaperSail.install.ini"; Section: "Setup"; Key: "Language"; String: "{language}"

[UninstallDelete]
Type: files; Name: "{app}\PaperSail.install.ini"
; Only remove the updater's managed store. The reader's profile and fallback
; PaperSailData directory can contain the user's notes and reading history.
Type: filesandordirs; Name: "{app}\PaperSailVersions"
Type: filesandordirs; Name: "{app}\FolioFerryVersions"
Type: filesandordirs; Name: "{app}\PaperRippleVersions"

[Code]
var
  SuggestedDirectory: String;
  CheckedUninstallKey, CanWriteUninstallKey: Boolean;

function CanWriteInstallDirectory(Dir: String): Boolean;
var
  Parent, Probe: String;
begin
  Result := False;
  while not DirExists(Dir) do
  begin
    if FileExists(Dir) then Exit;
    Parent := ExtractFileDir(Dir);
    if (Parent = '') or (Parent = Dir) then Exit;
    Dir := Parent;
  end;
  try
    Probe := GenerateUniqueName(Dir, '.tmp');
    if (Probe = '') or not CreateDir(Probe) then Exit;
    try
      Result := SaveStringToFile(Probe + '\write.tmp', 'test', False);
    finally
      DeleteFile(Probe + '\write.tmp');
      RemoveDir(Probe);
    end;
  except
    Log('Directory write check failed: ' + Dir + ': ' + GetExceptionMessage);
  end;
end;

function DefaultInstallDirectory(Param: String): String;
var
  Locations: TArrayOfString;
  I: Integer;
begin
  if SuggestedDirectory = '' then
  begin
    SetArrayLength(Locations, 3);
    Locations[0] := ExpandConstant('{localappdata}\Programs\PaperSail');
    Locations[1] := ExpandConstant('{localappdata}\Apps\PaperSail');
    Locations[2] := ExpandConstant('{%USERPROFILE}\Applications\PaperSail');
    if GetEnv('PAPERSAIL_SETUP_SOURCE_DIR') <> '' then
    begin
      SetArrayLength(Locations, 4);
      Locations[3] := AddBackslash(GetEnv('PAPERSAIL_SETUP_SOURCE_DIR')) + 'Applications\PaperSail';
    end;
    SuggestedDirectory := Locations[0];
    for I := 0 to GetArrayLength(Locations) - 1 do
      if CanWriteInstallDirectory(Locations[I]) then
      begin
        SuggestedDirectory := Locations[I];
        Break;
      end;
  end;
  Result := SuggestedDirectory;
end;

function NextButtonClick(CurPageID: Integer): Boolean;
begin
  Result := True;
  if (CurPageID <> wpSelectDir) or WizardSilent then Exit;
  Result := CanWriteInstallDirectory(WizardDirValue);
  if not Result then
    SuppressibleMsgBox(FmtMessage(CustomMessage('ChooseWritableDir'), [WizardDirValue]),
      mbError, MB_OK, IDOK);
end;

function CanCreateStartMenuShortcut: Boolean;
begin
  Result := CanWriteInstallDirectory(ExpandConstant('{group}'));
end;

function CanRegisterUninstall: Boolean;
var
  Probe: String;
begin
  if not CheckedUninstallKey then
  begin
    Probe := 'Software\Microsoft\Windows\CurrentVersion\Uninstall\PaperSail-check-' +
      ExtractFileName(ExpandConstant('{tmp}'));
    if not RegKeyExists(HKCU64, Probe) then
    begin
      CanWriteUninstallKey := RegWriteDWordValue(HKCU64, Probe, 'SystemComponent', 1);
      if CanWriteUninstallKey then RegDeleteKeyIncludingSubkeys(HKCU64, Probe);
    end;
    CheckedUninstallKey := True;
  end;
  Result := CanWriteUninstallKey;
end;

procedure CurPageChanged(CurPageID: Integer);
begin
  if CurPageID <> wpReady then Exit;
  if not CanCreateStartMenuShortcut then WizardForm.ReadyMemo.Lines.Add(CustomMessage('LocalLaunch'));
  if not CanRegisterUninstall then WizardForm.ReadyMemo.Lines.Add(CustomMessage('LocalUninstall'));
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
begin
  Result := '';
  if not CanWriteInstallDirectory(WizardDirValue) then
    Result := FmtMessage(CustomMessage('ChooseWritableDir'), [WizardDirValue]);
end;

function SetEnv(Name, Value: String): Boolean;
  external 'SetEnvironmentVariableW@kernel32.dll stdcall';

procedure RestoreReaderTemp;
begin
  if GetEnv('PAPERSAIL_SETUP_WORK') = '' then Exit;
  SetEnv('TMP', GetEnv('PAPERSAIL_PARENT_TMP'));
  SetEnv('TEMP', GetEnv('PAPERSAIL_PARENT_TEMP'));
end;

procedure RestoreSetupTemp;
var
  Work: String;
begin
  Work := GetEnv('PAPERSAIL_SETUP_WORK');
  if Work = '' then Exit;
  SetEnv('TMP', Work);
  SetEnv('TEMP', Work);
end;

function OwnsAssociation(const Brand, Launcher: String): Boolean;
var
  Command: String;
begin
  Result := RegQueryStringValue(HKCU, 'Software\Classes\' + Brand + '.PDF\shell\open\command', '', Command)
    and (CompareText(Command, '"' + ExpandConstant('{app}\') + Launcher + '" "%1"') = 0);
end;

procedure RemoveCapabilities(const Brand: String);
var
  Registered, Caps: String;
begin
  Caps := 'Software\' + Brand + '\Capabilities';
  RegDeleteKeyIncludingSubkeys(HKCU, Caps);
  if RegQueryStringValue(HKCU, 'Software\RegisteredApplications', Brand, Registered)
     and (CompareText(Registered, Caps) = 0) then
    RegDeleteValue(HKCU, 'Software\RegisteredApplications', Brand);
end;

function InstalledHere(const Brand: String): Boolean;
begin
  Result := FileExists(ExpandConstant('{app}\') + Brand + '.exe')
    and FileExists(ExpandConstant('{app}\') + Brand + '.install.ini');
end;

procedure RemoveShortcutTo(const LinkPath, Launcher: String);
var
  Shell, Link: Variant;
  Target: String;
begin
  if not FileExists(LinkPath) then Exit;
  try
    Shell := CreateOleObject('WScript.Shell');
    Link := Shell.CreateShortcut(LinkPath);
    Target := Link.TargetPath;
    if CompareText(Target, Launcher) = 0 then DeleteFile(LinkPath);
  except
    Log('Cannot read shortcut ' + LinkPath + ': ' + GetExceptionMessage);
  end;
end;

procedure RemoveOldLauncher(const Brand, LocalizedName: String);
var
  Group, Launcher: String;
begin
  Group := ExpandConstant('{userprograms}\') + Brand;
  Launcher := ExpandConstant('{app}\') + Brand + '.exe';
  RemoveShortcutTo(Group + '\' + Brand + '.lnk', Launcher);
  RemoveShortcutTo(ExpandConstant('{userdesktop}\') + Brand + '.lnk', Launcher);
  if LocalizedName <> Brand then
  begin
    RemoveShortcutTo(Group + '\' + LocalizedName + '.lnk', Launcher);
    RemoveShortcutTo(ExpandConstant('{userdesktop}\') + LocalizedName + '.lnk', Launcher);
  end;
  RemoveDir(Group);
  DeleteFile(ExpandConstant('{app}\') + Brand + '.exe');
  DeleteFile(ExpandConstant('{app}\') + Brand + '.portable');
  DeleteFile(ExpandConstant('{app}\') + Brand + '.install.ini');
end;

procedure WriteHandler(const Brand, Command, Icon: String);
var
  Key: String;
begin
  Key := 'Software\Classes\' + Brand + '.PDF';
  RegWriteStringValue(HKCU, Key + '\shell\open\command', '', Command);
  RegWriteStringValue(HKCU, Key + '\DefaultIcon', '', Icon);
end;

procedure CurStepChanged(Step: TSetupStep);
var
  Launcher, Command, Icon, Caps, Brand: String;
  LegacyBrands: TArrayOfString;
  I: Integer;
  HasRipple, HasFerry, WasRegistered, RegisterNew, Owned: Boolean;
begin
  if Step <> ssPostInstall then Exit;
  { Clear stale side-by-side self-update folders so reinstall/upgrade/downgrade
    never keeps launching an older active binary from *Versions. }
  DelTree(ExpandConstant('{app}\PaperSailVersions'), True, True, True);
  DelTree(ExpandConstant('{app}\FolioFerryVersions'), True, True, True);
  DelTree(ExpandConstant('{app}\PaperRippleVersions'), True, True, True);
  HasRipple := InstalledHere('PaperRipple');
  HasFerry := InstalledHere('FolioFerry');
  if not (HasRipple or HasFerry) then Exit;
  Launcher := ExpandConstant('{app}\PaperSail.exe');
  Command := '"' + Launcher + '" "%1"';
  Icon := '"' + Launcher + '",0';
  SetArrayLength(LegacyBrands, 2);
  LegacyBrands[0] := 'PaperRipple';
  LegacyBrands[1] := 'FolioFerry';
  WasRegistered := False;
  for I := 0 to GetArrayLength(LegacyBrands) - 1 do
  begin
    Brand := LegacyBrands[I];
    { Windows can retain either prior ProgID. Incremental updates can register
      either one for either old launcher. Preserve other installations' handlers. }
    Owned := (HasRipple and OwnsAssociation(Brand, 'PaperRipple.exe'))
      or (HasFerry and OwnsAssociation(Brand, 'FolioFerry.exe'));
    if Owned then
    begin
      WriteHandler(Brand, Command, Icon);
      RemoveCapabilities(Brand);
      WasRegistered := True;
    end;
  end;
  RegisterNew := (HasRipple and OwnsAssociation('PaperSail', 'PaperRipple.exe'))
    or (HasFerry and OwnsAssociation('PaperSail', 'FolioFerry.exe'))
    or (WasRegistered and not RegKeyExists(HKCU, 'Software\Classes\PaperSail.PDF'));
  if RegisterNew then
  begin
    RegWriteStringValue(HKCU, 'Software\Classes\PaperSail.PDF', '', 'PDF');
    WriteHandler('PaperSail', Command, Icon);
    Caps := 'Software\PaperSail\Capabilities';
    RegWriteStringValue(HKCU, Caps, 'ApplicationName', 'PaperSail');
    RegWriteStringValue(HKCU, Caps, 'ApplicationDescription', 'PaperSail PDF');
    RegWriteStringValue(HKCU, Caps, 'ApplicationIcon', Icon);
    RegWriteStringValue(HKCU, Caps + '\FileAssociations', '.pdf', 'PaperSail.PDF');
    RegWriteStringValue(HKCU, 'Software\RegisteredApplications', 'PaperSail', Caps);
  end;
  { Only remove files created by old installers after the new launcher is in place. }
  if HasRipple then RemoveOldLauncher('PaperRipple', 'PaperRipple');
  if HasFerry then RemoveOldLauncher('FolioFerry', '页渡 · FolioFerry');
end;

procedure CurUninstallStepChanged(Step: TUninstallStep);
begin
  if Step <> usPostUninstall then Exit;
  if OwnsAssociation('PaperSail', 'PaperSail.exe') then
  begin
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\PaperSail.PDF');
    RemoveCapabilities('PaperSail');
  end;
  if OwnsAssociation('FolioFerry', 'PaperSail.exe') then
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\FolioFerry.PDF');
  if OwnsAssociation('PaperRipple', 'PaperSail.exe') then
    RegDeleteKeyIncludingSubkeys(HKCU, 'Software\Classes\PaperRipple.PDF');
end;
