//! Alles, was die App über Podcasts und Sendungen zum Nachhören weiss, und wie sie auf Aufträge dazu reagiert.
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use swissecho_core::feeds::Episode;
use swissecho_core::library::{Download, Show, Started};
use swissecho_core::podcasts::{self, Topic};
use swissecho_core::taste::Kind as Taste;
use swissecho_core::Station;
use swissecho_engine::loader::Report;
use swissecho_engine::{Clip, Command, Over, Phase, Snapshot};

use crate::state::{Action, Message, Sheet, State, Tab};

const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
/// So weit zurück reicht der Posteingang, in Tagen; auf der Startseite nur das wirklich Neue.
const INBOX: i64 = 30;
const NEWS: i64 = 14;
/// So lange gelten Ranglisten, bis die Übersicht sie neu holt.
const CHARTED: i64 = 6 * HOUR;
/// So viel Hörzeit ginge höchstens verloren, wenn der Computer abstürzt.
const STEP: i64 = 10_000;

/// Eine Seite im Reiter «Podcasts»; die Übersicht ist die ohne Eintrag.
#[derive(Clone, Debug, PartialEq)]
pub enum Place {
    Topic(Topic),
    Search,
    Show(Show),
    Inbox,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Load<T> {
    Wait,
    Failed,
    Ready(T),
}

impl<T> Load<T> {
    fn new(found: Option<T>) -> Self {
        found.map_or(Load::Failed, Load::Ready)
    }

    pub fn ready(&self) -> Option<&T> {
        if let Load::Ready(value) = self { Some(value) } else { None }
    }
}

/// Eine Folge mit ihrer Sendung.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub show: Show,
    pub episode: Episode,
}

impl From<&Started> for Item {
    fn from(s: &Started) -> Self {
        let show = Show { id: s.show_id.clone(), title: s.show.clone(), image: s.image.clone(), ..Default::default() };
        let episode = Episode { url: s.url.clone(), title: s.title.clone(), show: s.show.clone(), duration: s.duration, image: s.image.clone(), ..Default::default() };
        Item { show, episode }
    }
}

impl Item {
    fn entry(&self) -> Started {
        let (show, e) = (&self.show, &self.episode);
        let image = if show.image.is_empty() { &e.image } else { &show.image };
        Started { url: e.url.clone(), title: e.title.clone(), show: show.title.clone(), show_id: show.id.clone(), image: image.clone(), duration: e.duration, position: 0 }
    }

    /// Ein HLS-Stream besteht aus vielen Stücken und lässt sich nicht als Datei laden.
    pub fn loadable(&self) -> bool {
        !self.episode.url.split('?').next().is_some_and(|url| url.ends_with(".m3u8"))
    }
}

#[derive(Clone, Debug)]
pub enum Pod {
    Open(Place),
    Back,
    Scroll(f32),
    /// Diese Reihe ist gleich zu sehen.
    Need(Topic),
    /// Dieses Bild ist gleich zu sehen.
    Look(String),
    Retry,
    Search(String),
    /// Das Suchfeld ruht seit dieser Eingabe.
    Rested(u64),
    Follow(Show),
    Less(String, String, bool),
    Play(Box<Item>),
    Notes(Box<Item>),
    /// Als Video anschauen.
    Video(String),
    /// Ob das Videoprogramm aufging.
    Filmed(bool),
    /// Aus dem Posteingang nehmen.
    Clear(String),
    /// Als gehört merken.
    Heard(String),
    AllHeard,
    /// Aus «Weiterhören» nehmen.
    Forget(String),
    Fetch(Box<Item>),
    /// Abbrechen oder löschen.
    Drop(String),
    Speed(u16),
    // Von aussen
    Chart(Topic, Option<Vec<Show>>),
    Found(String, Option<Vec<Show>>),
    Episodes(String, Option<(Show, Vec<Episode>)>),
    Inbox(Option<Vec<(Show, Vec<Episode>)>>),
    Shows(String, Option<Vec<Show>>),
    /// Adresse der Tondatei; `true` heisst laden statt spielen.
    Sound(Box<Item>, bool, Option<String>),
    Picture(String, Option<Vec<u8>>),
    Report(Report),
}

