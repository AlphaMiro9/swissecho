#!/usr/bin/env bash
# Signiert den Katalog wie "swissecho-catalog sign", aber nur mit OpenSSL: Im Nachtlauf sieht so kein fremder Baustein
# den Schlüssel. Aufruf: SWISSECHO_SIGNING_KEY=<64 Hex-Zeichen> tools/sign-catalog.sh <katalog.json>
set -euo pipefail
file="$1"
[[ "${SWISSECHO_SIGNING_KEY:-}" =~ ^[0-9a-fA-F]{64}$ ]] || { echo "SWISSECHO_SIGNING_KEY muss 64 Hex-Zeichen haben" >&2; exit 1; }
unhex() { while read -rn2 pair; do [ -z "$pair" ] || printf "\\x$pair"; done; }
umask 077
dir="$(mktemp -d)"
trap 'rm -rf "$dir"' EXIT
# PKCS#8-Hülle um den rohen Ed25519-Schlüssel.
printf '302e020100300506032b657004220420%s' "$SWISSECHO_SIGNING_KEY" | unhex > "$dir/key.der"
openssl pkeyutl -sign -rawin -keyform DER -inkey "$dir/key.der" -in "$file" -out "$dir/sig"
od -An -v -tx1 "$dir/sig" | tr -d ' \n' > "$file.sig"
