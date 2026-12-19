#!/bin/bash
# compare-sites.sh [sites.txt] [outdir]: renders every site with Chromium (reference) and with nexus-shot (engine from
# NEXUS_ENGINE, default v8), and ranks them by how much they differ. The side-by-side pictures are in outdir.
# Needs: node + playwright (Chromium), python3 with PIL and numpy, a release build of nexus-shot.
cd "$(dirname "$0")/.."
LIST=${1:-tools/sites.txt}; OUT=${2:-/tmp/nexus-compare}; mkdir -p "$OUT"
export NEXUS_ENGINE=${NEXUS_ENGINE:-v8} NEXUS_CODE_CACHE=0
one() {
  u="$1"; n=$(echo "$u" | sed 's|https\?://||; s|[^A-Za-z0-9]|_|g' | cut -c1-50)
  node tools/chrome-shot.js "$u" "$OUT/$n.chrome.png" 2>/dev/null
  timeout 90 ./target/release/nexus-shot "$u" --settle 6 --png "$OUT/$n.nexus.png" >/dev/null 2>&1
  if [ -s "$OUT/$n.chrome.png" ] && [ -s "$OUT/$n.nexus.png" ]; then
    echo "$(python3 tools/compare.py "$OUT/$n.chrome.png" "$OUT/$n.nexus.png" "$OUT/$n.png") $u"
  else echo "999 0 0 $u (no picture: chrome=$([ -s "$OUT/$n.chrome.png" ] && echo ok || echo none) nexus=$([ -s "$OUT/$n.nexus.png" ] && echo ok || echo none))"; fi
}
export -f one; export OUT
grep -v '^#' "$LIST" | xargs -d '\n' -P ${JOBS:-3} -I{} bash -c 'one "$1"' _ {} | sort -rn | tee "$OUT/ranking.txt"
echo "columns: difference%  ink(chrome)  ink(nexus)  url   (pictures: $OUT)"
