# Takes one Chrome picture and one Nexus picture (1280 x 800) of every corpus page and writes
# corpus/shots/index.html: per page a heading, Nexus's statistics line, Nexus left, Chrome right.
# Chrome gets a copy of the page (corpus/<page>/chrome.html, git-ignored) that mimics Nexus's setup:
# stylesheet links point to the local copies from resources.txt, <script> elements are removed and
# <noscript> tags are unwrapped (--blink-settings=scriptEnabled=false writes no picture). Offline,
# light colour scheme, so no web fonts or images and no dark theme.
# Needs Chrome and target/release/nexus-shot.exe (cargo build --release -p nexus-shot). Run from anywhere:
#   powershell -File corpus/compare/shoot.ps1 [-Pages wikipedia,blog-post]
# Exit code 1 if a picture is not 1280 x 800 or Chrome's is mostly black (dark scheme), 2 if the setup fails.
param(
    [string[]]$Pages,
    [string]$ChromeExe = "$env:ProgramFiles\Google\Chrome\Application\chrome.exe"
)
$ErrorActionPreference = 'Stop'
$repo = (Resolve-Path (Join-Path $PSScriptRoot '..\..')).Path
$corpus = Join-Path $repo 'corpus'
$shots = Join-Path $corpus 'shots'
$nexus = Join-Path $repo 'target\release\nexus-shot.exe'
if (-not (Test-Path $ChromeExe)) { Write-Error "Chrome not found: $ChromeExe"; exit 2 }
if (-not (Test-Path $nexus)) { Write-Error "missing $nexus (cargo build --release -p nexus-shot)"; exit 2 }
if (-not $Pages) {
    $Pages = @(Get-ChildItem $corpus -Directory | Where-Object {
        $_.Name -notin 'probe', 'shots', 'compare' -and (Test-Path (Join-Path $_.FullName 'index.html')) } | ForEach-Object { $_.Name })
}
New-Item -ItemType Directory -Force $shots | Out-Null
Add-Type -AssemblyName System.Drawing