#[derive(Default)]
pub struct Shows {
    pub path: Vec<Place>,
    /// Wie weit jede Seite geschoben ist, die Übersicht zuerst.
    offsets: Vec<f32>,
    pub charts: HashMap<Topic, Load<Vec<Show>>>,
    charted: i64,
    pub query: String,
    typed: u64,
    pub hits: Option<Load<Vec<Show>>>,
    /// Folgen je Sendung.
    pub episodes: HashMap<String, Load<Vec<Episode>>>,
    pub inbox: Option<Load<Vec<Item>>>,
    pub inbox_due: i64,
    /// Sendungen zum Nachhören je Sender.
    pub of: HashMap<String, Load<Vec<Show>>>,
    /// «Passt zu dir»; ordnet sich nur beim Öffnen neu.
    pub suits: Vec<Show>,
    /// Anteil je Datei, die gerade lädt.
    pub progress: HashMap<String, f32>,
    /// Die Adresse der laufenden Folge wird noch gesucht.
    pub asked: bool,
    /// Bilder als JPEG; ohne Wert ist eines unterwegs oder fehlt.
    pub pictures: HashMap<String, Option<cosmic::widget::image::Handle>>,
    /// Was nicht zu holen war. Auf der nächsten Seite versucht es die App wieder, sonst blieben Bilder nach einem Funkloch leer.
    pub missed: Vec<String>,
    /// Ihre kräftigste Farbe, für die Blüte im Player.
    pub accents: HashMap<String, cosmic::iced::Color>,
    /// Wo die geladenen Folgen liegen.
    pub folder: PathBuf,
}

impl Shows {
    pub fn offset(&self) -> f32 {
        self.offsets.get(self.path.len()).copied().unwrap_or(0.0)
    }
}

/// Aus einer Adresse ein Name ohne Zeichen, die ein Dateisystem stören, und immer derselbe.
pub fn hashed(url: &str) -> String {
    // FNV-1a; der Hasher von Rust dürfte sich mit einer neuen Version ändern.
    let hash = url.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
    format!("{hash:016x}")
}

/// Name der Datei einer Folge.
pub fn file(url: &str) -> String {
    let end = url.split(['?', '#']).next().and_then(|path| path.rsplit('/').next()?.rsplit_once('.')).map(|(_, end)| end.to_ascii_lowercase());
    let end = end.filter(|end| ["mp3", "m4a", "mp4", "aac", "ogg", "opus", "wav"].contains(&end.as_str())).unwrap_or("mp3".into());
    format!("{}.{end}", hashed(url))
}

impl State {
    /// Ob gerade etwas aus dem Netz geholt werden darf.
    pub fn free(&self) -> bool {
        !(self.clock.metered && self.settings().unmetered_only)
    }

    pub fn look_again(&mut self) {
        for url in std::mem::take(&mut self.shows.missed) {
            self.shows.pictures.remove(&url);
        }
    }

    fn local(&self, url: &str) -> Option<PathBuf> {
        self.library.download("", url).filter(|d| d.done).map(|d| self.shows.folder.join(&d.file))
    }

    /// Die laufende Folge liegt auf dem Gerät und braucht kein Netz.
    pub fn offline(&self) -> bool {
        self.clip.as_ref().is_some_and(|clip| self.local(&clip.episode.url).is_some())
    }

    pub fn is_clip(&self, episode: &Episode) -> bool {
        self.clip.as_ref().is_some_and(|clip| clip.episode.key() == episode.key() || !episode.id.is_empty() && clip.episode.id == episode.id)
    }

    pub fn is_new(&self, episode: &Episode) -> bool {
        !self.library.seen.iter().any(|key| key == episode.key())
    }

    /// Der Posteingang ohne das Weggeräumte.
    pub fn inbox(&self) -> Vec<&Item> {
        let list = self.shows.inbox.iter().filter_map(Load::ready).flatten();
        list.filter(|item| !self.library.cleared.iter().any(|key| key == item.episode.key())).collect()
    }

