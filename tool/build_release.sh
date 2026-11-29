#!/bin/bash
# Build the release binary against glibc 2.31 (Ubuntu 20.04) in Docker and
# check its dynamic dependencies. Output: dist/tile-boss (+ .tar.gz).
#
#   tool/build_release.sh            release binary + tarball
#   tool/build_release.sh --probe    also build the gdl probe example
#   tool/build_release.sh --clean    drop the cached cargo/target volumes first
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
probe=0
for a in "$@"; do
  case $a in
    --clean) docker volume rm -f tile-boss-adw-target tile-boss-adw-cargo >/dev/null ;;
    --probe) probe=1 ;;
    *) echo "unknown option $a" >&2; exit 2 ;;
  esac
done
docker image inspect tile-boss-build >/dev/null 2>&1 ||
  docker build -q -f "$root/tool/docker/Dockerfile.build" -t tile-boss-build "$root/tool/docker"

mkdir -p "$root/dist"
docker run --rm \
  -v "$root":/src:ro \
  -v tile-boss-adw-target:/target \
  -v tile-boss-adw-cargo:/opt/cargo/registry \
  -v "$root/dist":/dist \
  -e CARGO_TARGET_DIR=/target -e PROBE=$probe -e HOST_UID="$(id -u):$(id -g)" \
  -w /src tile-boss-build bash -c '
    set -e
    cargo build --release --locked -p tile-boss
    cp /target/release/tile-boss /dist/
    if [ "$PROBE" = 1 ]; then
      cargo build --release --locked -p gdl --example probe
      cp /target/release/examples/probe /dist/
    fi
    chown -R "$HOST_UID" /dist
  '
"$root/tool/check_elf.sh" "$root/dist/tile-boss"

# Tarball: binary, desktop entry, icon, installer.
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$root/Cargo.toml" | head -1)
pkg=tile-boss-$version-linux-x86_64
stage=$(mktemp -d)
mkdir "$stage/$pkg"
cp "$root/dist/tile-boss" "$root/data/dev.tileboss.TileBoss.desktop" "$root/data/dev.tileboss.TileBoss.svg" \
   "$root/data/dev.tileboss.TileBoss.xml" \
   "$root/data/install.sh" "$root/LICENSE" "$root/NOTICE" "$stage/$pkg/"
tar -C "$stage" -czf "$root/dist/$pkg.tar.gz" "$pkg"
rm -rf "$stage"
echo "dist/$pkg.tar.gz"
