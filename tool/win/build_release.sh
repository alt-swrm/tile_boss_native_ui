#!/bin/bash
# Portable Windows release zips, built from Linux with cargo-xwin
# (tool/win/xwin.sh) and checked with tool/win/check_pe.sh:
#   dist/win/TileBoss-<version>-windows-x64.zip
#   dist/win/TileBoss-<version>-windows-arm64.zip
# each holding one folder: TileBoss.exe, README.txt, LICENSE.txt, NOTICE.txt
# (CRLF text so Notepad on 1809 shows it right). Plus SHA256SUMS.
#
#   tool/win/build_release.sh [x64|arm64 ...]     (default: both)
set -euo pipefail
root=$(cd "$(dirname "$0")/../.." && pwd)
cd "$root"
arches=("$@")
[ ${#arches[@]} -gt 0 ] || arches=(x64 arm64)
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
out=dist/win
mkdir -p "$out"
for arch in "${arches[@]}"; do
  case $arch in
    x64) target=x86_64-pc-windows-msvc ;;
    arm64) target=aarch64-pc-windows-msvc ;;
    *) echo "unknown arch $arch (x64 or arm64)" >&2; exit 2 ;;
  esac
  XWIN_TARGET=$target tool/win/xwin.sh build --release -p tile-boss
  exe=target/xwin/$target/release/tile-boss.exe
  tool/win/check_pe.sh "$exe"
  pkg=TileBoss-$version-windows-$arch
  stage=$(mktemp -d)
  mkdir "$stage/$pkg"
  cp "$exe" "$stage/$pkg/TileBoss.exe"
  for f in data/win/README.txt:README.txt LICENSE:LICENSE.txt NOTICE:NOTICE.txt; do
    sed 's/\r$//; s/$/\r/' "${f%%:*}" > "$stage/$pkg/${f##*:}"
  done
  rm -f "$out/$pkg.zip"
  (cd "$stage" && TZ=UTC zip -qrX9 "$root/$out/$pkg.zip" "$pkg")
  rm -rf "$stage"
  echo "$out/$pkg.zip ($(du -h "$out/$pkg.zip" | cut -f1))"
done
(cd "$out" && sha256sum TileBoss-"$version"-windows-*.zip > SHA256SUMS)
