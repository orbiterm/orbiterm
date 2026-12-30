<#
.SYNOPSIS
  Builds Orbiterm for Windows (x64, MSVC) from the Rust build and makes its installer, as ../windows builds the Electron one.
  Nothing is published, signed, installed or started.

.DESCRIPTION
  packaging\windows.ps1                 the trial: "Orbiterm Rust", installed in its own folder with its own shortcuts and uninstall
                                        entry, so it stands beside the installed Orbiterm. It talks to the staging API, as
                                        ..\windows\scripts\staging.js, with the same keys: ~\.atalay-terminal\client-key-windows-staging
                                        and staging-access-key
  packaging\windows.ps1 -Release        the real one: "Orbiterm". Its installer takes the Electron app out first, with that app's own
                                        uninstaller, and goes in the same folder under the same shortcut names. Built with
                                        ORBITERM_RELEASE=1, which turns the trial limits off (crates/orbiterm/src/lib.rs TRIAL), and with
                                        the key a release signs its API calls with: ORBITERM_CLIENT_KEY_FILE, or
                                        ~\.atalay-terminal\client-key-windows, where ..\windows\scripts\release.js keeps it
  -Out <dir>                            where it goes (default: target\bundle)
  -NoInstaller                          stop after the staged folder (stage\orbiterm.exe and what runs beside it)
  -FetchRtk                             run ..\windows\scripts\fetch-rtk.js first (needs node and the network); else the rtk that is
                                        in ..\windows\vendor\rtk is used, and none means the token saver is off
  -Build <n>                            the build number in the file version's last part (default 0)

  The installer is made with Inno Setup 6.3 or newer (ISCC.exe, found on PATH, in %LOCALAPPDATA%\Programs\Inno Setup 6 or Program Files):
  installing needs no administrator rights (per user, [Setup] PrivilegesRequired=lowest). MSVC build tools, rustup's
  x86_64-pc-windows-msvc target, zig 0.16 (ZIG, for Ghostty's VT) and python3 (for the notices; packaging\LICENSES.md is used when it
  is there) are the other needs.
  Run it on Windows, from the rust folder or anywhere.
#>
param(
  [switch]$Release,
  [string]$Out,
  [switch]$NoInstaller,
  [switch]$FetchRtk,
  [int]$Build = 0
)
$ErrorActionPreference = 'Stop'
$Root = Split-Path -Parent $PSScriptRoot
$Repo = Split-Path -Parent $Root
Set-Location $Root
$Target = 'x86_64-pc-windows-msvc'

