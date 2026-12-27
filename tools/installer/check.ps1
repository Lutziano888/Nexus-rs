# check.ps1 -Setup <Lazuli-Setup.exe> -Program <nexus.exe> [-Keep]: installs without questions, as an update does, checks
# what is there and removes it again. Only for a machine without Lazuli (GitHub's runner): it ends every running Lazuli.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Program, [switch]$Keep)
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Lazuli'
$link = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Lazuli.lnk'
if (Test-Path $dir) { throw "already installed: $dir" }
function Wait-Until([scriptblock]$Condition, [string]$What) {
    foreach ($i in 1..60) { if (& $Condition) { return }; Start-Sleep -Milliseconds 500 }
    throw "did not happen: $What"
}
function Install([string]$What) {
    $p = Start-Process $Setup -ArgumentList '/SILENT', '/NORESTART' -PassThru
    if (-not $p.WaitForExit(120000)) { throw "$What hangs" }
    if ($p.ExitCode -ne 0) { throw "$What failed: $($p.ExitCode)" }
    foreach ($f in 'lazuli.exe', 'vcruntime140.dll', 'vcruntime140_1.dll', 'unins000.exe') {
        if (-not (Test-Path (Join-Path $dir $f))) { throw "$What left out $f" }
    }
    if ((Get-FileHash "$dir\lazuli.exe").Hash -ne (Get-FileHash $Program).Hash) { throw "$What put another program there" }
    Wait-Until { Get-Process lazuli -ErrorAction SilentlyContinue } "$What starts Lazuli"
}
Install 'the installation'
if (-not (Test-Path $link)) { throw 'no entry in the start menu' }
# An update: the program file is another one and in use.
$first = (Get-Process lazuli).Id
Install 'the update over a running Lazuli'
if ((Get-Process lazuli).Id -contains $first) { throw 'the old Lazuli still runs' }
Get-Process lazuli | Stop-Process -Force
Wait-Until { -not (Get-Process lazuli -ErrorAction SilentlyContinue) } 'Lazuli ends'
if (-not $Keep) {
    Start-Process "$dir\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -Wait
    Wait-Until { -not (Test-Path "$dir\lazuli.exe") -and -not (Test-Path $link) } 'the program is removed'
}
'installer ok'
