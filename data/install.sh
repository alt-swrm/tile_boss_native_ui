#!/bin/sh
# Install Tile Boss for the current user (~/.local), or system-wide
# (/usr/local) when run as root; PREFIX=... picks another place.
# Uninstall: ./install.sh --uninstall
set -e
cd "$(dirname "$0")"
if [ -n "${PREFIX:-}" ]; then
  prefix=$PREFIX
elif [ "$(id -u)" = 0 ]; then
  # Under sudo $HOME is /root: a per-user install there helps nobody.
  prefix=/usr/local
else
  prefix=$HOME/.local
fi
bin=$prefix/bin/tile-boss
app=$prefix/share/applications/dev.tileboss.TileBoss.desktop
icons=$prefix/share/icons/hicolor
icon=$icons/scalable/apps/dev.tileboss.TileBoss.svg
mime=$prefix/share/mime
types=$mime/packages/dev.tileboss.TileBoss.xml

# Icon themes only rescan when the theme folder itself changes (adding a
# file to scalable/apps doesn't touch it), so the shell would show no
# icon until the next login. Refresh an existing cache; never create one
# (a cache nobody updates hides icons other apps install later).
refresh() {
  command -v update-desktop-database >/dev/null &&
    update-desktop-database -q "$prefix/share/applications" || true
  # .tbalbum / .tblayout file types (Files shows them, opens them here).
  command -v update-mime-database >/dev/null && [ -d "$mime/packages" ] &&
    update-mime-database "$mime" || true
  [ -d "$icons" ] || return 0
  touch "$icons"
  if [ -f "$icons/icon-theme.cache" ]; then
    for t in gtk-update-icon-cache gtk4-update-icon-cache; do
      command -v $t >/dev/null && { $t -qtf "$icons" || true; break; }
    done
  fi
}

if [ "${1:-}" = --uninstall ]; then
  rm -f "$bin" "$app" "$icon" "$types"
  refresh
  echo "Removed Tile Boss from $prefix"
  exit 0
fi
install -Dm755 tile-boss "$bin"
install -Dm644 dev.tileboss.TileBoss.desktop "$app"
install -Dm644 dev.tileboss.TileBoss.svg "$icon"
install -Dm644 dev.tileboss.TileBoss.xml "$types"
sed -i "s|^Exec=tile-boss|Exec=$bin|" "$app"
refresh
echo "Installed Tile Boss to $bin"
