# Datenschutzerklärung SwissEcho

Stand: 27. Dezember 2026. Fragen dazu beantworten wir über die [Issues auf GitHub](https://github.com/AlphaMiro9/swissecho/issues).

## Kurz gesagt

SwissEcho hat kein Benutzerkonto, keine Werbung, keine Statistik und kein Tracking. Es gibt keinen Server von SwissEcho, an den Daten über dich gehen. Verbindest du Handy und Computer, tauschen sie sich direkt und verschlüsselt aus.

## Was auf deinem Gerät bleibt

Favoriten, Gruppen, eigene Sender, zuletzt gehörte Sender, die letzten 100 gehörten Titel mit Sender und Uhrzeit, gemerkte Titel, abonnierte Podcasts, Feed-Adressen geöffneter Podcasts, angefangene und weggeräumte Folgen, heruntergeladene Folgen, Einstellungen und Wecker. Je nach Gerät und Einstellung sichert Android diese Angaben, etwa in deinem eigenen Google-Konto oder mit Seedvault am Ort deiner Wahl. Aufnahmen liegen im Ordner `Music/SwissEcho`. Heruntergeladene Folgen und der Schlüssel für den Abgleich sind von Sicherungen ausgenommen.

**Am Computer** liegen dieselben Angaben unter Linux in `~/.local/share/swissecho` und unter Windows in `%LOCALAPPDATA%\SwissEcho`, Gelerntes dort in der eigenen Datei `gelerntes.json`. Heruntergeladene Folgen liegen daneben im Ordner `podcasts`. Im Flatpak liegen alle diese Ordner stattdessen unter `~/.var/app/ch.swissecho.SwissEcho`. Zwischengespeichertes, etwa der Ton zum Zurückspulen, Ranglisten und Bilder der Podcasts, liegt in `~/.cache/swissecho` und in `%LOCALAPPDATA%\SwissEcho\cache`. Einen Standort fragt der Computer nie ab. SwissEcho selbst sichert dort nichts automatisch; legst du eine Sicherung an, bestimmst du den Ort.

**Persönliche Vorschläge:** SwissEcho zählt auf dem Gerät, wie viele Minuten du einen Sender oder Podcast hörst, getrennt nach Werktag und Wochenende sowie Morgen, Tag, Abend und Nacht, und welche Sender du rasch wegschaltest. Genaue Zeitpunkte, Suchbegriffe und Standort gehören nicht dazu. Ältere Angaben verblassen: Nach 30 Tagen zählen sie noch halb. Diese Angaben verlassen das Gerät nie und sind auch von Sicherungen ausgenommen. In den Einstellungen unter «Persönliche Vorschläge» kannst du sie ansehen, löschen und das Lernen ausschalten.

**Standort:** Nur wenn du bei «In deiner Nähe» auf «Standort nutzen» tippst, fragt die App einmal nach dem ungefähren Standort. Er wird auf etwa einen Kilometer gerundet, nur auf dem Gerät gespeichert, von Sicherungen ausgenommen und nirgendwohin gesendet. Du kannst stattdessen einen Kanton wählen.

## Abgleich zwischen Handy und Computer

Freiwillig und erst nach dem Verbinden über den QR-Code. Ohne verbundenes Gerät läuft davon nichts.

- **Was abgeglichen wird:** Favoriten, Gruppen, eigene Sender, gemerkte Titel, abonnierte Podcasts, angefangene und weggeräumte Folgen samt Stelle, Sprachregion und Genres. In den Einstellungen unter «Was abgeglichen wird» wählst du davon ab, was du nicht möchtest. Heruntergeladene Folgen und Aufnahmen gehen nur hinüber, wenn du das dort einschaltest. Das Gelernte für die Vorschläge, der Verlauf, Wecker und der Standort bleiben auf dem Gerät, wo sie entstanden sind.
- **Wie:** direkt von Gerät zu Gerät und durchgehend verschlüsselt. Es gibt keine Kopie auf einem Server. Jedes Gerät hat einen eigenen Schlüssel, der es nie verlässt.
- **Dateien und gemeinsames Spielen:** Heruntergeladene Folgen, Aufnahmen und der Ton beim gemeinsamen Spielen gehen nur direkt von Gerät zu Gerät, nie über einen Vermittler. Spielen beide zusammen, holt nur der Computer den Ton aus dem Internet.
- **Im WLAN:** Handy und Computer finden sich im selben Netz. Solange die App läuft, kündigt sich das Handy dort unter einer zufälligen Kennung an, ohne deinen Namen.
- **Auch unterwegs:** Sind die Geräte nicht im selben Netz, hilft ein Vermittler von [iroh](https://www.iroh.computer) (Firma number 0, USA), dass sie sich finden, und reicht die Daten notfalls verschlüsselt weiter. Er kann sie nicht lesen, sieht aber die IP-Adressen, die Kennungen beider Geräte, Zeitpunkt und Datenmenge. Zum Verbinden über den QR-Code kann er ebenfalls dienen. Mit dem Schalter «Auch unterwegs» stellst du ihn ab; dann geht der Abgleich nur noch im WLAN.
- **Aufhören:** Halte in den Einstellungen das Gerät gedrückt oder wähle am Computer «Trennen». Danach fliesst nichts mehr; was schon abgeglichen ist, bleibt auf beiden Geräten.

## Mit wem sich die App verbindet

Wie bei jeder Internetverbindung sieht die Gegenseite deine IP-Adresse und den App-Namen. Dazu kommt die Version der App. Mehr sendet SwissEcho nicht mit.

| Wozu | Gegenseite |
| --- | --- |
| Radio hören | Streaming-Server des gewählten Senders |
| Beliebte Sender | radio-browser.info |
| Laufende Sendung, Titel und Folgen der SRG | il.srgssr.ch |
| Laufende Sendung bei laut.fm | api.laut.fm |
| Podcast-Ranglisten, Titelbilder und Podcast-Suche (sendet deinen Suchtext oder die Nummer des geöffneten Podcasts) | Apple (itunes.apple.com, mzstatic.com) |
| Podcast-Folgen und ihre Bilder; bei abonnierten Podcasts fragt die App beim Öffnen und etwa alle vier Stunden im Hintergrund nach neuen Folgen; das Fragen im Hintergrund lässt sich in den Einstellungen abschalten | Server, die der jeweilige Podcast angibt |
| Videos zu Podcasts, sobald du eines öffnest | Server, die der jeweilige Podcast angibt |
| Neue Senderliste, höchstens einmal täglich, nach einem Fehlschlag nach einer Stunde wieder; in den Einstellungen abschaltbar | GitHub (github.com, githubusercontent.com) |
| Neue Version der App, erst wenn du auf «Aktualisieren» tippst; kommt die App aus dem Zapstore, holt er sie | GitHub (api.github.com, github.com, githubusercontent.com) |
| Abgleich, falls du Geräte verbunden hast | Dein anderes Gerät; bei «Auch unterwegs» dazu ein Vermittler von iroh (iroh.link) |
| Chromecast, falls du es benutzt | Das gewählte Gerät in deinem WLAN; es holt den Ton selbst beim Sender oder Podcast. Am Computer sucht SwissEcho nur danach, solange die Auswahl der Geräte offen ist |

Tippst du bei einem Titel auf Spotify, YouTube Music oder Websuche, öffnet sich dieser Dienst mit dem Titel als Suchtext; am Computer sucht DuckDuckGo im Web. Meldest du einen fehlenden Sender, öffnet sich github.com mit Name und Adresse des Senders als Vorschlag; abgeschickt wird erst, wenn du dort mit deinem eigenen GitHub-Konto bestätigst. Der Eintrag «SwissEcho auf GitHub» in den Einstellungen öffnet nur unsere Seite dort. Unter «SwissEcho unterstützen» öffnet sich buymeacoffee.com im Browser oder deine eigene Lightning-Wallet; vorher geht nichts dorthin, und die App erfährt nicht, ob du spendest.

## Berechtigungen

- **Internet und Netzstatus:** Streams laden, «Nur über WLAN» einhalten
- **Mitteilungen:** Bedienung in der Benachrichtigung, Wecker, neue Podcast-Folgen
- **Wecker und Start nach Neustart:** Radiowecker
- **Ungefährer Standort (freiwillig):** Sender in deiner Nähe
- **Kamera (freiwillig):** den QR-Code am Computer lesen. Das Bild wird nur auf dem Handy ausgewertet und nie gespeichert
- **Apps installieren (freiwillig):** eine neue Version einrichten, wenn du es möchtest. Android fragt jedes Mal nach
- **Geräte in der Nähe (freiwillig, ab Android 17):** den verbundenen Computer im WLAN finden

## Löschen

Android-Einstellungen, Apps, SwissEcho, Speicher löschen, oder die App deinstallieren. Am Computer: die oben genannten Ordner löschen; das Entfernen der App lässt sie stehen, damit nach einer neuen Einrichtung alles noch da ist.
