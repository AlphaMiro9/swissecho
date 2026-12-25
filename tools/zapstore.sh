#!/usr/bin/env bash
# Startet zsp, das Werkzeug des Zapstore, in fester und geprüfter Version.
#
#   tools/zapstore.sh          Assistent: belegt mit App-Schlüssel und Nostr-Schlüssel, wem die App gehört, und veröffentlicht
#   tools/zapstore.sh check    zeigt den Stand, veröffentlicht nichts
set -euo pipefail
cd "$(dirname "$0")/.."

version=2.2.0
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) build=linux-amd64 sha=b5bb71a9a8e13d4ca1e6936ecdcc8a5ac67d3527eb209c8f396df6f8bbac7bb8 ;;
  Linux-aarch64) build=linux-arm64 sha=3f96dc0d512dcd57b89f6c70da46ee8305db7bc588aaa9844fa3b1ba686583c4 ;;
  Darwin-arm64) build=darwin-arm64 sha=d35b5eaa8e9937e598ecbcc1aa90dbd70a48dbc6c60c1cc5ba44bd21f63ff28c ;;
  *) echo "zsp gibt es für diesen Rechner nicht" >&2; exit 1 ;;
esac
zsp="${XDG_CACHE_HOME:-$HOME/.cache}/swissecho/zsp-$version"
matches() { [ "$( (sha256sum "$1" 2>/dev/null || shasum -a 256 "$1") | cut -d ' ' -f 1)" = "$sha" ]; }
if [ ! -f "$zsp" ] || ! matches "$zsp"; then
  mkdir -p "$(dirname "$zsp")"
  curl -fsSL -o "$zsp.part" "https://github.com/zapstore/zsp/releases/download/v$version/zsp-$version-$build"
  matches "$zsp.part" || { rm -f "$zsp.part"; echo "zsp: falsche Prüfsumme" >&2; exit 1; }
  chmod +x "$zsp.part"
  mv "$zsp.part" "$zsp"
fi
exec "$zsp" "$@"