    pub fn unheard(&self) -> usize {
        self.inbox().into_iter().filter(|item| self.is_new(&item.episode)).count()
    }

    /// Angefangenes, das sich weiterhören lässt.
    pub fn begun(&self) -> impl Iterator<Item = Item> {
        self.library.started.iter().filter(|s| s.position > 0).map(Item::from)
    }

    /// Für die Startseite: erst Angefangenes, dann Neues, von jedem Podcast höchstens zwei.
    pub fn fresh(&self) -> Vec<Item> {
        let mut list: Vec<Item> = self.begun().take(3).collect();
        let known: HashSet<String> = list.iter().map(|item| item.episode.key().to_owned()).collect();
        let mut counts: HashMap<&str, usize> = HashMap::new();
        let new = self.inbox().into_iter().filter(|item| {
            let fits = item.episode.time > self.clock.now - NEWS * DAY && self.is_new(&item.episode) && !known.contains(item.episode.key());
            let count = counts.entry(&item.show.id).or_default();
            *count += usize::from(fits);
            fits && *count <= 2
        });
        list.extend(new.take(8).cloned());
        list
    }

    /// Wer um diese Zeit meist Podcasts hört, sieht sie auf der Startseite weiter oben.
    pub fn podcasts_first(&self) -> bool {
        self.settings().personal && self.taste.podcast_share(self.clock.moment) >= 0.4
    }

    fn suit(&mut self) {
        self.shows.suits.clear();
        if !self.settings().personal {
            return;
        }
        let ready = || Topic::ALL.iter().filter(|t| t.ranked()).filter_map(|t| self.shows.charts.get(t)?.ready());
        let charts: Vec<Vec<String>> = ready().map(|list| list.iter().map(|show| show.id.clone()).collect()).collect();
        let followed: Vec<String> = self.library.podcasts.iter().map(|show| show.id.clone()).collect();
        let ids = self.taste.similar(&charts, &followed, 12, self.clock.moment.day);
        let suits: Vec<Show> = ids.iter().filter_map(|id| ready().flatten().find(|show| show.id == *id)).cloned().collect();
        // Zwei oder drei Vorschläge wären noch Zufall.
        if suits.len() >= 4 {
            self.shows.suits = suits;
        }
    }

    /// Bei jedem Öffnen der Übersicht.
    pub fn enter_podcasts(&mut self) {
        let shows = &mut self.shows;
        shows.path.clear();
        shows.offsets.clear();
        shows.charts.retain(|_, list| *list != Load::Failed);
        if !(0..CHARTED).contains(&(self.clock.now - shows.charted)) {
            shows.charts.clear();
            shows.charted = self.clock.now;
        }
        shows.inbox_due = shows.inbox_due.min(self.clock.now + 45 * MINUTE);
        self.suit();
    }

    fn open_place(&mut self, place: Place) -> Vec<Action> {
        self.tab = Tab::Podcasts;
        self.open = false;
        self.sheet = None;
        if self.shows.path.last() != Some(&place) {
            // Von Thema zu Thema führt «Zurück» trotzdem in die Übersicht.
            if matches!((self.shows.path.last(), &place), (Some(Place::Topic(_)), Place::Topic(_))) {
                self.shows.path.pop();
            }
            self.shows.path.push(place);
            self.shows.offsets.truncate(self.shows.path.len());
        }
        self.need()
    }

    /// Holt, was die offene Seite braucht.
    fn need(&mut self) -> Vec<Action> {
        match self.shows.path.last().cloned() {
            Some(Place::Topic(topic)) => self.chart(topic),
            Some(Place::Show(show)) => self.ask_episodes(show, true),
            Some(Place::Inbox) if self.shows.inbox.as_ref().is_none_or(|i| *i == Load::Failed) => self.collect(),
            _ => Vec::new(),
        }
    }

