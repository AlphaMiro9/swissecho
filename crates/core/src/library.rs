//! Was dem Nutzer gehört: Favoriten, eigene Sender, Titel und Einstellungen, dazu die Sicherung im Format der Android-App.
use crate::alarm::EVERY_DAY;
use crate::favorites::{tidy, Group};
use crate::playback::BANDS;
use crate::{Region, Station};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::HashSet;

const HISTORY: usize = 100;
const RECENT: usize = 12;
pub(crate) const STARTED: usize = 20;
/// So viele gehörte Folgen bleiben gemerkt; der Posteingang reicht nur dreissig Tage zurück.
pub(crate) const SEEN: usize = 1000;
/// Längster Name eines eigenen Senders.
pub const NAME: usize = 80;
/// Grösser ist keine Sicherung; mehr zu lesen füllte nur den Speicher.
pub const BACKUP: u64 = 4 << 20;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Buffer {
    #[default]
    Fast,
    Normal,
    Safe,
}

impl Buffer {
    /// Sekunden Vorrat, bevor der Ton beginnt, und nach einem Aussetzer.
    pub fn seconds(self) -> (f64, f64) {
        match self {
            Buffer::Fast => (0.4, 1.5),
            Buffer::Normal => (1.5, 4.0),
            Buffer::Safe => (4.0, 10.0),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Quality {
    #[default]
    Auto,
    High,
    Saver,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub onboarded: bool,
    pub autoplay: bool,
    /// Nicht streamen, solange das Netz Daten kostet.
    pub unmetered_only: bool,
    /// Den Knopf zeigen, wo es eine Folge auch als Video gibt.
    pub videos: bool,
    pub auto_update: bool,
    pub buffer: Buffer,
    pub quality: Quality,
    pub region: Option<Region>,
    pub genres: Vec<String>,
    /// Für «In deiner Nähe»; leer ohne Wahl.
    pub canton: String,
    /// Leer heisst: die Sprache des Systems.
    pub language: String,
    pub gains: [f32; BANDS.len()],
    pub personal: bool,
    pub tiles: bool,
    /// Senderwahl und weitere Folgen im Player weggeklappt.
    pub dial_folded: bool,
    pub episodes_folded: bool,
    /// Am Computer: Navigation links und Player rechts eingeklappt.
    pub rail_folded: bool,
    pub panel_folded: bool,
    /// Der Vorschlag, das andere Gerät zu verbinden, kommt nur einmal.
    pub pairing_offered: bool,
    pub volume: f32,
    /// Wer was spielt, wenn Handy und Computer zugleich spielen.
    pub side: crate::duet::Side,
    /// Tempo der Podcasts in Prozent.
    pub speed: u16,
    pub alarm: bool,
    /// Weckzeit in Minuten nach Mitternacht.
    pub alarm_minutes: u16,
    /// Wochentage als Bits, Montag zuerst; ohne läutet er einmal.
    pub alarm_days: u8,
    /// Leer, solange keiner gewählt ist.
    pub alarm_station: String,
    /// Bis dann wird geschlummert, in Millisekunden seit 1970; sonst 0.
    pub alarm_snooze: i64,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            onboarded: false,
            autoplay: false,
            unmetered_only: false,
            videos: false,
            auto_update: true,
            buffer: Buffer::Fast,
            quality: Quality::Auto,
            region: None,
            genres: Vec::new(),
            canton: String::new(),
            language: String::new(),
            gains: [0.0; BANDS.len()],
            personal: true,
            tiles: true,
            dial_folded: false,
            episodes_folded: false,
            rail_folded: false,
            panel_folded: false,
            pairing_offered: false,
            volume: 1.0,
            side: Default::default(),
            speed: 100,
            alarm: false,
            alarm_minutes: 7 * 60,
            alarm_days: EVERY_DAY,
            alarm_station: String::new(),
            alarm_snooze: 0,
        }
    }
}

/// Ein Titel, den ein Sender mitgeschickt hat. Die kurzen Namen sind die der Sicherung.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Played {
    /// Millisekunden seit 1970.
    #[serde(rename = "t")]
    pub time: i64,
    #[serde(rename = "s")]
    pub station: String,
    #[serde(rename = "n")]
    pub title: String,
}

