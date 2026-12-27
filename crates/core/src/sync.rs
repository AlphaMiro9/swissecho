//! Hält zwei Geräte auf demselben Stand. Reines Rechnen: Das Netz gehört `swissecho-sync`, die Uhr kommt von aussen.
//!
//! Jedes Gerät führt ein Buch: Zu jedem Eintrag steht darin, wann er sich zuletzt geändert hat. Der neuere gewinnt,
//! egal in welcher Reihenfolge die Änderungen ankommen. Die App muss Änderungen nicht melden; das Buch findet sie,
//! indem es den Bestand mit sich vergleicht.
use crate::favorites::{tidy, Group};
use crate::library::{Library, Own, Played, Show, Started, SEEN, STARTED};
use crate::Region;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashSet};

const DAY: i64 = 24 * 3_600_000;
/// So lange bleibt vermerkt, dass etwas gelöscht ist; sonst käme es vom anderen Gerät zurück.
pub const MEMORY: i64 = 365 * DAY;
/// So weit darf die Uhr des anderen Geräts vorgehen. Sonst gewänne sie jahrelang gegen jede Änderung.
const AHEAD: i64 = DAY;
/// Mehr Einträge hat niemand; darüber stimmt etwas nicht.
const ENTRIES: usize = 20_000;
/// Längster Schlüssel und längster Wert in Zeichen.
const KEY: usize = 4 << 10;
const VALUE: usize = 256 << 10;
/// In so viele Fächer teilt sich das Buch. Übertragen werden nur die, in denen sich etwas unterscheidet.
pub const SHELVES: usize = 64;

/// Was beide Geräte teilen. Android schickt und empfängt es als JSON.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Shared {
    pub groups: Vec<Group>,
    pub own: Vec<Own>,
    pub saved: Vec<Played>,
    pub podcasts: Vec<Show>,
    pub started: Vec<Started>,
    pub seen: Vec<String>,
    pub cleared: Vec<String>,
    /// DE, FR, IT, RM oder leer.
    pub region: String,
    pub genres: Vec<String>,
}

/// Zeitpunkt einer Änderung. Geht eine Uhr nach, zählt `count` weiter, damit die spätere Änderung die spätere bleibt.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Stamp(pub i64, pub u32, pub u32);

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    #[serde(rename = "s")]
    pub stamp: Stamp,
    /// Fehlt, wenn der Eintrag gelöscht ist.
    #[serde(rename = "v", default, skip_serializing_if = "Option::is_none")]
    pub value: Option<Value>,
}

pub type Entries = BTreeMap<String, Entry>;

/// Was die Geräte untereinander abgleichen. Die Wahl gilt für alle verbundenen Geräte; die spätere gewinnt.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub stamp: Stamp,
    /// Favoriten mit Gruppen, eigene Sender, Region und Musikrichtungen.
    pub stations: bool,
    pub titles: bool,
    /// Abos, «Weiterhören» und was gehört ist.
    pub podcasts: bool,
    /// Geladene Folgen und Aufnahmen. Von Haus aus nicht: Sie brauchen viel Platz.
    pub files: bool,
}

impl Default for Choice {
    fn default() -> Self {
        Choice { stamp: Stamp::default(), stations: true, titles: true, podcasts: true, files: false }
    }
}

impl Choice {
    fn covers(&self, kind: &str) -> bool {
        match kind {
            FAVORITE | ORDER | OWN | REGION | GENRES => self.stations,
            TITLE => self.titles,
            SHOW | EPISODE | SEEN_KEY | CLEARED => self.podcasts,
            _ => true,
        }
    }

    fn same(&self, other: &Choice) -> bool {
        Choice { stamp: other.stamp, ..*self } == *other
    }
}

/// Eine Datei, die ein Gerät anbietet: eine geladene Folge oder eine Aufnahme.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Parcel {
    /// Name der Aufnahme mit Endung; bei Folgen leer.
    #[serde(default)]
    pub name: String,
    pub size: u64,
    /// Kennung und Angaben der Folge; fehlt bei Aufnahmen.
    #[serde(default)]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<Started>,
}

/// Endungen, die eine Aufnahme haben kann.
const SOUNDS: [&str; 7] = ["m4a", "aac", "mp3", "ogg", "opus", "flac", "ts"];
/// Grösser ist keine Folge und keine Aufnahme.
const HEAVY: u64 = 4 << 30;
/// So viele Dateien merkt sich ein Gerät als schon gehabt.
const HAD: usize = 2_000;

impl Parcel {
    /// Woran beide Geräte dieselbe Datei erkennen.
    pub fn key(&self) -> &str {
        self.entry.as_ref().map_or(&self.name, |e| &e.url)
    }

