//! Alle Texte in fünf Sprachen. Was es auf Android schon gibt, kommt beim Bauen von dort; hier steht, was nur der Computer braucht.
use std::ops::Deref;

include!(concat!(env!("OUT_DIR"), "/texts.rs"));

pub struct Texts {
    phone: &'static Phone,
    pub volume: &'static str,
    pub connecting: &'static str,
    pub retrying: &'static str,
    pub mute: &'static str,
    pub unmetered: &'static str,
    pub blocked: &'static str,
    pub quality_note: &'static str,
    pub order_hint: &'static str,
    pub group_empty: &'static str,
    pub folder: &'static str,
    pub system: &'static str,
    pub damaged: &'static str,
    pub now_and_next: &'static str,
    pub today: &'static str,
    pub yesterday: &'static str,
    pub open_window: &'static str,
    pub quit: &'static str,
    pub cast_home: &'static str,
    pub alarm_note: &'static str,
    pub connect: &'static str,
    pub connect_text: &'static str,
    pub connect_note: &'static str,
    pub connect_new: &'static str,
    /// Titel des Vorschlags; auf dem Handy heisst er `pair_title`.
    pub full: &'static str,
    pub full_end: &'static str,
    pub pair_phone: &'static str,
    pub pair_phone_text: &'static str,
    pub copy_link: &'static str,
    /// Wo die App sich nicht selbst erneuern kann, etwa im Flatpak.
    pub new_version_text: &'static str,
    pub renewed: &'static str,
    pub restart: &'static str,
    pub rail_show: &'static str,
    pub rail_hide: &'static str,
    pub panel_hide: &'static str,
    /// Montag zuerst.
    pub weekdays: [&'static str; 7],
    /// In der Reihenfolge von [`GENRES`].
    genres: [&'static str; 11],
}

impl Deref for Texts {
    type Target = Phone;

    fn deref(&self) -> &Phone {
        self.phone
    }
}

/// So heissen die Genres im Katalog.
const GENRES: [&str; 11] = [
    "Pop & Hits", "Electronic", "Rock", "News & Kultur", "Retro", "Hip-Hop & Soul", "Latin & World", "Volksmusik & Schlager", "Jazz & Blues", "Klassik", "Glaube",
];

impl Texts {
    /// Ein unbekanntes Genre bleibt, wie es im Katalog steht.
    pub fn genre_name<'a>(&self, name: &'a str) -> &'a str {
        GENRES.iter().position(|genre| *genre == name).map_or(name, |at| self.genres[at])
    }
}

/// Setzt die Werte der Reihe nach für `%1$s`, `%1$d` oder `%s` ein.
pub fn fill(text: &str, values: &[&str]) -> String {
    let mut out = text.to_owned();
    for (i, value) in values.iter().enumerate() {
        for place in [format!("%{}$s", i + 1), format!("%{}$d", i + 1), "%s".into()] {
            out = out.replace(&place, value);
        }
    }
    out
}

/// Kürzel und Name jeder Sprache, in ihr selbst geschrieben.
pub const LANGUAGES: [(&str, &str); 5] = [("de", "Deutsch"), ("fr", "Français"), ("it", "Italiano"), ("rm", "Rumantsch"), ("en", "English")];

