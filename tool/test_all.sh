#!/bin/bash
# Unit tests, clippy (-D warnings) and rustfmt; with --ui also a scripted
# run of every toolkit tier available on this machine under Xvfb.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
if [ "${1:-}" = --ui ]; then
  cargo build
  tmp=$(mktemp -d)
  for t in adw gtk4 gtk3; do
    d=:$((100 + RANDOM % 100))
    Xvfb $d -screen 0 1500x950x24 >/dev/null 2>&1 & xp=$!
    sleep 0.7
    script="open:$PWD/tests/fixtures/photo.jpg;tab:spreads;select:L-c1-r1,L-c1-r2;assign;wait:500;export:$tmp/$t;shot:$tmp/$t.png;quit"
    if env -u WAYLAND_DISPLAY DISPLAY=$d GDK_BACKEND=x11 TB_UI=$t TB_DATA_DIR=$tmp/data-$t TB_SCRIPT="$script" \
        timeout 90 target/debug/tile-boss >"$tmp/$t.log" 2>&1 && [ "$(find "$tmp/$t" -name '*.jpg' | wc -l)" = 2 ]; then
      echo "UI $t: OK"
    else
      echo "UI $t: skipped or FAILED (log: $tmp/$t.log)"
    fi
    kill $xp
  done
fi
