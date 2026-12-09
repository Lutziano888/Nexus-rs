# Loads the images listed in corpus/<page>/images.txt (URL<TAB>local path) and adds them to resources.txt.
# Lists were made with `nexus-shot --images` (whole page, raster only; SVG stays broken in M6b).
# Usage: powershell -File corpus/fetch-images.ps1
$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$total = 0
foreach ($page in 'hackernews', 'news', 'wikipedia') {
    $dir = Join-Path $root $page
    $list = Join-Path $dir 'images.txt'
    if (-not (Test-Path $list)) { continue }
    New-Item -ItemType Directory -Force -Path (Join-Path $dir 'img') | Out-Null
    $resources = Join-Path $dir 'resources.txt'
    $known = @{}
    foreach ($line in Get-Content $resources) { $known[($line -split "`t")[0]] = $true }
    $added = @()
    foreach ($line in Get-Content $list) {
        if (-not $line) { continue }
        $url, $rel = $line -split "`t"
        $out = Join-Path $dir $rel
        try {
            Invoke-WebRequest -Uri $url -OutFile $out -UseBasicParsing -UserAgent 'Mozilla/5.0' -TimeoutSec 30
        } catch {
            Write-Warning "$page ${url}: $($_.Exception.Message)"
            continue
        }
        $size = (Get-Item $out).Length
        $total += $size
        if (-not $known.ContainsKey($url)) { $added += "$url`t$rel" }
    }
    if ($added.Count -gt 0) {
        $text = [IO.File]::ReadAllText($resources)
        if ($text.Length -gt 0 -and -not $text.EndsWith("`n")) { $text += "`r`n" }
        $text += ($added -join "`r`n") + "`r`n"
        [IO.File]::WriteAllText($resources, $text)
    }
    Write-Host "$page : $($added.Count) new entries"
}
Write-Host ("total: {0:N0} KB" -f ($total / 1KB))