$Version = (Select-String -Path 'Cargo.toml' -Pattern '^version = "(.*)"' | Select-Object -First 1).Matches[0].Groups[1].Value
if ($Release) {
  # The folder is the Electron app's (electron-builder names it after the package): a taskbar pin made for that app goes on opening
  # this one, whose program has the same name but for its capital.
  $Name = 'Orbiterm'; $Folder = 'atalay-terminal'; $HostFolder = 'orbiterm-host'
  $AppId = '115b33fd-756a-581f-8ae6-5c47193df066'
  # What electron-builder's installer called itself in the registry: the UUID v5 of com.atalaykarahan.atalay-terminal, bare. Inno's own
  # entry is "{AppId}_is1", so the two are never the same one, and the old app has to be taken out ([Code] PrepareToInstall).
  $OldApp = '115b33fd-756a-581f-8ae6-5c47193df066'
  $Aumid = 'com.atalaykarahan.atalay-terminal'
  $env:ORBITERM_RELEASE = '1'
  # A release never holds the staging API's key.
  Remove-Item Env:ORBITERM_ACCESS_KEY_FILE -ErrorAction SilentlyContinue
  $Features = @()
  if (-not $env:ORBITERM_CLIENT_KEY_FILE) { $env:ORBITERM_CLIENT_KEY_FILE = Join-Path $HOME '.atalay-terminal\client-key-windows' }
  if (-not (Test-Path $env:ORBITERM_CLIENT_KEY_FILE)) { throw "no API key ($env:ORBITERM_CLIENT_KEY_FILE): a build without it can't reach the API, so it is no release" }
} else {
  $Name = 'Orbiterm Rust'; $Folder = 'Orbiterm Rust'; $HostFolder = 'orbiterm-rust-host'
  $AppId = 'a17f7b3e-cf09-488d-af1c-2d46f018544f'
  $OldApp = ''
  $Aumid = 'com.atalay.orbiterm-rust'
  Remove-Item Env:ORBITERM_RELEASE -ErrorAction SilentlyContinue
  if (-not $env:ORBITERM_CLIENT_KEY_FILE) { $env:ORBITERM_CLIENT_KEY_FILE = Join-Path $HOME '.atalay-terminal\client-key-windows-staging' }
  if (-not $env:ORBITERM_ACCESS_KEY_FILE) { $env:ORBITERM_ACCESS_KEY_FILE = Join-Path $HOME '.atalay-terminal\staging-access-key' }
  foreach ($key in $env:ORBITERM_CLIENT_KEY_FILE, $env:ORBITERM_ACCESS_KEY_FILE) {
    if (-not (Test-Path $key)) { throw "$key is missing: the staging API answers only with its keys, and the trial would have no account, friends or leaderboard" }
  }
  $Features = @('--features', 'orbiterm-cloud/staging')
}
if (-not $Out) { $Out = Join-Path ($(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'target' })) 'bundle' }
# Whole: .NET takes a relative path from the process' folder, not from this one.
$Out = [IO.Path]::GetFullPath([IO.Path]::Combine($Root, $Out))
$Stage = Join-Path $Out 'stage'
# These would take the place of .cargo\config.toml's, which put the C runtime into the program.
Remove-Item Env:RUSTFLAGS, Env:CARGO_ENCODED_RUSTFLAGS -ErrorAction SilentlyContinue
# The shader compiler of the newest Windows SDK: GPUI's build can't choose between two on PATH.
if (-not $env:GPUI_FXC_PATH) {
  $fxc = Get-ChildItem "${env:ProgramFiles(x86)}\Windows Kits\10\bin\10.*\x64\fxc.exe" -ErrorAction SilentlyContinue | Sort-Object { [version]$_.Directory.Parent.Name } | Select-Object -Last 1
  if ($fxc) { $env:GPUI_FXC_PATH = $fxc.FullName }
}

Write-Host "windows.ps1: building $Name $Version ($Target)"
cargo build --release -p orbiterm @Features --target $Target
if ($LASTEXITCODE -ne 0) { throw 'the build failed' }
$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'target' }
$Exe = Join-Path $TargetDir "$Target\release\orbiterm.exe"

if (Test-Path $Stage) { Remove-Item $Stage -Recurse -Force }
New-Item -ItemType Directory -Force -Path $Stage, (Join-Path $Stage 'resources') | Out-Null
Copy-Item $Exe (Join-Path $Stage 'orbiterm.exe')

# (WebView2's loader is inside the program: an MSVC build links it in.)

# What the program looks up (crates/orbiterm/src/joins.rs resource(): resources\<name>; the Orbited page: web\ beside the program, only the files in orbiterm-ui-profile story.rs FILES).
# Nothing of Viktoria's files or the attack video.
$web = Join-Path $Repo 'mac\Resources\web'
foreach ($f in 'wrapped.js','wrapped.css','orbited-music.js','themes\fonts\Geist-Variable.woff2','themes\fonts\GeistMono-SemiBold.woff2') {
  $to = Join-Path (Join-Path $Stage 'web') $f
  New-Item -ItemType Directory -Force (Split-Path $to) | Out-Null
  Copy-Item (Join-Path $web $f) $to
}
Copy-Item (Join-Path $Repo 'mac\Resources\caveman') (Join-Path $Stage 'resources\caveman') -Recurse
$Rtk = Join-Path $Repo 'windows\vendor\rtk'
if ($FetchRtk) { node (Join-Path $Repo 'windows\scripts\fetch-rtk.js'); if ($LASTEXITCODE -ne 0) { throw 'fetch-rtk failed' } }
if (Test-Path (Join-Path $Rtk 'rtk.exe')) {
  Copy-Item (Join-Path $Rtk 'rtk.exe') (Join-Path $Stage 'resources\rtk.exe')
  if (Test-Path (Join-Path $Rtk 'LICENSE')) { Copy-Item (Join-Path $Rtk 'LICENSE') (Join-Path $Stage 'resources\rtk-LICENSE') }
} elseif ($Release) { throw "no rtk in $Rtk (-FetchRtk gets it): the token saver would be missing for everyone" }
else { Write-Warning "no rtk in $Rtk (-FetchRtk gets it): the token saver is off" }

