# Compares Nexus's painting of paint.html with Chrome's: for every probe (element with an id) the
# border box +-4 px is cut out of both 1280 x 800 screenshots and the pixels that differ by more than
# 64 in some channel are counted. A region passes with at most 3 % differing pixels. The text probes
# (id t-*) are only reported (ink pixels Nexus / Chrome), not scored; Chrome draws ClearType text.
# Needs Chrome. Run from anywhere:
#   powershell -File corpus/probe/paint.ps1
# Exit code 1 if a scored region is out of tolerance.
param(
    [string]$ChromeExe = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"
)

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$page = Join-Path $PSScriptRoot 'paint.html'
$url = ([System.Uri]$page).AbsoluteUri
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) "nexus-paint-$PID"
New-Item -ItemType Directory -Force $tmp | Out-Null
$chromePng = Join-Path $tmp 'chrome.png'
$nexusPng = Join-Path $tmp 'nexus.png'
$offline = '"--host-resolver-rules=MAP * ~NOTFOUND"'
$common = "--headless=new --disable-gpu --hide-scrollbars --user-data-dir=`"$tmp\profile`" --no-first-run " +
    "--disable-background-networking --disable-component-update --disable-sync $offline"

# (1) Chrome: the rectangles its script writes into <pre id="out">.
$domArgs = "$common --window-size=1296,895 --dump-dom `"$url`""
$domFile = Join-Path $tmp 'dom.txt'
$p = Start-Process -FilePath $ChromeExe -ArgumentList $domArgs -Wait -PassThru -NoNewWindow `
    -RedirectStandardOutput $domFile -RedirectStandardError (Join-Path $tmp 'dom.err')
$dom = Get-Content -Raw -Encoding UTF8 $domFile
if ($dom -notmatch '(?s)<pre id="out"[^>]*>(.*?)</pre>') {
    Write-Error 'Chrome output has no <pre id="out">'
    exit 2
}
$lines = @($Matches[1].Trim() -split '\r?\n')
$ref = [ordered]@{}
foreach ($l in $lines[1..($lines.Count - 1)]) {
    $f = $l.Trim() -split '\s+'
    $ref[$f[0]] = @([double]$f[1], [double]$f[2], [double]$f[3], [double]$f[4])
}

# (2) Chrome picture. Scripts stay on (scriptEnabled=false writes no picture); the probe's script only
# writes below the picture. The light scheme is forced, headless follows the dark Windows theme.
$shotArgs = "$common --window-size=1280,800 --blink-settings=preferredColorScheme=1 --screenshot=`"$chromePng`" `"$url`""
$p = Start-Process -FilePath $ChromeExe -ArgumentList $shotArgs -Wait -PassThru -NoNewWindow `
    -RedirectStandardOutput (Join-Path $tmp 'shot.out') -RedirectStandardError (Join-Path $tmp 'shot.err')
if (-not (Test-Path $chromePng)) {
    Write-Error 'Chrome wrote no screenshot'
    exit 2
}

# (3) Nexus picture.
Push-Location $repo
try {
    & cargo run --release -q -p nexus-shot -- corpus/probe/paint.html --png $nexusPng | Out-Null
} finally {
    Pop-Location
}
if ($LASTEXITCODE -ne 0 -or -not (Test-Path $nexusPng)) {
    Write-Error "nexus-shot failed ($LASTEXITCODE)"
    exit 2
}

# (4) Compare regions.
Add-Type -AssemblyName System.Drawing
function Read-Pixels([string]$path) {
    $bmp = New-Object System.Drawing.Bitmap $path
    try {
        $rect = New-Object System.Drawing.Rectangle 0, 0, $bmp.Width, $bmp.Height
        $data = $bmp.LockBits($rect, [System.Drawing.Imaging.ImageLockMode]::ReadOnly,
            [System.Drawing.Imaging.PixelFormat]::Format32bppArgb)
        $bytes = New-Object byte[] ($data.Stride * $bmp.Height)
        [System.Runtime.InteropServices.Marshal]::Copy($data.Scan0, $bytes, 0, $bytes.Length)
        $bmp.UnlockBits($data)
        return @{ W = $bmp.Width; H = $bmp.Height; Stride = $data.Stride; Bytes = $bytes }
    } finally {
        $bmp.Dispose()
    }
}
$c = Read-Pixels $chromePng
$n = Read-Pixels $nexusPng
if ($c.W -ne $n.W -or $c.H -ne $n.H) {
    Write-Error "picture sizes differ: Chrome $($c.W)x$($c.H), Nexus $($n.W)x$($n.H)"
    exit 2
}

Add-Type -TypeDefinition @'
public static class RegionDiff {
    // Pixels (BGRA) in [x0,x1) x [y0,y1) that differ by more than 64 in a channel; ink = not near white.
    public static int[] Count(byte[] a, byte[] b, int stride, int x0, int y0, int x1, int y1) {
        int diff = 0, inkA = 0, inkB = 0, total = 0;
        for (int y = y0; y < y1; y++) {
            for (int x = x0; x < x1; x++) {
                int i = y * stride + x * 4;
                bool bad = false;
                for (int k = 0; k < 3; k++) {
                    if (System.Math.Abs(a[i + k] - b[i + k]) > 64) bad = true;
                }
                if (bad) diff++;
                if (a[i] + a[i + 1] + a[i + 2] < 3 * 200) inkA++;
                if (b[i] + b[i + 1] + b[i + 2] < 3 * 200) inkB++;
                total++;
            }
        }
        return new int[] { diff, inkA, inkB, total };
    }
}
'@

$ok = 0
$scored = 0
foreach ($id in $ref.Keys) {
    $r = $ref[$id]
    $x0 = [Math]::Max(0, [int][Math]::Floor($r[0]) - 4)
    $y0 = [Math]::Max(0, [int][Math]::Floor($r[1]) - 4)
    $x1 = [Math]::Min($c.W, [int][Math]::Ceiling($r[0] + $r[2]) + 4)
    $y1 = [Math]::Min($c.H, [int][Math]::Ceiling($r[1] + $r[3]) + 4)
    # Chrome pixels first, Nexus second.
    $res = [RegionDiff]::Count($c.Bytes, $n.Bytes, $c.Stride, $x0, $y0, $x1, $y1)
    if ($id.StartsWith('t-')) {
        $ratio = if ($res[1] -gt 0) { $res[2] / $res[1] } else { 0 }
        "{0,-16} text ink Nexus/Chrome {1:N2} ({2} / {3} px), differing {4} of {5}" -f $id, $ratio, $res[2], $res[1], $res[0], $res[3]
        continue
    }
    $scored++
    if ($res[0] -le 0.03 * $res[3]) {
        $ok++
    } else {
        "{0,-16} {1} of {2} px differ ({3:N1} %) at x {4}..{5} y {6}..{7}" -f $id, $res[0], $res[3], (100.0 * $res[0] / $res[3]), $x0, $x1, $y0, $y1
    }
}
Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
"regions within tolerance: $ok of $scored"
if ($ok -lt $scored) {
    exit 1
}
