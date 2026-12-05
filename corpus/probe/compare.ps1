# Compares Nexus's layout of flow.html with Chrome's: the border box (x, y, width, height)
# of every element with an id must match within 1 px, the three paragraph heights exactly.
# Needs Chrome. Run from anywhere:
#   powershell -File corpus/probe/compare.ps1
# Exit code 1 if fewer than 90 % match or a paragraph height differs.
param(
    [string]$ChromeExe = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"
)

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$page = Join-Path $PSScriptRoot 'flow.html'
$url = ([System.Uri]$page).AbsoluteUri
$dataDir = Join-Path ([System.IO.Path]::GetTempPath()) "nexus-probe-$PID"

# Chrome: the rectangles its script writes into <pre id="out">.
$chromeArgs = @(
    '--headless', '--disable-gpu', '--hide-scrollbars', '--window-size=1296,895', "--user-data-dir=$dataDir",
    '--no-first-run', '--disable-background-networking', '--disable-component-update', '--disable-sync',
    '--dump-dom', $url
)
$dom = & $ChromeExe @chromeArgs 2>$null | Out-String
Remove-Item -Recurse -Force $dataDir -ErrorAction SilentlyContinue
if ($dom -notmatch '(?s)<pre id="out">(.*?)</pre>') {
    Write-Error 'Chrome output has no <pre id="out">'
    exit 2
}
$lines = @($Matches[1].Trim() -split '\r?\n')
if ($lines[0] -ne 'clientWidth 1280') {
    Write-Error "Chrome viewport is '$($lines[0])', expected 'clientWidth 1280'"
    exit 2
}
$ref = [ordered]@{}
foreach ($l in $lines[1..($lines.Count - 1)]) {
    $f = $l.Trim() -split '\s+'
    $ref[$f[0]] = @([double]$f[1], [double]$f[2], [double]$f[3], [double]$f[4])
}

# Nexus: `nexus-shot --rects` prints "id x y width height", then its statistics line.
Push-Location $repo
try {
    $out = & cargo run --release -q -p nexus-shot -- corpus/probe/flow.html --rects
} finally {
    Pop-Location
}
if ($LASTEXITCODE -ne 0) {
    Write-Error "nexus-shot failed ($LASTEXITCODE)"
    exit 2
}
$nexus = @{}
foreach ($l in $out) {
    $f = $l.Trim() -split '\s+'
    if ($f.Count -eq 5) {
        $nexus[$f[0]] = @([double]$f[1], [double]$f[2], [double]$f[3], [double]$f[4])
    }
}

$ok = 0
foreach ($id in $ref.Keys) {
    $c = $ref[$id]
    if (-not $nexus.ContainsKey($id)) {
        "{0,-16} missing in Nexus | Chrome {1}" -f $id, ($c -join ' ')
        continue
    }
    $n = $nexus[$id]
    $worst = 0.0
    for ($i = 0; $i -lt 4; $i++) {
        $worst = [Math]::Max($worst, [Math]::Abs($n[$i] - $c[$i]))
    }
    if ($worst -le 1.0) {
        $ok++
    } else {
        "{0,-16} Nexus {1} | Chrome {2}" -f $id, ($n -join ' '), ($c -join ' ')
    }
}

$exact = @('para-times', 'para-arial', 'para-lh')
$bad = 0
foreach ($id in $exact) {
    $nh = if ($nexus.ContainsKey($id)) { $nexus[$id][3] } else { 'missing' }
    $ch = $ref[$id][3]
    if ("$nh" -ne "$ch") { $bad++ }
    "height ${id}: Nexus $nh | Chrome $ch"
}
"within 1px: $ok of $($ref.Count)"
if ($ok -lt 0.9 * $ref.Count -or $bad -gt 0) {
    exit 1
}