# The notices.
$lic = Join-Path $PSScriptRoot 'LICENSES.md'
if (-not (Test-Path $lic) -or ((Get-Item (Join-Path $Root 'Cargo.lock')).LastWriteTime -gt (Get-Item $lic).LastWriteTime)) {
  $py = Get-Command python3, python, py -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($py) { & $py.Source -I (Join-Path $PSScriptRoot 'licenses.py') } else { Write-Warning 'no python: packaging\LICENSES.md is used as it is' }
}
Copy-Item $lic (Join-Path $Stage 'LICENSES.md')
Write-Host ('windows.ps1: staged {0} ({1:N1} MB program)' -f $Stage, ((Get-Item $Exe).Length / 1MB))
if ($NoInstaller) { return }

# The installer: one click, per user (no administrator rights), the program in %LOCALAPPDATA%\Programs\<folder>, shortcuts on the
# desktop and in the Start menu, an uninstall entry (Settings, Apps). An update leaves the session host and its terminals running (it
# runs from outside the app's folder); uninstalling ends it and removes its copy of the program.
$iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
if (-not $iscc) {
  $iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $iscc) { throw 'Inno Setup 6.3 or newer (ISCC.exe) is needed for the installer: https://jrsoftware.org/isdl.php (or -NoInstaller)' }
$ico = Join-Path $PSScriptRoot 'orbiterm.ico'
$setup = $(if ($Release) { "Orbiterm-Setup-$Version" } else { "Orbiterm-Rust-Setup-$Version" })
# (Inno: {{ is a brace. The [Code] part is filled in below, as PowerShell would take its $ and quotes for its own.)
$iss = @"
[Setup]
AppId={{$AppId}
AppName=$Name
AppVersion=$Version
AppVerName=$Name $Version
AppPublisher=Atalay Karahan
DefaultDirName={localappdata}\Programs\$Folder
DefaultGroupName=$Name
DisableProgramGroupPage=yes
DisableDirPage=yes
DisableReadyPage=yes
DisableWelcomePage=yes
DisableFinishedPage=yes
ShowLanguageDialog=no
PrivilegesRequired=lowest
MinVersion=10.0.17763
ArchitecturesAllowed=x64compatible
ArchitecturesInstallIn64BitMode=x64compatible
Compression=lzma2/max
SolidCompression=yes
SetupIconFile=$ico
UninstallDisplayIcon={app}\orbiterm.exe
UninstallDisplayName=$Name
OutputDir=$Out
OutputBaseFilename=$setup
VersionInfoVersion=$Version.$Build
VersionInfoProductName=$Name
VersionInfoDescription=$Name setup
; What still runs from the app's folder is ended, as the Electron app's installer does. The session host isn't in there.
CloseApplications=force
RestartApplications=no
WizardStyle=modern

[Languages]
Name: "en"; MessagesFile: "compiler:Default.isl"
Name: "tr"; MessagesFile: "compiler:Languages\Turkish.isl"

[Files]
; The program first: when it is in use nothing is installed, and the app that is there stays whole.
Source: "$Stage\orbiterm.exe"; DestDir: "{app}"; Flags: ignoreversion
Source: "$Stage\*"; Excludes: "\orbiterm.exe"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion; BeforeInstall: ClearOld

[Icons]
Name: "{autoprograms}\$Name"; Filename: "{app}\orbiterm.exe"; AppUserModelID: "$Aumid"
Name: "{autodesktop}\$Name"; Filename: "{app}\orbiterm.exe"; AppUserModelID: "$Aumid"; Check: WantDesktop

[Run]
Filename: "{app}\orbiterm.exe"; Flags: nowait runasoriginaluser; Check: WantStart

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\$HostFolder"
; The last setup that was downloaded.
Type: filesandordirs; Name: "{localappdata}\orbiterm-updater"

"@
$code = @'
[Code]
const
  OldApp = '%OLDAPP%';
  Uninstalls = 'Software\Microsoft\Windows\CurrentVersion\Uninstall\';

var
  Existed, Cleared: Boolean;

function Given(Switch: String): Boolean;
var
  I: Integer;
begin
  Result := False;
  for I := 1 to ParamCount do
    if CompareText(ParamStr(I), Switch) = 0 then
      Result := True;
end;

{ Ends the programs of that name that run from inside Dir, and waits until they are gone. }
procedure EndPrograms(Name, Dir: String);
var
  Code: Integer;
begin
  StringChangeEx(Dir, '''', '''''', True);
  Exec(ExpandConstant('{sys}\WindowsPowerShell\v1.0\powershell.exe'),
    '-NoProfile -NonInteractive -ExecutionPolicy Bypass -Command "$p = @(Get-Process ' + Name + ' -ErrorAction SilentlyContinue | ' +
    'Where-Object { $_.Path -and $_.Path.StartsWith(''' + Dir + '\'', ''OrdinalIgnoreCase'') }); ' +
    'if ($p) { $p | Stop-Process -Force -ErrorAction SilentlyContinue; $p | Wait-Process -Timeout 5 -ErrorAction SilentlyContinue }"',
    '', SW_HIDE, ewWaitUntilTerminated, Code);
