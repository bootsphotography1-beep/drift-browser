; Inno Setup 6 script for floe on Windows.
; Build via scripts/release-windows.ps1 so version, arch, binary paths,
; WebView2Loader.dll (GNU only), and optional Azure Trusted Signing hook
; are passed consistently.

#ifndef AppVersion
  #define AppVersion "0.2.0"
#endif

#ifndef AppArch
  #define AppArch "x64"
#endif

#ifndef AppExe
  #define AppExe "..\..\target\release\floe.exe"
#endif

#ifndef OutputDir
  #define OutputDir "..\..\dist"
#endif

#ifndef OutputBaseFilename
  #define OutputBaseFilename "floe-" + AppVersion + "-windows-" + AppArch + "-setup"
#endif

#define AppName "floe"
#define AppPublisher "Fin Boots"
#define AppURL "https://github.com/bootsphotography1-beep/drift-browser"
#define AppExeName "floe.exe"

; Permanent AppId identifies floe across upgrades so Settings > Apps keeps
; a single entry and upgrades happen cleanly in place.
#define AppIdGuid "{{6D6F3D5E-8B37-4D87-9F11-4F7A4D2F0C1B}"

#if AppArch == "arm64"
  #define ArchAllowed "arm64"
  #define Arch64BitMode "arm64"
#else
  #define ArchAllowed "x64compatible"
  #define Arch64BitMode "x64compatible"
#endif

