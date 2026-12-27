//! Was die App weiss und wie sie auf Aufträge reagiert. Kennt weder Fenster noch Ton noch Netz und lässt sich darum ganz prüfen.
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use swissecho_core::alarm::days_ahead;
use swissecho_core::ear::{Ear, Heard};
use swissecho_core::favorites::{self, Group};
use swissecho_core::library::{self, Buffer, Library, Played, Quality, Settings, Show, song_of};
use swissecho_core::duet::Side;
use swissecho_core::podcasts::Topic;
use swissecho_core::programme::{self, Airing};
use swissecho_core::search::fold;
use swissecho_core::sync::{self, Ledger, Shared};
use swissecho_core::taste::{Kind as Taste, Moment, Profile, Wish};
use swissecho_core::{Catalog, Filter, Region, Station, places, search};
use swissecho_sync::duet::News;
use swissecho_engine::cast::Device;
use swissecho_engine::{Command, Phase, Prefer, Pulse, Recorded, Screen, Snapshot};

use crate::cinema::{Cinema, Film};
use crate::logos::Logos;
use crate::map::View;
use crate::duet::Together;
use crate::peers::{Ask, Job};
use crate::presence::Press;
use crate::shows::{Item, Pod, Shows};
use crate::texts::{self, Texts, fill};
use crate::upgrade::Upgrade;

const CATALOG: &[u8] = include_bytes!("../../../android/app/src/main/assets/catalog.json");
/// So viele Sender fasst die Senderwahl.
const DIAL: usize = 60;
const HOUR: i64 = 3_600_000;
const MINUTE: i64 = 60_000;
/// So lange schlummert der Wecker, wie auf dem Handy.
const SNOOZE: i64 = 10 * MINUTE;
/// Schlief der Computer zur Weckzeit, läutet er so lange noch nachträglich.
const LATE: i64 = 15 * MINUTE;
/// Steht ein Wecker so bald bevor, schläft der Computer nicht von selbst ein.
const SOON: i64 = 12 * HOUR;
/// Unterscheidet beim Mitzählen Sendungen von Sendern.
const SHOW: &str = "sendung:";

pub const REGIONS: [(Region, &str); 4] =
    [(Region::De, "Deutsch"), (Region::Fr, "Français"), (Region::It, "Italiano"), (Region::Rm, "Rumantsch")];

pub fn shipped() -> Catalog {
    // Der Katalog steckt im Programm; dass er lesbar ist, belegt ein Test.
    serde_json::from_slice(CATALOG).expect("mitgelieferter Katalog")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Home,
    Discover,
    Podcasts,
    Map,
    Favorites,
    Settings,
}

/// Fenster im Fenster. Es gibt immer höchstens eines.
#[derive(Clone, Debug, PartialEq)]
pub enum Sheet {
    /// Was sich mit einem Sender tun lässt; der zweite Wert sagt, in welcher Reihe er stand.
    Station(String, Row),
    More,
    Sleep,
    Tone,
    /// Gespielte oder, mit `true`, gemerkte Titel.
    Titles(bool),
    /// Wo ein Titel zu suchen ist.
    Title(String),
    Programme,
    Place,
    /// Sender an einer Stelle der Karte.
    Here(Vec<String>),
    /// Name einer Gruppe: bisheriger Name, leer für eine neue, und der Sender, der hineinkommt.
    Group(String, Option<String>),
    Missing,
    Speed,
    /// Wo es spielt.
    Cast,
    /// Der QR-Code für das Handy.
    Connect,
    /// Was abgeglichen wird; mit dem Namen des Geräts, das gerade dazukam.
    Shared(Option<String>),
    /// Vorschlag, das Handy zu verbinden.
    Pair,
    /// Was sich mit einem Podcast oder einer Folge tun lässt.
    Show(Show),
    Episode(Box<Item>),
    Notes(Box<Item>),
    Confirm(Doom),
}

/// Was sich nicht zurücknehmen lässt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Doom {
    Own,
    Learned,
    Recording(PathBuf),
    /// Kennung und Name eines verbundenen Geräts.
    Part(String, String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Suggested,
    Recent,
    Favorites,
    Other,
}

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Genre,
    Region,
    Canton,
}

#[derive(Clone, Copy, Debug)]
pub enum Field {
    Name,
    Address,
}

/// Eine Änderung in den Einstellungen.
#[derive(Clone, Debug)]
pub enum Change {
    Autoplay(bool),
    UnmeteredOnly(bool),
    AutoUpdate(bool),
    Quality(Quality),
    Buffer(Buffer),
    Region(Option<Region>),
    Genre(String),
    Canton(String),
    Language(String),
    Gains([f32; 5]),
    Personal(bool),
    /// Senderwahl oder weitere Folgen im Player wegklappen.
    DialFolded(bool),
    EpisodesFolded(bool),
    /// Navigation links und Player rechts.
    RailFolded(bool),
    PanelFolded(bool),
    Onboarded(bool),
    Alarm(bool),
    /// Minuten nach Mitternacht.
    AlarmTime(u16),
    /// Schaltet diesen Wochentag um; Montag ist 0.
    AlarmDay(u8),
    AlarmStation(String),
    /// Das Schlummern beenden; der gewohnte Wecker bleibt gestellt.
    Awake,
}

