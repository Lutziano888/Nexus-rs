# Compares Nexus's painting of paint.html with Chrome's: for every probe (element with an id) the
# border box +-4 px is cut out of both 1280 x 800 screenshots and the pixels that differ by more than
# 64 in some channel are counted. A region passes with at most 3 % differing pixels. The text probes
# (id t-*) are only reported (ink pixels Nexus / Chrome), not scored; Chrome draws ClearType text.
# Decoration probes (u-*, s-*, o-*) are thin lines in a mostly white region, so 3 % of the pixels
# would hide a missing line: they are scored by a row profile instead (for every row the number of
# dark pixels, R < 128, in Chrome and Nexus; the worst row difference must be at most 3).
# -SelfTest proves that check: it erases the darkest row of u-times16 and shifts s-times16 down by
# one row in the Nexus picture, and both regions must then fail.
# Needs Chrome. Run from anywhere:
#   powershell -File corpus/probe/paint.ps1 [-SelfTest]
# Exit code 1 if a scored region is out of tolerance (or, with -SelfTest, a mutation went unnoticed),
# 2 if the setup fails.
param(
    [string]$ChromeExe = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe",
    [switch]$SelfTest
)

$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$page = Join-Path $PSScriptRoot 'paint.html'
$url = ([System.Uri]$page).AbsoluteUri
$script:code = 0
$tmp = Join-Path ([System.IO.Path]::GetTempPath()) "nexus-paint-$PID"
function Invoke-Probe {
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
    $script:code = 2; return
}
$lines = @($Matches[1].Trim() -split '\r?\n')
if ($lines[0] -ne 'clientWidth 1280') {
    Write-Error "Chrome viewport in the DOM dump is '$($lines[0])', expected 'clientWidth 1280' (the screenshot is 1280 wide)"
    $script:code = 2; return
}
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
    $script:code = 2; return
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
    $script:code = 2; return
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
if ($c.W -ne 1280 -or $c.H -ne 800) {
    Write-Error "Chrome picture is $($c.W)x$($c.H), expected 1280x800"
    $script:code = 2; return
}
if ($c.W -ne $n.W -or $c.H -ne $n.H) {
    Write-Error "picture sizes differ: Chrome $($c.W)x$($c.H), Nexus $($n.W)x$($n.H)"
    $script:code = 2; return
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

    // Per row, the number of dark pixels (R < 128) in [x0,x1); returns the worst difference between a and b.
    public static int WorstRowDelta(byte[] a, byte[] b, int stride, int x0, int y0, int x1, int y1) {
        int worst = 0;
        for (int y = y0; y < y1; y++) {
            int ca = 0, cb = 0;
            for (int x = x0; x < x1; x++) {
                int i = y * stride + x * 4 + 2;
                if (a[i] < 128) ca++;
                if (b[i] < 128) cb++;
            }
            worst = System.Math.Max(worst, System.Math.Abs(ca - cb));
        }
        return worst;
    }

    // The row of [y0,y1) with the most dark pixels in [x0,x1).
    public static int DarkestRow(byte[] a, int stride, int x0, int y0, int x1, int y1) {
        int best = y0, bestCount = -1;
        for (int y = y0; y < y1; y++) {
            int n = 0;
            for (int x = x0; x < x1; x++) if (a[y * stride + x * 4 + 2] < 128) n++;
            if (n > bestCount) { bestCount = n; best = y; }
        }
        return best;
    }

    // Shifts the rows of [y0,y1) down by one (the last row is dropped, the first becomes white).
    public static void ShiftDown(byte[] a, int stride, int x0, int y0, int x1, int y1) {
        for (int y = y1 - 1; y > y0; y--)
            System.Array.Copy(a, (y - 1) * stride + x0 * 4, a, y * stride + x0 * 4, (x1 - x0) * 4);
        for (int x = x0; x < x1; x++)
            for (int k = 0; k < 3; k++) a[y0 * stride + x * 4 + k] = 255;
    }

    public static void EraseRow(byte[] a, int stride, int x0, int y, int x1) {
        for (int x = x0; x < x1; x++)
            for (int k = 0; k < 3; k++) a[y * stride + x * 4 + k] = 255;
    }
}
'@

$ok = 0
$scored = 0
$failed = @{}
$selfIds = @{ 'u-times16' = 'erase'; 's-times16' = 'shift' }
foreach ($id in $ref.Keys) {
    $r = $ref[$id]
    $x0 = [Math]::Max(0, [int][Math]::Floor($r[0]) - 4)
    $y0 = [Math]::Max(0, [int][Math]::Floor($r[1]) - 4)
    $x1 = [Math]::Min($c.W, [int][Math]::Ceiling($r[0] + $r[2]) + 4)
    $y1 = [Math]::Min($c.H, [int][Math]::Ceiling($r[1] + $r[3]) + 4)
    if ($x1 -le $x0 -or $y1 -le $y0) {
        Write-Error "region of '$id' is empty or outside the picture ($x0..$x1, $y0..$y1)"
        $script:code = 2; return
    }
    if ($SelfTest -and $selfIds.ContainsKey($id)) {
        if ($selfIds[$id] -eq 'erase') {
            $row = [RegionDiff]::DarkestRow($n.Bytes, $n.Stride, $x0, $y0, $x1, $y1)
            [RegionDiff]::EraseRow($n.Bytes, $n.Stride, $x0, $row, $x1)
        } else {
            [RegionDiff]::ShiftDown($n.Bytes, $n.Stride, $x0, $y0, $x1, $y1)
        }
    }
    # Chrome pixels first, Nexus second.
    $res = [RegionDiff]::Count($c.Bytes, $n.Bytes, $c.Stride, $x0, $y0, $x1, $y1)
    if ($id.StartsWith('t-')) {
        $ratio = if ($res[1] -gt 0) { $res[2] / $res[1] } else { 0 }
        "{0,-16} text ink Nexus/Chrome {1:N2} ({2} / {3} px), differing {4} of {5}" -f $id, $ratio, $res[2], $res[1], $res[0], $res[3]
        continue
    }
    $scored++
    if ($id -match '^[uso]-') {
        $worst = [RegionDiff]::WorstRowDelta($c.Bytes, $n.Bytes, $c.Stride, $x0, $y0, $x1, $y1)
        $pass = $worst -le 3
        $detail = "worst row delta $worst (limit 3)"
    } else {
        $pass = $res[0] -le 0.03 * $res[3]
        $detail = "{0:N1} % (limit 3 %)" -f (100.0 * $res[0] / $res[3])
    }
    "{0,-16} {1,-4} {2,4} of {3} px differ, {4}" -f $id, $(if ($pass) { 'ok' } else { 'FAIL' }), $res[0], $res[3], $detail
    if ($pass) { $ok++ } else { $failed[$id] = $true }
}
"regions within tolerance: $ok of $scored"
if ($SelfTest) {
    $missed = @($selfIds.Keys | Where-Object { -not $failed.ContainsKey($_) })
    foreach ($id in $selfIds.Keys) {
        "self-test {0} ({1}): {2}" -f $id, $selfIds[$id], $(if ($failed.ContainsKey($id)) { 'failed as expected' } else { 'NOT DETECTED' })
    }
    if ($missed.Count -gt 0) { $script:code = 1 }
} elseif ($ok -lt $scored) {
    $script:code = 1
}
}
try {
    Invoke-Probe
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
exit $script:code