static DE: Texts = Texts {
    phone: &DE_PHONE,
    volume: "Lautstärke",
    connecting: "Lädt …",
    retrying: "Verbindung unterbrochen, neuer Versuch …",
    mute: "Kein Lautsprecher gefunden. Schliess einen an, dann geht es weiter.",
    unmetered: "Bei getakteter Verbindung nicht streamen",
    blocked: "Dieses Netz kostet Daten. In den Einstellungen kannst du das Hören trotzdem erlauben.",
    quality_note: "%1$d Sender bieten einen sparsamen Stream an; Automatisch nutzt ihn nur, wenn das Netz Daten kostet.",
    order_hint: "Rechtsklick oder lange drücken zum Verschieben und Entfernen, ziehen zum Ordnen.",
    group_empty: "Rechtsklick auf einen Sender oder lange drücken verschiebt ihn hierher.",
    folder: "Ordner öffnen",
    system: "Wie das System",
    damaged: "Deine gespeicherten Angaben waren unlesbar. Die alte Datei liegt noch daneben, eine Sicherung kannst du in den Einstellungen wiederherstellen.",
    now_and_next: "Sendung",
    today: "Heute",
    yesterday: "Gestern",
    open_window: "SwissEcho öffnen",
    quit: "Beenden",
    cast_home: "Zurück auf den Computer",
    alarm_note: "Der Computer muss eingeschaltet und SwissEcho offen sein. Das Fenster darfst du schliessen.",
    connect: "Handy verbinden",
    connect_text: "Öffne SwissEcho am Handy, wähle in den Einstellungen «Computer verbinden» und richte die Kamera auf den Code. Am Handy muss die neuste Version installiert sein.",
    connect_note: "Der Code gilt einmal und fünf Minuten lang.",
    connect_new: "Neuer Code",
    full: "Vollbild",
    full_end: "Vollbild beenden",
    pair_phone: "Auch auf dem Handy?",
    pair_phone_text: "SwissEcho gibt es auch für Android. Verbinde die beiden, dann hast du überall dieselben Favoriten und hörst Podcasts dort weiter, wo du aufgehört hast. Ohne Konto.",
    copy_link: "Link kopieren",
    new_version_text: "Auf GitHub ansehen und holen",
    renewed: "Die neue Version ist eingerichtet und läuft nach einem Neustart.",
    restart: "Neu starten",
    rail_show: "Leiste ausklappen",
    rail_hide: "Leiste einklappen",
    panel_hide: "Player einklappen",
    weekdays: ["Montag", "Dienstag", "Mittwoch", "Donnerstag", "Freitag", "Samstag", "Sonntag"],
    genres: [
        "Pop & Hits", "Electronic", "Rock", "News & Kultur", "Retro", "Hip-Hop & Soul", "Latin & World", "Volksmusik & Schlager", "Jazz & Blues", "Klassik", "Glaube",
    ],
};

static FR: Texts = Texts {
    phone: &FR_PHONE,
    volume: "Volume",
    connecting: "Chargement …",
    retrying: "Connexion interrompue, nouvel essai …",
    mute: "Aucun haut-parleur trouvé. Branche-en un et la lecture reprend.",
    unmetered: "Ne pas écouter sur une connexion limitée",
    blocked: "Ce réseau est limité. Tu peux quand même autoriser l’écoute dans les réglages.",
    quality_note: "%1$d stations proposent un flux économe ; Automatique ne l’utilise que sur un réseau limité.",
    order_hint: "Clic droit ou appui long pour déplacer ou retirer, glisse pour trier.",
    group_empty: "Un clic droit ou un appui long sur une station permet de la déplacer ici.",
    folder: "Ouvrir le dossier",
    system: "Comme le système",
    damaged: "Tes données enregistrées étaient illisibles. L’ancien fichier est conservé ; tu peux restaurer une sauvegarde dans les réglages.",
    now_and_next: "Émission",
    today: "Aujourd’hui",
    yesterday: "Hier",
    open_window: "Ouvrir SwissEcho",
    quit: "Quitter",
    cast_home: "Revenir à l’ordinateur",
    alarm_note: "L’ordinateur doit rester allumé et SwissEcho ouvert. Tu peux fermer la fenêtre.",
    connect: "Connecter le téléphone",
    connect_text: "Ouvre SwissEcho sur le téléphone, choisis «Connecter l’ordinateur» dans les réglages et vise le code. La dernière version doit être installée sur le téléphone.",
    connect_note: "Le code est valable une fois et pendant cinq minutes.",
    connect_new: "Nouveau code",
    full: "Plein écran",
    full_end: "Quitter le plein écran",
    pair_phone: "Aussi sur le téléphone ?",
    pair_phone_text: "SwissEcho existe aussi pour Android. Relie les deux : tu retrouves partout les mêmes favoris et tu reprends tes podcasts là où tu t’es arrêté. Sans compte.",
    copy_link: "Copier le lien",
    new_version_text: "Voir et télécharger sur GitHub",
    renewed: "La nouvelle version est installée et démarre au prochain lancement.",
    restart: "Redémarrer",
    rail_show: "Déplier la barre",
    rail_hide: "Replier la barre",
    panel_hide: "Replier le lecteur",
    weekdays: ["Lundi", "Mardi", "Mercredi", "Jeudi", "Vendredi", "Samedi", "Dimanche"],
    genres: [
        "Pop & Hits", "Électro", "Rock", "Info & Culture", "Rétro", "Hip-Hop & Soul", "Latino & Monde", "Folklore & Schlager", "Jazz & Blues", "Classique", "Foi",
    ],
};

