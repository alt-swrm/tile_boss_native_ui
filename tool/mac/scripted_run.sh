#!/bin/bash
# Scripted runs of the macOS app with screenshots (TB_SCRIPT, see
# crates/tile_ui/src/testing.rs): every tab, export, Preferences, photo
# browser, shortcuts window; then the main views again in dark mode.
#
#   tool/mac/scripted_run.sh [BINARY] [OUT_DIR]
set -uo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
bin=${1:-$root/target/debug/tile-boss}
out=${2:-$root/mac-run}
rm -rf "$out"; mkdir -p "$out"
photo=$root/tests/fixtures/photo.jpg
data=$(mktemp -d)

run() { # name, data dir, script
  echo "== $1"
  TB_DATA_DIR=$2 TB_SCRIPT=$3 perl -e 'alarm shift; exec @ARGV' 150 "$bin" >"$out/$1.log" 2>&1
  local rc=$?
  tail -3 "$out/$1.log"
  [ $rc = 0 ] || { echo "FAIL: $1 exited with $rc"; return 1; }
}

fail=0
s="wait:300;shot:$out/0-empty.png;open:$photo;wait:800;shot:$out/1-photos.png"
s+=";tab:album;wait:500;shot:$out/2-album.png"
s+=";tab:spreads;select:L-c1-r1,L-c1-r2;assign;wait:500;shot:$out/3-spreads.png"
s+=";export:$out/export;wait:300"
s+=";prefs;wait:600;shot:$out/4-prefs.png"
s+=";browser:$root/tests/fixtures;wait:1500;shot:$out/5-browser.png"
s+=";shortcuts;wait:600;shot:$out/6-shortcuts.png;quit"
run light "$data/light" "$s" || fail=1
n=$(find "$out/export" -name '*.jpg' 2>/dev/null | wc -l | tr -d ' ')
[ "$n" = 2 ] || { echo "FAIL: $n prints exported, want 2"; fail=1; }

mkdir -p "$data/dark"
echo '{"themeMode": "dark"}' >"$data/dark/settings.json"
s="open:$photo;wait:800;tab:spreads;select:L-c1-r1,L-c1-r2;assign;wait:500;shot:$out/7-dark-spreads.png"
s+=";tab:album;wait:500;shot:$out/8-dark-album.png;prefs;wait:600;shot:$out/9-dark-prefs.png;quit"
run dark "$data/dark" "$s" || fail=1

for f in 1-photos 2-album 3-spreads 4-prefs 5-browser 6-shortcuts 7-dark-spreads; do
  [ -s "$out/$f.png" ] || { echo "FAIL: no $f.png"; fail=1; }
done
ls "$out"
exit $fail
