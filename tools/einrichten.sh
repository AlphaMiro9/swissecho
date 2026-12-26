#!/bin/sh
# Legt das gebaute Programm mit allem, was die Oberfläche braucht, unter $1 ab. Für .deb und Flatpak.
set -eu
cd "$(dirname "$0")/.."
app=ch.swissecho.SwissEcho
install -Dm755 "${CARGO_TARGET_DIR:-target}/release/swissecho" "$1/bin/swissecho"
install -Dm644 paket/$app.desktop "$1/share/applications/$app.desktop"
install -Dm644 paket/$app.metainfo.xml "$1/share/metainfo/$app.metainfo.xml"
install -Dm644 crates/desktop/icons/app.svg "$1/share/icons/hicolor/scalable/apps/$app.svg"
