# build.ps1 -Version 1.2.3 -Program <nexus.exe> -Out <folder>: writes Lazuli-Setup.exe and update.txt, the two files of a
# release (apps/nexus/src/update.rs reads them). Needs Inno Setup 6 and Visual Studio's C++ runtime files.
param([Parameter(Mandatory)][string]$Version, [Parameter(Mandatory)][string]$Program, [Parameter(Mandatory)][string]$Out)
$ErrorActionPreference = 'Stop'
if ($Version -notmatch '^\d+\.\d+\.\d+$') { throw "not a version like 1.2.3: $Version" }
# Installed for all users, or (as winget does without an administrator) for this one.
$places = (Join-Path ${env:ProgramFiles(x86)} 'Inno Setup 6\ISCC.exe'), (Join-Path $env:LOCALAPPDATA 'Programs\Inno Setup 6\ISCC.exe')
$iscc = $places | Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $iscc) { throw "Inno Setup 6 is missing: $($places -join ', ')" }
$vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio\Installer\vswhere.exe'
$studio = & $vswhere -latest -products * -property installationPath
$runtime = Get-ChildItem "$studio\VC\Redist\MSVC\*\x64\Microsoft.VC*.CRT" -Directory |
    Where-Object { Test-Path (Join-Path $_.FullName 'vcruntime140_1.dll') } | Sort-Object FullName | Select-Object -Last 1
if (-not $runtime) { throw "no C++ runtime files in $studio" }
New-Item -ItemType Directory -Force $Out | Out-Null
$Out = (Resolve-Path $Out).Path
$Program = (Resolve-Path $Program).Path
& $iscc /Qp "/DVersion=$Version" "/DProgram=$Program" "/DRuntime=$($runtime.FullName)" "/O$Out" (Join-Path $PSScriptRoot 'lazuli.iss')
if ($LASTEXITCODE -ne 0) { throw "Inno Setup failed: $LASTEXITCODE" }
$hash = (Get-FileHash (Join-Path $Out 'Lazuli-Setup.exe') -Algorithm SHA256).Hash.ToLowerInvariant()
[IO.File]::WriteAllText((Join-Path $Out 'update.txt'), "version $Version`nsha256 $hash`n")
Get-ChildItem $Out | Format-Table Name, Length
