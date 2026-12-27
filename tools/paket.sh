#!/bin/bash
# Baut dist/swissecho_<Version>_amd64.deb. Braucht dpkg-dev; root braucht es nicht.
set -euo pipefail
umask 022
cd "$(dirname "$0")/.."
. tools/umgebung.sh
# Ohne nasm wäre das Video ohne ein Wort viel langsamer.
nasm -v >/dev/null
cargo build --release --locked -p swissecho-desktop

version=$(sed -n 's/^version = "\(.*\)"/\1/p' crates/desktop/Cargo.toml | head -1)
art=$(dpkg --print-architecture)
bau=$(mktemp -d)
trap 'rm -rf "$bau"' EXIT
wurzel=$bau/debian/swissecho
tools/einrichten.sh "$wurzel/usr"
strip --strip-unneeded "$wurzel/usr/bin/swissecho"
install -Dm644 paket/copyright "$wurzel/usr/share/doc/swissecho/copyright"
printf 'swissecho (%s) noble; urgency=medium\n\n  * Siehe NEUES.md im Git-Repo.\n\n -- SwissEcho <swissecho@localhost>  %s\n' \
    "$version" "$(git log -1 --format=%cD)" | gzip -9n >"$wurzel/usr/share/doc/swissecho/changelog.gz"

# Welche Bibliotheken nötig sind, liest dpkg-shlibdeps aus dem Programm; was erst beim Start geladen wird, steht unten.
printf 'Source: swissecho\n\nPackage: swissecho\nArchitecture: any\n' >"$bau/debian/control"
libs=$(cd "$bau" && dpkg-shlibdeps -O debian/swissecho/usr/bin/swissecho 2>/dev/null | sed -n 's/^shlibs:Depends=//p')
mkdir "$wurzel/DEBIAN"
cat >"$wurzel/DEBIAN/control" <<X
Package: swissecho
Version: $version
Architecture: $art
Maintainer: SwissEcho <swissecho@localhost>
Installed-Size: $(du -sk "$wurzel/usr" | cut -f1)
Depends: $libs, libwayland-client0, libegl1
Recommends: mesa-vulkan-drivers, libasound2-plugins, xdg-desktop-portal
Section: sound
Priority: optional
Homepage: https://github.com/AlphaMiro9/swissecho
Description: Alle Schweizer Radios und Podcasts in einer App
 Über 500 Sender und Podcasts, zurückspulen, aufnehmen, Karte, Wecker und
 Abgleich mit dem Handy. Ohne Konto, ohne Werbung, ohne Tracking.
X
(cd "$wurzel" && find usr -type f -print0 | sort -z | xargs -0 md5sum >DEBIAN/md5sums)
mkdir -p dist
dpkg-deb --root-owner-group --build "$wurzel" "dist/swissecho_${version}_$art.deb"
