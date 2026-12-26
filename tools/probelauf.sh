#!/bin/bash
# Startet ein fertiges Paket ohne Bildschirm und schaut, ob es läuft und sein Fenster zeigt: tools/probelauf.sh BEFEHL …
# Braucht weston.
set -uo pipefail
XDG_RUNTIME_DIR=$(mktemp -d)
export XDG_RUNTIME_DIR WAYLAND_DISPLAY=probe WAYLAND_DEBUG=client
weston --backend="${WESTON_BACKEND:-headless-backend.so}" --socket=probe --idle-time=0 >"$XDG_RUNTIME_DIR/weston.log" 2>&1 &
fenster=$!
for _ in {1..20}; do [ -S "$XDG_RUNTIME_DIR/probe" ] && break; sleep 0.5; done
"$@" >"$XDG_RUNTIME_DIR/app.log" 2>&1 &
app=$!
gut=1
# Ein Fenster ist erst da, wenn das Programm ihm ein Bild gibt.
for _ in {1..40}; do
    sleep 1
    if grep -q 'wl_surface.*\.attach(wl_buffer' "$XDG_RUNTIME_DIR/app.log"; then gut=0; break; fi
done
sleep 3
kill -0 $app 2>/dev/null || gut=1
grep -v -- '-> \|wl_\|xdg_\|zwp_\|wp_' "$XDG_RUNTIME_DIR/app.log" | head -40
[ $gut = 0 ] && echo "Läuft und zeigt sein Fenster." || { echo "Läuft nicht."; cat "$XDG_RUNTIME_DIR/weston.log"; }
kill $app $fenster 2>/dev/null
exit $gut