$tmp = Join-Path ([System.IO.Path]::GetTempPath()) "nexus-shoot-$PID"
$offline = '"--host-resolver-rules=MAP * ~NOTFOUND"'
$common = "--headless=new --disable-gpu --hide-scrollbars --user-data-dir=`"$tmp\profile`" --no-first-run " +
    "--disable-background-networking --disable-component-update --disable-sync $offline"

# Value of attribute $name in tag text $tag, or $null.
function Get-Attr([string]$tag, [string]$name) {
    $m = [regex]::Match($tag, '\s' + $name + '\s*=\s*(?:"([^"]*)"|''([^'']*)''|([^\s"''>]+))', 'IgnoreCase')
    if (-not $m.Success) { return $null }
    foreach ($g in 1..3) { if ($m.Groups[$g].Success) { return $m.Groups[$g].Value.Replace('&amp;', '&') } }
    return $null
}

# Fraction of pixels with R, G and B below 32.
function Get-DarkShare([string]$path) {
    $bmp = New-Object System.Drawing.Bitmap $path
    try {
        $dark = 0
        for ($y = 0; $y -lt $bmp.Height; $y += 4) {
            for ($x = 0; $x -lt $bmp.Width; $x += 4) {
                $c = $bmp.GetPixel($x, $y)
                if ($c.R -lt 32 -and $c.G -lt 32 -and $c.B -lt 32) { $dark++ }
            }
        }
        return $dark / (($bmp.Height / 4) * ($bmp.Width / 4))
    } finally { $bmp.Dispose() }
}

function Get-Size([string]$path) {
    $bmp = New-Object System.Drawing.Bitmap $path
    try { return @($bmp.Width, $bmp.Height) } finally { $bmp.Dispose() }
}

$code = 0
$sections = New-Object System.Collections.Generic.List[string]
try {
    New-Item -ItemType Directory -Force $tmp | Out-Null
    foreach ($page in $Pages) {
        $dir = Join-Path $corpus $page
        $html = [System.IO.File]::ReadAllText((Join-Path $dir 'index.html'), [Text.Encoding]::UTF8)
        $base = [Uri]([System.IO.File]::ReadAllText((Join-Path $dir 'url.txt')).Trim())
        $map = @{}
        foreach ($l in [System.IO.File]::ReadAllLines((Join-Path $dir 'resources.txt'))) {
            $f = $l -split "`t"
            if ($f.Count -eq 2) { $map[$f[0]] = $f[1] }
        }

        # (1) Chrome's copy of the page.
        $html = [regex]::Replace($html, '<link\b[^>]*>', {
            param($m)
            $tag = $m.Value
            $href = Get-Attr $tag 'href'
            if (-not $href) { return $tag }
            try { $abs = [Uri]::new($base, $href).AbsoluteUri } catch { return $tag }
            if (-not $map.ContainsKey($abs)) { return $tag }
            $rx = [regex]::new('(\shref\s*=\s*)(?:"[^"]*"|''[^'']*''|[^\s"''>]+)', 'IgnoreCase')
            return $rx.Replace($tag, { param($h) $h.Groups[1].Value + '"' + $map[$abs] + '"' }, 1)
        }, 'IgnoreCase')
        $html = [regex]::Replace($html, '<script\b[^>]*/>', '', 'IgnoreCase')
        $html = [regex]::Replace($html, '(?s)<script\b[^>]*>.*?</script\s*>', '', 'IgnoreCase')
        $html = [regex]::Replace($html, '</?noscript\b[^>]*>', '', 'IgnoreCase')
        $chromeHtml = Join-Path $dir 'chrome.html'
        [System.IO.File]::WriteAllText($chromeHtml, $html, (New-Object System.Text.UTF8Encoding $false))

        # (2) Chrome's picture.
        $chromePng = Join-Path $shots "$page-chrome.png"
        Remove-Item -Force $chromePng -ErrorAction SilentlyContinue
        $url = ([System.Uri]$chromeHtml).AbsoluteUri
        $args = "$common --window-size=1280,800 --blink-settings=preferredColorScheme=1 --screenshot=`"$chromePng`" `"$url`""
        Start-Process -FilePath $ChromeExe -ArgumentList $args -Wait -NoNewWindow `
            -RedirectStandardOutput (Join-Path $tmp 'shot.out') -RedirectStandardError (Join-Path $tmp 'shot.err') | Out-Null
        if (-not (Test-Path $chromePng)) { Write-Error "Chrome wrote no picture for $page"; exit 2 }
        $size = Get-Size $chromePng
        if ($size[0] -ne 1280 -or $size[1] -ne 800) {
            Write-Error "$page-chrome.png is $($size[0])x$($size[1]), expected 1280x800"; $code = 1; continue
        }
        $dark = Get-DarkShare $chromePng
        if ($dark -gt 0.5) {
            Write-Error ("{0}-chrome.png is {1:P0} black: Chrome used the dark scheme" -f $page, $dark); $code = 1; continue
        }

        # (3) Nexus's picture and statistics line.
        $nexusPng = Join-Path $shots "$page-nexus.png"
        $out = & $nexus (Join-Path $dir 'index.html') --png $nexusPng
        if ($LASTEXITCODE -ne 0 -or -not (Test-Path $nexusPng)) { Write-Error "nexus-shot failed for $page ($LASTEXITCODE)"; exit 2 }
        $stats = [string]($out | Where-Object { $_ -match 'glyphs' } | Select-Object -First 1)
        $size = Get-Size $nexusPng
        if ($size[0] -ne 1280 -or $size[1] -ne 800) {
            Write-Error "$page-nexus.png is $($size[0])x$($size[1]), expected 1280x800"; $code = 1; continue
        }
        "{0,-11} {1}" -f $page, $stats
        $enc = [System.Net.WebUtility]::HtmlEncode($stats)
        $sections.Add("<h2>$page</h2>`n<pre>$enc</pre>`n<div class=`"pair`"><figure><figcaption>Nexus</figcaption><img src=`"$page-nexus.png`" width=`"1280`" height=`"800`"></figure>" +
            "<figure><figcaption>Chrome</figcaption><img src=`"$page-chrome.png`" width=`"1280`" height=`"800`"></figure></div>")
    }
    # (4) The comparison page.
    $doc = "<!DOCTYPE html>`n<html><head><meta charset=`"utf-8`"><title>Nexus vs Chrome</title>`n" +
        "<style>body{font:14px Arial,sans-serif;margin:16px}.pair{display:flex;gap:16px}figure{margin:0}" +
        "img{display:block;border:1px solid #888}pre{margin:4px 0 8px}</style></head><body>`n" +
        "<h1>Nexus (left) vs Chrome (right), 1280 x 800</h1>`n" + ($sections -join "`n") + "`n</body></html>`n"
    [System.IO.File]::WriteAllText((Join-Path $shots 'index.html'), $doc, (New-Object System.Text.UTF8Encoding $false))
    "wrote $($sections.Count) picture pairs and corpus/shots/index.html"
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
exit $code
