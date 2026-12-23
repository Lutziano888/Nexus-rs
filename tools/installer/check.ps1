# check.ps1 -Setup <Nexus-Setup.exe> -Program <nexus.exe> [-Keep]: installs without questions, as an update does, checks
# what is there and removes it again. Only for a machine without Nexus (GitHub's runner): it ends every running Nexus.
param([Parameter(Mandatory)][string]$Setup, [Parameter(Mandatory)][string]$Program, [switch]$Keep)
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:LOCALAPPDATA 'Programs\Nexus'
$link = Join-Path $env:APPDATA 'Microsoft\Windows\Start Menu\Programs\Nexus.lnk'
if (Test-Path $dir) { throw "already installed: $dir" }
function Wait-Until([scriptblock]$Condition, [string]$What) {
    foreach ($i in 1..60) { if (& $Condition) { return }; Start-Sleep -Milliseconds 500 }
    throw "did not happen: $What"
}
function Install([string]$What) {
    $p = Start-Process $Setup -ArgumentList '/SILENT', '/NORESTART' -PassThru
    if (-not $p.WaitForExit(120000)) { throw "$What hangs" }
    if ($p.ExitCode -ne 0) { throw "$What failed: $($p.ExitCode)" }
    foreach ($f in 'nexus.exe', 'vcruntime140.dll', 'vcruntime140_1.dll', 'unins000.exe') {
        if (-not (Test-Path (Join-Path $dir $f))) { throw "$What left out $f" }
    }
    if ((Get-FileHash "$dir\nexus.exe").Hash -ne (Get-FileHash $Program).Hash) { throw "$What put another program there" }
    Wait-Until { Get-Process nexus -ErrorAction SilentlyContinue } "$What starts Nexus"
}
Install 'the installation'
if (-not (Test-Path $link)) { throw 'no entry in the start menu' }
# An update: the program file is another one and in use.
$first = (Get-Process nexus).Id
Install 'the update over a running Nexus'
if ((Get-Process nexus).Id -contains $first) { throw 'the old Nexus still runs' }
Get-Process nexus | Stop-Process -Force
Wait-Until { -not (Get-Process nexus -ErrorAction SilentlyContinue) } 'Nexus ends'
if (-not $Keep) {
    Start-Process "$dir\unins000.exe" -ArgumentList '/VERYSILENT', '/SUPPRESSMSGBOXES' -Wait
    Wait-Until { -not (Test-Path "$dir\nexus.exe") -and -not (Test-Path $link) } 'the program is removed'
}
'installer ok'
