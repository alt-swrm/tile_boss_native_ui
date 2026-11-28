#!/bin/bash
# Run the release binary (dist/tile-boss) on stock Ubuntu images under Xvfb:
# open a photo, place it on every pocket, export, and screenshot each tab.
# Output: dist/matrix/<ubuntu>/*.png and the exported files.
#
#   tool/test_matrix.sh [20.04 22.04 24.04 ...]
set -uo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
bin=$root/dist/tile-boss
[ -x "$bin" ] || { echo "build first: tool/build_release.sh" >&2; exit 2; }
versions=${*:-20.04 22.04 24.04}
"$root/tool/docker/build_images.sh" >/dev/null
fail=0
for v in $versions; do
  out=$root/dist/matrix/$v
  rm -rf "$out"; mkdir -p "$out"
  ids="L-c1-r1,L-c1-r2,L-c2-r1,L-c2-r2,L-c2-r3,R-c1-r1,R-c1-r2,R-c1-r3,R-c2-r1,R-c2-r2"
  script="open:/fixtures/photo.jpg;wait:800;shot:/out/photos.png;tab:album;pocket:L-c1-r1;wait:600;shot:/out/album.png"
  script+=";tab:spreads;select:$ids;assign;wait:800;shot:/out/spreads.png;export:/out/export;wait:500"
  script+=";browser:/fixtures;wait:1500;shot:/out/browser.png;wait:200;quit"
  # GTK 4.6 (22.04) with its GL renderer on Mesa llvmpipe stalls when the
  # machine has <= 2 cores (GitHub runners, headless VMs): use cairo there.
  gsk=${GSK_RENDERER:-}
  [ "$v" = 22.04 ] && gsk=${GSK_RENDERER:-cairo}
  script2="prefs;wait:800;shot:/out/prefs.png;about;wait:800;shot:/out/about.png;quit"
  timeout 180 docker run ${TB_DOCKER_OPTS:-} --rm -u "$(id -u):$(id -g)" \
    -v "$bin":/usr/local/bin/tile-boss:ro \
    -v "$root/tests/fixtures":/fixtures:ro \
    -v "$out":/out \
    -e HOME=/tmp -e TB_DATA_DIR=/tmp/data -e TB_VERBOSE=1 -e GSK_RENDERER="$gsk" -e TB_SCRIPT="$script" \
    tile-boss-test:$v \
    bash -c 'Xvfb :5 -screen 0 1500x950x24 -nolisten tcp 2>/dev/null & sleep 1; DISPLAY=:5 timeout 120 tile-boss' > "$out/log.txt" 2>&1
  rc=$?
  # Dialogs (fallbacks differ per libadwaita version).
  timeout 120 docker run ${TB_DOCKER_OPTS:-} --rm -u "$(id -u):$(id -g)" \
    -v "$bin":/usr/local/bin/tile-boss:ro -v "$out":/out \
    -e HOME=/tmp -e TB_DATA_DIR=/tmp/data -e GSK_RENDERER="$gsk" -e TB_SCRIPT="$script2" \
    tile-boss-test:$v \
    bash -c 'Xvfb :5 -screen 0 1500x950x24 -nolisten tcp 2>/dev/null & sleep 1; DISPLAY=:5 timeout 60 tile-boss' >> "$out/log.txt" 2>&1 || rc=1
  files=$(find "$out/export" -name '*.jpg' 2>/dev/null | wc -l)
  tier=$(grep -o 'tile-boss: .*' "$out/log.txt" | head -1)
  if [ $rc -eq 0 ] && [ "$files" -eq 10 ] && [ -f "$out/assembly.png" -o -f "$out/export/assembly/s01.png" ]; then
    echo "Ubuntu $v: OK ($tier, $files prints)"
  else
    echo "Ubuntu $v: FAILED (exit $rc, $files prints) — see $out/log.txt"; fail=1
  fi
done
exit $fail
