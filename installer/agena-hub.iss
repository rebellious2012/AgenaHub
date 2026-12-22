; AgenaHub installer (Inno Setup 6)
; Build: ISCC /DMyAppVersion=0.1.3 installer\agena-hub.iss

#ifndef MyAppVersion
#define MyAppVersion "0.1.3"
#endif

#define MyAppName "AgenaHub"
#define MyAppPublisher "AgenaHub"
#define MyAppExeName "agena-hub.exe"
#define MyAppURL "https://github.com/rebellious2012/AgenaHub"

[Setup]
AppId={{D7B9A7D0-7E3A-4E0A-9D7D-7F8A4F9D2C11}
AppName={#MyAppName}
AppVersion={#MyAppVersion}
AppPublisher={#MyAppPublisher}
AppPublisherURL={#MyAppURL}
AppSupportURL={#MyAppURL}
AppUpdatesURL={#MyAppURL}/releases/latest
DefaultDirName={localappdata}\Programs\{#MyAppName}
DefaultGroupName={#MyAppName}
DisableProgramGroupPage=yes
; Per-user install: no admin prompt, autostart is HKCU (same user).
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=commandline
OutputDir=..\dist
OutputBaseFilename=agena-hub-setup-x64
Compression=lzma
SolidCompression=yes
WizardStyle=modern
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
UninstallDisplayIcon={app}\{#MyAppExeName}
CloseApplications=yes
RestartApplications=no

[Languages]
Name: "russian"; MessagesFile: "compiler:Languages\Russian.isl"
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked
Name: "autostart"; Description: "Запускать AgenaHub вместе с Windows"; GroupDescription: "Автозапуск:";

[Files]
Source: "..\dist\{#MyAppExeName}"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\README.md"; DestDir: "{app}"; Flags: ignoreversion
; Скрипт проверки процессов нужен до замены exe, поэтому только во временную папку.
Source: "..\scripts\hub-processes.ps1"; DestDir: "{tmp}"; Flags: dontcopy

[Icons]
Name: "{group}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"
Name: "{group}\Открыть папку данных AgenaHub"; Filename: "{userappdata}\AgenaHub"
Name: "{group}\{cm:UninstallProgram,{#MyAppName}}"; Filename: "{uninstallexe}"
Name: "{autodesktop}\{#MyAppName}"; Filename: "{app}\{#MyAppExeName}"; Tasks: desktopicon

[Registry]
; Autostart for current user (same key the app toggles itself)
Root: HKCU; Subkey: "Software\Microsoft\Windows\CurrentVersion\Run"; ValueType: string; ValueName: "AgenaHub"; ValueData: """{app}\{#MyAppExeName}"""; Flags: uninsdeletevalue; Tasks: autostart

[Run]
Filename: "{app}\{#MyAppExeName}"; Description: "Запустить AgenaHub"; Flags: nowait postinstall skipifsilent

[Code]
// Перед заменой exe проверяем ВСЕ процессы AgenaHub — и GUI, и MCP-адаптеры
// (`agena-hub.exe --mcp`), которые держат файл занятым.
function HubProcessList(out Details: string): Boolean;
var
  ScriptFile, OutFile, PowerShell: string;
  ResultCode: Integer;
  Lines: TStringList;
begin
  Result := False;
  Details := '';
  try
    ExtractTemporaryFile('hub-processes.ps1');
  except
    Exit;
  end;
  ScriptFile := ExpandConstant('{tmp}\hub-processes.ps1');
  OutFile := ExpandConstant('{tmp}\hub-processes.txt');
  PowerShell := ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe');
  DeleteFile(OutFile);
  if not Exec(PowerShell,
    '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' + ScriptFile + '" -OutFile "' + OutFile + '"',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode) then
    Exit;
  if not FileExists(OutFile) then
    Exit;
  Lines := TStringList.Create;
  try
    Lines.LoadFromFile(OutFile);
    Details := Trim(Lines.Text);
    Result := True;
  finally
    Lines.Free;
  end;
end;

function HubProcessesStop(): Boolean;
var
  ScriptFile, PowerShell: string;
  ResultCode: Integer;
begin
  ScriptFile := ExpandConstant('{tmp}\hub-processes.ps1');
  PowerShell := ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe');
  Result := Exec(PowerShell,
    '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' + ScriptFile + '" -Stop',
    '', SW_HIDE, ewWaitUntilTerminated, ResultCode) and (ResultCode = 0);
  Sleep(500);
end;

function PrepareToInstall(var NeedsRestart: Boolean): string;
var
  Details, StillRunning: string;
begin
  Result := '';
  if not HubProcessList(Details) then
    Exit;
  if Details = '' then
    Exit;

  if MsgBox(
    'Найдены запущенные процессы AgenaHub (GUI и/или MCP):' + #13#10 + Details + #13#10#13#10 +
    'Для обновления их нужно закрыть. Агенты перезапустят MCP-адаптер при следующем вызове.' + #13#10 +
    'Закрыть процессы и продолжить?',
    mbConfirmation, MB_YESNO) <> IDYES then
  begin
    Result := 'Установка отменена: процессы AgenaHub всё ещё запущены.';
    Exit;
  end;

  if not HubProcessesStop() then
  begin
    Result := 'Не удалось закрыть процессы AgenaHub. Закройте их вручную и повторите установку.';
    Exit;
  end;

  if HubProcessList(StillRunning) and (StillRunning <> '') then
    Result := 'Некоторые процессы AgenaHub не закрылись:' + #13#10 + StillRunning + #13#10 +
      'Закройте их вручную и повторите установку.';
end;
