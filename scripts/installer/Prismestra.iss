#include "generated.iss"

[Setup]
AppId={{{#InstallerAppId}}
AppName={#ProductName}
AppVersion={#InstallerVersion}
VersionInfoVersion={#InstallerVersion}
AppPublisher=Prismestra
AppPublisherURL=https://github.com/376east/prismestra
DefaultDirName={autopf}\{#ProductDirectory}
DisableStartupPrompt=yes
DisableDirPage=yes
UsePreviousAppDir=no
DisableProgramGroupPage=yes
PrivilegesRequired=admin
ArchitecturesAllowed=x64os
ArchitecturesInstallIn64BitMode=x64os
MinVersion=10.0.18362
CloseApplications=no
RestartApplications=no
RedirectionGuard=yes
UninstallDisplayName={#ProductName}
UninstallDisplayIcon={app}\Prismestra.exe
OutputDir=dist
OutputBaseFilename={#InstallerBaseName}
Compression=lzma2/max
SolidCompression=yes
DiskSpanning=no
WizardStyle=modern
SetupLogging=yes
LanguageDetectionMethod=uilanguage
ShowLanguageDialog=no
UsePreviousLanguage=no
UsePreviousTasks=no
#ifndef LifecycleTest
DisableReadyPage=yes
#endif

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "ru"; MessagesFile: "compiler:Languages\Russian.isl"

#ifndef LifecycleTest
[Messages]
en.SelectTasksLabel2=Review your choices and click Install.
ru.SelectTasksLabel2=Проверьте параметры и нажмите «Установить».
#endif

[CustomMessages]
en.StartAtSignIn=Start Prismestra when I sign in
ru.StartAtSignIn=Запускать Prismestra при входе в Windows
en.SignInStartupGroup=Start Prismestra when you sign in
ru.SignInStartupGroup=Автозапуск при входе в Windows
en.KeepSignInStartup=Keep the current setting
ru.KeepSignInStartup=Оставить как есть
en.EnableSignInStartup=Turn on
ru.EnableSignInStartup=Включить
en.DisableSignInStartup=Turn off
ru.DisableSignInStartup=Выключить
en.UpdatePageTitle=Update Prismestra
ru.UpdatePageTitle=Обновить Prismestra
en.UpdatePageDescription=Your scenes and settings will be kept.
ru.UpdatePageDescription=Ваши сцены и настройки сохранятся.
en.UpdateButton=Update
ru.UpdateButton=Обновить
en.ShowUpdateOptions=Change startup and shortcuts
ru.ShowUpdateOptions=Настроить автозапуск и ярлыки
en.HideUpdateOptions=Hide startup and shortcut settings
ru.HideUpdateOptions=Скрыть настройки автозапуска и ярлыков
en.StartMenuShortcutGroup=Start menu shortcut
ru.StartMenuShortcutGroup=Ярлык в меню «Пуск»
en.DesktopShortcutGroup=Desktop shortcut
ru.DesktopShortcutGroup=Ярлык на рабочем столе
en.KeepShortcut=Keep as is
ru.KeepShortcut=Оставить как есть
en.AddShortcut=Create shortcut
ru.AddShortcut=Создать ярлык
en.RemoveShortcut=Remove shortcut
ru.RemoveShortcut=Удалить ярлык
en.InstallPawnIO=Enable supported RAM and motherboard lighting (installs PawnIO)
ru.InstallPawnIO=Включить подсветку поддерживаемых модулей памяти и плат (установить PawnIO)
en.LaunchAfterSetup=Open Prismestra after installation
ru.LaunchAfterSetup=Открыть Prismestra после установки
en.CreateStartMenuShortcut=Create a Start menu shortcut
ru.CreateStartMenuShortcut=Создать ярлык в меню «Пуск»
en.OpenAfterRestart=Restart Windows to finish installing the required runtimes. Then open Prismestra in your usual Windows account.
ru.OpenAfterRestart=Перезагрузите Windows для завершения установки компонентов. Затем откройте Prismestra из своей обычной учётной записи.
en.OpenFromUsualAccount=Prismestra is installed. Open it from your usual Windows account.
ru.OpenFromUsualAccount=Prismestra установлена. Откройте её из своей обычной учётной записи.
en.OpenFromStartMenu=Open Prismestra from the Start menu.
ru.OpenFromStartMenu=Откройте Prismestra из меню «Пуск».
en.OpenFromInstallFolder=Open %1 (use the --installed argument).
ru.OpenFromInstallFolder=Запустите %1 с параметром --installed.
en.DowngradeVersion=Prismestra %1 is already installed. This Setup is for %2.
ru.DowngradeVersion=Уже установлена Prismestra %1. Этот установщик предназначен для версии %2.
en.DowngradeAdvice=Use Setup for your installed version or a newer release.
ru.DowngradeAdvice=Запустите установщик текущей или более новой версии.
en.ConflictingStartupOptions=Select only one sign-in startup option.
ru.ConflictingStartupOptions=Выберите только один вариант запуска при входе.
en.ConflictingShortcutOptions=Choose only one action for each shortcut.
ru.ConflictingShortcutOptions=Выберите по одному действию для каждого ярлыка.
en.ExistingInstallUnverified=Setup could not verify the existing installation. If an update was interrupted, run the same Setup again. See the Setup log for details.
ru.ExistingInstallUnverified=Не удалось проверить существующую установку. Если обновление прервалось, снова запустите тот же установщик. Подробности есть в журнале установки.
en.ManagedUpdateAccount=Open Setup from the ordinary Windows session that owns Prismestra and use the same account for elevation. The existing managed PC installation must be available.
ru.ManagedUpdateAccount=Запустите установщик из обычной учётной записи Windows, которой принадлежит установка Prismestra. Для повышения прав используйте ту же учётную запись. Существующая управляемая установка должна быть доступна.
en.WebViewStartFailed=Could not start the WebView2 installer.
ru.WebViewStartFailed=Не удалось запустить установщик WebView2.
en.WebViewInstallFailed=The required WebView2 Runtime could not be installed.
ru.WebViewInstallFailed=Не удалось установить необходимую среду выполнения WebView2.
en.WebViewUnverified=Setup could not verify the required WebView2 Runtime.
ru.WebViewUnverified=Не удалось проверить наличие необходимой среды выполнения WebView2.
en.WebViewOfflineAdvice=Check your Internet connection or use Prismestra Offline Setup from the release page.
ru.WebViewOfflineAdvice=Проверьте подключение к интернету или скачайте автономный установщик Prismestra со страницы выпуска.
en.VcStartFailed=Could not start the offline Visual C++ installer.
ru.VcStartFailed=Не удалось запустить автономный установщик Visual C++.
en.VcInstallFailed=The required x64 Visual C++ runtime could not be installed.
ru.VcInstallFailed=Не удалось установить необходимые компоненты Visual C++ для x64.
en.VcVersionUnverified=Setup could not verify the minimum x64 Visual C++ runtime version.
ru.VcVersionUnverified=Не удалось проверить, что установлена необходимая версия компонентов Visual C++ для x64.
en.SetupCloseFailed=Setup could not close Prismestra or verify its installation folder.%n%nIf Prismestra is running, apply or discard any pending changes, then choose Exit Prismestra from the notification area and run Setup again. If Prismestra is already closed, check the Setup log for details.
ru.SetupCloseFailed=Установщик не смог закрыть Prismestra или проверить папку установки.%n%nЕсли Prismestra запущена, примените или отмените правки и выберите «Выйти» в области уведомлений. Затем запустите установщик снова. Если Prismestra уже закрыта, проверьте журнал установки.
en.InstallDirectoryFailed=Setup could not prepare the protected Program Files directory.
ru.InstallDirectoryFailed=Не удалось подготовить защищённую папку в Program Files.
en.UpdatePreparationFailed=Setup could not prepare a recoverable installation update. See the Setup log for details.
ru.UpdatePreparationFailed=Не удалось подготовить обновление с возможностью восстановления. Подробности есть в журнале установки.
en.UpdateUnfinished=Prismestra Setup did not finish the update. Run the same Setup again to recover. See the Setup log for details.
ru.UpdateUnfinished=Установщик Prismestra не завершил обновление. Для восстановления снова запустите тот же установщик. Подробности есть в журнале установки.
en.StartupPreferenceDeferred=Setup could not change sign-in startup. To try again, double-click Setup from your usual Windows account.
ru.StartupPreferenceDeferred=Не удалось изменить запуск при входе. Чтобы повторить попытку, запустите установщик двойным щелчком из своей обычной учётной записи Windows.
en.PawnIODeferred=Setup could not install PawnIO. Some RAM and motherboard lights may be unavailable.
ru.PawnIODeferred=Не удалось установить PawnIO. Подсветка некоторых модулей памяти и материнских плат может быть недоступна.
en.InstalledAccessCheckFailed=The installed Prismestra files did not pass access checks.
ru.InstalledAccessCheckFailed=Не удалось подтвердить права доступа к установленным файлам Prismestra.
en.LegacyStartupPermissionsDeferred=Your Prismestra profile was imported. Setup kept the old Prismestra sign-in tasks enabled because it could not verify Task Scheduler permissions.%n%nIn Task Scheduler, review only the entries whose actions reference the folder where you ran the previous version of Prismestra. See the Setup log for the exact reason.
ru.LegacyStartupPermissionsDeferred=Профиль Prismestra импортирован. Установщик оставил прежние задачи запуска при входе включёнными, поскольку не удалось проверить разрешения планировщика заданий.%n%nВ планировщике заданий проверьте только записи, в действиях которых указана папка запуска прежней версии Prismestra. Точная причина указана в журнале установки.
en.UninstallUpdatePending=Finish the interrupted update with the same Prismestra Setup before uninstalling.
ru.UninstallUpdatePending=Перед удалением завершите прерванное обновление с помощью того же установщика Prismestra.
en.UninstallPolicyOwnerInvalid=The Prismestra policy ownership entry is invalid. See the uninstall log for details.
ru.UninstallPolicyOwnerInvalid=Запись о владельце политики Prismestra недействительна. Подробности есть в журнале удаления.
en.UninstallPolicyUnverified=Could not verify the installer-owned managed PC policy. See the uninstall log for details.
ru.UninstallPolicyUnverified=Не удалось проверить политику управляемого ПК, настроенную установщиком Prismestra. Подробности есть в журнале удаления.
en.UninstallAppUnverified=Could not verify the installer-owned Prismestra application. See the uninstall log for details.
ru.UninstallAppUnverified=Не удалось проверить экземпляр Prismestra, добавленный установщиком. Подробности есть в журнале удаления.
en.UninstallCloseFailed=The uninstaller could not close Prismestra or verify its installation folder.%n%nIf Prismestra is running, apply or discard any pending changes, then choose Exit Prismestra from the notification area and try uninstalling again. If Prismestra is already closed, check the uninstall log for details.
ru.UninstallCloseFailed=Программа удаления не смогла закрыть Prismestra или проверить папку установки.%n%nЕсли Prismestra запущена, примените или отмените правки и выберите «Выйти» в области уведомлений. Затем повторите удаление. Если Prismestra уже закрыта, проверьте журнал удаления.
en.UninstallStartupRemoveFailed=Could not remove installer-owned Prismestra sign-in tasks. See the uninstall log for details.
ru.UninstallStartupRemoveFailed=Не удалось удалить задачи запуска Prismestra при входе, созданные установщиком. Подробности есть в журнале удаления.
en.UninstallRestartedApp=Prismestra started again during uninstall and could not be closed. Exit Prismestra from the notification area and try uninstalling again.
ru.UninstallRestartedApp=Во время удаления Prismestra запустилась снова, и её не удалось закрыть. Выберите «Выйти» в области уведомлений и повторите удаление.
en.UninstallPolicyRemoveFailed=Could not remove the installer-owned managed PC policy.
ru.UninstallPolicyRemoveFailed=Не удалось удалить политику управляемого ПК, настроенную установщиком Prismestra.
en.UninstallPolicyOwnerRemoveFailed=Could not remove the Prismestra policy ownership entry.
ru.UninstallPolicyOwnerRemoveFailed=Не удалось удалить запись о владельце политики Prismestra.

[Tasks]
#ifdef LifecycleTest
Name: "autostart"; Description: "{cm:StartAtSignIn}"
#else
Name: "autostart"; Description: "{cm:StartAtSignIn}"; Check: IsFreshStartupInstall
Name: "preservestartup"; Description: "{cm:KeepSignInStartup}"; GroupDescription: "{cm:SignInStartupGroup}"; Flags: exclusive; Check: IsStartupUpdate
Name: "autostart"; Description: "{cm:EnableSignInStartup}"; GroupDescription: "{cm:SignInStartupGroup}"; Flags: exclusive unchecked checkedonce; Check: IsStartupUpdate
Name: "disableautostart"; Description: "{cm:DisableSignInStartup}"; GroupDescription: "{cm:SignInStartupGroup}"; Flags: exclusive unchecked checkedonce; Check: IsStartupUpdate
Name: "startmenuicon"; Description: "{cm:CreateStartMenuShortcut}"; Check: IsFreshStartupInstall
Name: "keepstartmenu"; Description: "{cm:KeepShortcut}"; GroupDescription: "{cm:StartMenuShortcutGroup}"; Flags: exclusive; Check: IsStartupUpdate
Name: "startmenuicon"; Description: "{cm:AddShortcut}"; GroupDescription: "{cm:StartMenuShortcutGroup}"; Flags: exclusive unchecked; Check: IsStartupUpdate
Name: "removestartmenu"; Description: "{cm:RemoveShortcut}"; GroupDescription: "{cm:StartMenuShortcutGroup}"; Flags: exclusive unchecked; Check: IsStartupUpdate
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; Check: IsFreshStartupInstall
Name: "keepdesktop"; Description: "{cm:KeepShortcut}"; GroupDescription: "{cm:DesktopShortcutGroup}"; Flags: exclusive; Check: IsStartupUpdate
Name: "desktopicon"; Description: "{cm:AddShortcut}"; GroupDescription: "{cm:DesktopShortcutGroup}"; Flags: exclusive unchecked; Check: IsStartupUpdate
Name: "removedesktop"; Description: "{cm:RemoveShortcut}"; GroupDescription: "{cm:DesktopShortcutGroup}"; Flags: exclusive unchecked; Check: IsStartupUpdate
#endif
#ifdef LifecycleTest
Name: "launch"; Description: "{cm:LaunchAfterSetup}"
#endif
#ifdef IncludePawnIO
Name: "pawnio"; Description: "{cm:InstallPawnIO}"; Flags: unchecked; Check: OfferPawnIO
#endif

[Files]
#ifndef LifecycleTest
Source: "prerequisites\Prismestra-Setup-Probe.exe"; Flags: dontcopy solidbreak
Source: "payload\Prismestra-Setup-Policy.exe"; Flags: dontcopy solidbreak
Source: "prerequisites\Prismestra-Update-Target.json"; Flags: dontcopy solidbreak
#endif
Source: "payload\*"; DestDir: "{app}"; Flags: ignoreversion recursesubdirs
#ifndef LifecycleTest
Source: "prerequisites\vc_redist.x64.exe"; Flags: dontcopy solidbreak
#ifdef DownloadWebView
Source: "prerequisites\MicrosoftEdgeWebview2Setup.exe"; Flags: dontcopy solidbreak
#define WebViewInstaller "MicrosoftEdgeWebview2Setup.exe"
#else
Source: "prerequisites\MicrosoftEdgeWebView2RuntimeInstallerX64.exe"; Flags: dontcopy solidbreak nocompression
#define WebViewInstaller "MicrosoftEdgeWebView2RuntimeInstallerX64.exe"
#endif
#ifdef IncludePawnIO
Source: "prerequisites\PawnIO_setup.exe"; Flags: dontcopy solidbreak
#endif
#endif

[Icons]
#ifdef LifecycleTest
Name: "{autoprograms}\{#ShortcutName}"; Filename: "{app}\Prismestra.exe"; Parameters: "--installed"; WorkingDir: "{app}"
#else
Name: "{autoprograms}\{#ShortcutName}"; Filename: "{app}\Prismestra.exe"; Parameters: "--installed"; WorkingDir: "{app}"; Tasks: startmenuicon
Name: "{autodesktop}\{#ShortcutName}"; Filename: "{app}\Prismestra.exe"; Parameters: "--installed"; WorkingDir: "{app}"; Tasks: desktopicon

[Run]
Filename: "{app}\Prismestra.exe"; Parameters: "--setup-launch-installed"; WorkingDir: "{app}"; Description: "{cm:LaunchProgram,{#ProductName}}"; Flags: postinstall runasoriginaluser skipifsilent runhidden waituntilterminated; Check: OfferLaunch
#endif

[UninstallDelete]
Type: dirifempty; Name: "{app}"

[Code]
const
  UninstallKey = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\{' + '{#InstallerAppId}' + '}_is1';
#ifdef LifecycleTest
  RunKey = 'Software\Microsoft\Windows\CurrentVersion\Run';
#else
  ProductKey = 'Software\Prismestra\Installer\{#InstallerAppId}';
  VcKey = 'SOFTWARE\Microsoft\VisualStudio\14.0\VC\Runtimes\x64';
  MaxStartupCandidates = 64;
  StartupMatchCode = 10;
#endif

var
  RebootRequired: Boolean;
#ifndef LifecycleTest
  WebViewProbeExtracted: Boolean;
  LegacyStartupPermissionsDeferred: Boolean;
  UpdateFilesExtracted: Boolean;
  SourceSetupSha256: String;
  UpdateOwner: String;
  ManagedUpdate: Boolean;
  UpdateFinalized: Boolean;
  PawnIODeferred: Boolean;
  StartupPreferenceDeferred: Boolean;
  SetupOriginalSID: String;
  StartupUpdate: Boolean;
  UpdateOptionsButton: TNewButton;
#endif

function InstallPath: String;
begin
  Result := ExpandConstant('{app}');
end;

function FixedInstallPath: Boolean;
begin
  Result := CompareText(InstallPath, ExpandConstant('{autopf}\{#ProductDirectory}')) = 0;
end;

#include "guard-native.iss"

function SetupOperationMutex(Security: Cardinal; InitiallyOwned: Integer; Name: String): Cardinal;
  external 'CreateMutexW@kernel32.dll stdcall';

function AcquireSetupOperation: Boolean;
var
  Handle: Cardinal;
  Code: Integer;
begin
  Handle := SetupOperationMutex(0, 0, 'Global\Prismestra-Setup-{#InstallerAppId}');
  Code := DLLGetLastError;
  Result := (Handle <> 0) and (Code <> GuardAlreadyExists);
  if not Result then begin
    if Handle <> 0 then GuardClose(Handle);
    Log('Another Prismestra Setup or Uninstall is running, or its operation lock is unavailable.');
  end;
  { The process retains a successful handle until Setup or Uninstall exits. }
end;

function InitializeSetup: Boolean;
begin
  Result := AcquireSetupOperation;
#ifndef LifecycleTest
  if Result then
    StartupUpdate := RegKeyExists(HKLM64, UninstallKey) or
      FileExists(ExpandConstant('{autopf}\{#ProductDirectory}\install-manifest.json')) or
      FileExists(ExpandConstant('{commonappdata}\Prismestra\update-pending.json'));
#endif
end;

#ifndef LifecycleTest
function IsStartupUpdate: Boolean;
begin
  Result := StartupUpdate;
end;

function IsFreshStartupInstall: Boolean;
begin
  Result := not StartupUpdate;
end;

procedure ToggleUpdateOptions(Sender: TObject);
begin
  WizardForm.TasksList.Visible := not WizardForm.TasksList.Visible;
  if WizardForm.TasksList.Visible then
    UpdateOptionsButton.Caption := CustomMessage('HideUpdateOptions')
  else
    UpdateOptionsButton.Caption := CustomMessage('ShowUpdateOptions');
end;

procedure InitializeWizard;
begin
  if not StartupUpdate then Exit;
  UpdateOptionsButton := TNewButton.Create(WizardForm);
  UpdateOptionsButton.Parent := WizardForm.TasksList.Parent;
  UpdateOptionsButton.Left := WizardForm.TasksList.Left;
  UpdateOptionsButton.Top := WizardForm.SelectTasksLabel.Top;
  UpdateOptionsButton.Width := ScaleX(262);
  UpdateOptionsButton.Height := ScaleY(24);
  UpdateOptionsButton.TabOrder := WizardForm.TasksList.TabOrder;
  UpdateOptionsButton.Caption := CustomMessage('ShowUpdateOptions');
  UpdateOptionsButton.OnClick := @ToggleUpdateOptions;
  WizardForm.TasksList.Height := WizardForm.TasksList.Height -
    (UpdateOptionsButton.Top + UpdateOptionsButton.Height + ScaleY(8) - WizardForm.TasksList.Top);
  WizardForm.TasksList.Top := UpdateOptionsButton.Top + UpdateOptionsButton.Height + ScaleY(8);
  WizardForm.TasksList.Visible := False;
  WizardForm.SelectTasksLabel.Visible := False;
end;

function StartMenuShortcutPath: String;
begin
  Result := ExpandConstant('{autoprograms}\{#ShortcutName}.lnk');
end;

procedure RemoveSelectedShortcuts;
var
  Shortcut: String;
begin
  if WizardIsTaskSelected('removestartmenu') then begin
    Shortcut := StartMenuShortcutPath;
    if FileExists(Shortcut) and not DeleteFile(Shortcut) then
      Log('Could not remove the previous Prismestra Start menu shortcut.');
  end;
  if WizardIsTaskSelected('removedesktop') then begin
    Shortcut := ExpandConstant('{autodesktop}\{#ShortcutName}.lnk');
    if FileExists(Shortcut) and not DeleteFile(Shortcut) then
      Log('Could not remove the previous Prismestra desktop shortcut.');
  end;
end;
#endif

function InitializeUninstall: Boolean;
begin
  Result := AcquireSetupOperation;
end;

function RunOriginalInstalledCommand(const Arguments: String): Boolean;
var
  Code: Integer;
begin
  try
    Result := GuardInstall('Check') and
      ExecAsOriginalUser(InstallPath + '\Prismestra.exe', Arguments,
        InstallPath, SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
  except
    Log(GetExceptionMessage);
    Result := False;
  end;
end;

#ifndef LifecycleTest
function VcRuntimeReady: Boolean;
var
  Installed, Major, Minor, Build, Revision: Cardinal;
begin
  Result := False;
  if not RegQueryDWordValue(HKLM64, VcKey, 'Installed', Installed) or (Installed <> 1) or
    not RegQueryDWordValue(HKLM64, VcKey, 'Major', Major) or
    not RegQueryDWordValue(HKLM64, VcKey, 'Minor', Minor) or
    not RegQueryDWordValue(HKLM64, VcKey, 'Bld', Build) or
    not RegQueryDWordValue(HKLM64, VcKey, 'Rbld', Revision) then Exit;
  if Major <> {#VcMajor} then Result := Major > {#VcMajor}
  else if Minor <> {#VcMinor} then Result := Minor > {#VcMinor}
  else if Build <> {#VcBuild} then Result := Build > {#VcBuild}
  else Result := Revision >= {#VcRevision};
end;

function SupportedWebViewVersion(const Value: String): Boolean;
var
  VersionNumber: Int64;
begin
  Result := False;
  if not StrToVersion(Value, VersionNumber) then Exit;
  { StrToVersion accepts partial and extra components. Require the exact
    four-component format used by EdgeUpdate. }
  Result := (Value = VersionToStr(VersionNumber)) and
    (ComparePackedVersion(VersionNumber, PackVersionComponents(105, 0, 0, 0)) >= 0);
end;

function SetupProbePath: String;
begin
  if not WebViewProbeExtracted then begin
    ExtractTemporaryFile('Prismestra-Setup-Probe.exe');
    WebViewProbeExtracted := True;
  end;
  Result := ExpandConstant('{tmp}\Prismestra-Setup-Probe.exe');
  if CompareText(GetSHA256OfFile(Result), '{#WebViewProbeSha256}') <> 0 then
    RaiseException('Native Setup probe failed its SHA-256 check.');
end;

function RunOriginalSetupProbe(const Arguments: String; var Code: Integer): Boolean;
var
  Source, Suffix, Directory, Image: String;
  Bytes: AnsiString;
  Attempt, I: Integer;
begin
  Result := False;
  try
    Source := SetupProbePath;
    { The elevated user's private temporary directory cannot be assumed readable
      when the account used for UAC differs from Setup's original user. }
    Suffix := Lowercase(ExtractFileName(ExpandConstant('{tmp}')));
    if (Length(Suffix) < 8) or (Length(Suffix) > 40) or
      (Copy(Suffix, 1, 3) <> 'is-') or (Copy(Suffix, Length(Suffix) - 3, 4) <> '.tmp') then Exit;
    for I := 4 to Length(Suffix) - 4 do
      if not (((Suffix[I] >= 'a') and (Suffix[I] <= 'z')) or ((Suffix[I] >= '0') and (Suffix[I] <= '9')))
        then Exit;
    if not GuardInstall('Check') then Exit;
    Directory := ExpandConstant('{autopf}\Prismestra Setup Probe-') + Suffix;
    Image := Directory + '\Prismestra-Setup-Probe.exe';
    GuardPrepareDirectory(Directory, False);
    try
      if not LoadStringFromFile(Source, Bytes) or not SaveStringToFile(Image, Bytes, False) then Exit;
      if CompareText(GetSHA256OfFile(Image), '{#WebViewProbeSha256}') <> 0 then Exit;
      Result := ExecAsOriginalUser(Image, Arguments, ExpandConstant('{sys}'), SW_HIDE,
        ewWaitUntilTerminated, Code);
    finally
      for Attempt := 1 to 5 do begin
        if not FileExists(Image) or DeleteFile(Image) then Break;
        Sleep(100);
      end;
      if not RemoveDir(Directory) then Log('Could not remove the protected Setup probe directory.');
    end;
  except
    Log(GetExceptionMessage);
    Result := False;
  end;
end;

function OriginalUserWebViewReady: Boolean;
var
  Code: Integer;
begin
  Result := RunOriginalSetupProbe('', Code) and (Code = 0);
end;

function WebViewReady: Boolean;
var
  Version: String;
begin
  Result := RegQueryStringValue(HKLM32,
    'Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}',
    'pv', Version) and SupportedWebViewVersion(Version);
  if not Result then Result := OriginalUserWebViewReady;
end;

function PawnIOPresent: Boolean;
begin
  Result := RegKeyExists(HKLM64, 'SYSTEM\CurrentControlSet\Services\PawnIO');
end;

function InstallPrerequisite(const FileName, Parameters: String; var Code: Integer): Boolean;
begin
  ExtractTemporaryFile(FileName);
  Result := Exec(ExpandConstant('{tmp}\') + FileName, Parameters, ExpandConstant('{tmp}'),
    SW_HIDE, ewWaitUntilTerminated, Code);
  if Result then Log(FileName + ' exit code ' + IntToStr(Code))
  else Log(FileName + ' could not start: ' + IntToStr(Code));
end;

#ifdef IncludePawnIO
function OfferPawnIO: Boolean;
begin
  Result := not PawnIOPresent;
end;
#endif

function ValidSID(const Value: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  if (Length(Value) < 8) or (Length(Value) > 184) or (Copy(Value, 1, 4) <> 'S-1-') then Exit;
  for I := 5 to Length(Value) do
    if not (((Value[I] >= '0') and (Value[I] <= '9')) or (Value[I] = '-')) then Exit;
  Result := True;
end;

function CurrentSID: String;
var
  Code: Integer;
  Output: TExecOutput;
begin
  Result := '';
  try
    if not ExecAndCaptureOutput(SetupProbePath, '--current-sid',
      ExpandConstant('{sys}'), SW_HIDE, ewWaitUntilTerminated, Code, Output) then Exit;
  except
    Log(GetExceptionMessage);
    Exit;
  end;
  if (Code = 0) and not Output.Error and (GetArrayLength(Output.StdOut) = 1) and
    ValidSID(Trim(Output.StdOut[0])) then Result := Trim(Output.StdOut[0]);
end;

function ProbeOriginalUser(const SID: String): Boolean;
var
  Code: Integer;
begin
  Result := False;
  if not ValidSID(SID) then Exit;
  Result := RunOriginalSetupProbe('--check-original-user ' + SID, Code) and (Code = 0);
end;

function CanonicalStartupSID(const SID: String): Boolean;
var
  Tail, Component: String;
  I, Separator: Integer;
  Value: Int64;
begin
  Result := False;
  if not ValidSID(SID) or
    ((Copy(SID, 1, 9) <> 'S-1-5-21-') and (Copy(SID, 1, 9) <> 'S-1-12-1-')) then Exit;
  Tail := Copy(SID, 10, Length(SID));
  for I := 1 to 4 do begin
    Separator := Pos('-', Tail);
    if (Separator = 0) <> (I = 4) then Exit;
    if Separator = 0 then Component := Tail
    else begin
      Component := Copy(Tail, 1, Separator - 1);
      Delete(Tail, 1, Separator);
    end;
    if (Length(Component) = 0) or (Length(Component) > 10) then Exit;
    if (Length(Component) > 1) and (Component[1] = '0') then Exit;
    Value := StrToInt64Def(Component, -1);
    if (Value < 0) or (Value > 4294967295) then Exit;
  end;
  Result := True;
end;

function OriginalStartupSID: String;
var
  Hives, Candidates: TArrayOfString;
  I, Count, Code: Integer;
  List: String;
begin
  Result := '';
  if not RegGetSubkeyNames(HKU, '', Hives) then Exit;
  SetArrayLength(Candidates, MaxStartupCandidates);
  Count := 0;
  List := '';
  for I := 0 to GetArrayLength(Hives) - 1 do begin
    if CanonicalStartupSID(Hives[I]) then begin
      if Count = MaxStartupCandidates then Exit;
      Candidates[Count] := Hives[I];
      Count := Count + 1;
      if List <> '' then List := List + ',';
      List := List + Hives[I];
    end;
  end;
  if Count = 0 then Exit;
  if RunOriginalSetupProbe('--identify-startup-user "' + List + '"', Code) and
    (Code >= StartupMatchCode) and (Code < StartupMatchCode + Count) then
    Result := Candidates[Code - StartupMatchCode];
end;

function ReadUpdateOwner(var SID: String): Boolean;
begin
  SID := '-';
  Result := True;
  if RegValueExists(HKLM64, ProductKey, 'PolicySid') then
    Result := RegQueryStringValue(HKLM64, ProductKey, 'PolicySid', SID) and ValidSID(SID);
end;

function RunSetupUpgrade(const Operation, Owner: String; var State: String): Boolean;
var
  Tool, RegistryOwner, Authority: String;
  Code, I: Integer;
  Output: TExecOutput;
begin
  Result := False;
  State := '';
  try
    if not ReadUpdateOwner(RegistryOwner) or (Owner <> RegistryOwner) then Exit;
    if not UpdateFilesExtracted then begin
      ExtractTemporaryFile('Prismestra-Setup-Policy.exe');
      ExtractTemporaryFile('Prismestra-Update-Target.json');
      SourceSetupSha256 := Lowercase(GetSHA256OfFile(ExpandConstant('{srcexe}')));
      UpdateFilesExtracted := True;
    end;
    Tool := ExpandConstant('{tmp}\Prismestra-Setup-Policy.exe');
    if GetSHA256OfFile(Tool) <> '{#PolicyToolSha256}' then Exit;
    Authority := '-';
    if Operation <> '--inspect-upgrade' then begin
      if ManagedUpdate then Authority := 'managed'
      else Authority := 'ordinary';
    end;
    if not ExecAndCaptureOutput(Tool, Operation + ' ' + Owner + ' {#UpdateTargetSha256} ' +
      SourceSetupSha256 + ' ' + Authority,
      ExpandConstant('{sys}'), SW_HIDE, ewWaitUntilTerminated, Code, Output) then Exit;
    for I := 0 to GetArrayLength(Output.StdErr) - 1 do Log(Output.StdErr[I]);
    if Output.Error or (Code <> 0) then Exit;
    if GetArrayLength(Output.StdOut) = 1 then State := Trim(Output.StdOut[0]);
    Result := True;
  except
    Log(GetExceptionMessage);
  end;
end;

function RunInstalledPolicy(const Arguments: String): Boolean;
var
  Tool: String;
  Code: Integer;
begin
  Result := False;
  try
    Tool := InstallPath + '\Prismestra-Setup-Policy.exe';
    Result := GuardInstall('Check') and FileExists(Tool) and
      (GetSHA256OfFile(Tool) = '{#PolicyToolSha256}') and
      ExecAndLogOutput(Tool, Arguments, ExpandConstant('{sys}'),
        SW_HIDE, ewWaitUntilTerminated, Code, nil) and (Code = 0);
  except
    Log(GetExceptionMessage);
  end;
end;

function RunManagedPolicy(const Operation, SID: String): Boolean;
begin
  Result := ValidSID(SID) and RunInstalledPolicy(Operation + ' ' + SID);
end;

procedure InstallPolicy;
var
  SID, PreviousSID: String;
begin
  SID := CurrentSID;
  if RegQueryStringValue(HKLM64, ProductKey, 'PolicySid', PreviousSID) and
    (PreviousSID <> SID) then begin
    Log('Existing managed PC policy belongs to a different administrator; no new policy provisioned.');
    Exit;
  end;
  if PawnIODeferred or not PawnIOPresent then Exit;
  if not ProbeOriginalUser(SID) then begin
    Log('Managed PC task needs matching ordinary and elevated identities; ordinary backend available.');
    Exit;
  end;
  { Record the protected recovery intent before provisioning an owned task. }
  if not RegWriteStringValue(HKLM64, ProductKey, 'PolicySid', SID) then begin
    Log('Could not record managed PC policy ownership; no task provisioned.');
    Exit;
  end;
  if not RunManagedPolicy('--install', SID) then
    Log('Managed PC task unavailable; retained ownership intent for safe cleanup.');
end;

function LegacyStartup(const Action, SID: String): Integer;
var
  Tool, Args: String;
  Code: Integer;
begin
  Tool := InstallPath + '\Prismestra-Legacy-Startup.exe';
  Args := Action + ' ' + SID;
  if Action = 'Disable' then Args := Args + ' --setup-outcome';
  Result := -1;
  if ValidSID(SID) and GuardInstall('Check') and FileExists(Tool) and
    (GetSHA256OfFile(Tool) = '{#LegacyStartupToolSha256}') and
    ExecAndLogOutput(Tool, Args, ExpandConstant('{sys}'), SW_HIDE,
      ewWaitUntilTerminated, Code, nil) then
    Result := Code;
end;

procedure RetireLegacyStartup(const SID: String);
var
  Code: Integer;
begin
  if CurrentSID <> SID then begin
    Log('Legacy startup migration requires matching original and elevated user identities.');
    Exit;
  end;
  if LegacyStartup('Prepare', SID) <> 0 then begin
    Log('Legacy startup source could not be prepared; previous startup entries kept.');
    Exit;
  end;
  if RebootRequired then begin
    Log('Verified legacy source saved for next launch; profile preparation and prior task retirement require Setup after restart.');
    Exit;
  end;
  if not RunOriginalInstalledCommand('--setup-prepare-installed ' + SID) then begin
    Log('Legacy profile could not be prepared as the original ordinary user; previous startup entries kept.');
    Exit;
  end;
  Code := LegacyStartup('Disable', SID);
  { Exact exit codes from the hash-verified helper. Its JSON remains in the log. }
  LegacyStartupPermissionsDeferred := (Code = 20) or (Code = 21);
  if LegacyStartupPermissionsDeferred then
    Log('Profile imported. Setup kept the old Prismestra sign-in tasks enabled because it could not verify Task Scheduler permissions.')
  else if Code <> 0 then
    Log('Legacy startup migration was deferred; previous startup definitions were preserved.');
end;

procedure ApplyStartupPreference(const SID: String);
var
  Operation, Preference: String;
  Code: Integer;
begin
  if WizardIsTaskSelected('autostart') then Preference := 'enable'
  else if not StartupUpdate or WizardIsTaskSelected('disableautostart') then Preference := 'disable'
  else Preference := 'preserve';
  Log('Sign-in startup preference: ' + Preference + '.');
  if Preference = 'preserve' then Exit;

  if SID = '' then begin
    StartupPreferenceDeferred := StartupUpdate or (Preference = 'enable');
    Log('Could not verify the original ordinary user. Previous sign-in startup was preserved.');
    Exit;
  end;
  Operation := '--startup-' + Preference;
  if not RunInstalledPolicy(Operation + ' ' + SID) then begin
    StartupPreferenceDeferred := True;
    Log('Could not apply the original ordinary user''s sign-in startup preference. Previous startup entries were preserved.');
    Exit;
  end;
  if not RunOriginalSetupProbe('--retire-startup ' + SID + ' "' + InstallPath + '\Prismestra.exe"', Code) or
    (Code <> 0) then begin
    Log('The sign-in task preference was applied, but Setup could not finish retiring previous startup entries. Run Setup again to retry.');
    Exit;
  end;
  RetireLegacyStartup(SID);
end;
#endif

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  DisplayVersion: String;
  InstalledVersion, SetupVersion: Int64;
#ifndef LifecycleTest
  Code: Integer;
  State: String;
#endif
begin
  Result := '';
  if RegQueryStringValue(HKLM64, UninstallKey, 'DisplayVersion', DisplayVersion) and
    StrToVersion(DisplayVersion, InstalledVersion) and
    StrToVersion('{#InstallerVersion}', SetupVersion) and
    (ComparePackedVersion(InstalledVersion, SetupVersion) > 0) then begin
    Result := FmtMessage(CustomMessage('DowngradeVersion'), [DisplayVersion, '{#InstallerVersion}']) + #13#10#13#10 +
      CustomMessage('DowngradeAdvice');
    Log(Result);
    Exit;
  end;
#ifndef LifecycleTest
  if StartupUpdate and WizardIsTaskSelected('autostart') and WizardIsTaskSelected('disableautostart') then begin
    Result := CustomMessage('ConflictingStartupOptions');
    Log(Result);
    Exit;
  end;
  if StartupUpdate and
    ((WizardIsTaskSelected('startmenuicon') and WizardIsTaskSelected('removestartmenu')) or
     (WizardIsTaskSelected('desktopicon') and WizardIsTaskSelected('removedesktop'))) then begin
    Result := CustomMessage('ConflictingShortcutOptions');
    Log(Result);
    Exit;
  end;

  if not GuardInstall('Check') or not ReadUpdateOwner(UpdateOwner) or
    not RunSetupUpgrade('--inspect-upgrade', UpdateOwner, State) or
    ((State <> 'managed') and (State <> 'ordinary')) then begin
    Result := CustomMessage('ExistingInstallUnverified');
    Exit;
  end;
  ManagedUpdate := State = 'managed';
  if ManagedUpdate and ((CurrentSID <> UpdateOwner) or not ProbeOriginalUser(UpdateOwner) or
    not PawnIOPresent) then begin
    Result := CustomMessage('ManagedUpdateAccount');
    Exit;
  end;
  { Resolve required runtimes before stopping the existing resident.
    Light can reject missing network access before installing the local VC runtime. }
  if not WebViewReady then begin
    if not InstallPrerequisite('{#WebViewInstaller}', '/silent /install', Code) then
      Result := CustomMessage('WebViewStartFailed')
    else if (Code = 3010) or (Code = 1641) then RebootRequired := True
    else if (Code <> 0) and (Code <> 1638) then
      Result := CustomMessage('WebViewInstallFailed')
    else if not WebViewReady then
      Result := CustomMessage('WebViewUnverified');
    if Result <> '' then begin
#ifdef DownloadWebView
      Result := Result + #13#10#13#10 +
        CustomMessage('WebViewOfflineAdvice');
#endif
      Exit;
    end;
  end;
  if not VcRuntimeReady then begin
    if not InstallPrerequisite('vc_redist.x64.exe', '/install /quiet /norestart', Code) then
      Result := CustomMessage('VcStartFailed')
    else if (Code = 3010) or (Code = 1641) then begin
      RebootRequired := True;
    end
    else if (Code <> 0) and (Code <> 1638) then
      Result := CustomMessage('VcInstallFailed')
    else if not VcRuntimeReady then
      Result := CustomMessage('VcVersionUnverified');
    if Result <> '' then Exit;
  end;
#endif
  if not GuardInstall('Stop') then begin
    Result := ExpandConstant('{cm:SetupCloseFailed}');
    Exit;
  end;
#ifndef LifecycleTest
#ifdef IncludePawnIO
  if WizardIsTaskSelected('pawnio') and not PawnIOPresent then begin
    if not InstallPrerequisite('PawnIO_setup.exe', '-install -silent', Code) then
      Result := 'Could not start the selected PawnIO installer.'
    else if (Code = 3010) or (Code = 1641) then RebootRequired := True
    else if ((Code <> 0) and (Code <> 183)) or not PawnIOPresent then
      Result := 'The selected PawnIO driver could not be installed.';
    if Result <> '' then begin
      Log(Result + ' Prismestra will continue with independent outputs.');
      PawnIODeferred := True;
      Result := '';
    end;
  end;
#endif
#endif
  if (Result = '') and not GuardInstall('Prepare') then
    Result := CustomMessage('InstallDirectoryFailed');
#ifndef LifecycleTest
  if (Result = '') and not RunSetupUpgrade('--begin-upgrade', UpdateOwner, State) then
    Result := CustomMessage('UpdatePreparationFailed');
#endif
end;

#ifndef LifecycleTest
function UnfinishedUpdateMessage: String;
begin
  Result := CustomMessage('UpdateUnfinished');
end;

function GetCustomSetupExitCode: Integer;
begin
  Result := 0;
  { Inno checks NeedRestart before ssPostInstall. Report prerequisite
    restarts only after the protected update has actually finished. }
  if not UpdateFinalized then Result := 9
  else if RebootRequired then Result := StrToIntDef(ExpandConstant('{param:RESTARTEXITCODE|3010}'), 3010);
end;

function OfferLaunch: Boolean;
begin
  Result := not WizardSilent and UpdateFinalized and not RebootRequired and
    (SetupOriginalSID <> '') and GuardInstall('Check');
end;

procedure CurPageChanged(CurPageID: Integer);
var
  Message: String;
begin
  if CurPageID = wpSelectTasks then begin
    { Remembered task selections can leave all three startup options clear. }
    if StartupUpdate and not WizardIsTaskSelected('autostart') and
      not WizardIsTaskSelected('disableautostart') and
      not WizardIsTaskSelected('preservestartup') then
      WizardSelectTasks('preservestartup');
    if StartupUpdate then begin
      WizardForm.PageDescriptionLabel.Caption := CustomMessage('UpdatePageDescription');
      WizardForm.PageNameLabel.Caption := CustomMessage('UpdatePageTitle');
      WizardForm.NextButton.Caption := CustomMessage('UpdateButton');
      WizardForm.ActiveControl := WizardForm.NextButton;
    end else
      WizardForm.NextButton.Caption := SetupMessage(msgButtonInstall);
  end;
  if CurPageID <> wpFinished then Exit;
  if not UpdateFinalized then begin
    WizardForm.FinishedLabel.Caption := UnfinishedUpdateMessage;
    if WizardForm.NoRadio.Visible then WizardForm.NoRadio.Checked := True;
    Exit;
  end;
  Message := WizardForm.FinishedLabel.Caption;
  if RebootRequired then
    Message := CustomMessage('OpenAfterRestart')
  else if SetupOriginalSID = '' then
    Message := CustomMessage('OpenFromUsualAccount');
  if RebootRequired or (SetupOriginalSID = '') then begin
    if FileExists(StartMenuShortcutPath) then
      Message := Message + ' ' + CustomMessage('OpenFromStartMenu')
    else
      Message := Message + ' ' +
        FmtMessage(CustomMessage('OpenFromInstallFolder'), [ExpandConstant('{app}\Prismestra.exe')]);
  end;
  if StartupPreferenceDeferred then
    Message := Message + #13#10#13#10 +
      CustomMessage('StartupPreferenceDeferred');
  if PawnIODeferred then
    Message := Message + #13#10#13#10 +
      CustomMessage('PawnIODeferred');
  WizardForm.FinishedLabel.Caption := Message;
end;
#endif

procedure CurStepChanged(Step: TSetupStep);
var
#ifdef LifecycleTest
  StartupReady: Boolean;
#else
  State: String;
#endif
begin
  if Step = ssPostInstall then begin
    if not GuardInstall('Check') then
      RaiseException(CustomMessage('InstalledAccessCheckFailed'));
#ifndef LifecycleTest
    if not RunSetupUpgrade('--finish-upgrade', UpdateOwner, State) then
      RaiseException(UnfinishedUpdateMessage);
    UpdateFinalized := True;
    if not ManagedUpdate then InstallPolicy;
    if StartupUpdate then RemoveSelectedShortcuts;
    SetupOriginalSID := OriginalStartupSID;
    ApplyStartupPreference(SetupOriginalSID);
#else
    if WizardIsTaskSelected('autostart') then begin
      StartupReady := RunOriginalInstalledCommand('--setup-enable-startup');
      if not StartupReady then
        Log('Could not enable sign-in startup for the original ordinary user.');
    end else begin
      StartupReady := RunOriginalInstalledCommand('--setup-disable-startup');
      if not StartupReady then
        Log('Could not check sign-in startup for the original ordinary user.');
    end;
#endif
  end;
#ifdef LifecycleTest
  if (Step = ssDone) and not WizardSilent and not RebootRequired and
    WizardIsTaskSelected('launch') and not RunOriginalInstalledCommand('--setup-launch-installed') then
    Log('Setup could not open Prismestra. Open Prismestra from the Start menu in your usual Windows account.');
#else
  if (Step = ssDone) and not WizardSilent and LegacyStartupPermissionsDeferred then
    SuppressibleMsgBox(
      ExpandConstant('{cm:LegacyStartupPermissionsDeferred}'),
      mbInformation, MB_OK, IDOK);
#endif
end;

#ifdef LifecycleTest
procedure RemoveLoadedRunEntries;
var
  Hives: TArrayOfString;
  I: Integer;
  Key, Command: String;
begin
  if not RegGetSubkeyNames(HKU, '', Hives) then
    RaiseException('Could not inspect loaded Windows user startup entries.');
  for I := 0 to GetArrayLength(Hives) - 1 do begin
    Key := Hives[I] + '\' + RunKey;
    if RegQueryStringValue(HKU, Key, '{#StartupValue}', Command) and
      (Command = '"' + InstallPath + '\Prismestra.exe" --installed --autostart') then begin
      if not RegDeleteValue(HKU, Key, '{#StartupValue}') then
        RaiseException('Could not remove an owned Prismestra sign-in entry from HKEY_USERS\' + Key + '.');
    end;
  end;
end;
#endif

procedure CurUninstallStepChanged(Step: TUninstallStep);
#ifndef LifecycleTest
var
  SID: String;
#endif
begin
  if Step <> usUninstall then Exit;
#ifndef LifecycleTest
  if FileExists(ExpandConstant('{commonappdata}\Prismestra\update-pending.json')) or
    DirExists(ExpandConstant('{commonappdata}\Prismestra\update-pending.json')) then
    RaiseException(CustomMessage('UninstallUpdatePending'));
  if not ReadUpdateOwner(SID) then
    RaiseException(CustomMessage('UninstallPolicyOwnerInvalid'));
  if SID <> '-' then begin
    if not RunManagedPolicy('--verify-uninstall', SID) then
      RaiseException(CustomMessage('UninstallPolicyUnverified'));
  end;
  if not RunInstalledPolicy('--verify-uninstall-app') then
    RaiseException(CustomMessage('UninstallAppUnverified'));
#endif
  if not GuardInstall('Stop') then
    RaiseException(ExpandConstant('{cm:UninstallCloseFailed}'));
#ifndef LifecycleTest
  if not RunInstalledPolicy('--startup-remove-all') then
    RaiseException(CustomMessage('UninstallStartupRemoveFailed'));
  { A logon may have started the resident after the first graceful stop. }
  if not GuardInstall('Stop') then
    RaiseException(CustomMessage('UninstallRestartedApp'));
  if SID <> '-' then begin
    if not RunManagedPolicy('--uninstall', SID) then
      RaiseException(CustomMessage('UninstallPolicyRemoveFailed'));
    if not RegDeleteValue(HKLM64, ProductKey, 'PolicySid') then
      RaiseException(CustomMessage('UninstallPolicyOwnerRemoveFailed'));
    RegDeleteKeyIfEmpty(HKLM64, ProductKey);
  end;
#else
  RemoveLoadedRunEntries;
#endif
end;
