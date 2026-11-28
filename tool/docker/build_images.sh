#!/bin/bash
# Build the runtime test images (tile-boss-test:<ubuntu>).
set -e
cd "$(dirname "$0")"
build() { docker build -q -f Dockerfile.test --build-arg UBUNTU=$1 --build-arg "PKGS=$2" -t tile-boss-test:$1 . ; }
build 20.04 "libgtk-3-0"
build 22.04 "libgtk-3-0 libgtk-4-1 libadwaita-1-0 adwaita-icon-theme-full"
build 24.04 "libgtk-3-0 libgtk-4-1 libadwaita-1-0"