/// Eine Sendung oder ein Podcast, von dem es Folgen zum Nachhören gibt.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Show {
    pub id: String,
    #[serde(rename = "t")]
    pub title: String,
    #[serde(rename = "l", default)]
    pub lead: String,
    #[serde(rename = "i", default)]
    pub image: String,
}

/// Eine Folge mit allem, was es zum Weiterhören braucht. Zeiten in Millisekunden, 0 heisst unbekannt.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Started {
    pub url: String,
    pub title: String,
    pub show: String,
    pub show_id: String,
    pub image: String,
    pub duration: i64,
    /// Wo es weitergeht; 0 heisst von vorn.
    pub position: i64,
}

/// Eine Folge auf dem Gerät oder auf dem Weg dorthin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Download {
    pub id: String,
    pub entry: Started,
    /// Name der Datei im Ordner der Podcasts.
    pub file: String,
    pub done: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Own {
    pub name: String,
    pub url: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub settings: Settings,
    pub groups: Vec<Group>,
    pub own: Vec<Own>,
    pub saved: Vec<Played>,
    pub history: Vec<Played>,
    pub recent: Vec<String>,
    pub podcasts: Vec<Show>,
    /// Zuletzt gehörte Folgen, die neuste zuerst.
    pub started: Vec<Started>,
    /// Folgen, die schon einmal liefen oder weggeräumt wurden, gelten nicht mehr als neu.
    pub seen: Vec<String>,
    /// Aus dem Posteingang weggeräumt.
    pub cleared: Vec<String>,
    /// Die neuste zuerst.
    pub downloads: Vec<Download>,
}

/// Gleiche Kennung wie auf Android, damit Favoriten eigener Sender eine Sicherung überstehen.
pub fn custom(name: &str, url: &str) -> Station {
    let digest = Sha256::digest(url.as_bytes());
    let id: String = digest.iter().take(10).map(|byte| format!("{byte:02x}")).collect();
    let old = url.encode_utf16().fold(0i32, |hash, unit| hash.wrapping_mul(31).wrapping_add(i32::from(unit)));
    Station {
        id: format!("custom-{id}"),
        name: name.into(),
        url: url.into(),
        hls: url.split('?').next().is_some_and(|path| path.ends_with(".m3u8")),
        // Bis Version 0.9.1 war die Kennung auf Android so kurz.
        aliases: vec![format!("custom-{:x}", old as u32)],
        ..Default::default()
    }
}

fn is_address(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// Der Titel, sofern es ein Titel ist und nicht der Sendername oder Eigenwerbung.
pub fn song_of<'a>(station: &str, title: &'a str) -> Option<&'a str> {
    let clean = title.trim().trim_matches('-').trim();
    let small = clean.to_lowercase();
    let promo = ["www.", "http:", "https:", "angebot der srg"].iter().any(|word| small.contains(word));
    let word = |c: char| c.is_alphanumeric() || c == '_';
    let site = small.match_indices('.').any(|(at, _)| {
        let named = small[..at].ends_with(|c| word(c) || c == '-');
        let end: String = small[at + 1..].chars().take_while(|c| word(*c)).collect();
        named && ["ch", "com", "fm", "net", "org", "radio"].contains(&end.as_str())
    });
    (clean.chars().count() >= 3 && small != station.to_lowercase() && !promo && !site).then_some(clean)
}

/// Hängt an und vergisst das Älteste.
fn mark(list: &mut Vec<String>, key: &str) {
    if !list.iter().any(|known| known == key) {
        list.push(key.into());
        let old = list.len().saturating_sub(SEEN);
        list.drain(..old);
    }
}

impl Library {
    pub fn is_favorite(&self, id: &str) -> bool {
        self.groups.iter().any(|g| g.ids.iter().any(|known| known == id))
    }

    pub fn favorites(&self) -> impl Iterator<Item = &String> {
        self.groups.iter().flat_map(|g| &g.ids)
    }

    pub fn toggle_favorite(&mut self, id: &str) {
        let known = self.is_favorite(id);
        self.groups = tidy(std::mem::take(&mut self.groups));
        if known {
            self.groups.iter_mut().for_each(|g| g.ids.retain(|other| other != id));
        } else if let Some(first) = self.groups.first_mut() {
            first.ids.push(id.into());
        }
    }

