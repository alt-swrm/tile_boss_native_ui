#!/bin/sh
# Install Tile Boss for the current user (~/.local), or system-wide with
# PREFIX=/usr/local (as root). Uninstall: ./install.sh --uninstall
set -e
cd "$(dirname "$0")"
prefix=${PREFIX:-$HOME/.local}
bin=$prefix/bin/tile-boss
app=$prefix/share/applications/dev.tileboss.TileBoss.desktop
icon=$prefix/share/icons/hicolor/scalable/apps/dev.tileboss.TileBoss.svg
if [ "${1:-}" = --uninstall ]; then
  rm -f "$bin" "$app" "$icon"
  echo "Removed Tile Boss from $prefix"
  exit 0
fi
install -Dm755 tile-boss "$bin"
install -Dm644 dev.tileboss.TileBoss.desktop "$app"
install -Dm644 dev.tileboss.TileBoss.svg "$icon"
sed -i "s|^Exec=.*|Exec=$bin|" "$app"
command -v update-desktop-database >/dev/null && update-desktop-database -q "$prefix/share/applications" || true
echo "Installed Tile Boss to $bin"
