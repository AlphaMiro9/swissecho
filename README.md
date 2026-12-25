<img src="design/app-icon-512.png" width="96" alt="">

# SwissEcho

Alle Schweizer Radios, Webradios und Podcasts in einer App für Android. Ohne Konto, ohne Werbung, ohne Tracking.

**[Neuste Version herunterladen](https://github.com/AlphaMiro9/swissecho/releases/latest)** · [Datenschutz](DATENSCHUTZ.md) · [Fehlenden Sender oder Fehler melden](https://github.com/AlphaMiro9/swissecho/issues)

- Über 500 Sender, auf der Karte, nach Genre oder nach Beliebtheit
- Laufendes Programm bis zu 30 Minuten zurückspulen und aufnehmen
- Podcasts abonnieren mit Posteingang, Shownotes und Download
- Schlaftimer, Wecker, Widget, Chromecast und Android Auto
- Vorschläge, die nur auf deinem Gerät entstehen

Die APK läuft auf Handys mit 64-Bit-ARM. Android fragt beim ersten Mal, ob du Apps aus dieser Quelle installieren möchtest.

## Technik

Rust-Kern (Katalog, Suche, Klanganalyse, Signaturprüfung) und Android-App mit Jetpack Compose, Material 3 Expressive und Media3. Oberfläche in Deutsch, Französisch, Italienisch, Rätoromanisch und Englisch.

## Bauen

Braucht JDK 21, Android SDK mit NDK, Rust mit den Targets `aarch64-linux-android` und `x86_64-linux-android` sowie `cargo-ndk`.

```bash
cd android && JAVA_HOME=$HOME/.jdks/temurin-21 ./gradlew assembleRelease
```

```bash
adb install -r android/app/build/outputs/apk/release/app-release.apk
```

Drei Varianten liegen nebeneinander auf dem Gerät: `release` (ch.swissecho), `debug` (.debug, für Tests) und `benchmark` (.bench, wie release, für Messungen). `release` und `benchmark` enthalten nur arm64-Code.

### Eigener Schlüssel

Ohne `android/keystore.properties` ist `release` mit dem Debug-Schlüssel signiert. Wer selbst veröffentlicht, füllt `android/keystore.properties.example` mit dem eigenen Schlüssel aus. Die offiziellen Versionen baut und signiert `.github/workflows/release.yml`, sobald eine Marke wie `v0.8.4` hochgeladen wird; Schlüssel und Passwort liegen als Geheimnisse `KEYSTORE_BASE64` und `KEYSTORE_PASSWORD` im Repo.

### Startprofil

`android/app/src/main/baseline-prof.txt` beschleunigt Start und Blättern. Nach grösseren Umbauten neu aufzeichnen, `StartProfile_startAndBrowse-startup-prof.txt` vom Gerät holen und dorthin kopieren:

```bash
cd android && ./gradlew :app:installBenchmark :profile:installBenchmark -Pprofile && adb shell am instrument -w -e androidx.benchmark.suppressErrors DEBUGGABLE ch.swissecho.profile/androidx.test.runner.AndroidJUnitRunner
```

## Tests

```bash
cargo test --workspace
```

```bash
cd android && ./gradlew testDebugUnitTest lintDebug connectedDebugAndroidTest
```

Ohne Handy laufen die Gerätetests im Emulator (Abbild `system-images;android-37.2;google_apis;x86_64`, AVD `swissecho`):

```sh
$ANDROID_HOME/emulator/emulator -avd swissecho -no-window -no-audio &
cd android && ANDROID_SERIAL=emulator-5554 ./gradlew connectedDebugAndroidTest
```

`testDebugUnitTest` prüft Bedienabläufe und Zwischenspeicher mit Robolectric auch ohne Handy (`src/sharedTest`). Dafür braucht es den Rust-Kern für den eigenen Rechner: `cargo build --release -p swissecho-ffi`. Bilder aller Seiten entstehen mit `./gradlew testDebugUnitTest -Pscreens --tests '*ScreensTest'` unter `android/app/build/screens`.


`LiveTest` prüft mit echten Sendern und läuft nur auf Wunsch:

```bash
adb shell am instrument -w -e live 1 -e class ch.swissecho.LiveTest ch.swissecho.debug.test/androidx.test.runner.AndroidJUnitRunner
```

## Zurückspulen und Aufnehmen

ExoPlayer kann in Live-Streams nicht springen. `Timeshift` liest den Stream darum selbst in eine Ringdatei (30 Minuten, höchstens 96 MB, im Cache) und gibt ihn dem Player von der gewünschten Stelle aus weiter. HLS- und Ogg-Sender laufen ohne diesen Umweg und lassen sich nicht zurückspulen. `Recorder` speichert als AAC, was zu hören ist, nach `Music/SwissEcho`.

## Sendungen, Podcasts und sparsame Streams

`curation.toml` ordnet Sendern unter `[[programme]]` ihren SRG-Kanal oder Podcast-Feeds zu; laut.fm-Sender erkennt die App an der Adresse. Sparsame Streams sucht `low.rs`. Ohne neuen Katalog-Lauf trägt dieser Befehl beides nach:

```bash
cargo run --release -p swissecho-catalog -- enrich android/app/src/main/assets/catalog.json
```

## Senderkatalog erneuern

```bash
cargo run --release -p swissecho-catalog -- android/app/src/main/assets/catalog.json --check --logos android/app/src/main/assets/logos --dab dab --report PRUEFBERICHT.txt
```

`dab/` enthält die CSV-Listen von dab-swiss.ch (ohne `--dab` entfällt der Abgleich). Handkorrekturen und ergänzte Sender stehen in `curation.toml`; Meldungen aus der App kommen als GitHub-Issue im selben Format.

## Automatische Katalog-Updates

`.github/workflows/catalog.yml` baut jede Nacht die Senderliste, signiert sie mit dem Geheimnis `SWISSECHO_SIGNING_KEY` und legt sie im Release `catalog` ab. Adresse und öffentlicher Schlüssel stehen in `android/gradle.properties`; ohne sie zeigt die App «Jetzt prüfen» nicht an. Ein eigenes Schlüsselpaar erzeugt:

```bash
cargo run --release -p swissecho-catalog -- keygen katalog.key
```

Die App prüft beim Start höchstens einmal täglich und übernimmt nur gültig signierte, nicht ältere Kataloge mit mindestens 90 % der bisherigen Sender.

## Karte

`tools/map.py` erzeugt `assets/map.txt` aus Natural Earth (gemeinfrei): `ne_10m_admin_1_states_provinces`, `ne_10m_lakes`, `ne_10m_lakes_europe` als GeoJSON.

## Offen

- Nicht geprüft: Chromecast mit echtem Empfänger, Android Auto im Fahrzeug (Blättern und Suche sind getestet), TalkBack von Hand, Tablet.
- Rätoromanische Texte sollte jemand mit Muttersprache gegenlesen.
- Die Startseite holt die Rangliste «Im Moment beliebt» stündlich und beim Herunterziehen von radio-browser.info; ohne Netz gilt die letzte.
- 30 DAB+-Programme ohne Treffer und viele Webradios ohne Kanton, siehe `PRUEFBERICHT.txt`.

## Hinweis

SwissEcho ist ein unabhängiges Projekt und mit keinem Sender verbunden. Streams, Namen und Logos gehören den jeweiligen Sendern. Wer seinen Sender ändern oder entfernen lassen möchte, meldet sich über die [Issues](https://github.com/AlphaMiro9/swissecho/issues).

## Zapstore

Der Eintrag steht in `zapstore.yaml`. Einmal einrichten, nur durch den Entwickler selbst: `node tools/zapstore-key.mjs` starten, dann `tools/zapstore.sh`. Bei der Frage nach künftigen Versionen «Set up CI/CD publishing (advanced)» wählen und den gezeigten `npub` einfügen. Danach bringt GitHub jede neue Version selbst dorthin. `tools/zapstore.sh check` zeigt den Stand. Der Nachweis gilt zwei Jahre.

Die Bilder macht [Screenshot Studio](https://github.com/bernaferrari/screenshot-studio) 0.1.1 aus echten Aufnahmen: Texte in `store-listing/<Sprache>/copy.json`, Aussehen in `theme.css` und `theme.ts`, erzeugen mit `npx screenshot-studio@0.1.1 export --gallery phone`.