    pub fn is_saved(&self, title: &str) -> bool {
        self.saved.iter().any(|p| p.title == title)
    }

    pub fn toggle_saved(&mut self, entry: Played) {
        if self.is_saved(&entry.title) {
            self.saved.retain(|p| p.title != entry.title);
        } else {
            self.saved.insert(0, entry);
        }
    }

    /// Merkt sich einen gespielten Titel und meldet, ob er neu ist.
    pub fn add_title(&mut self, station: &str, title: &str, time: i64) -> bool {
        let Some(title) = song_of(station, title) else { return false };
        if self.history.first().is_some_and(|p| p.station == station && p.title.to_lowercase() == title.to_lowercase()) {
            return false;
        }
        self.history.insert(0, Played { time, station: station.into(), title: title.into() });
        self.history.truncate(HISTORY);
        true
    }

    pub fn remember(&mut self, id: &str) {
        self.recent.retain(|known| known != id);
        self.recent.insert(0, id.into());
        self.recent.truncate(RECENT);
    }

    pub fn follows(&self, show: &str) -> bool {
        self.podcasts.iter().any(|p| p.id == show)
    }

    pub fn toggle_follow(&mut self, show: Show) {
        if self.follows(&show.id) {
            self.podcasts.retain(|p| p.id != show.id);
        } else {
            self.podcasts.insert(0, show);
        }
    }

    pub fn mark_seen(&mut self, key: &str) {
        mark(&mut self.seen, key);
    }

    pub fn clear_away(&mut self, key: &str) {
        mark(&mut self.cleared, key);
        self.mark_seen(key);
    }

    /// Merkt sich eine begonnene Folge und nennt, wo sie weitergeht.
    pub fn start(&mut self, mut entry: Started) -> i64 {
        // Ohne Längenangabe des Feeds bleibt eine früher gemessene stehen.
        if let Some(at) = self.started.iter().position(|s| s.url == entry.url) {
            let known = self.started.remove(at);
            entry.duration = if entry.duration > 0 { entry.duration } else { known.duration };
            entry.position = known.position;
            if entry.show_id.is_empty() {
                entry.show_id = known.show_id;
            }
        }
        self.mark_seen(&entry.url);
        let position = entry.position;
        self.started.insert(0, entry);
        // Was auf dem Gerät liegt, behält seine Stelle.
        let mut count = 0;
        let downloads = &self.downloads;
        self.started.retain(|s| {
            count += 1;
            count <= STARTED || downloads.iter().any(|d| d.entry.url == s.url)
        });
        position
    }

    /// Wo eine Folge weitergeht; kaum begonnene und fast fertig gehörte beginnen wieder von vorn.
    pub fn remember_position(&mut self, url: &str, position: i64, duration: i64) {
        let Some(entry) = self.started.iter_mut().find(|s| s.url == url) else { return };
        if duration > 0 {
            entry.duration = duration;
        }
        entry.position = if position < 10_000 || duration > 0 && position > duration - 20_000 { 0 } else { position };
    }

    pub fn position(&self, url: &str) -> i64 {
        self.started.iter().find(|s| s.url == url).map_or(0, |s| s.position)
    }

    /// Nimmt eine Folge aus «Weiterhören» und vergisst die Stelle.
    pub fn forget_started(&mut self, url: &str) {
        self.started.retain(|s| s.url != url);
        self.mark_seen(url);
    }

    /// Manche Folgen nennen ihre Adresse erst später, darum gilt auch die Kennung.
    pub fn download(&self, id: &str, url: &str) -> Option<&Download> {
        self.downloads.iter().find(|d| d.id == id || !url.is_empty() && d.entry.url == url)
    }

    pub fn own_stations(&self) -> Vec<Station> {
        self.own.iter().map(|o| custom(&o.name, &o.url)).collect()
    }

    pub fn save_own(&mut self, name: &str, url: &str) {
        self.own.retain(|o| o.url != url);
        self.own.push(Own { name: name.chars().take(NAME).collect(), url: url.into() });
    }