    fn chart(&mut self, topic: Topic) -> Vec<Action> {
        if self.shows.charts.get(&topic).is_some_and(|list| *list != Load::Failed) {
            return Vec::new();
        }
        let free = self.free();
        self.shows.charts.insert(topic, if free { Load::Wait } else { Load::Failed });
        if free { vec![Action::Chart(topic)] } else { Vec::new() }
    }

    /// Die Folgen einer Sendung; `renew` fragt auch, wenn schon welche da sind.
    fn ask_episodes(&mut self, show: Show, renew: bool) -> Vec<Action> {
        let known = self.shows.episodes.get(&show.id).is_some_and(|list| list.ready().is_some());
        if show.id.is_empty() || known && !renew {
            return Vec::new();
        }
        let free = self.free();
        if !known {
            self.shows.episodes.insert(show.id.clone(), if free { Load::Wait } else { Load::Failed });
        }
        if free { vec![Action::Episodes(show)] } else { Vec::new() }
    }

    pub fn collect(&mut self) -> Vec<Action> {
        if self.library.podcasts.is_empty() {
            self.shows.inbox = Some(Load::Ready(Vec::new()));
            return Vec::new();
        }
        let free = self.free();
        // Auch ein Fehlschlag wartet; mit Netz sieht der nächste Versuch schon anders aus.
        self.shows.inbox_due = self.clock.now + if free { HOUR } else { MINUTE };
        if self.shows.inbox.as_ref().is_none_or(|i| i.ready().is_none()) {
            self.shows.inbox = Some(if free { Load::Wait } else { Load::Failed });
        }
        if free { vec![Action::Inbox(self.library.podcasts.clone())] } else { Vec::new() }
    }

    /// Fragt nach den Sendungen eines Senders zum Nachhören.
    pub fn ask_shows(&mut self, station: Station) -> Vec<Action> {
        let known = self.shows.of.get(&station.id).is_some_and(|list| *list != Load::Failed);
        if known || !self.free() || !swissecho_core::programme::has_shows(&station) {
            return Vec::new();
        }
        self.shows.of.insert(station.id.clone(), Load::Wait);
        vec![Action::Shows(Box::new(station))]
    }

    /// Die Adresse des Videos zu dieser Folge, nur auf Wunsch und solange der Ton aus diesem Computer kommt.
    pub fn video<'a>(&'a self, item: &'a Item) -> Option<&'a str> {
        if !self.settings().videos || self.duet.is_some() || self.now.cast.is_some() {
            return None;
        }
        // «Weiterhören» kennt sie nicht; der geladene Feed schon.
        let known = self.shows.episodes.get(&item.show.id).and_then(Load::ready).and_then(|list| list.iter().find(|e| e.key() == item.episode.key()));
        [Some(&item.episode), known].into_iter().flatten().map(|e| e.video.as_str()).find(|url| !url.is_empty())
    }

    pub fn play_item(&mut self, mut item: Item) -> Vec<Action> {
        // Wer aus «Weiterhören» startet, soll trotzdem lesen können, worum es geht.
        if let Some(full) = self.shows.episodes.get(&item.show.id).and_then(Load::ready).and_then(|list| list.iter().find(|e| e.key() == item.episode.key())) {
            item.episode = full.clone();
        }
        self.browsing = None;
        self.shows.asked = false;
        self.library.mark_seen(item.episode.key());
        self.changed = true;
        if item.episode.url.is_empty()
            && let Some(known) = self.library.download(&item.episode.id, "")
        {
            item.episode.url.clone_from(&known.entry.url);
        }
        let mut out = self.ask_episodes(item.show.clone(), false);
        let file = self.local(&item.episode.url);
        self.now = Snapshot { recorded: self.now.recorded.clone(), sleep: self.now.sleep, cast: self.now.cast.clone(), ..Default::default() };
        self.clip = Some(item.clone());
        self.seek = None;
        self.blocked = file.is_none() && !self.free();
        if self.blocked {
            out.push(Action::Engine(Command::Stop));
            return out;
        }
        self.now.phase = Phase::Connecting;
        if item.episode.url.is_empty() {
            // Der Sender soll nicht weiterspielen, während die Adresse gesucht wird.
            self.shows.asked = true;
            out.push(Action::Engine(Command::Stop));
            out.push(Action::Sound(Box::new(item), false));
            return out;
        }
        let from = self.library.start(item.entry());
        self.now.position = (from / 1000) as u32;
        self.now.duration = (item.episode.duration / 1000) as u32;
        self.now.clip = Some(item.episode.url.clone());
        out.push(Action::Engine(Command::Episode(Box::new(Clip { url: item.episode.url, file, from: from as f64 / 1000.0, title: item.episode.title, show: item.show.title, image: item.show.image }))));
        out
    }

