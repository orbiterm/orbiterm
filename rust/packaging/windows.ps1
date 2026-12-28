<#
.SYNOPSIS
  Builds Orbiterm for Windows (x64, MSVC) from the Rust build and makes its installer, as ../windows builds the Electron one.
  Nothing is published, signed, installed or started.

.DESCRIPTION
  packaging\windows.ps1                 the trial: "Orbiterm Rust", installed in its own folder with its own shortcuts and uninstall
                                        entry, so it stands beside the installed Orbiterm
  packaging\windows.ps1 -Release        the real one: "Orbiterm", the installed app's folder, shortcut names and uninstall entry
                                        (its Inno AppId is the GUID electron-builder made from com.atalaykarahan.atalay-terminal),
                                        built with ORBITERM_RELEASE=1, which turns the trial limits off (crates/orbiterm/src/lib.rs TRIAL)
  -Out <dir>                            where it goes (default: target\bundle)
  -NoInstaller                          stop after the staged folder (stage\orbiterm.exe and what runs beside it)
  -FetchRtk                             run ..\windows\scripts\fetch-rtk.js first (needs node and the network); else the rtk that is
                                        in ..\windows\vendor\rtk is used, and none means the token saver is off
  -Build <n>                            the build number in the file version's last part (default 0)

  The installer is made with Inno Setup 6 (ISCC.exe, found on PATH, in %LOCALAPPDATA%\Programs\Inno Setup 6 or Program Files):
  installing needs no administrator rights (per user, [Setup] PrivilegesRequired=lowest). MSVC build tools, rustup's
  x86_64-pc-windows-msvc target and python3 (for the notices; packaging\LICENSES.md is used when it is there) are the other needs.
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
  $Name = 'Orbiterm'; $Folder = 'Orbiterm'
  # electron-builder's appGuid for com.atalaykarahan.atalay-terminal (UUID v5 of the appId): the same uninstall entry, so the
  # installer takes the Electron app's place and an update keeps its shortcuts.
  $AppId = '115b33fd-756a-581f-8ae6-5c47193df066'
  $env:ORBITERM_RELEASE = '1'
} else {
  $Name = 'Orbiterm Rust'; $Folder = 'Orbiterm Rust'
  $AppId = 'a17f7b3e-cf09-488d-af1c-2d46f018544f'
  Remove-Item Env:ORBITERM_RELEASE -ErrorAction SilentlyContinue
}
if (-not $Out) { $Out = Join-Path ($(if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'target' })) 'bundle' }
$Stage = Join-Path $Out 'stage'

Write-Host "windows.ps1: building $Name $Version ($Target)"
cargo build --release --locked -p orbiterm --target $Target
if ($LASTEXITCODE -ne 0) { throw 'the build failed' }
$TargetDir = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $Root 'target' }
$Exe = Join-Path $TargetDir "$Target\release\orbiterm.exe"

if (Test-Path $Stage) { Remove-Item $Stage -Recurse -Force }
New-Item -ItemType Directory -Force -Path $Stage, (Join-Path $Stage 'resources') | Out-Null
Copy-Item $Exe (Join-Path $Stage 'orbiterm.exe')

# WebView2's loader: wry loads it by name, so it sits beside the program. (The session host runs from a copy of the program that
# takes the DLLs beside it along: src\host\windows.rs placed_exe.)
$meta = cargo metadata --format-version 1 --locked --offline --filter-platform $Target | ConvertFrom-Json
$sys = $meta.packages | Where-Object { $_.name -eq 'webview2-com-sys' } | Select-Object -First 1
if ($sys) {
  Copy-Item (Join-Path (Split-Path -Parent $sys.manifest_path) 'x64\WebView2Loader.dll') $Stage
} else { Write-Warning 'webview2-com-sys is not in the build: no WebView2Loader.dll to carry' }