    pub fn clear_own(&mut self) {
        let gone: HashSet<String> = self.own_stations().into_iter().map(|s| s.id).collect();
        self.own.clear();
        self.groups.iter_mut().for_each(|g| g.ids.retain(|id| !gone.contains(id)));
        self.recent.retain(|id| !gone.contains(id));
    }

    /// Stellt Gespeichertes auf die heutigen Kennungen um; `today` kennt sie.
    pub fn adopt(&mut self, today: impl Fn(&str) -> Option<String>) {
        let own = self.own_stations();
        let name = |id: &String| {
            let mine = || own.iter().find(|s| s.id == *id || s.aliases.contains(id)).map(|s| s.id.clone());
            today(id).or_else(mine).unwrap_or_else(|| id.clone())
        };
        self.groups.iter_mut().for_each(|g| g.ids = g.ids.iter().map(name).collect());
        self.groups = tidy(std::mem::take(&mut self.groups));
        let mut seen = HashSet::new();
        self.recent = self.recent.iter().map(name).filter(|id| seen.insert(id.clone())).collect();
    }

    pub fn backup(&self) -> String {
        let region = self.settings.region.map_or(String::new(), |r| format!("{r:?}").to_uppercase());
        let mut genres = self.settings.genres.clone();
        genres.sort();
        let all = json!({
            "swissecho": 1,
            "favorites": self.favorites().collect::<Vec<_>>(),
            "groups": self.groups,
            "saved": self.saved,
            "own": self.own,
            "podcasts": self.podcasts,
            "region": region,
            "genres": genres,
        });
        format!("{all:#}")
    }

    /// Übernimmt eine Sicherung ganz oder gar nicht. Vorhandenes bleibt erhalten.
    pub fn restore(&mut self, text: &str, today: impl Fn(&str) -> Option<String>) -> Result<(), String> {
        /// Was in jeder Sicherung steht; der Rest fehlt in denen älterer Versionen.
        #[derive(Deserialize)]
        struct Backup {
            swissecho: u32,
            favorites: Vec<String>,
            groups: Option<Vec<Group>>,
            #[serde(default)]
            saved: Vec<Played>,
            own: Vec<Own>,
            #[serde(default)]
            podcasts: Vec<Show>,
            region: Value,
            genres: Vec<String>,
        }
        let backup: Backup = serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| e.to_string())?;
        if backup.swissecho != 1 {
            return Err("unbekannte Version".into());
        }
        if !backup.own.iter().all(|o| is_address(&o.url)) {
            return Err("eigener Sender ohne gültige Adresse".into());
        }
        let region = match backup.region.as_str() {
            Some("DE") => Some(Region::De),
            Some("FR") => Some(Region::Fr),
            Some("IT") => Some(Region::It),
            Some("RM") => Some(Region::Rm),
            Some("" | "OTHER") => None,
            _ => return Err("unbekannte Region".into()),
        };
        // Ab hier kann nichts mehr scheitern.
        for own in backup.own {
            if !self.own.iter().any(|o| o.url == own.url) {
                self.save_own(&own.name, &own.url);
            }
        }
        for show in backup.podcasts {
            let known = self.podcasts.iter().any(|p| p.id == show.id);
            if !known && (is_address(&show.id) || show.id.starts_with("itunes:")) {
                self.podcasts.push(show);
            }
        }
        for title in backup.saved {
            if !self.is_saved(&title.title) {
                self.saved.push(title);
            }
        }
        self.saved.sort_by_key(|p| std::cmp::Reverse(p.time));
        self.groups.extend(backup.groups.unwrap_or_else(|| vec![Group { name: String::new(), ids: backup.favorites }]));
        self.adopt(today);
        self.settings.region = region;
        self.settings.genres = backup.genres;
        Ok(())
    }
}

