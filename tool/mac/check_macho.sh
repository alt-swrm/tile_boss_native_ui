#!/bin/bash
# The macOS binary must run on Ventura: deployment target (minos) 13.0 and
# only system libraries (/usr/lib, /System/Library/Frameworks) linked.
set -euo pipefail
bin=${1:?usage: check_macho.sh BINARY}
fail=0
echo "== $bin"
file "$bin"
otool -L "$bin"
# Library lines start with a tab; the others name the file / arch slice.
bad=$(otool -L "$bin" | awk '/^\t/{print $1}' |
  grep -vE '^(/usr/lib/|/System/Library/Frameworks/)' || true)
if [ -n "$bad" ]; then
  echo "FAIL: non-system libraries:"; echo "$bad"; fail=1
fi
# Every architecture slice: LC_BUILD_VERSION minos.
for arch in $(lipo -archs "$bin"); do
  minos=$(otool -arch "$arch" -l "$bin" | awk '/LC_BUILD_VERSION/{f=1} f&&/minos/{print $2; exit}')
  echo "$arch: minos $minos"
  if [ "$minos" != "13.0" ]; then
    echo "FAIL: $arch minos is $minos, want 13.0"; fail=1
  fi
done
exit $fail