# What the program looks up (crates/orbiterm/src/joins.rs resource(): resources\<name>; orbiterm-web: web\ beside the program).
# Without Viktoria's files, which the app downloads, and the attack video, as the Electron app leaves them out.
$web = Join-Path $Repo 'mac\Resources\web'
robocopy $web (Join-Path $Stage 'web') /E /XD vrm live2d /XF show.webm video.js .DS_Store /NFL /NDL /NJH /NJS /NP | Out-Null
if ($LASTEXITCODE -ge 8) { throw 'copying the pages failed' }
# robocopy's /XD would also skip other folders named vrm or live2d; the two it means are under mascot only.
Copy-Item (Join-Path $Repo 'mac\Resources\caveman') (Join-Path $Stage 'resources\caveman') -Recurse
$Rtk = Join-Path $Repo 'windows\vendor\rtk'
if ($FetchRtk) { node (Join-Path $Repo 'windows\scripts\fetch-rtk.js'); if ($LASTEXITCODE -ne 0) { throw 'fetch-rtk failed' } }
if (Test-Path (Join-Path $Rtk 'rtk.exe')) {
  Copy-Item (Join-Path $Rtk 'rtk.exe') (Join-Path $Stage 'resources\rtk.exe')
  if (Test-Path (Join-Path $Rtk 'LICENSE')) { Copy-Item (Join-Path $Rtk 'LICENSE') (Join-Path $Stage 'resources\rtk-LICENSE') }
} else { Write-Warning "no rtk in $Rtk (-FetchRtk gets it): the token saver is off" }

# The notices.
$lic = Join-Path $PSScriptRoot 'LICENSES.md'
if (-not (Test-Path $lic) -or ((Get-Item (Join-Path $Root 'Cargo.lock')).LastWriteTime -gt (Get-Item $lic).LastWriteTime)) {
  $py = Get-Command python3, python, py -ErrorAction SilentlyContinue | Select-Object -First 1
  if ($py) { & $py.Source -I (Join-Path $PSScriptRoot 'licenses.py') } else { Write-Warning 'no python: packaging\LICENSES.md is used as it is' }
}
Copy-Item $lic (Join-Path $Stage 'LICENSES.md')
Write-Host ('windows.ps1: staged {0} ({1:N1} MB program)' -f $Stage, ((Get-Item $Exe).Length / 1MB))
if ($NoInstaller) { return }

# The installer: one click, per user (no administrator rights), the program in %LOCALAPPDATA%\Programs\<name>, shortcuts on the
# desktop and in the Start menu, an uninstall entry (Settings, Apps). Uninstalling also ends this build's session host and removes
# its copy of the program (it runs from outside the app's folder, so that an update leaves it and its terminals running).
$iscc = (Get-Command ISCC.exe -ErrorAction SilentlyContinue).Source
if (-not $iscc) {
  $iscc = @("$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe", "${env:ProgramFiles(x86)}\Inno Setup 6\ISCC.exe", "$env:ProgramFiles\Inno Setup 6\ISCC.exe") | Where-Object { Test-Path $_ } | Select-Object -First 1
}
if (-not $iscc) { throw 'Inno Setup 6 (ISCC.exe) is needed for the installer: https://jrsoftware.org/isdl.php (or -NoInstaller)' }
$ico = Join-Path $PSScriptRoot 'orbiterm.ico'
$setup = "Orbiterm-Rust-Setup-$Version" + $(if ($Release) { '' } else { '-trial' })
# (Inno: "" is a quote inside a quoted value, {{ a brace.)
$stopArgs = '-NoProfile -WindowStyle Hidden -Command ""Get-Process orbiterm -ErrorAction SilentlyContinue | Where-Object {{ $_.Path -like ''*\orbiterm-rust-host\*'' } | Stop-Process -Force""'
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
PrivilegesRequired=lowest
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
CloseApplications=yes
RestartApplications=no
WizardStyle=modern

[Files]
Source: "$Stage\*"; DestDir: "{app}"; Flags: recursesubdirs createallsubdirs ignoreversion

[Icons]
Name: "{autoprograms}\$Name"; Filename: "{app}\orbiterm.exe"
Name: "{autodesktop}\$Name"; Filename: "{app}\orbiterm.exe"

[Run]
Filename: "{app}\orbiterm.exe"; Description: "Start $Name"; Flags: nowait skipifsilent runasoriginaluser

[UninstallRun]
Filename: "powershell.exe"; Parameters: "$stopArgs"; Flags: runhidden; RunOnceId: "StopHost"

[UninstallDelete]
Type: filesandordirs; Name: "{localappdata}\orbiterm-rust-host"
"@
$issFile = Join-Path $Out "orbiterm.iss"
Set-Content -Path $issFile -Value $iss -Encoding UTF8
& $iscc /Qp $issFile
if ($LASTEXITCODE -ne 0) { throw 'Inno Setup failed' }
$installer = Join-Path $Out "$setup.exe"
Write-Host ('windows.ps1: {0} ({1:N1} MB)' -f $installer, ((Get-Item $installer).Length / 1MB))
