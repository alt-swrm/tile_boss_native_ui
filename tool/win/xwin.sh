#!/bin/sh
# Runs cargo-xwin for a Windows target in Docker (tool/win/xwin.Dockerfile):
#   tool/win/xwin.sh build --release
#   tool/win/xwin.sh test --no-run -p tile_core -p tile_ui
#   XWIN_TARGET=aarch64-pc-windows-msvc tool/win/xwin.sh build --release
# Output in target/xwin/<target>/. The MSVC CRT and Windows SDK are
# downloaded by xwin on first use (accepting Microsoft's license for them)
# and cached in target/xwin-cache.
set -eu
cd "$(dirname "$0")/../.."
image=tileboss-xwin
docker image inspect "$image" >/dev/null 2>&1 \
  || docker build -q -t "$image" -f tool/win/xwin.Dockerfile tool/win >/dev/null
sub=$1; shift
target=${XWIN_TARGET:-x86_64-pc-windows-msvc}
mkdir -p target/xwin-cache "${CARGO_HOME:-$HOME/.cargo}/registry"
exec docker run --rm \
  -v "$PWD":/io -w /io \
  -v "${CARGO_HOME:-$HOME/.cargo}/registry":/usr/local/cargo/registry \
  -u "$(id -u):$(id -g)" -e HOME=/tmp \
  -e CARGO_TARGET_DIR=/io/target/xwin \
  -e XWIN_CACHE_DIR=/io/target/xwin-cache \
  -e XWIN_ACCEPT_LICENSE=1 \
  "$image" cargo xwin "$sub" --locked --target "$target" "$@"