    /// Weiter mit dem, was im Player steht.
    pub fn play_again(&mut self) -> Vec<Action> {
        self.clip.clone().map(|clip| self.play_item(clip)).unwrap_or_default()
    }

    fn fetch(&mut self, item: Item) -> Vec<Action> {
        if self.library.download(&item.episode.id, &item.episode.url).is_some() {
            return Vec::new();
        }
        if item.episode.url.is_empty() {
            return vec![Action::Sound(Box::new(item), true)];
        }
        let (name, url) = (file(&item.episode.url), item.episode.url.clone());
        self.library.downloads.insert(0, Download { id: item.episode.key().into(), entry: item.entry(), file: name.clone(), done: false });
        self.changed = true;
        vec![Action::Fetch(name, url)]
    }

    /// Nimmt beim Start wieder auf, was noch nicht fertig geladen war.
    pub fn unfinished(&self) -> Vec<Action> {
        let mut list: Vec<_> = self.library.downloads.iter().filter(|d| !d.done).map(|d| Action::Fetch(d.file.clone(), d.entry.url.clone())).collect();
        // Zuoberst steht das Neuste; geladen wird der Reihe nach.
        list.reverse();
        list
    }

    /// Neue Angaben zur laufenden Folge.
    pub fn follow_clip(&mut self, old: &Snapshot) {
        let now = &self.now;
        let Some(url) = now.clip.clone().filter(|url| self.clip.as_ref().is_some_and(|clip| clip.episode.url == *url)) else { return };
        let (position, duration) = (i64::from(now.position) * 1000, i64::from(now.duration) * 1000);
        if let (Some(over), None) = (now.over, old.over) {
            match over {
                Over::Finished => {
                    let end = duration.max(position).max(1);
                    self.library.remember_position(&url, end, end);
                }
                Over::Broken => {
                    self.library.remember_position(&url, position, duration);
                    self.say(self.texts.load_failed);
                }
            }
            self.changed = true;
            return;
        }
        let rested = old.phase != now.phase && matches!(now.phase, Phase::Paused | Phase::Idle);
        if now.over.is_none() && now.phase != Phase::Connecting && (rested || (position - self.library.position(&url)).abs() >= STEP) {
            self.library.remember_position(&url, position, duration);
            self.changed = true;
        }
    }