[Setup]
AppId={#AppIdGuid}
AppName={#AppName}
AppVersion={#AppVersion}
AppVerName={#AppName} {#AppVersion}
AppPublisher={#AppPublisher}
AppPublisherURL={#AppURL}
AppSupportURL={#AppURL}
AppUpdatesURL={#AppURL}
DefaultDirName={autopf}\{#AppName}
DefaultGroupName={#AppName}
AllowNoIcons=yes
LicenseFile=..\..\LICENSE
OutputDir={#OutputDir}
OutputBaseFilename={#OutputBaseFilename}
SetupIconFile=..\..\assets\icons\floe.ico
UninstallDisplayIcon={app}\{#AppExeName}
UninstallDisplayName={#AppName}
Compression=lzma2/max
SolidCompression=yes
; The classic wizard has a picture of its own on the first and the last page.
WizardStyle=classic
DisableWelcomePage=no
DisableDirPage=no
DisableProgramGroupPage=no

; The brush of the first-run tour, painted by tools/ink.py. Setup takes the
; picture that fits the scale of the screen.
WizardImageFile=assets\wizard-large.bmp,assets\wizard-large-125.bmp,assets\wizard-large-150.bmp,assets\wizard-large-200.bmp
WizardSmallImageFile=assets\wizard-small.bmp,assets\wizard-small-125.bmp,assets\wizard-small-150.bmp,assets\wizard-small-200.bmp

; Per-user install by default (no admin required), with a dialog option to
; install for all users when the user chooses to elevate.
PrivilegesRequired=lowest
PrivilegesRequiredOverridesAllowed=dialog

ArchitecturesAllowed={#ArchAllowed}
ArchitecturesInstallIn64BitMode={#Arch64BitMode}

; Ask to close running floe instances before upgrading or uninstalling.
CloseApplications=yes
RestartApplications=yes

; PE version metadata on the setup executable.
VersionInfoVersion={#AppVersion}.0
VersionInfoCompany={#AppPublisher}
#ifdef SourceRevision
VersionInfoDescription={#AppName} Setup ({#AppArch}, {#SourceRevision})
#else
VersionInfoDescription={#AppName} Setup
#endif
VersionInfoProductName={#AppName}
VersionInfoProductVersion={#AppVersion}

; Optional signing hook driven by scripts/release-windows.ps1.
#ifdef SignToolCmd
  SignTool=floe
  SignedUninstaller=yes
#endif

[Languages]
Name: "english"; MessagesFile: "compiler:Default.isl"

[Tasks]
Name: "desktopicon"; Description: "{cm:CreateDesktopIcon}"; GroupDescription: "{cm:AdditionalIcons}"; Flags: unchecked

[Files]
Source: "{#AppExe}"; DestDir: "{app}"; Flags: ignoreversion
#ifdef LoaderDll
  Source: "{#LoaderDll}"; DestDir: "{app}"; Flags: ignoreversion
#endif
Source: "..\..\LICENSE"; DestDir: "{app}"; Flags: ignoreversion
Source: "..\..\THIRD-PARTY-NOTICES.md"; DestDir: "{app}"; Flags: ignoreversion

[Icons]
Name: "{group}\{#AppName}"; Filename: "{app}\{#AppExeName}"
Name: "{autodesktop}\{#AppName}"; Filename: "{app}\{#AppExeName}"; Tasks: desktopicon

; The first start opens the tour.
[Run]
Filename: "{app}\{#AppExeName}"; Description: "Open {#AppName}"; Flags: nowait postinstall skipifsilent

[Code]
const
  WebView2ClientKey = 'Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}';
  WebView2BootstrapperUrl = 'https://go.microsoft.com/fwlink/p/?LinkId=2124703';
  WebView2DownloadPageUrl = 'https://developer.microsoft.com/en-us/microsoft-edge/webview2/';
  WebView2BootstrapperName = 'MicrosoftEdgeWebview2Setup.exe';

function HasFlag(const FlagName: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
  begin
    if CompareText(ParamStr(I), FlagName) = 0 then
    begin
      Result := True;
      Exit;
    end;
  end;
end;

function HasValidWebView2Version(const RootKey: Integer; const SubKey: String): Boolean;
var
  Version: String;
begin
  Result := False;
  if RegQueryStringValue(RootKey, SubKey, 'pv', Version) then
  begin
    Version := Trim(Version);
    if (Version <> '') and (Version <> '0.0.0.0') then
      Result := True;
  end;
end;

function IsWebView2Installed(): Boolean;
begin
  Result :=
    HasValidWebView2Version(HKLM32, 'SOFTWARE\' + WebView2ClientKey) or
    HasValidWebView2Version(HKLM64, 'SOFTWARE\' + WebView2ClientKey) or
    HasValidWebView2Version(HKCU, 'Software\' + WebView2ClientKey);
end;

function InstallWebView2Bootstrapper(var ErrorMessage: String): Boolean;
var
  BootstrapperPath: String;
  ResultCode: Integer;
begin
  Result := False;
  ErrorMessage := '';
  try
    DownloadTemporaryFile(WebView2BootstrapperUrl, WebView2BootstrapperName, '', nil);
  except
    ErrorMessage := 'Could not download the Microsoft Edge WebView2 Runtime bootstrapper.' + #13#10 +
      'Details: ' + GetExceptionMessage + #13#10#13#10 +
      'You can install it manually later from:' + #13#10 + WebView2DownloadPageUrl;
    Exit;
  end;

  BootstrapperPath := ExpandConstant('{tmp}\' + WebView2BootstrapperName);
  if not FileExists(BootstrapperPath) then
  begin
    ErrorMessage := 'The downloaded WebView2 bootstrapper could not be found.';
    Exit;
  end;

  if not Exec(BootstrapperPath, '/install', '', SW_SHOW, ewWaitUntilTerminated, ResultCode) then
  begin
    ErrorMessage := 'Could not launch the Microsoft Edge WebView2 Runtime bootstrapper (error ' +
      IntToStr(ResultCode) + ').';
    Exit;
  end;

  if (ResultCode <> 0) or (not IsWebView2Installed()) then
  begin
    ErrorMessage := 'The WebView2 Runtime installer exited with code ' + IntToStr(ResultCode) +
      ', or the runtime was not detected afterwards.' + #13#10#13#10 +
      'You can install it manually from:' + #13#10 + WebView2DownloadPageUrl;
    Exit;
  end;

  Result := True;
end;

function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Choice: Integer;
  ErrorMessage: String;
begin
  Result := '';

  if HasFlag('/SKIPWEBVIEW2CHECK') then
    Exit;

  if HasFlag('/FORCEWEBVIEW2PROMPT') or (not IsWebView2Installed()) then
  begin
    if WizardSilent then
    begin
      if not IsWebView2Installed() then
        Result := 'Microsoft Edge WebView2 Runtime is not installed. Install it from ' +
          WebView2DownloadPageUrl + ' and run Setup again.';
      Exit;
    end;

    Choice := MsgBox(
      'floe requires the Microsoft Edge WebView2 Runtime (Evergreen) to display web pages, and it was not detected on this PC.' + #13#10#13#10 +
      'Would you like Setup to download and install the WebView2 Runtime from Microsoft now?' + #13#10#13#10 +
      'Yes: Download and install WebView2 Runtime now' + #13#10 +
      'No: Continue installing floe without WebView2 (you will need to install it before launching floe)',
      mbConfirmation, MB_YESNOCANCEL);

    if Choice = IDCANCEL then
    begin
      Result := 'Setup was cancelled because Microsoft Edge WebView2 Runtime is not installed.';
      Exit;
    end;

    if Choice = IDYES then
    begin
      if HasFlag('/FORCEWEBVIEW2PROMPT') then
      begin
        MsgBox('Test flag /FORCEWEBVIEW2PROMPT active: skipping actual bootstrapper download.', mbInformation, MB_OK);
        Exit;
      end;

      if not InstallWebView2Bootstrapper(ErrorMessage) then
      begin
        if MsgBox(ErrorMessage + #13#10#13#10 + 'Continue installing floe anyway?',
          mbError, MB_YESNO or MB_DEFBUTTON2) = IDNO then
        begin
          Result := 'Microsoft Edge WebView2 Runtime installation did not complete.';
          Exit;
        end;
      end;
    end;
  end;
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
var
  LocalDataDir: String;
  RoamingDataDir: String;
  HasLocal: Boolean;
  HasRoaming: Boolean;
  PromptText: String;
begin
  if CurUninstallStep <> usPostUninstall then
    Exit;

  // Never delete profile data during silent uninstalls.
  if UninstallSilent then
    Exit;

  LocalDataDir := ExpandConstant('{localappdata}\floe');
  RoamingDataDir := ExpandConstant('{userappdata}\floe');
  HasLocal := DirExists(LocalDataDir);
  HasRoaming := DirExists(RoamingDataDir);

  if (not HasLocal) and (not HasRoaming) then
    Exit;

  PromptText := 'Do you also want to delete your floe browsing data?' + #13#10#13#10;
  if HasLocal then
    PromptText := PromptText + '  ' + LocalDataDir + #13#10;
  if HasRoaming then
    PromptText := PromptText + '  ' + RoamingDataDir + #13#10;
  PromptText := PromptText + #13#10 +
    'This includes saved tabs, history, settings, cookies, and site cache.' + #13#10 +
    'Choose No (default) to keep your data if you reinstall or upgrade floe later.' + #13#10#13#10 +
    'Windows Credential Manager entries (your profile encryption key and saved passwords) are never removed by this uninstaller.';

  // MB_DEFBUTTON2 makes "No" (keep user data) the default action.
  if MsgBox(PromptText, mbConfirmation, MB_YESNO or MB_DEFBUTTON2) = IDYES then
  begin
    if HasLocal then
      DelTree(LocalDataDir, True, True, True);
    if HasRoaming then
      DelTree(RoamingDataDir, True, True, True);
  end;
end;