    /// Der Name kommt von aussen und wird hier zu einer Datei: kein Weg in einen anderen Ordner.
    fn sound(&self) -> bool {
        let plain = |name: &str| {
            let end = name.rsplit_once('.').map(|(stem, end)| !stem.trim().is_empty() && SOUNDS.contains(&end));
            end == Some(true) && name.len() <= 200 && !name.starts_with('.') && !name.contains(|c: char| c.is_control() || "\\/:*?\"<>|".contains(c))
        };
        self.size > 0 && self.size <= HEAVY && self.entry.as_ref().map_or_else(|| plain(&self.name), |e| address(&e.url) && e.url.len() <= KEY)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Ledger {
    /// Unterscheidet die Geräte bei gleicher Zeit.
    device: u32,
    last: Stamp,
    choice: Choice,
    /// Dateien, die hier liegen oder einmal lagen.
    had: Vec<String>,
    entries: Entries,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// Die Uhren liegen mehr als einen Tag auseinander.
    Clock,
    Broken,
}

const FAVORITE: &str = "fav";
const ORDER: &str = "order";
const OWN: &str = "own";
const TITLE: &str = "title";
const SHOW: &str = "show";
const EPISODE: &str = "episode";
const SEEN_KEY: &str = "seen";
const CLEARED: &str = "cleared";
const REGION: &str = "region";
const GENRES: &str = "genres";

fn key(kind: &str, name: &str) -> String {
    format!("{kind}\n{name}")
}

fn split(key: &str) -> (&str, &str) {
    key.split_once('\n').unwrap_or((key, ""))
}

fn address(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

fn read<T: for<'a> Deserialize<'a>>(value: &Value) -> Option<T> {
    T::deserialize(value).ok()
}

/// Ob der Wert zu seinem Schlüssel passt. Arten, die erst eine neuere App kennt, reisen unbesehen mit.
fn sound(key: &str, value: &Value) -> bool {
    let (kind, name) = split(key);
    match kind {
        FAVORITE | SEEN_KEY | CLEARED => !name.is_empty(),
        ORDER => read::<Vec<Group>>(value).is_some(),
        OWN => address(name) && value.is_string(),
        TITLE => read::<(i64, String)>(value).is_some(),
        SHOW => read::<Show>(value).is_some_and(|s| s.id == name && (address(name) || name.starts_with("itunes:"))),
        EPISODE => read::<Started>(value).is_some_and(|s| s.url == name && address(name) && s.position >= 0 && s.duration >= 0),
        REGION => value.as_str().is_some_and(|r| ["DE", "FR", "IT", "RM"].contains(&r)),
        GENRES => read::<Vec<String>>(value).is_some(),
        _ => true,
    }
}

/// Der Bestand als einzelne Einträge, das Älteste jeder Liste zuerst.
fn facts(shared: &Shared) -> Vec<(String, Value)> {
    let mut all = Vec::new();
    let groups = tidy(shared.groups.clone());
    all.extend(groups.iter().flat_map(|g| &g.ids).map(|id| (key(FAVORITE, id), json!(true))));
    if groups.iter().any(|g| !g.ids.is_empty() || !g.name.is_empty()) {
        all.push((ORDER.into(), json!(groups)));
    }
    all.extend(shared.own.iter().map(|o| (key(OWN, &o.url), json!(o.name))));
    all.extend(shared.saved.iter().rev().map(|p| (key(TITLE, &p.title), json!((p.time, &p.station)))));
    all.extend(shared.podcasts.iter().rev().map(|s| (key(SHOW, &s.id), json!(s))));
    all.extend(shared.started.iter().rev().map(|s| (key(EPISODE, &s.url), json!(s))));
    all.extend(shared.seen.iter().map(|s| (key(SEEN_KEY, s), json!(true))));
    all.extend(shared.cleared.iter().map(|s| (key(CLEARED, s), json!(true))));
    if !shared.region.is_empty() {
        all.push((REGION.into(), json!(shared.region)));
    }
    if !shared.genres.is_empty() {
        let mut genres = shared.genres.clone();
        genres.sort();
        all.push((GENRES.into(), json!(genres)));
    }
    // Was das andere Gerät ablehnen müsste, bleibt hier.
    all.retain(|(key, value)| key.len() <= KEY && sound(key, value));
    all
}

fn shelf(key: &str) -> usize {
    key.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)) as usize % SHELVES
}

impl Ledger {
    pub fn new(device: u32) -> Self {
        Ledger { device, ..Default::default() }
    }