    pub fn pod(&mut self, message: Pod) -> Vec<Action> {
        match message {
            Pod::Open(place) => {
                self.look_again();
                return self.open_place(place);
            }
            Pod::Back => {
                self.look_again();
                self.shows.path.pop();
                self.shows.offsets.truncate(self.shows.path.len() + 1);
                return vec![Action::Return(self.shows.offset())];
            }
            Pod::Scroll(at) => {
                let depth = self.shows.path.len();
                self.shows.offsets.resize(depth + 1, 0.0);
                self.shows.offsets[depth] = at;
            }
            Pod::Need(topic) => return self.chart(topic),
            Pod::Look(url) => {
                if self.free() && !self.shows.pictures.contains_key(&url) {
                    self.shows.pictures.insert(url.clone(), None);
                    return vec![Action::Picture(url)];
                }
            }
            Pod::Retry => {
                self.look_again();
                let failed: Vec<Topic> = self.shows.charts.iter().filter(|(_, list)| **list == Load::Failed).map(|(topic, _)| *topic).collect();
                let mut out: Vec<_> = if self.shows.path.is_empty() { failed.into_iter().flat_map(|topic| self.chart(topic)).collect() } else { self.need() };
                if self.shows.path.last() == Some(&Place::Search) {
                    out.extend(self.find_shows());
                }
                return out;
            }
            Pod::Search(query) => {
                self.shows.query = query;
                self.shows.typed += 1;
                if self.shows.query.trim().chars().count() < 2 {
                    self.shows.hits = None;
                    return Vec::new();
                }
                return vec![Action::Rest(self.shows.typed)];
            }
            Pod::Rested(typed) => {
                if typed == self.shows.typed {
                    return self.find_shows();
                }
            }
            Pod::Follow(show) => {
                self.library.toggle_follow(show);
                self.changed = true;
                self.sheet = None;
                return self.collect();
            }
            Pod::Less(id, name, less) => {
                self.taste.set_less(Taste::Show, &id, &name, less, self.clock.moment.day);
                self.learned = true;
                self.sheet = None;
                self.shows.suits.retain(|show| show.id != id);
            }
            Pod::Play(item) => {
                if self.is_clip(&item.episode) && self.now.phase != Phase::Idle {
                    return self.update(Message::Toggle);
                }
                self.sheet = None;
                return self.play_item(*item);
            }
            // Der Ton wartet, solange das Video in seinem eigenen Programm läuft.
            Pod::Video(_) if !self.free() => self.say(self.texts.blocked),
            Pod::Video(url) => return vec![Action::Engine(Command::Pause), Action::Video(url)],
            Pod::Filmed(done) => {
                if !done {
                    self.say(self.texts.load_failed);
                }
            }
            Pod::Notes(item) => {
                // Die Seite kennt nur einen Teil der Angaben; die Folge aus dem Feed hat den ganzen Text.
                let mut out = Vec::new();
                if item.episode.notes.is_empty() {
                    out = self.ask_episodes(item.show.clone(), false);
                }
                self.sheet = Some(Sheet::Notes(item));
                return out;
            }
            Pod::Clear(key) => {
                self.library.clear_away(&key);
                self.changed = true;
                self.sheet = None;
            }
            Pod::Heard(key) => {
                self.library.mark_seen(&key);
                self.changed = true;
                self.sheet = None;
            }
            Pod::AllHeard => {
                let keys: Vec<String> = self.inbox().iter().map(|item| item.episode.key().to_owned()).collect();
                keys.iter().for_each(|key| self.library.mark_seen(key));
                self.changed = true;
            }
            Pod::Forget(url) => {
                self.library.forget_started(&url);
                self.changed = true;
                self.sheet = None;
            }
            Pod::Fetch(item) => {
                self.sheet = None;
                return self.fetch(*item);
            }
            Pod::Drop(file) => {
                self.library.downloads.retain(|d| d.file != file);
                self.shows.progress.remove(&file);
                self.changed = true;
                self.sheet = None;
                return vec![Action::Drop(file)];
            }
            Pod::Speed(percent) => {
                self.library.settings.speed = percent;
                self.changed = true;
                return vec![self.speed()];
            }

            Pod::Chart(topic, list) => {
                self.shows.charts.insert(topic, Load::new(list));
                // Nur solange die Übersicht noch entsteht; später rückte sonst alles unter dem Zeiger weg.
                if topic == Topic::Top {
                    self.suit();
                }
            }
            Pod::Found(query, list) => {
                if query == self.shows.query.trim() {
                    self.shows.hits = Some(Load::new(list));
                }
            }
            Pod::Episodes(id, found) => {
                let known = self.shows.episodes.get(&id).is_some_and(|list| list.ready().is_some());
                match found {
                    Some((show, list)) => {
                        // Aus «Weiterhören» oder von einem Sender kommt die Sendung ohne Beschreibung.
                        for place in &mut self.shows.path {
                            if let Place::Show(open) = place
                                && open.id == id
                            {
                                open.clone_from(&show);
                            }
                        }
                        if let Some(clip) = self.clip.as_mut().filter(|clip| clip.show.id == id)
                            && let Some(full) = list.iter().find(|e| e.key() == clip.episode.key())
                        {
                            clip.episode = full.clone();
                        }
                        self.shows.episodes.insert(id, Load::Ready(list));
                    }
                    None if !known => drop(self.shows.episodes.insert(id, Load::Failed)),
                    None => {}
                }
            }
            Pod::Inbox(found) => match found {
                Some(found) => {
                    let list = podcasts::inbox(found, INBOX, self.clock.now);
                    self.shows.inbox = Some(Load::Ready(list.into_iter().map(|(show, episode)| Item { show, episode }).collect()));
                }
                None => {
                    self.shows.inbox_due = self.clock.now + 10 * MINUTE;
                    if self.shows.inbox.as_ref().is_none_or(|i| i.ready().is_none()) {
                        self.shows.inbox = Some(Load::Failed);
                    }
                }
            },
            Pod::Shows(station, list) => drop(self.shows.of.insert(station, Load::new(list))),
            Pod::Sound(mut item, keep, url) => {
                let waiting = keep || self.shows.asked && self.is_clip(&item.episode);
                self.shows.asked &= keep || !waiting;
                match url {
                    Some(url) if waiting => {
                        item.episode.url = url;
                        return if keep { self.fetch(*item) } else { self.play_item(*item) };
                    }
                    None if waiting => {
                        if !keep {
                            self.now.phase = Phase::Idle;
                        }
                        self.say(self.texts.load_failed);
                    }
                    _ => {}
                }
            }
            Pod::Picture(url, data) => {
                if let Some(data) = data {
                    if let Some(accent) = crate::logos::accent_of(&data) {
                        self.shows.accents.insert(url.clone(), accent);
                    }
                    self.shows.pictures.insert(url, Some(cosmic::widget::image::Handle::from_bytes(data)));
                } else {
                    self.shows.missed.push(url);
                }
            }
            Pod::Report(report) => match report {
                Report::Progress(file, part) => {
                    // Eine späte Meldung zu etwas Abgebrochenem.
                    if self.library.downloads.iter().any(|d| d.file == file) {
                        self.shows.progress.insert(file, part);
                    }
                }
                Report::Done(file) => {
                    self.shows.progress.remove(&file);
                    self.library.downloads.iter_mut().filter(|d| d.file == file).for_each(|d| d.done = true);
                    self.changed = true;
                }
                Report::Failed(file) => {
                    self.shows.progress.remove(&file);
                    self.library.downloads.retain(|d| d.file != file);
                    self.changed = true;
                    self.say(self.texts.download_failed);
                }
            },
        }
        Vec::new()
    }