#[derive(Clone, Debug)]
pub enum Message {
    Go(Tab),
    Pod(Pod),
    Film(Film),
    Search(String),
    /// Eine Auswahl aus einem Filter; die erste Zeile heisst «Alle».
    Pick(Kind, usize),
    Genre(String),
    Reset,
    /// Region in der Einrichtung; nichts führt zurück zum ersten Schritt.
    Setup(Option<Option<Region>>),
    /// Zwischen Kacheln und Liste wechseln.
    Look,
    Scroll(f32),
    /// Den grossen Player zeigen oder schliessen.
    Player(bool),
    Play(String),
    /// Anhalten oder weiterspielen.
    Toggle,
    Surprise,
    /// Am Mausrad der Senderwahl gedreht; ein Touchpad meldet Bruchteile.
    Turn(f32),
    /// Die Senderwahl um so viele Sender drehen.
    Dial(i32),
    /// Den Griff der Zeitleiste ziehen: so viele Sekunden hinter Live oder in der Folge.
    Seek(f32),
    Sought,
    /// Die Senderwahl steht seit dieser Drehung still.
    Settle(u64),
    Send(Command),
    Volume(f32),
    Favorite(String),
    /// Favoriten einer Gruppe in neuer Reihenfolge.
    Order(String, Vec<String>),
    /// In die Gruppe mit diesem Namen verschieben.
    Move(String, String),
    /// Um einen Platz nach vorn oder hinten.
    Shift(String, i32),
    NameGroup,
    DropGroup(String),
    Forget(String),
    Less(String, bool),
    SaveTitle(String, String),
    ClearHistory,
    Open(Sheet),
    Close,
    Type(Field, String),
    AddOwn,
    TryOwn,
    /// Die neue Version holen, nicht mehr holen, oder neu starten, wenn sie eingerichtet ist.
    Renew,
    KeepOld,
    Restart,
    Upgrade(Upgrade),
    Suggest,
    Doomed(Doom),
    Set(Change),
    Map(View),
    MapSearch(String),
    /// Kommt nur unter Wayland.
    #[cfg_attr(windows, allow(dead_code))]
    Pinch(f32),
    /// Eine Adresse oder Datei mit dem Programm öffnen, das dafür zuständig ist.
    Show(String),
    Update,
    Export,
    Import,
    /// Auf diesem Chromecast weiterspielen, ohne Gerät wieder am Computer.
    Cast(Option<Device>),
    Snooze,
    Job(Job),
    Copy(String),
    // Von aussen
    Ask(Ask),
    Peers(swissecho_sync::View),
    Duet(News),
    /// Mit diesem Gerät zugleich spielen, ohne Gerät wieder allein.
    Together(Option<String>),
    Side(Side),
    Sooner(i32),
    /// Neue Wahl, was abgeglichen wird.
    Share(sync::Choice),
    Press(Press),
    Devices(Vec<Device>),
    /// Die Suche nach Geräten geht gerade nicht.
    NoDevices,
    Now(Box<Snapshot>),
    Tick(Clock),
    Popular(Option<Vec<String>>),
    Aired(Vec<(String, [Option<Airing>; 2])>),
    Song(String, Option<String>),
    Catalog(Option<Box<Catalog>>),
    Imported(Option<String>),
    Exported(bool),
    Recordings(Vec<PathBuf>),
}

/// Was ausserhalb geschehen soll.
#[derive(Clone, Debug)]
pub enum Action {
    Engine(Command),
    /// Nach kurzer Ruhe mit [`Message::Settle`] antworten.
    Settle(u64),
    Popular,
    Air(Vec<Station>),
    Song(Box<Station>),
    Update,
    /// Die neue Version als Paket mit dieser Endung laden und einrichten.
    Renew(&'static str),
    KeepOld,
    Restart,
    Open(String),
    Export(String),
    Import,
    Recordings,
    Delete(PathBuf),
    /// Eine Seite wieder dorthin schieben, wo sie war.
    Return(f32),
    /// Nach kurzer Ruhe im Suchfeld mit [`Pod::Rested`] antworten.
    Rest(u64),
    Chart(Topic),
    Find(String),
    Episodes(Show),
    Inbox(Vec<Show>),
    Shows(Box<Station>),
    Sound(Box<Item>, bool),
    Picture(String),
    /// Datei und Adresse.
    Fetch(String, String),
    Drop(String),
    /// Mit dem Laden warten, solange das Netz Daten kostet.
    Hold(bool),
    Job(Job),
    Copy(String),
    /// Das Fenster zeigen, wenn möglich zuvorderst.
    Raise(Option<String>),
    Quit,
}

/// Zeit und Netz, wie sie das Fenster alle paar Sekunden meldet.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    /// Millisekunden seit 1970.
    pub now: i64,
    /// Läuft gleichmässig, auch wenn jemand die Uhr stellt.
    pub steady: u64,
    pub hour: u32,
    /// Sekunden seit Mitternacht nach der Uhr an der Wand, und der Wochentag ab Montag gleich 0.
    pub seconds: u32,
    pub weekday: u8,
    pub moment: Moment,
    pub metered: bool,
    pub calm: bool,
}

/// Was ein Filter anbietet, mit «Alle» zuoberst.
pub struct Choice {
    pub values: Vec<String>,
    pub labels: Vec<String>,
}

impl Choice {
    fn new(all: &str, mut options: Vec<(String, String)>) -> Self {
        options.sort_by_key(|(_, label)| fold(label));
        options.dedup();
        options.insert(0, (String::new(), all.into()));
        let (values, labels) = options.into_iter().unzip();
        Choice { values, labels }
    }
}

/// Rangliste von radio-browser.info mit ihrem Stand; so liegt sie auch im Cache.
#[derive(Clone, Debug, Default, serde::Serialize, serde::Deserialize)]
pub struct Popular {
    pub ids: Vec<String>,
    pub time: i64,
}

pub struct State {
    pub texts: &'static Texts,
    pub library: Library,
    pub taste: Profile,
    pub popular: Popular,
    /// Ob Bibliothek oder Gelerntes zu speichern ist.
    pub changed: bool,
    pub learned: bool,
    /// Wann zuletzt eine neue Senderliste gesucht wurde.
    pub checked: i64,

    pub catalog: Catalog,
    /// Katalog und eigene Sender.
    pub stations: Vec<Station>,
    by_id: HashMap<String, usize>,

    pub tab: Tab,
    /// Gewählte Region im zweiten Schritt der Einrichtung.
    pub setting_up: Option<Option<Region>>,
    pub sheet: Option<Sheet>,
    /// Ob der grosse Player offen ist; im breiten Fenster steht er immer da.
    pub open: bool,

    pub hits: Vec<Station>,
    pub filter: Filter,
    pub genres: Choice,
    pub regions: Choice,
    pub cantons: Choice,
    pub scroll: f32,
    /// Steigt mit jeder neuen Liste, damit sie wieder oben beginnt.
    pub turn: u64,

    /// Vorschläge ordnen sich nur beim Öffnen neu, nie unter dem Zeiger.
    pub suggested: Vec<String>,
    pub aired: HashMap<String, [Option<Airing>; 2]>,
    air_due: i64,
    song: Option<(String, String)>,
    song_due: u64,
    pub view: View,
    /// Wie weit auf dem Touchpad insgesamt gespreizt wurde; die Karte rechnet mit dem Unterschied.
    pub pinch: f32,
    pub map_query: String,
    /// Treffer der Suche auf der Karte.
    pub found: Option<Vec<Station>>,

    pub name: String,
    pub address: String,

    /// Sender, auf dem die Senderwahl gerade steht, bis er spielt.
    pub browsing: Option<Station>,
    turned: u64,
    wheel: f32,
    /// Wo der Griff der Zeitleiste gerade gehalten wird.
    pub seek: Option<f32>,
    guest: Option<Station>,

