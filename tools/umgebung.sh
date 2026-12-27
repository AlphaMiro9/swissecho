# Einlesen, nicht starten: . tools/umgebung.sh  (vorher einmal tools/bau-umgebung.sh)
wurzel=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
if [ -d "$wurzel/.sysroot" ]; then
    export PKG_CONFIG_PATH=$wurzel/.sysroot/usr/lib/x86_64-linux-gnu/pkgconfig:$wurzel/.sysroot/usr/share/pkgconfig
    export PATH=$wurzel/.sysroot/usr/bin:$PATH
    export RUSTFLAGS="-L native=$wurzel/.sysroot/link"
fi
