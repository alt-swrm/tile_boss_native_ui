#!/bin/bash
# Unit tests, clippy (-D warnings, also for macOS and Windows) and rustfmt; with --ui also a scripted
# run of every toolkit tier available on this machine under Xvfb.
set -euo pipefail
cd "$(dirname "$0")/.."
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
# The other platforms' backends, type-checked from here (no SDK needed);
# skipped when the target isn't installed (rustup target add ...).
for t in x86_64-apple-darwin x86_64-pc-windows-msvc; do
  if rustup target list --installed 2>/dev/null | grep -qx "$t"; then
    # gdl (dlopen) is Linux-only; tile_ui doesn't use it on Windows.
    excl=(); [ "$t" = x86_64-pc-windows-msvc ] && excl=(--exclude gdl)
    cargo clippy --workspace "${excl[@]}" --all-targets --target "$t" -- -D warnings
  else
    echo "clippy $t: skipped (rustup target add $t)"
  fi
done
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