    fn tick(&mut self, now: i64) -> Stamp {
        self.last = if now > self.last.0 { Stamp(now, 0, self.device) } else { Stamp(self.last.0, self.last.1 + 1, self.device) };
        self.last
    }

    pub fn choice(&self) -> Choice {
        self.choice
    }

    /// Der Nutzer hat neu gewählt.
    pub fn choose(&mut self, choice: Choice, now: i64) {
        let stamp = self.tick(now);
        self.switch(Choice { stamp, ..choice });
    }

    /// Einigt sich mit der Wahl des anderen Geräts. Meldet, ob sie verschieden waren; dann wird nur zusammengelegt.
    pub fn agree(&mut self, theirs: Choice, now: i64) -> bool {
        let differs = !theirs.same(&self.choice);
        if theirs.stamp > self.choice.stamp && theirs.stamp.0 <= now + AHEAD {
            self.switch(theirs);
        }
        differs
    }

    /// Was von den Angeboten des anderen Geräts hier noch nie lag. Wer eine Datei löscht, bekommt sie darum nicht wieder,
    /// und auf dem anderen Gerät bleibt sie.
    pub fn missing(&mut self, mine: &[Parcel], theirs: Vec<Parcel>) -> Vec<Parcel> {
        mine.iter().for_each(|parcel| self.got(parcel.key()));
        theirs.into_iter().filter(|p| p.sound() && !self.had.iter().any(|key| key == p.key())).collect()
    }

    /// Diese Datei liegt nun hier.
    pub fn got(&mut self, key: &str) {
        if !self.had.iter().any(|known| known == key) {
            self.had.push(key.to_owned());
            let over = self.had.len().saturating_sub(HAD);
            self.had.drain(..over);
        }
    }

    fn switch(&mut self, new: Choice) {
        let old = std::mem::replace(&mut self.choice, new);
        // Was wechselt, beginnt von vorn: Eingeschaltet soll es zusammenkommen, nicht nachträglich löschen.
        self.entries.retain(|key, _| old.covers(split(key).0) && new.covers(split(key).0));
    }

    /// Trägt nach, was sich seit dem letzten Mal geändert hat, und meldet, ob es etwas war.
    pub fn note(&mut self, shared: &Shared, now: i64) -> bool {
        // Ging die eigene Uhr einmal weit vor, lehnten die anderen Geräte sonst alles ab.
        if self.last.0 > now + AHEAD {
            self.entries.values_mut().filter(|e| e.stamp.0 > now).for_each(|e| e.stamp.0 = now);
            self.last.0 = now;
        }
        let before = self.entries.len();
        self.entries.retain(|_, e| e.value.is_some() || now - e.stamp.0 < MEMORY);
        let mut changed = before != self.entries.len();
        let mut facts = facts(shared);
        facts.retain(|(key, _)| self.choice.covers(split(key).0));
        for (key, value) in &facts {
            if self.entries.get(key).and_then(|e| e.value.as_ref()) != Some(value) {
                let stamp = self.tick(now);
                self.entries.insert(key.clone(), Entry { stamp, value: Some(value.clone()) });
                changed = true;
            }
        }
        let here: HashSet<&str> = facts.iter().map(|(key, _)| key.as_str()).collect();
        // Ist «Weiterhören» voll, fällt das Älteste heraus. Das ist kein Löschen.
        let full = shared.started.len() >= STARTED;
        let oldest = shared.started.iter().filter_map(|s| self.entries.get(&key(EPISODE, &s.url))).map(|e| e.stamp).min();
        let gone: Vec<String> = self.entries.iter().filter(|(key, entry)| {
            entry.value.is_some() && !here.contains(key.as_str()) && match split(key).0 {
                EPISODE => !full || oldest.is_some_and(|oldest| entry.stamp > oldest),
                FAVORITE | ORDER | OWN | TITLE | SHOW | REGION | GENRES => true,
                // Gehörtes und Weggeräumtes wird nie wieder ungehört; die Listen vergessen nur das Älteste.
                _ => false,
            }
        }).map(|(key, _)| key.clone()).collect();
        for key in gone {
            let stamp = self.tick(now);
            self.entries.insert(key, Entry { stamp, value: None });
            changed = true;
        }
        for kind in [SEEN_KEY, CLEARED, EPISODE] {
            self.trim(kind);
        }
        changed
    }

    fn trim(&mut self, kind: &str) {
        let mut list: Vec<(Stamp, String)> = self.of(kind).map(|(_, e, key)| (e.stamp, key.clone())).collect();
        if list.len() > SEEN {
            list.sort();
            list[..list.len() - SEEN].iter().for_each(|(_, key)| drop(self.entries.remove(key)));
        }
    }

