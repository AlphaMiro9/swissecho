//! Alle Texte in fünf Sprachen. Fehlt eine Übersetzung, meldet es schon der Compiler.

pub struct Texts {
    pub search: &'static str,
    pub none: &'static str,
    pub stop: &'static str,
    pub play: &'static str,
    pub volume: &'static str,
    pub connecting: &'static str,
    pub retrying: &'static str,
    pub live: &'static str,
    pub mute: &'static str,
    pub genre: &'static str,
    pub region: &'static str,
    pub canton: &'static str,
    pub all: &'static str,
    /// Nach der Zahl der Treffer.
    pub stations: &'static str,
    pub reset: &'static str,
    pub list: &'static str,
    pub tiles: &'static str,
    pub pick: &'static str,
    pub close: &'static str,
    /// In der Reihenfolge von [`GENRES`].
    genres: [&'static str; 11],
}

/// So heissen die Genres im Katalog.
const GENRES: [&str; 11] = DE.genres;

impl Texts {
    /// Ein unbekanntes Genre bleibt, wie es im Katalog steht.
    pub fn genre_name<'a>(&self, name: &'a str) -> &'a str {
        GENRES.iter().position(|genre| *genre == name).map_or(name, |at| self.genres[at])
    }
}

const DE: Texts = Texts {
    search: "Sender suchen",
    none: "Kein Sender passt zu dieser Suche.",
    stop: "Stopp",
    play: "Abspielen",
    volume: "Lautstärke",
    connecting: "Lädt …",
    retrying: "Verbindung unterbrochen, neuer Versuch …",
    live: "Live",
    mute: "Kein Lautsprecher gefunden. Schliess einen an, dann geht es weiter.",
    genre: "Genre",
    region: "Region",
    canton: "Kanton",
    all: "Alle",
    stations: "Sender",
    reset: "Alle Sender zeigen",
    list: "Als Liste zeigen",
    tiles: "Als Kacheln zeigen",
    pick: "Wähl einen Sender.",
    close: "Schliessen",
    genres: [
        "Pop & Hits", "Electronic", "Rock", "News & Kultur", "Retro", "Hip-Hop & Soul", "Latin & World", "Volksmusik & Schlager", "Jazz & Blues", "Klassik", "Glaube",
    ],
};

static FR: Texts = Texts {
    search: "Chercher une station",
    none: "Aucune station ne correspond à cette recherche.",
    stop: "Arrêter",
    play: "Lecture",
    volume: "Volume",
    connecting: "Chargement …",
    retrying: "Connexion interrompue, nouvel essai …",
    live: "En direct",
    mute: "Aucun haut-parleur trouvé. Branche-en un et la lecture reprend.",
    genre: "Genre",
    region: "Région",
    canton: "Canton",
    all: "Toutes",
    stations: "stations",
    reset: "Afficher toutes les stations",
    list: "Afficher en liste",
    tiles: "Afficher en tuiles",
    pick: "Choisis une station.",
    close: "Fermer",
    genres: [
        "Pop & Hits", "Électro", "Rock", "Info & Culture", "Rétro", "Hip-Hop & Soul", "Latino & Monde", "Folklore & Schlager", "Jazz & Blues", "Classique", "Foi",
    ],
};

static IT: Texts = Texts {
    search: "Cerca stazione",
    none: "Nessuna stazione corrisponde a questa ricerca.",
    stop: "Ferma",
    play: "Riproduci",
    volume: "Volume",
    connecting: "Caricamento …",
    retrying: "Connessione interrotta, nuovo tentativo …",
    live: "In diretta",
    mute: "Nessun altoparlante trovato. Collegane uno e la riproduzione riprende.",
    genre: "Genere",
    region: "Regione",
    canton: "Cantone",
    all: "Tutte",
    stations: "stazioni",
    reset: "Mostra tutte le stazioni",
    list: "Mostra come elenco",
    tiles: "Mostra a riquadri",
    pick: "Scegli una stazione.",
    close: "Chiudi",
    genres: [
        "Pop & Hit", "Elettronica", "Rock", "Notizie & Cultura", "Retrò", "Hip-Hop & Soul", "Latina & Mondo", "Folclore & Schlager", "Jazz & Blues", "Classica", "Fede",
    ],
};

static RM: Texts = Texts {
    search: "Tschertgar emetturs",
    none: "Nagin emettur correspunda a questa tschertga.",
    stop: "Fermar",
    play: "Far ir",
    volume: "Volumen",
    connecting: "Chargia …",
    retrying: "Colliaziun interrutta, nova emprova …",
    live: "Live",
    mute: "Chattà nagin autpledader. Collia in, lura vai vinavant.",
    genre: "Gener",
    region: "Regiun",
    canton: "Chantun",
    all: "Tuts",
    stations: "emetturs",
    reset: "Mussar tut ils emetturs",
    list: "Mussar sco glista",
    tiles: "Mussar sco plattas",
    pick: "Tscherna in emettur.",
    close: "Serrar",
    genres: [
        "Pop & Hits", "Electronica", "Rock", "Novitads & Cultura", "Retro", "Hip-Hop & Soul", "Latin & Mund", "Musica populara & Schlager", "Jazz & Blues", "Classica", "Cardientscha",
    ],
};

static EN: Texts = Texts {
    search: "Search stations",
    none: "No station matches this search.",
    stop: "Stop",
    play: "Play",
    volume: "Volume",
    connecting: "Loading …",
    retrying: "Connection lost, trying again …",
    live: "Live",
    mute: "No speaker found. Connect one and playback continues.",
    genre: "Genre",
    region: "Region",
    canton: "Canton",
    all: "All",
    stations: "stations",
    reset: "Show all stations",
    list: "Show as list",
    tiles: "Show as tiles",
    pick: "Pick a station.",
    close: "Close",
    genres: [
        "Pop & Hits", "Electronic", "Rock", "News & Culture", "Retro", "Hip-Hop & Soul", "Latin & World", "Folk & Schlager", "Jazz & Blues", "Classical", "Faith",
    ],
};

pub fn system() -> &'static Texts {
    choose(&sys_locale::get_locale().unwrap_or_default())
}

pub fn choose(locale: &str) -> &'static Texts {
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
    fn speaks_the_language_of_the_system() {
        let stop = ["de-CH", "fr_CH.UTF-8", "it", "rm-CH", "C", ""].map(|locale| choose(locale).stop);
        assert_eq!(["Stopp", "Arrêter", "Ferma", "Fermar", "Stop", "Stop"], stop);
    }

    #[test]
    fn every_genre_of_the_catalog_is_translated() {
        for station in crate::page::stations() {
            for genre in &station.genres {
                assert!(GENRES.contains(&genre.as_str()), "{genre}");
            }
        }
        assert_eq!("Classique", FR.genre_name("Klassik"));
        assert_eq!("Polka", FR.genre_name("Polka"));
    }
}