static IT: Texts = Texts {
    phone: &IT_PHONE,
    volume: "Volume",
    connecting: "Caricamento …",
    retrying: "Connessione interrotta, nuovo tentativo …",
    mute: "Nessun altoparlante trovato. Collegane uno e la riproduzione riprende.",
    unmetered: "Non riprodurre con una connessione a consumo",
    blocked: "Questa rete è a consumo. Puoi comunque consentire l’ascolto nelle impostazioni.",
    quality_note: "%1$d stazioni offrono un flusso leggero; Automatica lo usa solo con una rete a consumo.",
    order_hint: "Clic destro o pressione lunga per spostare o rimuovere, trascina per ordinare.",
    group_empty: "Clic destro o pressione lunga su una stazione per spostarla qui.",
    folder: "Apri la cartella",
    system: "Come il sistema",
    damaged: "I tuoi dati salvati erano illeggibili. Il vecchio file è conservato; puoi ripristinare un backup nelle impostazioni.",
    now_and_next: "Programma",
    today: "Oggi",
    yesterday: "Ieri",
    open_window: "Apri SwissEcho",
    quit: "Esci",
    cast_home: "Torna al computer",
    alarm_note: "Il computer deve restare acceso e SwissEcho aperto. Puoi chiudere la finestra.",
    connect: "Collega il telefono",
    connect_text: "Apri SwissEcho sul telefono, scegli «Collega il computer» nelle impostazioni e inquadra il codice. Sul telefono deve essere installata l’ultima versione.",
    connect_note: "Il codice vale una volta sola, per cinque minuti.",
    connect_new: "Nuovo codice",
    full: "Schermo intero",
    full_end: "Esci da schermo intero",
    pair_phone: "Anche sul telefono?",
    pair_phone_text: "SwissEcho c’è anche per Android. Collega i due: avrai ovunque gli stessi preferiti e riprenderai i podcast da dove eri rimasto. Senza account.",
    copy_link: "Copia link",
    new_version_text: "Guarda e scarica su GitHub",
    renewed: "La nuova versione è installata e parte al prossimo avvio.",
    restart: "Riavvia",
    rail_show: "Espandi la barra",
    rail_hide: "Comprimi la barra",
    panel_hide: "Comprimi il lettore",
    weekdays: ["Lunedì", "Martedì", "Mercoledì", "Giovedì", "Venerdì", "Sabato", "Domenica"],
    genres: [
        "Pop & Hit", "Elettronica", "Rock", "Notizie & Cultura", "Retrò", "Hip-Hop & Soul", "Latina & Mondo", "Folclore & Schlager", "Jazz & Blues", "Classica", "Fede",
    ],
};

static RM: Texts = Texts {
    phone: &RM_PHONE,
    volume: "Volumen",
    connecting: "Chargia …",
    retrying: "Colliaziun interrutta, nova emprova …",
    mute: "Chattà nagin autpledader. Collia in, lura vai vinavant.",
    unmetered: "Betg emetter cun ina colliaziun limitada",
    blocked: "Questa rait custa datas. En ils parameters pos ti tuttina lubir il tadlar.",
    quality_note: "%1$d emetturs porschan in stream spargnus; Automatic al dovra mo sche la rait custa datas.",
    order_hint: "Clic dretg u smatgar ditg per spustar u allontanar, tira per ordinar.",
    group_empty: "Clic dretg u smatgar ditg sin in emettur al spusta nà qua.",
    folder: "Avrir l’ordinatur",
    system: "Sco il sistem",
    damaged: "Tias datas memorisadas n’eran betg legiblas. La datoteca veglia è anc qua; ina copia da segirezza pos ti restaurar en ils parameters.",
    now_and_next: "Emissiun",
    today: "Oz",
    yesterday: "Ier",
    open_window: "Avrir SwissEcho",
    quit: "Terminar",
    cast_home: "Enavos al computer",
    alarm_note: "Il computer sto restar envidà e SwissEcho avert. La fanestra pos ti serrar.",
    connect: "Colliar il telefonin",
    connect_text: "Avra SwissEcho sin il telefonin, tscherna «Colliar il computer» en ils parameters e drizza la camera sin il code. Sin il telefonin sto esser installada la versiun la pli nova.",
    connect_note: "Il code vala ina giada e tschintg minutas.",
    connect_new: "Nov code",
    full: "Entir visur",
    full_end: "Finir l’entir visur",
    pair_phone: "Era sin il telefonin?",
    pair_phone_text: "SwissEcho datti era per Android. Collia ils dus, lura has ti dapertut ils medems favurits e taidlas vinavant ils podcasts là nua che ti has chalà. Senza conto.",
    copy_link: "Copiar la colliaziun",
    new_version_text: "Guardar e chargiar giu sin GitHub",
    renewed: "La nova versiun è installada e parta cun la proxima avertura.",
    restart: "Reaviar",
    rail_show: "Avrir la barra",
    rail_hide: "Serrar la barra",
    panel_hide: "Serrar il player",
    weekdays: ["Glindesdi", "Mardi", "Mesemna", "Gievgia", "Venderdi", "Sonda", "Dumengia"],
    genres: [
        "Pop & Hits", "Electronica", "Rock", "Novitads & Cultura", "Retro", "Hip-Hop & Soul", "Latin & Mund", "Musica populara & Schlager", "Jazz & Blues", "Classica", "Cardientscha",
    ],
};