    /// Vorhandene Einträge einer Art: Name, Eintrag und Schlüssel.
    fn of<'a>(&'a self, kind: &'a str) -> impl Iterator<Item = (&'a str, &'a Entry, &'a String)> {
        self.entries.iter().filter(move |(key, e)| e.value.is_some() && split(key).0 == kind).map(|(key, e)| (split(key).1, e, key))
    }

    /// Eine Zahl je Fach. Gleiche Zahlen heissen gleicher Inhalt.
    pub fn shelves(&self) -> Vec<u64> {
        let mut out = vec![0_u64; SHELVES];
        for (key, entry) in &self.entries {
            // Der Zeitpunkt samt Gerät steht für den Inhalt; der Wert zählt bei gleichem Zeitpunkt mit.
            let text = format!("{key}\n{:?}\n{}", entry.stamp, entry.value.as_ref().map_or(String::new(), Value::to_string));
            let hash = text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3));
            let place = &mut out[shelf(key)];
            *place = place.wrapping_add(hash);
        }
        out
    }

    /// Alles, was in den Fächern liegt, die beim anderen Gerät anders aussehen.
    pub fn differing(&self, theirs: &[u64]) -> Entries {
        let mine = self.shelves();
        self.entries.iter().filter(|(key, _)| theirs.get(shelf(key)) != Some(&mine[shelf(key)])).map(|(k, e)| (k.clone(), e.clone())).collect()
    }

    /// Übernimmt die Einträge des anderen Geräts, ganz oder gar nicht. `first`: Die zwei treffen sich zum ersten Mal
    /// oder nach langer Zeit; dann wird nur zusammengelegt und nichts gelöscht.
    pub fn merge(&mut self, theirs: Entries, first: bool, now: i64) -> Result<(), Refusal> {
        if theirs.len() > ENTRIES {
            return Err(Refusal::Broken);
        }
        for (key, entry) in &theirs {
            if entry.stamp.0 > now + AHEAD {
                return Err(Refusal::Clock);
            }
            let fits = |value: &Value| value.to_string().len() <= VALUE && sound(key, value);
            if entry.stamp.0 < 0 || key.len() > KEY || !entry.value.as_ref().is_none_or(fits) {
                return Err(Refusal::Broken);
            }
        }
        // Ab hier kann nichts mehr scheitern.
        for (key, new) in theirs.into_iter().filter(|(key, _)| self.choice.covers(split(key).0)).collect::<Vec<_>>() {
            // Auch die eigene Uhr rückt vor, sonst verlöre die nächste Änderung hier gegen die gerade gelesene.
            self.last = self.last.max(new.stamp);
            let Some(old) = self.entries.get(&key) else {
                self.entries.insert(key, new);
                continue;
            };
            let rank = |e: &Entry| (e.stamp, e.value.as_ref().map(Value::to_string));
            let (late, early) = if rank(&new) > rank(old) { (new, old.clone()) } else { (old.clone(), new) };
            let entry = match (&late.value, &early.value) {
                (None, Some(_)) if first => Entry { stamp: late.stamp, ..early },
                (Some(a), Some(b)) if first && key == ORDER => {
                    let both = [a, b].into_iter().filter_map(read::<Vec<Group>>).flatten().collect();
                    Entry { stamp: late.stamp, value: Some(json!(tidy(both))) }
                }
                _ => late,
            };
            self.entries.insert(key, entry);
        }
        // Die Reihenfolge nennt genau die Favoriten, die es noch gibt. Beide Geräte rechnen dasselbe aus.
        let groups = self.groups();
        if let Some(order) = self.entries.get_mut(ORDER).filter(|e| e.value.is_some()) {
            order.value = Some(json!(groups));
        }
        Ok(())
    }

    fn groups(&self) -> Vec<Group> {
        let mut favorites: Vec<(Stamp, &str)> = self.of(FAVORITE).map(|(id, e, _)| (e.stamp, id)).collect();
        favorites.sort();
        let known: HashSet<&str> = favorites.iter().map(|(_, id)| *id).collect();
        let order = self.entries.get(ORDER).and_then(|e| read::<Vec<Group>>(e.value.as_ref()?)).unwrap_or_default();
        let mut groups = tidy(order);
        groups.iter_mut().for_each(|g| g.ids.retain(|id| known.contains(id.as_str())));
        let placed: HashSet<String> = groups.iter().flat_map(|g| g.ids.iter().cloned()).collect();
        groups[0].ids.extend(favorites.iter().filter(|(_, id)| !placed.contains(*id)).map(|(_, id)| id.to_string()));
        groups
    }

    /// Der gemeinsame Bestand nach diesem Buch. Was nicht abgeglichen wird, bleibt wie in `here`.
    pub fn shared(&self, here: &Shared) -> Shared {
        // Das zuletzt Geänderte zuerst.
        fn late<'a, T>(ledger: &'a Ledger, kind: &'a str, make: impl Fn(&str, &Value) -> Option<T>) -> Vec<T> {
            let mut list: Vec<_> = ledger.of(kind).collect();
            list.sort_by_key(|(name, e, _)| Reverse((e.stamp, *name)));
            list.into_iter().filter_map(|(name, e, _)| make(name, e.value.as_ref()?)).collect()
        }
        let early = |mut list: Vec<String>| { list.reverse(); list };
        let mut own = late(self, OWN, |url, name| Some(Own { name: name.as_str()?.into(), url: url.into() }));
        own.reverse();
        let mut saved = late(self, TITLE, |title, v| read::<(i64, String)>(v).map(|(time, station)| Played { time, station, title: title.into() }));
        saved.sort_by_key(|p| Reverse(p.time));
        let single = |key: &str| self.entries.get(key).and_then(|e| e.value.as_ref());
        let all = Shared {
            groups: self.groups(),
            own,
            saved,
            podcasts: late(self, SHOW, |_, v| read(v)),
            started: late(self, EPISODE, |_, v| read(v)),
            seen: early(late(self, SEEN_KEY, |url, _| Some(url.into()))),
            cleared: early(late(self, CLEARED, |url, _| Some(url.into()))),
            region: single(REGION).and_then(Value::as_str).unwrap_or_default().into(),
            genres: single(GENRES).and_then(read).unwrap_or_default(),
        };
        let here = here.clone();
        let Choice { stations, titles, podcasts, .. } = self.choice;
        let (groups, own, region, genres) = if stations { (all.groups, all.own, all.region, all.genres) } else { (here.groups, here.own, here.region, here.genres) };
        let (podcasts, started, seen, cleared) = if podcasts { (all.podcasts, all.started, all.seen, all.cleared) } else { (here.podcasts, here.started, here.seen, here.cleared) };
        Shared { groups, own, region, genres, podcasts, started, seen, cleared, saved: if titles { all.saved } else { here.saved } }
    }
}