end;

{ Pages and programs an older version had and this one has not. Called before each file: once is enough. }
procedure ClearOld;
begin
  if not Cleared then
  begin
    Cleared := True;
    DelTree(ExpandConstant('{app}\web'), True, True, True);
    DelTree(ExpandConstant('{app}\resources'), True, True, True);
    { The installers the Electron app had downloaded. The one that runs from there stays, until the next update. }
    if OldApp <> '' then
      DelTree(ExpandConstant('{localappdata}\atalay-terminal-updater'), True, True, True);
  end;
end;

{ Inno's own Exec and ShellExec refuse to start the setup itself. }
function ShellExecute(Window: HWND; Verb, FileName, Args, Dir: String; Show: Integer): THandle;
  external 'ShellExecuteW@shell32.dll stdcall';

{ The updaters, the Electron app's and this one's, start an installer the way electron-builder's wants it: --updated /S --force-run.
  /S is nothing to Inno, so it starts itself again with its own word for silent. }
function InitializeSetup: Boolean;
var
  Args: String;
begin
  Result := True;
  Existed := RegKeyExists(HKCU, Uninstalls + '{%APPID%}_is1') or ((OldApp <> '') and RegKeyExists(HKCU, Uninstalls + OldApp));
  if Given('/S') and not WizardSilent then
  begin
    Args := '/VERYSILENT /SUPPRESSMSGBOXES /NORESTART';
    if Given('--updated') then
      Args := Args + ' --updated';
    if Given('--force-run') then
      Args := Args + ' --force-run';
    { Up to 32 it is an error: then this one goes on, with its window. }
    Result := ShellExecute(0, 'open', ExpandConstant('{srcexe}'), Args, '', SW_SHOWNORMAL) <= 32;
  end;
end;

{ Inno shows its "ready" page when it would be the first, even with DisableReadyPage. The Electron app's installer asked for no click. }
procedure CurPageChanged(CurPageID: Integer);
begin
  if (CurPageID = wpReady) and not WizardSilent then
    { CN_COMMAND, as of a click on Install: the page isn't up yet, so it is posted. }
    PostMessage(WizardForm.NextButton.Handle, $BC00 + $0111, 0, 0);
end;

{ A desktop shortcut the user deleted stays deleted. }
function WantDesktop: Boolean;
begin
  Result := not Existed or FileExists(ExpandConstant('{autodesktop}\%NAME%.lnk'));
end;

{ A silent update that goes in as the app quits leaves it closed. }
function WantStart: Boolean;
begin
  Result := not WizardSilent or Given('--force-run');
end;

{ The Electron app goes with its own uninstaller, called as electron-builder's installer calls it for an update: the user's data, the
  shortcuts and the taskbar pin stay, and when one of its files is in use it puts everything back and says so. Then nothing is
  installed and the old app is whole. }
function PrepareToInstall(var NeedsRestart: Boolean): String;
var
  Uninstaller, Dir, Copied: String;
  Code, Attempt: Integer;
  Gone: Boolean;
begin
  Result := '';
  if (OldApp = '') or not RegQueryStringValue(HKCU, Uninstalls + OldApp, 'UninstallString', Uninstaller) then
    Exit;
  { "C:\...\Uninstall Orbiterm.exe" /currentuser }
  Delete(Uninstaller, 1, Pos('"', Uninstaller));
  Uninstaller := Copy(Uninstaller, 1, Pos('"', Uninstaller) - 1);
  if not RegQueryStringValue(HKCU, 'Software\' + OldApp, 'InstallLocation', Dir) then
    Dir := ExtractFileDir(Uninstaller);
  { It started this and is quitting: a moment to do it by itself. }
  if Given('--updated') then
    Sleep(1300);
  if FileExists(Uninstaller) then
  begin
    { From outside the folder it removes. _?= makes it do the work itself instead of in a copy nobody waits for; it is the last
      word, without quotes. }
    Copied := ExpandConstant('{tmp}\old-uninstaller.exe');
    Gone := False;
    if FileCopy(Uninstaller, Copied, False) then
      for Attempt := 1 to 5 do
        if not Gone then
        begin
          if Attempt > 1 then
            Sleep(1000);
          Gone := Exec(Copied, '/S /KEEP_APP_DATA /currentuser --keep-shortcuts --updated _?=' + Dir, '', SW_HIDE, ewWaitUntilTerminated, Code) and (Code = 0);
        end;
    if not Gone then
    begin
      Result := SetupMessage(msgErrorCloseApplications);
      Exit;
    end;
  end;
  { Its folder may have been deleted by hand: then only its entry is left. }
  RegDeleteKeyIncludingSubkeys(HKCU, Uninstalls + OldApp);
  RegDeleteKeyIncludingSubkeys(HKCU, 'Software\' + OldApp);
  { Its session host stays, with the terminals in it, as after an update of the Electron app: this app takes them over at its first
    start and ends it then (crates/orbiterm/src/legacy/windows.rs). }
end;

procedure CurUninstallStepChanged(CurUninstallStep: TUninstallStep);
begin
  if CurUninstallStep = usUninstall then
  begin
    EndPrograms('orbiterm', ExpandConstant('{app}'));
    EndPrograms('orbiterm', ExpandConstant('{localappdata}\%HOST%'));
    { The Electron app's host, when this one was never started after it, and the last installer it had downloaded. }
    if OldApp <> '' then
    begin
      DelTree(ExpandConstant('{localappdata}\atalay-terminal-updater'), True, True, True);
      EndPrograms('atalay-terminal-host-*', ExpandConstant('{localappdata}\atalay-terminal-host'));
      DelTree(ExpandConstant('{localappdata}\atalay-terminal-host'), True, True, True);
    end;
  end;
end;
'@
$code = $code.Replace('%OLDAPP%', $OldApp).Replace('%APPID%', $AppId).Replace('%NAME%', $Name).Replace('%HOST%', $HostFolder)
$issFile = Join-Path $Out 'orbiterm.iss'
# With the mark at its start: Inno reads a file without one in the PC's own code page.
[IO.File]::WriteAllText($issFile, $iss + $code, (New-Object Text.UTF8Encoding $true))
& $iscc /Qp $issFile
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup failed' }
$installer = Join-Path $Out "$setup.exe"
Write-Host ('windows.ps1: {0} ({1:N1} MB)' -f $installer, ((Get-Item $installer).Length / 1MB))