/// Auswahl für die Einrichtung: die meistgehörten Sender der Sprachregion. Die ersten zwei sind vorgewählt, SRF ist immer dabei.
pub fn starters(stations: &[Station], region: Option<Region>) -> Vec<&Station> {
    const GERMAN: [&str; 10] = [
        "Radio SRF 1", "Radio SRF 3", "Radio Swiss Pop", "SRF Musikwelle", "Radio Pilatus", "Radio 24", "Energy Zürich (NRJ)",
        "Radio Zürisee", "Radio Central", "Radio FM1",
    ];
    let names: Vec<&str> = match region {
        Some(Region::Fr) => vec![
            "RTS La Première", "Radio SRF 3", "Radio Swiss Pop", "LFM", "RTS Option Musique", "One FM", "Rhône FM", "Rouge FM",
            "RTS Couleur 3", "RadioFr. Fribourg", "Radio Lac",
        ],
        Some(Region::It) => vec![
            "RSI Rete Uno", "Radio SRF 3", "Radio 3i", "Radio Ticino", "RSI Rete Tre", "Radio Swiss Pop", "RSI Rete Due",
            "Radio Ticino Pop", "Radio Swiss Jazz", "Radio Svizzera Classica",
        ],
        // Für die rätoromanische Schweiz gibt es keine eigene Messung.
        Some(Region::Rm) => {
            let rest = GERMAN.into_iter().filter(|name| *name != "Radio SRF 3").take(8);
            ["RTR Radio Rumantsch", "Radio SRF 3"].into_iter().chain(rest).collect()
        }
        _ => GERMAN.to_vec(),
    };
    names.into_iter().filter_map(|name| stations.iter().find(|s| s.name == name)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// So schreibt die Android-App: `JSONObject.toString(2)` mit maskierten Schrägstrichen.
    const PHONE: &str = r#"{
  "swissecho": 1,
  "favorites": ["alt", "custom-b4db0b1c", "srf1"],
  "groups": [{"name": "", "ids": ["alt", "srf1"]}, {"name": "Znacht", "ids": ["custom-b4db0b1c"]}],
  "saved": [{"t": 1766000000000, "s": "Radio SRF 3", "n": "Patent Ochsner - Bälpmoos"}, {"t": 1767000000000, "s": "Radio 24", "n": "Züri West - I schänke dr mis Härz"}],
  "own": [{"name": "Mein Sender", "url": "https:\/\/example.org\/stream.mp3"}],
  "podcasts": [{"id": "itunes:123", "t": "Echo der Zeit", "l": "", "i": "https:\/\/example.org\/b.jpg"}, {"id": "file:x", "t": "?", "l": "", "i": ""}],
  "region": "DE",
  "genres": ["Rock"]
}"#;

    fn today(id: &str) -> Option<String> {
        match id {
            "alt" | "neu" => Some("neu".into()),
            "srf1" => Some("srf1".into()),
            _ => None,
        }
    }

    #[test]
    fn a_backup_from_the_phone_arrives_completely() {
        let mine = custom("Mein Sender", "https://example.org/stream.mp3");
        let phone = PHONE.replace("custom-b4db0b1c", &mine.aliases[0]);
        let mut library = Library { groups: vec![Group { name: String::new(), ids: vec!["srf1".into(), "hier".into()] }], ..Default::default() };
        library.restore(&phone, today).unwrap();
        assert_eq!(
            vec![Group { name: String::new(), ids: vec!["srf1".into(), "hier".into(), "neu".into()] }, Group { name: "Znacht".into(), ids: vec![mine.id.clone()] }],
            library.groups
        );
        assert_eq!(vec!["Züri West - I schänke dr mis Härz", "Patent Ochsner - Bälpmoos"], library.saved.iter().map(|p| p.title.as_str()).collect::<Vec<_>>());
        assert_eq!(vec![mine.id], library.own_stations().into_iter().map(|s| s.id).collect::<Vec<_>>());
        assert_eq!(vec!["Echo der Zeit"], library.podcasts.iter().map(|p| p.title.as_str()).collect::<Vec<_>>());
        assert_eq!((Some(Region::De), vec!["Rock".to_string()]), (library.settings.region, library.settings.genres.clone()));

        // Nochmals dieselbe ändert nichts, und die eigene kommt anderswo gleich an.
        let before = library.clone();
        library.restore(&phone, today).unwrap();
        assert_eq!(before, library);
        let mut other = Library::default();
        other.restore(&library.backup(), today).unwrap();
        assert_eq!(library, other);
    }

    #[test]
    fn an_old_backup_without_groups_still_works() {
        let mut library = Library::default();
        library.restore(r#"{"swissecho":1,"favorites":["srf1"],"own":[],"region":"","genres":[]}"#, today).unwrap();
        assert!(library.is_favorite("srf1"));
    }

    #[test]
    fn a_broken_backup_changes_nothing() {
        for broken in [
            "",
            "[]",
            &PHONE[..PHONE.len() - 20],
            &PHONE.replace("\"swissecho\": 1", "\"swissecho\": 2"),
            &PHONE.replace("https:\\/\\/example.org\\/stream.mp3", "file:\\/\\/etc"),
            &PHONE.replace("\"DE\"", "\"XX\""),
        ] {
            let mut library = Library::default();
            assert!(library.restore(broken, today).is_err(), "{broken}");
            assert_eq!(Library::default(), library);
        }
    }

    #[test]
    fn only_songs_count_as_songs() {
        assert_eq!(Some("Züri West - Fingt ds Glück eim"), song_of("Radio X", " Züri West - Fingt ds Glück eim - "));
        assert_eq!(Some("Mr. President - Coco Jamboo"), song_of("Radio X", "Mr. President - Coco Jamboo"));
        for promo in ["Radio X", "radio x", "Hör uns auf radiox.ch", "www.x", "https://a", "Ein Angebot der SRG", "- -", "ab"] {
            assert_eq!(None, song_of("Radio X", promo), "{promo}");
        }
    }

    #[test]
    fn titles_and_stations_are_remembered_once() {
        let mut library = Library::default();
        assert!(library.add_title("A", "Eins - Zwei", 1));
        assert!(!library.add_title("A", "EINS - zwei", 2));
        assert!(library.add_title("B", "Eins - Zwei", 3));
        for i in 0..20 {
            library.remember(&format!("{}", i % 15));
        }
        assert_eq!((12, "4"), (library.recent.len(), library.recent[0].as_str()));
        library.toggle_favorite("x");
        assert!(library.is_favorite("x"));
        library.toggle_favorite("x");
        assert!(!library.is_favorite("x"));
        library.save_own("Mein", "https://a.ch/x");
        let id = library.own_stations()[0].id.clone();
        library.toggle_favorite(&id);
        library.clear_own();
        assert_eq!(0, library.favorites().count());
    }

    #[test]
    fn episodes_continue_where_they_stopped() {
        let mut library = Library::default();
        let entry = |url: &str, duration| Started { url: url.into(), duration, ..Default::default() };
        assert_eq!(0, library.start(entry("a", 0)));
        library.remember_position("a", 600_000, 3_600_000);
        assert_eq!((600_000, 3_600_000), (library.start(entry("a", 0)), library.started[0].duration));
        for (position, kept) in [(9_000, 0), (3_590_000, 0), (30_000, 30_000)] {
            library.remember_position("a", position, 3_600_000);
            assert_eq!(kept, library.position("a"));
        }
        library.downloads.push(Download { id: "a".into(), entry: entry("a", 0), file: "a".into(), done: true });
        for i in 0..30 {
            library.start(entry(&i.to_string(), 0));
        }
        assert_eq!((21, 30_000), (library.started.len(), library.position("a")));
        library.forget_started("a");
        assert_eq!(0, library.position("a"));
        (0..2000).for_each(|i| library.clear_away(&i.to_string()));
        assert_eq!((SEEN, SEEN, "1999"), (library.seen.len(), library.cleared.len(), library.seen.last().unwrap().as_str()));
        // Nichts davon steht in der Sicherung.
        assert!(!library.backup().contains("1999"));
    }

    #[test]
    fn the_setup_offers_stations_of_every_region() {
        let catalog = include_str!("../../../android/app/src/main/assets/catalog.json");
        let stations = crate::Catalog::from_json(catalog).unwrap().stations;
        for region in [None, Some(Region::De), Some(Region::Fr), Some(Region::It), Some(Region::Rm)] {
            let found = starters(&stations, region);
            assert!(found.len() >= 9, "{region:?}: {}", found.len());
            assert!(found[..2].iter().any(|s| s.name.contains("SRF")), "{region:?}");
        }
    }
}