impl Library {
    pub fn shared(&self) -> Shared {
        Shared {
            groups: self.groups.clone(),
            own: self.own.clone(),
            saved: self.saved.clone(),
            podcasts: self.podcasts.clone(),
            started: self.started.clone(),
            seen: self.seen.clone(),
            cleared: self.cleared.clone(),
            region: self.settings.region.map_or(String::new(), |r| format!("{r:?}").to_uppercase()),
            genres: self.settings.genres.clone(),
        }
    }

    /// Übernimmt den gemeinsamen Bestand; `today` kennt die heutigen Kennungen der Sender.
    pub fn share(&mut self, shared: Shared, today: impl Fn(&str) -> Option<String>) {
        self.groups = shared.groups;
        self.own = shared.own;
        self.saved = shared.saved;
        self.podcasts = shared.podcasts;
        self.seen = shared.seen;
        self.cleared = shared.cleared;
        self.settings.region = match shared.region.as_str() {
            "DE" => Some(Region::De),
            "FR" => Some(Region::Fr),
            "IT" => Some(Region::It),
            "RM" => Some(Region::Rm),
            _ => None,
        };
        self.settings.genres = shared.genres;
        // Was hier auf dem Gerät liegt, behält seine Stelle auch jenseits der Grenze.
        let mut count = 0;
        self.started = shared.started;
        let downloads = &self.downloads;
        self.started.retain(|s| {
            count += 1;
            count <= STARTED || downloads.iter().any(|d| d.entry.url == s.url)
        });
        self.adopt(today);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: i64 = 1_800_000_000_000;

    fn group(name: &str, ids: &[&str]) -> Group {
        Group { name: name.into(), ids: ids.iter().map(|id| id.to_string()).collect() }
    }

    fn show(id: &str) -> Show {
        Show { id: format!("itunes:{id}"), title: id.into(), ..Default::default() }
    }

    fn episode(id: usize, position: i64) -> Started {
        Started { url: format!("https://a.ch/{id}"), title: id.to_string(), position, ..Default::default() }
    }

    struct Device {
        ledger: Ledger,
        library: Library,
    }

    #[test]
    fn what_is_switched_off_stays_apart_and_comes_together_again() {
        let (mut a, mut b) = (Device::new(1), Device::new(2));
        a.library.toggle_favorite("a");
        b.library.toggle_favorite("b");
        a.library.toggle_saved(Played { time: 1, station: "S".into(), title: "A".into() });
        b.ledger.choose(Choice { titles: false, ..Default::default() }, NOW);
        meet(&mut a, &mut b, true, (NOW + 1, NOW + 1));
        assert!(!a.ledger.choice().titles, "die Wahl gilt für beide");
        assert!(a.library.is_favorite("b") && b.library.is_favorite("a"));
        assert!(b.library.saved.is_empty() && a.library.saved.len() == 1, "hier bleibt, was hier war");
        // Inzwischen auf beiden Seiten etwas: Nach dem Einschalten haben beide alles.
        b.library.toggle_saved(Played { time: 2, station: "S".into(), title: "B".into() });
        a.ledger.choose(Choice::default(), NOW + 2);
        meet(&mut b, &mut a, false, (NOW + 3, NOW + 3));
        assert_eq!((2, 2), (a.library.saved.len(), b.library.saved.len()));
    }

    #[test]
    fn files_travel_once_and_only_as_files() {
        let song = |name: &str| Parcel { name: name.into(), size: 5, id: String::new(), entry: None };
        let mut book = Ledger::new(1);
        let theirs = || vec![song("a.m4a"), song("b.mp3"), song("../b.mp3"), song("b.sh"), song(".m4a"), Parcel { size: 0, ..song("leer.aac") }];
        assert_eq!(vec![song("b.mp3")], book.missing(&[song("a.m4a")], theirs()));
        book.got("b.mp3");
        // Hier inzwischen gelöscht: Sie kommen nicht zurück.
        assert!(book.missing(&[], theirs()).is_empty());
        let clip = |url: &str| Parcel { entry: Some(Started { url: url.into(), ..Default::default() }), ..song("") };
        assert_eq!(1, book.missing(&[], vec![clip("https://a.ch/1.mp3"), clip("file:///etc/passwd")]).len());
    }

    impl Device {
        fn new(id: u32) -> Self {
            Device { ledger: Ledger::new(id), library: Library::default() }
        }

        fn note(&mut self, now: i64) {
            self.ledger.note(&self.library.shared(), now);
        }
    }

    /// Genau das, was über die Leitung geht, für beide Uhren einzeln.
    fn meet(a: &mut Device, b: &mut Device, first: bool, (at, bt): (i64, i64)) {
        let (a_wants, b_wants) = (a.ledger.choice(), b.ledger.choice());
        let first = a.ledger.agree(b_wants, at) | b.ledger.agree(a_wants, bt) | first;
        a.note(at);
        b.note(bt);
        let (from_a, from_b) = (a.ledger.differing(&b.ledger.shelves()), b.ledger.differing(&a.ledger.shelves()));
        // Alles muss die Reise als Text überstehen.
        let post = |entries: Entries| serde_json::from_str::<Entries>(&serde_json::to_string(&entries).unwrap()).unwrap();
        a.ledger.merge(post(from_b), first, at).unwrap();
        b.ledger.merge(post(from_a), first, bt).unwrap();
        for device in [a, b] {
            device.library.share(device.ledger.shared(&device.library.shared()), |_| None);
        }
    }

    fn same(a: &Device, b: &Device) {
        assert_eq!(a.library.shared(), b.library.shared());
        assert_eq!(a.ledger.shelves(), b.ledger.shelves());
    }

    #[test]
    fn the_first_meeting_loses_nothing() {
        let (mut a, mut b) = (Device::new(1), Device::new(2));
        a.library.groups = vec![group("", &["srf1", "x"]), group("Morgen", &["y"])];
        a.library.podcasts = vec![show("neu"), show("alt")];
        a.library.save_own("Mein", "https://a.ch/x");
        a.library.settings.region = Some(Region::De);
        b.library.groups = vec![group("", &["srf1", "z"]), group("Abend", &["y"])];
        b.library.podcasts = vec![show("drittes")];
        b.library.started = vec![episode(1, 60_000)];
        b.library.saved = vec![Played { time: 5, station: "S".into(), title: "Lied".into() }];
        meet(&mut a, &mut b, true, (NOW, NOW + 5));
        same(&a, &b);
        let all: HashSet<_> = a.library.favorites().cloned().collect();
        assert_eq!(HashSet::from(["srf1", "x", "y", "z"].map(String::from)), all);
        assert_eq!(vec!["", "Abend", "Morgen"], { let mut names: Vec<_> = a.library.groups.iter().map(|g| g.name.as_str()).collect(); names.sort_unstable(); names });
        assert_eq!((3, 60_000, 1, 1), (a.library.podcasts.len(), a.library.position("https://a.ch/1"), b.library.own.len(), a.library.saved.len()));
        assert_eq!(Some(Region::De), b.library.settings.region);
        // Nochmals treffen ändert nichts, und es gibt nichts zu übertragen.
        let before = a.library.clone();
        a.note(NOW + 9);
        b.note(NOW + 9);
        assert!(a.ledger.differing(&b.ledger.shelves()).is_empty());
        meet(&mut a, &mut b, false, (NOW + 10, NOW + 10));
        assert_eq!(before, a.library);
    }

    #[test]
    fn what_is_deleted_stays_deleted() {
        let (mut a, mut b) = (Device::new(1), Device::new(2));
        a.library.groups = vec![group("", &["a", "b", "c"])];
        a.library.podcasts = vec![show("x")];
        a.library.started = vec![episode(1, 60_000)];
        meet(&mut a, &mut b, true, (NOW, NOW));
        a.library.toggle_favorite("b");
        a.library.toggle_follow(show("x"));
        a.library.forget_started("https://a.ch/1");
        b.library.toggle_favorite("d");
        meet(&mut a, &mut b, false, (NOW + 10, NOW + 10));
        same(&a, &b);
        assert_eq!(vec!["a", "c", "d"], b.library.favorites().collect::<Vec<_>>());
        assert!(b.library.podcasts.is_empty() && b.library.started.is_empty());
        // Wieder hinzufügen geht.
        b.library.toggle_favorite("b");
        meet(&mut a, &mut b, false, (NOW + 20, NOW + 20));
        assert!(a.library.is_favorite("b"));
    }

    #[test]
    fn listening_continues_on_the_other_device() {
        let (mut a, mut b) = (Device::new(1), Device::new(2));
        a.library.started = vec![episode(1, 60_000)];
        meet(&mut a, &mut b, true, (NOW, NOW));
        b.library.remember_position("https://a.ch/1", 900_000, 3_600_000);
        meet(&mut a, &mut b, false, (NOW + 10, NOW + 10));
        assert_eq!(900_000, a.library.position("https://a.ch/1"));
        // Was zuletzt lief, steht auf beiden zuvorderst.
        b.library.start(episode(2, 0));
        meet(&mut a, &mut b, false, (NOW + 20, NOW + 20));
        assert_eq!("https://a.ch/2", a.library.started[0].url);
    }

    #[test]
    fn a_full_list_forgets_without_deleting() {
        let (mut a, mut b) = (Device::new(1), Device::new(2));
        a.library.started = vec![episode(0, 60_000)];
        meet(&mut a, &mut b, true, (NOW, NOW));
        // Am zweiten Gerät liegt die Folge auf der Platte und behält ihre Stelle.
        b.library.downloads = vec![crate::library::Download { id: "0".into(), entry: episode(0, 0), file: "0".into(), done: true }];
        for i in 1..30 {
            a.library.start(episode(i, 0));
            a.note(NOW + i as i64);
        }
        meet(&mut a, &mut b, false, (NOW + 100, NOW + 100));
        meet(&mut a, &mut b, false, (NOW + 200, NOW + 200));
        assert_eq!((STARTED, STARTED + 1), (a.library.started.len(), b.library.started.len()));
        assert_eq!(60_000, b.library.position("https://a.ch/0"));
    }

    #[test]
    fn a_slow_clock_does_not_undo_newer_changes() {
        let (mut a, mut b) = (Device::new(1), Device::new(2));
        a.library.groups = vec![group("", &["a"])];
        meet(&mut a, &mut b, true, (NOW, NOW - 3_600_000));
        // Die Uhr von b geht eine Stunde nach; seine Änderung ist trotzdem die spätere.
        b.library.toggle_favorite("a");
        meet(&mut a, &mut b, false, (NOW + 10, NOW - 3_599_990));
        assert!(!a.library.is_favorite("a"));
    }

    #[test]
    fn a_clock_from_the_future_is_refused_and_recovers() {
        let (mut a, mut b) = (Device::new(1), Device::new(2));
        b.library.groups = vec![group("", &["a"])];
        let far = NOW + 400 * DAY;
        b.note(far);
        a.note(NOW);
        let before = a.ledger.clone();
        assert_eq!(Err(Refusal::Clock), a.ledger.merge(b.ledger.differing(&a.ledger.shelves()), true, NOW));
        assert_eq!(before, a.ledger);
        meet(&mut a, &mut b, true, (NOW, NOW));
        assert!(a.library.is_favorite("a"));
    }

    #[test]
    fn strange_data_changes_nothing() {
        let mut a = Device::new(1);
        a.library.groups = vec![group("", &["a"])];
        a.note(NOW);
        let good = ("fav\nb".to_string(), Entry { stamp: Stamp(NOW, 0, 2), value: Some(json!(true)) });
        let big = "x".repeat(VALUE);
        for (key, value) in [
            ("order", json!(1)), ("own\nfile:///etc", json!("x")), ("own\nhttps://a.ch", json!(1)), ("title\nx", json!("x")),
            ("show\nitunes:1", json!({"id": "itunes:2", "t": "x"})), ("episode\nfile:///x", json!({"url": "file:///x"})),
            ("episode\nhttps://a.ch", json!({"url": "https://a.ch", "position": -1})), ("region", json!("XX")), ("genres", json!("x")),
            ("own\nhttps://a.ch", json!(big)), ("fav", json!(true)),
        ] {
            let bad = (key.to_string(), Entry { stamp: Stamp(NOW, 0, 2), value: Some(value) });
            let before = a.ledger.clone();
            assert_eq!(Err(Refusal::Broken), a.ledger.merge(Entries::from([good.clone(), bad]), false, NOW), "{key}");
            assert_eq!(before, a.ledger);
        }
        // Was erst eine neuere App kennt, reist mit, ohne zu stören.
        let new = ("ganz neu\nx".to_string(), Entry { stamp: Stamp(NOW, 0, 2), value: Some(json!([1])) });
        a.ledger.merge(Entries::from([new.clone()]), false, NOW).unwrap();
        a.note(NOW + 1);
        assert_eq!(Some(&new.1), a.ledger.differing(&[]).get(&new.0));
    }

    #[test]
    fn deleted_entries_are_forgotten_after_a_year() {
        let mut a = Device::new(1);
        a.library.groups = vec![group("", &["a"])];
        a.note(NOW);
        a.library.toggle_favorite("a");
        a.note(NOW + 1);
        assert!(a.ledger.differing(&[]).contains_key("fav\na"));
        a.note(NOW + 2 + MEMORY);
        assert!(a.ledger.differing(&[]).is_empty());
    }

    /// Drei Geräte, zufällige Änderungen, Uhren um Stunden falsch, manche Übertragung bricht nach der Hälfte ab.
    #[test]
    fn chaos_ends_in_agreement() {
        for seed in 1..16_u64 {
            let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let mut dice = |n: u64| { state ^= state << 13; state ^= state >> 7; state ^= state << 17; state % n };
            let mut all: Vec<Device> = (1..=3).map(Device::new).collect();
            let skew = [0, dice(20) as i64 * 3_600_000 - 36_000_000, dice(20) as i64 * 3_600_000 - 36_000_000];
            let mut met = HashSet::new();
            for step in 0..200 {
                let now = NOW + step * 1000;
                let who = dice(3) as usize;
                let id = dice(12);
                let library = &mut all[who].library;
                match dice(9) {
                    0 | 1 => library.toggle_favorite(&id.to_string()),
                    2 => library.groups = crate::favorites::move_to(&library.groups, &id.to_string(), ["", "A", "B"][dice(3) as usize]),
                    3 => library.toggle_follow(show(&id.to_string())),
                    4 => drop(library.start(episode(id as usize, 0))),
                    5 => library.remember_position(&format!("https://a.ch/{id}"), dice(1000) as i64 * 1000, 3_600_000),
                    6 => library.toggle_saved(Played { time: now, station: "S".into(), title: id.to_string() }),
                    7 => library.settings.region = [None, Some(Region::De), Some(Region::Fr)][dice(3) as usize],
                    _ => {
                        let other = (who + 1 + dice(2) as usize) % 3;
                        let (low, high) = (who.min(other), who.max(other));
                        let first = !met.contains(&(low, high));
                        let (left, right) = all.split_at_mut(high);
                        let (a, b) = (&mut left[low], &mut right[0]);
                        if dice(4) == 0 {
                            // Nur eine Richtung kam an.
                            a.note(now + skew[low]);
                            b.note(now + skew[high]);
                            let sent = a.ledger.differing(&b.ledger.shelves());
                            b.ledger.merge(sent, first, now + skew[high]).unwrap();
                            b.library.share(b.ledger.shared(&b.library.shared()), |_| None);
                        } else {
                            met.insert((low, high));
                            meet(a, b, first, (now + skew[low], now + skew[high]));
                        }
                    }
                }
                all[who].note(now + skew[who]);
            }
            for round in 0..3 {
                for (low, high) in [(0, 1), (1, 2), (0, 2)] {
                    let (left, right) = all.split_at_mut(high);
                    let now = NOW + 300_000 + round * 1000;
                    meet(&mut left[low], &mut right[0], false, (now + skew[low], now + skew[high]));
                }
            }
            same(&all[0], &all[1]);
            same(&all[1], &all[2]);
        }
    }
}
