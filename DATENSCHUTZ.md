# Datenschutzerklärung SwissEcho

Stand: 26. Dezember 2026. Fragen dazu beantworten wir über die [Issues auf GitHub](https://github.com/AlphaMiro9/swissecho/issues).

## Kurz gesagt

SwissEcho hat kein Benutzerkonto, keine Werbung, keine Statistik und kein Tracking. Es gibt keinen Server von SwissEcho, an den Daten über dich gehen.

## Was auf deinem Gerät bleibt

Favoriten, Gruppen, eigene Sender, zuletzt gehörte Sender, die letzten 100 gehörten Titel mit Sender und Uhrzeit, gemerkte Titel, abonnierte Podcasts, Feed-Adressen geöffneter Podcasts, angefangene und weggeräumte Folgen, heruntergeladene Folgen, Einstellungen und Wecker. Je nach Gerät und Einstellung sichert Android diese Angaben, etwa in deinem eigenen Google-Konto oder mit Seedvault am Ort deiner Wahl. Aufnahmen liegen im Ordner `Music/SwissEcho`. Heruntergeladene Folgen sind von Sicherungen ausgenommen.

**Am Computer** liegen dieselben Angaben unter Linux in `~/.local/share/swissecho` und unter Windows in `%LOCALAPPDATA%\SwissEcho`, Gelerntes dort in der eigenen Datei `gelerntes.json`. Heruntergeladene Folgen liegen daneben im Ordner `podcasts`. Zwischengespeichertes, etwa der Ton zum Zurückspulen, Ranglisten und Bilder der Podcasts, liegt in `~/.cache/swissecho` und in `%LOCALAPPDATA%\SwissEcho\cache`. Einen Standort fragt der Computer nie ab. SwissEcho selbst sichert dort nichts automatisch; legst du eine Sicherung an, bestimmst du den Ort.

**Persönliche Vorschläge:** SwissEcho zählt auf dem Gerät, wie viele Minuten du einen Sender oder Podcast hörst, getrennt nach Werktag und Wochenende sowie Morgen, Tag, Abend und Nacht, und welche Sender du rasch wegschaltest. Genaue Zeitpunkte, Suchbegriffe und Standort gehören nicht dazu. Ältere Angaben verblassen: Nach 30 Tagen zählen sie noch halb. Diese Angaben verlassen das Gerät nie und sind auch von Sicherungen ausgenommen. In den Einstellungen unter «Persönliche Vorschläge» kannst du sie ansehen, löschen und das Lernen ausschalten.

**Standort:** Nur wenn du bei «In deiner Nähe» auf «Standort nutzen» tippst, fragt die App einmal nach dem ungefähren Standort. Er wird auf etwa einen Kilometer gerundet, nur auf dem Gerät gespeichert, von Sicherungen ausgenommen und nirgendwohin gesendet. Du kannst stattdessen einen Kanton wählen.

## Mit wem sich die App verbindet

Wie bei jeder Internetverbindung sieht die Gegenseite deine IP-Adresse und den App-Namen. Dazu kommt die Version der App. Mehr sendet SwissEcho nicht mit.

| Wozu | Gegenseite |
| --- | --- |
| Radio hören | Streaming-Server des gewählten Senders |
| Beliebte Sender | radio-browser.info |
| Laufende Sendung, Titel und Folgen der SRG | il.srgssr.ch |
| Laufende Sendung bei laut.fm | api.laut.fm |
| Podcast-Ranglisten, Titelbilder und Podcast-Suche (sendet deinen Suchtext oder die Nummer des geöffneten Podcasts) | Apple (itunes.apple.com, mzstatic.com) |
| Podcast-Folgen und ihre Bilder; bei abonnierten Podcasts fragt die App beim Öffnen nach neuen Folgen | Server, die der jeweilige Podcast angibt |
| Neue Senderliste, höchstens einmal täglich, nach einem Fehlschlag nach einer Stunde wieder; in den Einstellungen abschaltbar | GitHub (github.com, githubusercontent.com) |
| Chromecast, falls du es benutzt | Das gewählte Gerät in deinem WLAN; es holt den Ton selbst beim Sender oder Podcast. Am Computer sucht SwissEcho nur danach, solange die Auswahl der Geräte offen ist |

Tippst du bei einem Titel auf Spotify, YouTube Music oder Websuche, öffnet sich dieser Dienst mit dem Titel als Suchtext; am Computer sucht DuckDuckGo im Web. Meldest du einen fehlenden Sender, öffnet sich github.com mit Name und Adresse des Senders als Vorschlag; abgeschickt wird erst, wenn du dort mit deinem eigenen GitHub-Konto bestätigst.

## Berechtigungen

- **Internet und Netzstatus:** Streams laden, «Nur über WLAN» einhalten
- **Mitteilungen:** Bedienung in der Benachrichtigung, Wecker
- **Wecker und Start nach Neustart:** Radiowecker
- **Ungefährer Standort (freiwillig):** Sender in deiner Nähe

## Löschen

Android-Einstellungen, Apps, SwissEcho, Speicher löschen, oder die App deinstallieren. Am Computer: die oben genannten Ordner löschen.
