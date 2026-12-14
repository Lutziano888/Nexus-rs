# Downloads the raw server HTML of the Nexus test corpus (no re-encoding, no JS) plus its
# linked stylesheets (and their @imports, one level deep).
# Per page it writes: index.html, content-type.txt, url.txt, css/<nn>.css and resources.txt
# (lines "absolute-url<TAB>relative-path", read by nexus-engine's CorpusLoader).
# Usage: powershell -ExecutionPolicy Bypass -File corpus/fetch.ps1 [-Only <name>]
#   -Only fetches just that page (e.g. blog-post) and leaves the other folders untouched.
param([string]$Only)
$ErrorActionPreference = 'Stop'
$ua = 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) Nexus/0.1'
$pages = [ordered]@{
    wikipedia  = 'https://de.wikipedia.org/wiki/Rust_(Programmiersprache)'
    hackernews = 'https://news.ycombinator.com/'
    mdn        = 'https://developer.mozilla.org/de/docs/Web/CSS/display'
    blog       = 'https://blog.rust-lang.org/'
    news       = 'https://www.tagesschau.de/'
    'blog-post' = 'https://blog.rust-lang.org/2026/11/12/Rust-1.100.0/'
    google     = 'https://www.google.com/'
    github     = 'https://github.com/'
    'github-repo' = 'https://github.com/rust-lang/rust'
    'google-search' = 'https://www.google.com/search?q=Test&hl=de&gbv=2'
}

# Value of attribute $name in tag text $tag (double, single or no quotes), or $null.
function Get-Attr([string]$tag, [string]$name) {
    $m = [regex]::Match($tag, '\s' + $name + '\s*=\s*(?:"([^"]*)"|''([^'']*)''|([^\s"''>]+))', 'IgnoreCase')
    if (-not $m.Success) { return $null }
    foreach ($g in 1..3) { if ($m.Groups[$g].Success) { return $m.Groups[$g].Value.Replace('&amp;', '&') } }
    return $null
}

foreach ($name in @($pages.Keys)) {
    if ($Only -and $name -ne $Only) { continue }
    $dir = Join-Path $PSScriptRoot $name
    New-Item -ItemType Directory -Force $dir | Out-Null
    $resp = Invoke-WebRequest -UseBasicParsing -Uri $pages[$name] -UserAgent $ua
    $out = [System.IO.File]::Create((Join-Path $dir 'index.html'))
    try { $resp.RawContentStream.Position = 0; $resp.RawContentStream.CopyTo($out) } finally { $out.Close() }
    [System.IO.File]::WriteAllText((Join-Path $dir 'content-type.txt'), [string]$resp.Headers['Content-Type'])
    $base = [Uri]$pages[$name]
    if ($resp.BaseResponse.ResponseUri) { $base = $resp.BaseResponse.ResponseUri }
    [System.IO.File]::WriteAllText((Join-Path $dir 'url.txt'), $base.AbsoluteUri)

    # Linked stylesheets, in document order.
    $html = [System.IO.File]::ReadAllText((Join-Path $dir 'index.html'), [Text.Encoding]::UTF8)
    $queue = New-Object System.Collections.Generic.List[object]
    foreach ($m in [regex]::Matches($html, '<link\b[^>]*>', 'IgnoreCase')) {
        $rel = Get-Attr $m.Value 'rel'
        $href = Get-Attr $m.Value 'href'
        if (-not $rel -or -not $href) { continue }
        $tokens = $rel.ToLowerInvariant() -split '\s+'
        if (($tokens -notcontains 'stylesheet') -or ($tokens -contains 'alternate')) { continue }
        $queue.Add(@{ Uri = [Uri]::new($base, $href); Level = 0 })
    }

    $cssDir = Join-Path $dir 'css'
    if (Test-Path $cssDir) { Remove-Item -Recurse -Force $cssDir }
    New-Item -ItemType Directory -Force $cssDir | Out-Null
    $manifest = New-Object System.Collections.Generic.List[string]
    $seen = @{}
    $n = 0
    for ($i = 0; $i -lt $queue.Count; $i++) {
        $item = $queue[$i]
        $abs = $item.Uri.AbsoluteUri
        if ($seen.ContainsKey($abs)) { continue }
        $seen[$abs] = $true
        $rel = 'css/{0:D2}.css' -f $n
        try {
            Invoke-WebRequest -UseBasicParsing -Uri $abs -UserAgent $ua -OutFile (Join-Path $dir $rel)
        } catch {
            Write-Warning "skip $abs ($($_.Exception.Message))"
            continue
        }
        $n++
        $manifest.Add("$abs`t$rel")
        if ($item.Level -lt 1) {
            $css = [System.IO.File]::ReadAllText((Join-Path $dir $rel), [Text.Encoding]::UTF8)
            $imports = [regex]::Matches($css, '@import\s+(?:url\(\s*["'']?([^"''\)\s]+)["'']?\s*\)|["'']([^"'']+)["''])', 'IgnoreCase')
            foreach ($im in $imports) {
                $target = if ($im.Groups[1].Success) { $im.Groups[1].Value } else { $im.Groups[2].Value }
                $queue.Add(@{ Uri = [Uri]::new($item.Uri, $target); Level = $item.Level + 1 })
            }
        }
    }
    [System.IO.File]::WriteAllLines((Join-Path $dir 'resources.txt'), [string[]]$manifest)

    $size = (Get-Item (Join-Path $dir 'index.html')).Length
    "{0,-11} {1,8} bytes  {2,2} css  {3}" -f $name, $size, $n, $resp.Headers['Content-Type']
}