    pub now: Snapshot,
    /// Die Folge im Player; dann steht dort kein Sender.
    pub clip: Option<Item>,
    pub shows: Shows,
    /// Das Video, das gerade zu sehen ist.
    pub cinema: Option<Cinema>,
    pub screen: Screen,
    pub clock: Clock,
    started: bool,
    ear: Ear,
    pub recordings: Vec<PathBuf>,
    /// Kurze Nachricht, die von selbst wieder geht.
    pub notice: Option<(String, u64)>,
    /// Weil das Netz Daten kostet, spielt gerade nichts.
    pub blocked: bool,
    /// Chromecasts in der Nähe, solange danach gesucht wird.
    pub devices: Vec<Device>,
    /// Wann es das nächste Mal läutet.
    pub alarm_due: Option<i64>,
    /// Was wann geändert wurde, für den Abgleich.
    pub ledger: Ledger,
    /// Ob es zu speichern ist.
    pub noted: bool,
    pub peers: swissecho_sync::View,
    /// Das Gerät, das gerade mitspielt.
    pub duet: Option<Together>,
    /// Der QR-Code als Bild.
    pub code: Option<cosmic::widget::icon::Handle>,

    /// Das System wünscht wenig Bewegung.
    pub calm: bool,
    pub logos: Logos,
    pub pulse: Pulse,
    /// Endung des Pakets, mit dem die App sich selbst erneuern kann.
    pub parcel: Option<&'static str>,
    pub upgrade: Upgrade,
}

impl State {
    pub fn new(library: Library, taste: Profile, popular: Popular, catalog: Catalog, clock: Clock) -> Self {
        let texts = texts::choose(&library.settings.language);
        let empty = || Choice { values: Vec::new(), labels: Vec::new() };
        let mut state = State {
            texts,
            library,
            taste,
            popular,
            changed: false,
            learned: false,
            checked: 0,
            catalog,
            stations: Vec::new(),
            by_id: HashMap::new(),
            tab: Tab::Home,
            setting_up: None,
            sheet: None,
            open: false,
            hits: Vec::new(),
            filter: Filter::default(),
            genres: empty(),
            regions: empty(),
            cantons: empty(),
            scroll: 0.0,
            turn: 0,
            suggested: Vec::new(),
            aired: HashMap::new(),
            air_due: 0,
            song: None,
            song_due: 0,
            view: View::default(),
            pinch: 1.0,
            map_query: String::new(),
            found: None,
            name: String::new(),
            address: String::new(),
            browsing: None,
            turned: 0,
            wheel: 0.0,
            seek: None,
            guest: None,
            now: Snapshot::default(),
            clip: None,
            shows: Shows::default(),
            calm: clock.calm,
            clock,
            started: false,
            ear: Ear::default(),
            recordings: Vec::new(),
            notice: None,
            blocked: false,
            devices: Vec::new(),
            alarm_due: None,
            ledger: Ledger::default(),
            noted: false,
            peers: Default::default(),
            duet: None,
            code: None,
            logos: Logos::default(),
            pulse: Pulse::default(),
            parcel: None,
            upgrade: Upgrade::default(),
            cinema: None,
            screen: Screen::default(),
        };
        state.index();
        let last = state.library.recent.first().and_then(|id| state.station(id)).cloned();
        state.now.station = last;
        state
    }

    /// Nach jeder neuen Senderliste und jedem eigenen Sender.
    fn index(&mut self) {
        self.stations = self.library.own_stations();
        self.stations.extend(self.catalog.stations.iter().cloned());
        let aliases = self.stations.iter().enumerate().flat_map(|(i, s)| s.aliases.iter().map(move |a| (a.clone(), i)));
        self.by_id = aliases.collect();
        self.by_id.extend(self.stations.iter().enumerate().map(|(i, s)| (s.id.clone(), i)));
        let by_id = &self.by_id;
        let stations = &self.stations;
        let before = (self.library.groups.clone(), self.library.recent.clone());
        self.library.adopt(|id| by_id.get(id).map(|i| stations[*i].id.clone()));
        self.changed |= before != (self.library.groups.clone(), self.library.recent.clone());
        self.label();
        self.find();
        self.suggest();
    }

    /// Übernimmt den Bestand nach einem Abgleich.
    pub fn share(&mut self, shared: Shared) {
        let (stations, by_id) = (&self.stations, &self.by_id);
        self.library.share(shared, |id| by_id.get(id).map(|i| stations[*i].id.clone()));
        self.renewed();
    }

    /// Der Bestand kam von aussen.
    fn renewed(&mut self) {
        self.changed = true;
        self.shows.inbox_due = 0;
        self.index();
    }

    /// Alles, was von der Sprache abhängt.
    fn label(&mut self) {
        let t = self.texts;
        let genres = self.stations.iter().flat_map(|s| &s.genres).map(|g| (g.clone(), t.genre_name(g).into())).collect();
        let cantons = self.stations.iter().filter(|s| !s.canton.is_empty()).map(|s| (s.canton.clone(), s.canton.clone())).collect();
        self.genres = Choice::new(t.all, genres);
        self.regions = Choice::new(t.all, REGIONS.map(|(_, name)| (name.into(), name.into())).into());
        self.cantons = Choice::new(t.all, cantons);
    }

    pub fn station(&self, id: &str) -> Option<&Station> {
        self.by_id.get(id).map(|i| &self.stations[*i])
    }

    pub fn settings(&self) -> &Settings {
        &self.library.settings
    }

    pub fn all_of<'a>(&'a self, ids: impl IntoIterator<Item = &'a String>) -> Vec<&'a Station> {
        ids.into_iter().filter_map(|id| self.station(id)).collect()
    }

    pub fn favorites(&self) -> Vec<&Station> {
        self.all_of(self.library.favorites())
    }

    /// Von jeder Senderfamilie kommt nur der stärkste, sonst füllte eine die Reihe allein.
    pub fn popular(&self) -> Vec<&Station> {
        let mut seen = HashSet::new();
        let ranked = self.all_of(&self.popular.ids);
        ranked.into_iter().chain(&self.catalog.stations).filter(|s| seen.insert(s.family())).take(10).collect()
    }

    pub fn near(&self) -> Vec<&Station> {
        places::near(&self.stations, &self.settings().canton, 12)
    }

    /// Die zwölf häufigsten Genres.
    pub fn top_genres(&self) -> Vec<&str> {
        let mut counts: Vec<(&str, usize)> = Vec::new();
        for genre in self.stations.iter().flat_map(|s| &s.genres) {
            match counts.iter_mut().find(|(name, _)| name == genre) {
                Some((_, count)) => *count += 1,
                None => counts.push((genre, 1)),
            }
        }
        counts.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        counts.into_iter().take(12).map(|(name, _)| name).collect()
    }

