#!/bin/bash
# Scripted runs of the macOS app with screenshots (TB_SCRIPT, see
# crates/tile_ui/src/testing.rs): every tab, export, Preferences, photo
# browser, shortcuts window; the main views again in dark mode; canvas input
# (drag, scroll, Shift+scroll, click) with synthetic events.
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
# Green system accent (CI runners are throwaway): canvas selections follow it.
defaults write -g AppleAccentColor -int 3
run dark "$data/dark" "$s" || fail=1
defaults delete -g AppleAccentColor || true

# Canvas input through AppKit (synthetic NSEvents): drag pans the photo,
# scroll zooms, Shift+scroll rotates (the wheel arrives horizontal), click
# selects; on the Album tab an Alt-drag moves a freeform pocket.
p=L-c1-r1
s="open:$photo;wait:800;tab:spreads;select:$p,L-c1-r2;assign;wait:500;placement:$p"
s+=";drag:$p,40,25;placement:$p;scroll:$p,-3;placement:$p;scroll:$p,2,shift;placement:$p"
s+=";click:L-c2-r1,ctrl;wait:300;shot:$out/10-input-spreads.png"
s+=";tab:album;freeform:L;wait:300;placement:$p;drag:$p,40,40,alt;wait:300;placement:$p"
s+=";shot:$out/11-input-album.png;quit"
run input "$data/input" "$s" || fail=1
# Each step must change the placement: 4 distinct spread placements, 2 pocket rects.
n=$(grep "^placement $p:" "$out/input.log" | grep -v None | sort -u | wc -l | tr -d ' ')
[ "$n" = 4 ] || { echo "FAIL: canvas input gave $n distinct placements, want 4"; grep "^placement" "$out/input.log"; fail=1; }
grep "^placement $p:" "$out/input.log" | tail -1 | grep -q "rotation_deg: 0.0 }" &&
  { echo "FAIL: Shift+scroll did not rotate"; fail=1; }
n=$(grep "^pocket $p:" "$out/input.log" | grep -v None | sort -u | wc -l | tr -d ' ')
[ "$n" = 2 ] || { echo "FAIL: album drag gave $n distinct pocket rects, want 2"; grep "^pocket" "$out/input.log"; fail=1; }

for f in 1-photos 2-album 3-spreads 4-prefs 5-browser 6-shortcuts 7-dark-spreads 10-input-spreads 11-input-album; do
  [ -s "$out/$f.png" ] || { echo "FAIL: no $f.png"; fail=1; }
done
ls "$out"
exit $fail
