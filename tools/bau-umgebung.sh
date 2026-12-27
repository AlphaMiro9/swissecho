#!/bin/bash
# Stellt die Entwicklerpakete für die Linux-Version ohne root bereit. Danach reicht: . tools/umgebung.sh
# Mit root ist das unnötig: sudo apt install libasound2-dev libxkbcommon-dev nasm
set -euo pipefail
cd "$(dirname "$0")/.."
ziel=$PWD/.sysroot
lib=usr/lib/x86_64-linux-gnu
mkdir -p "$ziel/debs" "$ziel/link"
(
    cd "$ziel/debs"
    apt-get download libasound2-dev libxkbcommon-dev nasm
    for paket in *.deb; do dpkg-deb -x "$paket" ..; done
)
sed -i "s#=/usr#=$ziel/usr#" "$ziel/$lib"/pkgconfig/*.pc
# Gebunden wird gegen die Laufzeit-Bibliotheken, die auf dem Rechner schon da sind.
for name in asound xkbcommon; do
    ln -sf "$(ls /$lib/lib$name.so.* | head -1)" "$ziel/link/lib$name.so"
done
echo "Bereit: . tools/umgebung.sh"
