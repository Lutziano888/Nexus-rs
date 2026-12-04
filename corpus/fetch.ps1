# Downloads the raw server HTML of the Nexus test corpus (no re-encoding, no JS).
# Usage: powershell -ExecutionPolicy Bypass -File corpus/fetch.ps1
$ErrorActionPreference = 'Stop'
$pages = [ordered]@{
    wikipedia  = 'https://de.wikipedia.org/wiki/Rust_(Programmiersprache)'
    hackernews = 'https://news.ycombinator.com/'
    mdn        = 'https://developer.mozilla.org/de/docs/Web/CSS/display'
    blog       = 'https://blog.rust-lang.org/'
    news       = 'https://www.tagesschau.de/'
}
foreach ($name in $pages.Keys) {
    $dir = Join-Path $PSScriptRoot $name
    New-Item -ItemType Directory -Force $dir | Out-Null
    $resp = Invoke-WebRequest -UseBasicParsing -Uri $pages[$name] -UserAgent 'Mozilla/5.0 (Windows NT 10.0; Win64; x64) Nexus/0.1'
    $out = [System.IO.File]::Create((Join-Path $dir 'index.html'))
    try { $resp.RawContentStream.Position = 0; $resp.RawContentStream.CopyTo($out) } finally { $out.Close() }
    [System.IO.File]::WriteAllText((Join-Path $dir 'content-type.txt'), [string]$resp.Headers['Content-Type'])
    $size = (Get-Item (Join-Path $dir 'index.html')).Length
    "{0,-11} {1,8} bytes  {2}" -f $name, $size, $resp.Headers['Content-Type']
}
