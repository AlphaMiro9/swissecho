#!/usr/bin/env bash
# Bringt die neuste Version von GitHub in den Zapstore und wartet, bis sie dort steht. Für .github/workflows/zapstore.yml;
# braucht SIGN_WITH. Eine Version, die schon dort steht, gilt als erledigt;
# mit REPLACE=true wird ihr Eintrag ersetzt.
set -euo pipefail
zapstore="$(dirname "$0")/zapstore.sh"
if [ -z "${SIGN_WITH:-}" ]; then echo "::error::Das Secret ZAPSTORE_SIGN_WITH fehlt, siehe tools/zapstore.sh"; exit 1; fi

# Der Schlüssel ist nur zum Veröffentlichen da, das Prüfen braucht ihn nicht.
check() { env -u SIGN_WITH "$zapstore" check --json || true; }
wanted=$(check | jq -r '.apk.version_code // empty')
if [ -z "$wanted" ]; then echo "::error::Keine Version zum Veröffentlichen gefunden"; exit 1; fi

# Erfolg steht in der normalen Ausgabe, Fehler im Fehlerkanal; auch "schon veröffentlicht" zählt dort als Fehler.
errors=$(mktemp)
flags=(-q --json)
if [ "${REPLACE:-}" = true ]; then flags+=(--overwrite-release); fi
result=$("$zapstore" publish "${flags[@]}" 2> "$errors") || true
if [ -z "$result" ]; then result=$(grep -m1 '^{' "$errors" || echo '{}'); fi
echo "$result" | jq .
if ! echo "$result" | jq -e '.ok == true or .error.code == "release_already_published"' > /dev/null; then
  echo "::error::Der Zapstore nahm Version $wanted nicht an: $(echo "$result" | jq -r '.error.detail // "kein Grund genannt"')"
  exit 1
fi

# Der Zapstore prüft die APK zuerst, das dauert meist ein paar Minuten.
for _ in $(seq "${ZAPSTORE_CHECKS:-20}"); do
  listed=$(check | jq -r '.published_version_code // 0')
  if [ "${listed:-0}" -ge "$wanted" ]; then echo "Version $wanted steht im Zapstore"; exit 0; fi
  sleep "${ZAPSTORE_WAIT:-60}"
done
echo "::error::Der Zapstore nahm Version $wanted an, zeigt aber noch ${listed:-keine}"
exit 1