static EN: Texts = Texts {
    phone: &EN_PHONE,
    volume: "Volume",
    connecting: "Loading …",
    retrying: "Connection lost, trying again …",
    mute: "No speaker found. Connect one and playback continues.",
    unmetered: "Do not stream on metered connections",
    blocked: "This network is metered. You can still allow playback in the settings.",
    quality_note: "%1$d stations offer a data-saving stream; Automatic uses it only on metered networks.",
    order_hint: "Right-click or long-press to move or remove, drag to reorder.",
    group_empty: "Right-click or long-press a station to move it here.",
    folder: "Open folder",
    system: "Same as system",
    damaged: "Your saved data could not be read. The old file is kept next to it; you can restore a backup in the settings.",
    now_and_next: "Programme",
    today: "Today",
    yesterday: "Yesterday",
    open_window: "Open SwissEcho",
    quit: "Quit",
    cast_home: "Back to the computer",
    alarm_note: "The computer must stay on with SwissEcho running. You can close the window.",
    connect: "Connect phone",
    connect_text: "Open SwissEcho on your phone, choose “Connect computer” in the settings and point the camera at the code. The latest version must be installed on the phone.",
    connect_note: "The code works once and for five minutes.",
    connect_new: "New code",
    full: "Full screen",
    full_end: "Exit full screen",
    pair_phone: "On your phone too?",
    pair_phone_text: "SwissEcho is also available for Android. Connect the two and you’ll have the same favourites everywhere and pick up podcasts where you left off. No account.",
    copy_link: "Copy link",
    new_version_text: "View and download on GitHub",
    renewed: "The new version is installed and runs after a restart.",
    restart: "Restart",
    rail_show: "Expand sidebar",
    rail_hide: "Collapse sidebar",
    panel_hide: "Collapse player",
    weekdays: ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"],
    genres: [
        "Pop & Hits", "Electronic", "Rock", "News & Culture", "Retro", "Hip-Hop & Soul", "Latin & World", "Folk & Schlager", "Jazz & Blues", "Classical", "Faith",
    ],
};

/// `wish` ist die Sprache aus den Einstellungen, leer für die des Systems.
pub fn choose(wish: &str) -> &'static Texts {
    let system = || sys_locale::get_locale().unwrap_or_default();
    let locale = if wish.is_empty() { system() } else { wish.to_owned() };
    match locale.get(..2) {
        Some("de") => &DE,
        Some("fr") => &FR,
        Some("it") => &IT,
        Some("rm") => &RM,
        _ => &EN,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaks_five_languages() {
        let loading = ["de-CH", "fr_CH.UTF-8", "it", "rm-CH", "C"].map(|locale| choose(locale).connecting);
        assert_eq!(["Lädt …", "Chargement …", "Caricamento …", "Chargia …", "Loading …"], loading);
        assert_eq!("Favoriten", choose("de").favorites);
        assert_eq!("Los geht's", choose("de").done);
        assert_eq!("12 Sender, Stand 1", fill("%1$d Sender, Stand %2$s", &["12", "1"]));
    }

    #[test]
    fn placeholders_match_in_every_language() {
        for (code, _) in LANGUAGES {
            let t = choose(code);
            for (text, count) in [(t.catalog_state, 2), (t.quality_note, 1), (t.stations, 1), (t.about_text, 1), (t.missing_added, 1), (t.minutes, 1), (t.behind_live, 1), (t.cast_on, 1), (t.cast_ended, 1), (t.alarm_station, 1), (t.alarm_snoozing, 1), (t.synced, 1), (t.connected, 1), (t.part_title, 1), (t.duet_with, 1), (t.duet_ended, 1), (t.duet_failed, 1)] {
                let filled = fill(text, &["7", "8"][..count]);
                assert!(!filled.contains('%') && filled.contains('7'), "{code}: {text}");
            }
        }
    }

    #[test]
    fn every_genre_of_the_catalog_is_translated() {
        for station in crate::state::shipped().stations {
            for genre in &station.genres {
                assert!(GENRES.contains(&genre.as_str()), "{genre}");
            }
        }
        assert_eq!("Classique", FR.genre_name("Klassik"));
        assert_eq!("Polka", FR.genre_name("Polka"));
    }
}