    fn likely(&self, hidden: HashSet<String>, limit: usize) -> Vec<String> {
        let settings = self.settings();
        let wish = Wish { region: settings.region, genres: settings.genres.clone(), hidden, limit };
        let blank = Profile::default();
        let taste = if settings.personal { &self.taste } else { &blank };
        taste.suggest(&self.catalog.stations, &wish, self.clock.moment).into_iter().map(|s| s.id.clone()).collect()
    }

    fn suggest(&mut self) {
        // Was in einer anderen Reihe steht, braucht hier keinen zweiten Platz, ausser es ist jetzt Gewohnheit.
        let hidden = self.popular().into_iter().map(|s| s.id.clone()).chain(self.library.favorites().cloned()).collect();
        self.suggested = self.likely(hidden, 14);
    }

    /// Favoriten zuerst, danach Vorschläge, damit die Skala nie leer wirkt. Ein Sender von anderswo steht hinter den Favoriten
    /// und bleibt, damit die Skala beim Weiterdrehen nicht springt.
    pub fn dial(&self) -> Vec<&Station> {
        let mut list = self.favorites();
        let count = list.len();
        let known: HashSet<&str> = list.iter().map(|s| s.id.as_str()).collect();
        let more = self.all_of(&self.suggested).into_iter().chain(self.popular()).chain(&self.catalog.stations);
        let mut seen = known.clone();
        let more: Vec<_> = more.filter(|s| seen.insert(&s.id)).take(DIAL.saturating_sub(count)).collect();
        list.extend(more);
        if let Some(guest) = self.guest.as_ref().filter(|g| list.iter().all(|s| s.id != g.id)) {
            list.insert(count, guest);
        }
        list
    }

    /// Der Sender, der im Player steht; beim Drehen schon der neue.
    pub fn shown(&self) -> Option<&Station> {
        self.browsing.as_ref().or(self.now.station.as_ref())
    }

    pub fn active(&self) -> bool {
        matches!(self.now.phase, Phase::Playing | Phase::Connecting | Phase::Reconnecting | Phase::Mute)
    }

    pub fn is_playing(&self, station: &Station) -> bool {
        self.now.phase != Phase::Idle && self.now.station.as_ref().is_some_and(|s| s.id == station.id)
    }

    /// Das laufende Lied. Schickt der Stream selbst eines, ist das genauer als die Schnittstelle der SRG.
    pub fn song(&self) -> Option<&str> {
        let station = self.now.station.as_ref().filter(|_| self.browsing.is_none() && self.now.phase != Phase::Idle)?;
        let asked = || self.song.as_ref().filter(|(id, _)| *id == station.id && self.now.behind == 0).map(|(_, song)| song.as_str());
        song_of(&station.name, &self.now.title).or_else(asked)
    }

    pub fn airing(&self) -> Option<&Airing> {
        self.aired.get(&self.shown()?.id)?[0].as_ref().filter(|a| a.end == 0 || a.end > self.clock.now)
    }

    fn find(&mut self) {
        self.hits = search(&self.stations, &self.filter).into_iter().cloned().collect();
        self.top();
    }

    fn top(&mut self) {
        self.scroll = 0.0;
        self.turn += 1;
    }

    /// Ob der sparsame Stream gilt.
    fn prefer(&self) -> Command {
        let settings = self.settings();
        let thrifty = match settings.quality {
            Quality::Auto => self.clock.metered,
            Quality::High => false,
            Quality::Saver => true,
        };
        Command::Prefer(Prefer { thrifty, buffer: settings.buffer })
    }

    /// Was die Wiedergabe beim Start wissen muss.
    pub fn begin(&self) -> Vec<Action> {
        vec![
            Action::Engine(self.prefer()),
            Action::Engine(Command::Volume(self.settings().volume)),
            Action::Engine(Command::Tone(self.settings().gains)),
            self.speed(),
            // Bis bekannt ist, was das Netz kostet.
            Action::Hold(true),
            Action::Recordings,
        ]
        .into_iter()
        .chain(self.unfinished())
        .collect()
    }

    /// Spielt beim Start weiter, sobald bekannt ist, was das Netz kostet.
    fn resume(&mut self) -> Vec<Action> {
        let first = !std::mem::replace(&mut self.started, true);
        if !first || self.active() || !self.settings().onboarded || !self.settings().autoplay {
            return Vec::new();
        }
        let habit = self.taste.habit(self.clock.moment).filter(|_| self.settings().personal).and_then(|id| self.station(id)).cloned();
        habit.or_else(|| self.now.station.clone()).map(|station| self.play(station)).unwrap_or_default()
    }

    pub fn play(&mut self, station: Station) -> Vec<Action> {
        self.browsing = None;
        self.clip = None;
        self.shows.asked = false;
        if self.dial().iter().all(|s| s.id != station.id) {
            self.guest = Some(station.clone());
        }
        self.blocked = self.settings().unmetered_only && self.clock.metered;
        if self.blocked {
            self.now.station = Some(station);
            return vec![Action::Engine(Command::Stop)];
        }
        // Ausprobiertes gehört noch nicht dazu.
        if self.station(&station.id).is_some() {
            self.library.remember(&station.id);
            self.changed = true;
        }
        self.now.station = Some(station.clone());
        self.song_due = 0;
        self.air_due = 0;
        vec![Action::Engine(self.prefer()), Action::Engine(Command::Play(Box::new(station)))]
    }