    pub fn speed(&self) -> Action {
        Action::Engine(Command::Speed(f32::from(self.settings().speed) / 100.0))
    }

    fn find_shows(&mut self) -> Vec<Action> {
        let query = self.shows.query.trim().to_owned();
        if query.is_empty() {
            return Vec::new();
        }
        let free = self.free();
        // Alte Treffer bleiben stehen, bis die neuen da sind.
        if !free {
            self.shows.hits = Some(Load::Failed);
        } else if self.shows.hits.as_ref().is_none_or(|h| h.ready().is_none()) {
            self.shows.hits = Some(Load::Wait);
        }
        if free { vec![Action::Find(query)] } else { Vec::new() }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn files_have_harmless_and_stable_names() {
        for (url, end) in [("https://a.ch/folge.MP3?t=../x.exe", ".mp3"), ("https://a.ch/ton.m4a#x", ".m4a"), ("https://a.ch/lauf.sh", ".mp3"), ("https://a.ch", ".mp3")] {
            let name = super::file(url);
            assert!(name.ends_with(end) && name.len() == 20 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'.'), "{url}: {name}");
            assert_eq!(name, super::file(url));
        }
        assert_ne!(super::file("https://a.ch/1.mp3"), super::file("https://a.ch/2.mp3"));
    }
}