    pub fn say(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), self.clock.steady + 6000));
    }

    /// Neue Angaben zur Wiedergabe.
    fn hear(&mut self, now: Snapshot) -> Vec<Action> {
        let old = std::mem::replace(&mut self.now, now);
        let t = self.texts;
        if self.clip.is_some() {
            // Eine letzte Meldung des Senders von vorhin.
            self.now.station = None;
            if self.shows.asked {
                self.now.phase = Phase::Connecting;
            }
            self.follow_clip(&old);
        } else if self.now.station.is_none() {
            self.now.station = old.station;
        }
        if let (Some(station), 0) = (&self.now.station, self.now.behind)
            && old.title != self.now.title
        {
            self.changed |= self.library.add_title(&station.name, &self.now.title, self.clock.now);
        }
        if let Some(name) = self.now.left.clone().filter(|_| old.left != self.now.left) {
            self.say(fill(t.cast_ended, &[&name]));
        }
        if old.recorded != self.now.recorded {
            match self.now.recorded {
                Some(Recorded::Saved(_)) => self.say(t.record_saved),
                Some(Recorded::Failed) => self.say(t.record_failed),
                None => {}
            }
            return vec![Action::Recordings];
        }
        Vec::new()
    }

    /// Zählt mit, was gehört wird, sofern der Nutzer das will.
    fn learn(&mut self) {
        let show = self.clip.as_ref().map(|clip| format!("{SHOW}{}", clip.show.id));
        let id = show.or_else(|| self.now.station.as_ref().map(|s| s.id.clone()));
        let heard = self.ear.update(id.as_deref(), self.now.phase == Phase::Playing, self.clock.steady);
        if !self.settings().personal {
            return;
        }
        for heard in heard {
            match heard {
                Heard::Minutes(id, minutes) if id.starts_with(SHOW) => {
                    let id = &id[SHOW.len()..];
                    let name = self.library.started.iter().find(|s| s.show_id == id).map_or("", |s| s.show.as_str());
                    self.taste.listen(Taste::Show, id, name, minutes, self.clock.moment);
                }
                // Von einem Sender zu einer Folge zu wechseln, heisst nicht, dass er nicht gefiel.
                Heard::Skipped { from, to } if from.starts_with(SHOW) || to.starts_with(SHOW) => continue,
                Heard::Minutes(id, minutes) => self.taste.listen(Taste::Station, &id, "", minutes, self.clock.moment),
                Heard::Skipped { from, .. } => self.taste.skip(&from, self.clock.moment.day),
            }
            self.learned = true;
        }
    }

    /// Hält an, was in diesem Netz nicht laufen soll.
    fn restrict(&mut self) -> Vec<Action> {
        let mut out = vec![Action::Hold(!self.free())];
        if !self.free() && self.active() && !self.offline() {
            self.blocked = true;
            out.push(Action::Engine(Command::Stop));
        }
        out
    }

    /// Rechnet aus, wann es das nächste Mal läutet.
    fn plan(&mut self) {
        let (s, clock) = (&self.library.settings, &self.clock);
        let regular = s.alarm.then(|| {
            let ahead = days_ahead(s.alarm_minutes, (clock.seconds / 60) as u16, clock.weekday, s.alarm_days);
            let minutes = i64::from(ahead) * 24 * 60 + i64::from(s.alarm_minutes);
            clock.now - i64::from(clock.seconds) * 1000 + minutes * MINUTE
        });
        self.alarm_due = regular.into_iter().chain((s.alarm_snooze > 0).then_some(s.alarm_snooze)).min();
    }

    pub fn alarm_soon(&self) -> bool {
        self.alarm_due.is_some_and(|due| due - self.clock.now < SOON)
    }

    /// Ob die App ohne Fenster weiterlebt.
    pub fn stays(&self) -> bool {
        self.now.phase != Phase::Idle || self.alarm_due.is_some()
    }

    /// Der Sender, mit dem geweckt wird, solange keiner gewählt ist: der aktuelle, sonst ein Favorit.
    pub fn alarm_station(&self) -> Option<&Station> {
        let chosen = self.station(&self.settings().alarm_station).or(self.now.station.as_ref());
        chosen.or_else(|| self.library.favorites().chain(&self.suggested).find_map(|id| self.station(id)))
    }

    fn ring(&mut self) -> Vec<Action> {
        let settings = &mut self.library.settings;
        // Ohne Wochentage läutet er einmal, ein Schlummern gehört noch dazu.
        if settings.alarm_snooze == 0 && settings.alarm_days == 0 {
            settings.alarm = false;
        }
        settings.alarm_snooze = 0;
        self.changed = true;
        let station = self.alarm_station().cloned();
        self.now.station = station.clone();
        self.clip = None;
        self.shows.asked = false;
        self.browsing = None;
        self.sheet = None;
        self.blocked = false;
        // Wo das Netz Daten kostet, läutet der eingebaute Ton.
        let station = station.filter(|_| self.free()).map(Box::new);
        vec![Action::Engine(self.prefer()), Action::Engine(Command::Wake(station)), Action::Raise(None)]
    }

    fn pressed(&mut self, press: Press) -> Vec<Action> {
        match press {
            Press::Show(token) => vec![Action::Raise(token)],
            Press::Play if self.active() => Vec::new(),
            Press::Pause if !self.active() => Vec::new(),
            Press::Toggle | Press::Play | Press::Pause => self.update(Message::Toggle),
            Press::Dial(step) if self.clip.is_none() => self.update(Message::Dial(step)),
            Press::Dial(_) => Vec::new(),
            Press::Jump(seconds) => vec![Action::Engine(Command::Jump(seconds))],
            Press::Seek(at) if self.clip.is_some() => {
                self.now.position = at as u32;
                vec![Action::Engine(Command::Seek(at))]
            }
            Press::Seek(_) => Vec::new(),
            Press::Volume(level) => self.update(Message::Volume(level)),
            Press::Snooze => self.update(Message::Snooze),
            Press::Quit => vec![Action::Quit],
        }
    }

    /// Fragt nach, was veraltet ist.
    fn tick(&mut self, clock: Clock) -> Vec<Action> {
        let mut out = Vec::new();
        if clock.metered != self.clock.metered {
            self.clock = clock;
            out.push(Action::Engine(self.prefer()));
            out.extend(self.restrict());
        }
        self.clock = clock;
        if let Some(due) = self.alarm_due.filter(|due| *due <= clock.now) {
            if clock.now - due < LATE {
                out.extend(self.ring());
            } else if self.settings().alarm_snooze > 0 {
                self.library.settings.alarm_snooze = 0;
                self.changed = true;
            }
        }
        self.plan();
        if !self.started {
            out.push(Action::Hold(!self.free()));
        }
        self.calm = clock.calm;
        out.extend(self.resume());
        self.learn();
        if self.notice.as_ref().is_some_and(|(_, until)| *until <= clock.steady) {
            self.notice = None;
        }
        if !self.free() {
            return out;
        }
        if clock.now >= self.shows.inbox_due && !self.library.podcasts.is_empty() {
            out.extend(self.collect());
        }
        if !(0..HOUR).contains(&(clock.now - self.popular.time)) {
            // Schon jetzt merken: Auch ein Fehlschlag wartet bis zum nächsten Versuch.
            self.popular.time = clock.now - HOUR + HOUR / 6;
            out.push(Action::Popular);
        }
        if self.settings().auto_update && !(0..24 * HOUR).contains(&(clock.now - self.checked)) {
            self.checked = clock.now - 23 * HOUR;
            out.push(Action::Update);
        }
        if clock.now >= self.air_due {
            self.air_due = clock.now + HOUR / 4;
            let region = self.settings().region;
            let own = self.stations.iter().filter(|s| region.is_none_or(|r| s.region == r));
            let mut seen = HashSet::new();
            let ask = self.now.station.iter().chain(self.favorites()).chain(self.popular()).chain(own);
            let ask: Vec<_> = ask.filter(|s| programme::address(s).is_some() && seen.insert(s.id.clone())).take(9).cloned().collect();
            out.push(Action::Air(ask));
        }
        let live = self.now.phase == Phase::Playing && self.now.behind == 0;
        if let Some(station) = self.now.station.as_ref().filter(|s| live && clock.steady >= self.song_due && programme::song_address(s).is_some()) {
            out.push(Action::Song(Box::new(station.clone())));
            self.song_due = clock.steady + 30_000;
        }
        out
    }

    /// Sender mit laufender Sendung für die Startseite.
    pub fn on_air(&self) -> Vec<(&Station, &Airing)> {
        let mut found: Vec<_> = self
            .stations
            .iter()
            .filter_map(|s| Some((s, self.aired.get(&s.id)?[0].as_ref()?)))
            .filter(|(_, a)| a.end == 0 || a.end > self.clock.now)
            .collect();
        found.sort_by_key(|(s, _)| !self.library.is_favorite(&s.id));
        found.truncate(8);
        found
    }

    /// Adresse des eigenen Senders, sofern sie eine ist.
    pub fn stream(&self) -> Option<String> {
        let text = self.address.trim();
        let full = if text.contains("://") { text.to_owned() } else { format!("https://{text}") };
        let host = full.strip_prefix("https://").or_else(|| full.strip_prefix("http://"))?.split(['/', ':', '?']).next()?;
        (host.contains('.') && !host.starts_with('.') && !host.ends_with('.') && !full.contains(char::is_whitespace)).then_some(full)
    }

    fn set(&mut self, change: Change) -> Vec<Action> {
        let mut out = Vec::new();
        self.changed = true;
        let settings = &mut self.library.settings;
        match change {
            Change::Autoplay(on) => settings.autoplay = on,
            Change::UnmeteredOnly(on) => {
                settings.unmetered_only = on;
                self.blocked &= on;
                out.extend(self.restrict());
            }
            Change::AutoUpdate(on) => settings.auto_update = on,
            Change::DialFolded(on) => settings.dial_folded = on,
            Change::RailFolded(on) => settings.rail_folded = on,
            Change::PanelFolded(on) => settings.panel_folded = on,
            Change::EpisodesFolded(on) => settings.episodes_folded = on,
            Change::Quality(quality) => {
                settings.quality = quality;
                out.push(Action::Engine(self.prefer()));
            }
            Change::Buffer(buffer) => {
                settings.buffer = buffer;
                out.push(Action::Engine(self.prefer()));
            }
            Change::Region(region) => {
                settings.region = region;
                self.air_due = 0;
                self.suggest();
            }
            Change::Genre(genre) => {
                match settings.genres.iter().position(|g| *g == genre) {
                    Some(at) => drop(settings.genres.remove(at)),
                    None => settings.genres.push(genre),
                }
                self.suggest();
            }
            Change::Canton(canton) => {
                settings.canton = canton;
                self.sheet = None;
            }
            Change::Language(language) => {
                self.texts = texts::choose(&language);
                settings.language = language;
                self.label();
            }
            Change::Gains(gains) => {
                settings.gains = gains;
                out.push(Action::Engine(Command::Tone(gains)));
            }
            Change::Personal(on) => {
                settings.personal = on;
                self.suggest();
            }
            Change::Onboarded(on) => {
                settings.onboarded = on;
                self.setting_up = None;
                self.tab = Tab::Home;
                self.open = false;
            }
            Change::Alarm(on) => {
                settings.alarm = on;
                settings.alarm_snooze = 0;
                if on && settings.alarm_station.is_empty() {
                    let id = self.alarm_station().map(|s| s.id.clone()).unwrap_or_default();
                    self.library.settings.alarm_station = id;
                }
            }
            Change::AlarmTime(minutes) => settings.alarm_minutes = minutes,
            Change::AlarmDay(day) => settings.alarm_days ^= 1 << day,
            Change::AlarmStation(id) => settings.alarm_station = id,
            Change::Awake => settings.alarm_snooze = 0,
        }
        self.plan();
        out
    }

    /// Wählt in der Einrichtung die Sprachregion und die ersten Favoriten.
    fn setup(&mut self, region: Option<Region>) {
        let ids = |state: &State, region| library::starters(&state.catalog.stations, region).iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        // Doch eine andere Region: Die Auswahl der ersten bliebe sonst ungesehen in den Favoriten.
        if region != self.settings().region {
            for id in ids(self, self.settings().region) {
                if self.library.is_favorite(&id) {
                    self.library.toggle_favorite(&id);
                }
            }
        }
        self.library.settings.region = region;
        if self.library.favorites().next().is_none() {
            for id in ids(self, region).iter().take(2) {
                self.library.toggle_favorite(id);
            }
        }
        self.changed = true;
        self.suggest();
    }

    fn pick(&mut self, kind: Kind, at: usize) {
        let some = |choice: &Choice| (at > 0).then(|| choice.values[at].clone());
        match kind {
            Kind::Genre => {
                self.filter.genre = some(&self.genres);
                // Wie auf Android: Wer ein Genre wählt, will es ganz sehen.
                if at > 0 {
                    self.filter.query.clear();
                }
            }
            Kind::Region => {
                let name = some(&self.regions);
                self.filter.region = REGIONS.iter().find(|(_, n)| Some(*n) == name.as_deref()).map(|(region, _)| *region);
            }
            Kind::Canton => self.filter.canton = some(&self.cantons),
        }
        self.find();
    }

    fn regroup(&mut self, groups: Vec<Group>) {
        self.library.groups = favorites::tidy(groups);
        self.changed = true;
    }

    pub fn update(&mut self, message: Message) -> Vec<Action> {
        let before = self.sheet.clone();
        let mut out = self.react(message);
        out.extend(self.inviting(before.as_ref()));
        // Geweckt wird nur hier.
        if self.now.alarm {
            out.extend(self.apart());
        }
        out.extend(self.retell());
        self.follow_film();
        out
    }

    fn react(&mut self, message: Message) -> Vec<Action> {
        let t = self.texts;
        match message {
            Message::Go(tab) => {
                if tab == Tab::Home && self.tab != Tab::Home {
                    self.suggest();
                }
                self.tab = tab;
                self.open = false;
                self.look_again();
                self.top();
                if tab == Tab::Podcasts {
                    self.enter_podcasts();
                }
                if tab == Tab::Favorites {
                    return vec![Action::Recordings];
                }
            }
            Message::Pod(message) => return self.pod(message),
            Message::Film(wish) => return self.film(wish),
            Message::Search(query) => {
                self.filter.query = query;
                self.find();
            }
            Message::Pick(kind, at) => self.pick(kind, at),
            Message::Genre(genre) => {
                self.filter = Filter { genre: Some(genre), ..Default::default() };
                self.find();
                self.tab = Tab::Discover;
            }
            Message::Reset => {
                self.filter = Filter::default();
                self.find();
            }
            Message::Setup(region) => {
                self.setting_up = region;
                if let Some(region) = region {
                    self.setup(region);
                }
            }
            Message::Look => {
                self.library.settings.tiles = !self.settings().tiles;
                self.changed = true;
                self.top();
            }
            Message::Scroll(at) => self.scroll = at,
            Message::Player(open) => self.open = open,
            Message::Play(id) => {
                let found = self.station(&id).cloned();
                if matches!(self.sheet, Some(Sheet::Here(_) | Sheet::Station(..))) {
                    self.sheet = None;
                }
                // Ein Treffer auf der Karte zeigt gleich, wo er liegt.
                if let Some(station) = found.as_ref().filter(|_| self.tab == Tab::Map && self.found.is_some()) {
                    self.view = View::around(std::slice::from_ref(station));
                }
                return found.map(|station| self.play(station)).unwrap_or_default();
            }
            Message::Toggle => {
                if self.now.phase == Phase::Paused {
                    return vec![Action::Engine(Command::Resume)];
                }
                if self.active() {
                    return vec![Action::Engine(Command::Pause)];
                }
                if self.clip.is_some() {
                    return self.play_again();
                }
                return self.now.station.clone().map(|station| self.play(station)).unwrap_or_default();
            }
            Message::Surprise => {
                // Die Uhr ist zufällig genug, und jeder Sender hat dieselbe Chance.
                let at = (self.clock.steady.wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 33) as usize % self.stations.len().max(1);
                self.clock.steady += 1;
                self.open = true;
                return self.stations.get(at).cloned().map(|station| self.play(station)).unwrap_or_default();
            }
            Message::Turn(part) => {
                self.wheel -= part;
                let step = self.wheel.trunc();
                self.wheel -= step;
                if step != 0.0 {
                    return self.update(Message::Dial(step as i32));
                }
            }
            Message::Seek(behind) => self.seek = Some(behind),
            Message::Sought if self.clip.is_some() => {
                let Some(at) = self.seek.take() else { return Vec::new() };
                // Schon jetzt zeigen, sonst spränge der Griff bis zur Antwort zurück.
                self.now.position = at as u32;
                return vec![Action::Engine(Command::Seek(at))];
            }
            Message::Sought => return self.seek.take().map(|behind| Action::Engine(Command::Behind(behind))).into_iter().collect(),
            Message::Dial(step) => {
                let next = {
                    let list = self.dial();
                    let current = self.shown().map(|s| s.id.as_str());
                    let at = list.iter().position(|s| Some(s.id.as_str()) == current).map_or(0, |at| at as i32 + step);
                    list.get(at.clamp(0, list.len() as i32 - 1).max(0) as usize).map(|s| (*s).clone())
                };
                self.browsing = next;
                self.turned += 1;
                return vec![Action::Settle(self.turned)];
            }
            Message::Settle(turn) => {
                if turn == self.turned
                    && let Some(station) = self.browsing.take()
                    && !(self.active() && self.is_playing(&station))
                {
                    return self.play(station);
                }
            }
            Message::Send(command) => {
                self.sheet = self.sheet.take().filter(|_| !matches!(command, Command::Sleep(_)));
                return vec![Action::Engine(command)];
            }
            Message::Volume(level) => {
                let level = level.clamp(0.0, 1.0);
                // Der Regler gilt für das Gerät, das spielt.
                if let Some(cast) = &mut self.now.cast {
                    cast.level = level;
                    return vec![Action::Engine(Command::Level(level))];
                }
                self.library.settings.volume = level;
                self.changed = true;
                return vec![Action::Engine(Command::Volume(self.settings().volume))];
            }
            Message::Favorite(id) => {
                self.library.toggle_favorite(&id);
                self.changed = true;
                self.sheet = None;
            }
            Message::Order(name, ids) => {
                let mut groups = self.library.groups.clone();
                if let Some(group) = groups.iter_mut().find(|g| g.name == name) {
                    // Sender, die es gerade nicht gibt, zeigt die Seite nicht; verloren gehen sie trotzdem nicht.
                    let hidden = group.ids.iter().filter(|id| !ids.contains(id)).cloned().collect::<Vec<_>>();
                    group.ids = ids.into_iter().filter(|id| group.ids.contains(id)).chain(hidden).collect();
                }
                self.regroup(groups);
            }
            Message::Move(id, name) => {
                self.sheet = None;
                self.regroup(favorites::move_to(&self.library.groups, &id, &name));
            }
            Message::Shift(id, step) => {
                let mut rows = favorites::rows(&self.library.groups);
                let at = rows.iter().position(|row| *row == favorites::Line::Item(id.clone()));
                if let Some(at) = at
                    && let Some(to) = at.checked_add_signed(step as isize).filter(|to| *to < rows.len())
                {
                    let row = rows.remove(at);
                    rows.insert(to, row);
                    self.regroup(favorites::groups(rows));
                }
            }
            Message::NameGroup => {
                let name = self.name.trim().to_owned();
                if let Some(Sheet::Group(old, station)) = self.sheet.take().filter(|_| !name.is_empty()) {
                    let mut groups = self.library.groups.clone();
                    match (station, groups.iter_mut().find(|g| !old.is_empty() && g.name == old)) {
                        (Some(id), _) => groups = favorites::move_to(&groups, &id, &name),
                        (None, Some(group)) => group.name = name,
                        (None, None) => groups.push(Group { name, ids: Vec::new() }),
                    }
                    self.regroup(groups);
                }
            }
            Message::DropGroup(name) => {
                self.sheet = None;
                let mut groups = self.library.groups.clone();
                groups.iter_mut().filter(|g| g.name == name).for_each(|g| g.name.clear());
                self.regroup(groups);
            }
            Message::Forget(id) => {
                self.library.recent.retain(|known| *known != id);
                self.changed = true;
                self.sheet = None;
            }
            Message::Less(id, less) => {
                self.taste.set_less(Taste::Station, &id, "", less, self.clock.moment.day);
                self.learned = true;
                self.sheet = None;
                self.suggest();
            }
            Message::SaveTitle(station, title) => {
                self.library.toggle_saved(Played { time: self.clock.now, station, title });
                self.changed = true;
            }
            Message::ClearHistory => {
                self.library.history.clear();
                self.changed = true;
            }
            Message::Open(sheet) => {
                self.name = if let Sheet::Group(name, _) = &sheet { name.clone() } else { String::new() };
                self.address.clear();
                let programme = sheet == Sheet::Programme;
                self.sheet = Some(sheet);
                if programme && let Some(station) = self.shown().cloned() {
                    return self.ask_shows(station);
                }
            }
            Message::Close => self.sheet = None,
            Message::Type(Field::Name, text) => self.name = text.chars().take(library::NAME).collect(),
            Message::Type(Field::Address, text) => self.address = text.chars().take(500).collect(),
            Message::AddOwn => {
                if let Some(url) = self.stream() {
                    let name = self.name.trim().to_owned();
                    self.library.save_own(&name, &url);
                    self.changed = true;
                    self.sheet = None;
                    self.index();
                    self.say(fill(t.missing_added, &[&name]));
                }
            }
            Message::TryOwn => {
                if let Some(url) = self.stream() {
                    let name = if self.name.trim().is_empty() { &url } else { self.name.trim() };
                    return self.play(library::custom(name, &url));
                }
            }
            Message::Renew => return self.renew(),
            Message::KeepOld => return vec![Action::KeepOld],
            Message::Restart => return vec![Action::Restart],
            Message::Upgrade(upgrade) => self.upgrade = upgrade,
            Message::Suggest => {
                let url = self.stream().unwrap_or_default();
                let name = self.name.trim();
                // Dieselbe Meldung wie aus der Android-App; abgeschickt wird sie erst auf GitHub.
                let id = library::custom(name, &url).id;
                let quoted = |text: &str| text.replace('\\', "\\\\").replace('"', "\\\"");
                let body = format!("```toml\n[[add]]\nid = \"{id}\"\nname = \"{}\"\nurl = \"{}\"\n```\n", quoted(name), quoted(&url));
                let mut link = url::Url::parse("https://github.com/AlphaMiro9/swissecho/issues/new").expect("feste Adresse");
                link.query_pairs_mut().append_pair("title", &format!("Fehlender Sender: {name}")).append_pair("body", &body);
                self.sheet = None;
                return vec![Action::Open(link.into())];
            }
            Message::Doomed(doom) => {
                self.sheet = None;
                match doom {
                    Doom::Own => {
                        self.library.clear_own();
                        self.changed = true;
                        self.index();
                    }
                    Doom::Learned => {
                        self.taste = Profile::default();
                        self.learned = true;
                        self.suggest();
                    }
                    Doom::Part(id, _) => return vec![Action::Job(Job::Part(id))],
                    Doom::Recording(path) => return vec![Action::Delete(path), Action::Recordings],
                }
            }
            Message::Set(change) => return self.set(change),
            Message::Map(view) => self.view = view,
            // Nur auf der Karte, sonst spränge sie beim nächsten Öffnen.
            Message::Pinch(by) if self.tab == Tab::Map => self.pinch = (self.pinch * by).clamp(1e-30, 1e30),
            Message::Pinch(_) => {}
            Message::MapSearch(query) => {
                self.map_query = query;
                let query = self.map_query.trim();
                let find = || search(&self.stations, &Filter { query: query.into(), ..Default::default() }).into_iter().cloned().collect();
                self.found = (!query.is_empty()).then(find);
                self.view = self.found.as_deref().map(View::around).unwrap_or_default();
            }
            Message::Show(what) => {
                self.sheet = None;
                return vec![Action::Open(what)];
            }
            Message::Update => return vec![Action::Update],
            Message::Export => return vec![Action::Export(self.library.backup())],
            Message::Import => return vec![Action::Import],

            Message::Cast(device) => {
                self.sheet = None;
                let mut out = self.apart();
                out.push(Action::Engine(Command::Cast(device)));
                return out;
            }
            Message::Duet(news) => return self.duet(news),
            Message::Together(id) => {
                self.sheet = None;
                return id.map_or_else(|| self.apart(), |id| vec![Action::Job(Job::Together(id))]);
            }
            Message::Side(side) => return self.choose_side(side),
            Message::Sooner(millis) => self.choose_shift(millis),
            Message::Snooze => {
                if self.now.alarm {
                    self.library.settings.alarm_snooze = self.clock.now + SNOOZE;
                    self.changed = true;
                    self.plan();
                    return vec![Action::Engine(Command::Stop)];
                }
            }
            Message::Press(press) => return self.pressed(press),
            Message::Devices(devices) => self.devices = devices,
            Message::NoDevices => {
                self.sheet = None;
                self.say(t.cast_failed);
            }

            Message::Now(now) => {
                self.blocked &= now.phase == Phase::Idle;
                return self.hear(*now);
            }
            Message::Tick(clock) => return self.tick(clock),
            Message::Popular(ids) => {
                if let Some(ids) = ids {
                    self.popular = Popular { ids, time: self.clock.now };
                }
            }
            Message::Aired(list) => {
                // Bis die erste Sendung endet, höchstens eine Viertelstunde.
                let end = list.iter().filter_map(|(_, [now, _])| now.as_ref()).map(|a| a.end).min().unwrap_or(0);
                self.air_due = end.clamp(self.clock.now + 60_000, self.clock.now + HOUR / 4);
                self.aired = list.into_iter().collect();
            }
            Message::Song(id, song) => {
                self.song = song.map(|song| (id, song));
                if let (Some(station), Some((id, song))) = (&self.now.station, &self.song)
                    && station.id == *id
                    && song_of(&station.name, &self.now.title).is_none()
                {
                    self.changed |= self.library.add_title(&station.name, song, self.clock.now);
                }
            }
            Message::Catalog(new) => match new {
                Some(new) => {
                    self.checked = self.clock.now;
                    if new.built != self.catalog.built {
                        self.catalog = *new;
                        self.index();
                    }
                    if self.tab == Tab::Settings {
                        self.say(t.update_ok);
                    }
                }
                None if self.tab == Tab::Settings => self.say(t.update_failed),
                None => {}
            },
            Message::Imported(text) => {
                let (stations, by_id) = (&self.stations, &self.by_id);
                let today = |id: &str| by_id.get(id).map(|i| stations[*i].id.clone());
                match text.ok_or("unlesbar".into()).and_then(|text| self.library.restore(&text, today)) {
                    Ok(()) => {
                        self.renewed();
                        self.say(t.backup_done);
                    }
                    Err(why) => {
                        tracing::warn!("Sicherung: {why}");
                        self.say(t.backup_failed);
                    }
                }
            }
            Message::Exported(ok) => self.say(if ok { t.backup_done } else { t.record_failed }),
            Message::Recordings(list) => self.recordings = list,
            Message::Ask(ask) => return self.answer(ask),
            Message::Peers(view) => self.meet(view),
            Message::Share(choice) => return self.choose_shared(choice),
            Message::Job(job) => return vec![Action::Job(job)],
            Message::Copy(text) => {
                self.say(t.copied);
                return vec![Action::Copy(text)];
            }
        }
        Vec::new()
    }
}

