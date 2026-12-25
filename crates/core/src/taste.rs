//! Lernt auf dem Gerät, was jemand wann hört, und schlägt danach vor.
//!
//! Gespeichert werden nur Summen je Sender oder Podcast und Tageszeit, keine Zeitpunkte und kein
//! Verlauf. Nichts davon verlässt das Gerät.
use crate::station::{Region, Station};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Morgen, Tag, Abend, Nacht; erst werktags, dann am Wochenende.
pub const SLOTS: usize = 8;
const PARTS: usize = 4;

/// Nach so vielen Tagen zählt Gehörtes noch halb.
const HALF_LIFE: f32 = 30.0;

/// Nach so vielen Minuten zählen Gelerntes und Voreinstellung gleich viel.
const TRUST: f32 = 300.0;

/// Ab so vielen Minuten gilt ein Sender zu einer Tageszeit als Gewohnheit.
const HABIT: f32 = 15.0;

/// So oft muss jemand schnell weggeschaltet haben, bis es zählt.
const SKIPS: f32 = 3.0;

/// Jeder wievielte Platz etwas Neuem gehört.
const FRESH: usize = 5;

/// Tag seit 1970 und Tageszeit nach Ortszeit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Moment {
    pub day: i32,
    pub slot: usize,
}

impl Moment {
    pub fn new(day: i32, hour: u32, weekend: bool) -> Self {
        let part = match hour {
            5..=9 => 0,
            10..=16 => 1,
            17..=21 => 2,
            _ => 3,
        };
        Moment { day, slot: part + if weekend { PARTS } else { 0 } }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Station,
    Show,
}

/// Summen zu einem Sender oder Podcast, Stand [`Row::day`].
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Row {
    /// Name eines Podcasts für die Anzeige; Sender stehen im Katalog.
    #[serde(skip_serializing_if = "String::is_empty")]
    name: String,
    minutes: [f32; SLOTS],
    skips: f32,
    day: i32,
    /// "Weniger davon" gewählt.
    less: bool,
}

impl Row {
    fn fade(&self, day: i32) -> f32 {
        0.5f32.powf((day - self.day).max(0) as f32 / HALF_LIFE)
    }

    /// Bringt die Summen auf den Stand von `day`; eine zurückgestellte Uhr ändert nichts.
    fn age(&mut self, day: i32) {
        let f = self.fade(day);
        self.minutes.iter_mut().for_each(|m| *m *= f);
        self.skips *= f;
        self.day = self.day.max(day);
    }

    fn total(&self, day: i32) -> f32 {
        self.minutes.iter().sum::<f32>() * self.fade(day)
    }

    /// Minuten zu dieser Tageszeit; werktags und Wochenende stützen sich gegenseitig.
    fn at(&self, now: Moment) -> f32 {
        let other = (now.slot + PARTS) % SLOTS;
        (self.minutes[now.slot] + 0.5 * self.minutes[other]) * self.fade(now.day)
    }

    /// Wie [`Row::at`], nur zählen andere Tageszeiten ein wenig mit.
    fn pull(&self, now: Moment) -> f32 {
        self.at(now) + 0.15 * self.total(now.day)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    stations: BTreeMap<String, Row>,
    shows: BTreeMap<String, Row>,
}

/// Was die Einrichtung vorgibt und was schon anderswo auf der Seite steht.
#[derive(Clone, Debug, Default)]
pub struct Wish {
    pub region: Option<Region>,
    pub genres: Vec<String>,
    /// Diese Sender erscheinen nur, wenn sie zu dieser Tageszeit Gewohnheit sind.
    pub hidden: HashSet<String>,
    pub limit: usize,
}

/// Gewohnheit einer Tageszeit, für die Anzeige in den Einstellungen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Habit {
    pub part: usize,
    pub station: String,
    pub genre: Option<String>,
}

impl Profile {
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.stations.is_empty() && self.shows.is_empty()
    }

    fn rows(&mut self, kind: Kind) -> &mut BTreeMap<String, Row> {
        match kind {
            Kind::Station => &mut self.stations,
            Kind::Show => &mut self.shows,
        }
    }

    fn row(&mut self, kind: Kind, id: &str, day: i32) -> &mut Row {
        let row = self.rows(kind).entry(id.to_string()).or_insert_with(|| Row { day, ..Default::default() });
        row.age(day);
        row
    }

    pub fn listen(&mut self, kind: Kind, id: &str, name: &str, minutes: f32, now: Moment) {
        if !minutes.is_finite() || minutes <= 0.0 || now.slot >= SLOTS {
            return;
        }
        let row = self.row(kind, id, now.day);
        row.minutes[now.slot] += minutes;
        if !name.is_empty() {
            row.name = name.to_string();
        }
        self.prune(now.day);
    }

    pub fn skip(&mut self, id: &str, day: i32) {
        self.row(Kind::Station, id, day).skips += 1.0;
    }

    /// "Weniger davon" setzen oder zurücknehmen.
    pub fn set_less(&mut self, kind: Kind, id: &str, name: &str, less: bool, day: i32) {
        let row = self.row(kind, id, day);
        row.less = less;
        if !name.is_empty() {
            row.name = name.to_string();
        }
        self.prune(day);
    }

    /// Verblasstes verschwindet ganz; Entscheide des Nutzers bleiben.
    fn prune(&mut self, day: i32) {
        for rows in [&mut self.stations, &mut self.shows] {
            rows.retain(|_, r| r.less || r.total(day) >= 0.5 || r.skips * r.fade(day) >= 0.25);
        }
    }

    /// Kennungen und Namen, zu denen "Weniger davon" gewählt ist.
    pub fn less(&self, kind: Kind) -> Vec<(String, String)> {
        let rows = if kind == Kind::Station { &self.stations } else { &self.shows };
        rows.iter().filter(|(_, r)| r.less).map(|(id, r)| (id.clone(), r.name.clone())).collect()
    }

    /// Wie stark jedes Genre gehört wird, 1 für das stärkste.
    fn genres(&self, stations: &[Station], now: Moment) -> HashMap<String, f32> {
        let mut sums: HashMap<String, f32> = HashMap::new();
        for s in stations {
            let Some(row) = self.stations.get(&s.id).filter(|r| !r.less) else { continue };
            let pull = row.pull(now);
            for g in &s.genres {
                *sums.entry(g.clone()).or_default() += pull / s.genres.len() as f32;
            }
        }
        let max = sums.values().copied().fold(0.0, f32::max);
        if max > 0.0 {
            sums.values_mut().for_each(|v| *v /= max);
        }
        sums
    }

    /// Vorschläge für den Moment. Ohne Gelerntes zählen Region, Lieblingsgenres und die Reihenfolge
    /// von `stations` (die meistgehörten zuerst); Gelerntes übernimmt nach und nach.
    pub fn suggest<'a>(&self, stations: &'a [Station], wish: &Wish, now: Moment) -> Vec<&'a Station> {
        let total: f32 = self.stations.values().map(|r| r.total(now.day)).sum();
        let trust = total / (total + TRUST);
        let genres = self.genres(stations, now);
        let strongest = self.stations.values().map(|r| r.pull(now)).fold(0.0, f32::max).max(f32::MIN_POSITIVE);
        let mut disliked: HashMap<&str, f32> = HashMap::new();
        for s in stations.iter().filter(|s| self.stations.get(&s.id).is_some_and(|r| r.less)) {
            for g in &s.genres {
                *disliked.entry(g).or_default() += 0.05;
            }
        }
        let mean = |s: &Station, of: &dyn Fn(&str) -> f32| {
            if s.genres.is_empty() { 0.0 } else { s.genres.iter().map(|g| of(g)).sum::<f32>() / s.genres.len() as f32 }
        };
        let mut scored: Vec<(f32, bool, &Station)> = stations
            .iter()
            .enumerate()
            .filter_map(|(i, s)| {
                let row = self.stations.get(&s.id);
                if row.is_some_and(|r| r.less) {
                    return None;
                }
                let habit = row.is_some_and(|r| r.at(now) >= HABIT);
                if wish.hidden.contains(&s.id) && !habit {
                    return None;
                }
                let wanted = s.genres.iter().any(|g| wish.genres.contains(g));
                let start = if wish.region == Some(s.region) { 0.6 } else { 0.0 }
                    + if wanted { 0.3 } else { 0.0 }
                    + 0.1 * (1.0 - i as f32 / stations.len() as f32);
                let pull = row.map_or(0.0, |r| r.pull(now)) / strongest;
                let fit = mean(s, &|g| genres.get(g).copied().unwrap_or(0.0));
                let against = mean(s, &|g| disliked.get(g).copied().unwrap_or(0.0).min(0.3));
                // Wer einen Sender auch lange hört, darf ihn oft wegschalten.
                let bored = row.is_some_and(|r| {
                    let f = r.fade(now.day);
                    r.skips * f >= SKIPS && r.total(now.day) < 10.0 * r.skips * f
                });
                let score = (1.0 - 0.7 * trust) * start + trust * (1.2 * pull + 0.6 * fit) - against
                    - if bored { 1.0 } else { 0.0 };
                Some((score, row.is_none(), s))
            })
            .collect();
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        // Eine Senderfamilie füllt die Reihe nicht allein; Gewohnheiten dürfen aber nebeneinander stehen.
        let mut families = HashSet::new();
        scored.retain(|(_, _, s)| {
            families.insert(family(&s.name)) || self.stations.get(&s.id).is_some_and(|r| r.at(now) >= HABIT)
        });
        let picks: Vec<(bool, &Station)> = scored.into_iter().map(|(_, new, s)| (new, s)).collect();
        weave(picks, wish.limit, now.day, total > 0.0)
    }

    /// Der Sender, den jemand zu dieser Tageszeit gewohnt ist.
    pub fn habit(&self, now: Moment) -> Option<&str> {
        self.stations
            .iter()
            .filter(|(_, r)| !r.less && r.at(now) >= 4.0 * HABIT)
            .max_by(|a, b| a.1.at(now).total_cmp(&b.1.at(now)))
            .map(|(id, _)| id.as_str())
    }

    /// Anteil der Podcasts am Hören zu dieser Tageszeit, 0 bis 1.
    pub fn podcast_share(&self, now: Moment) -> f32 {
        let sum = |rows: &BTreeMap<String, Row>| rows.values().map(|r| r.at(now)).sum::<f32>();
        let (shows, stations) = (sum(&self.shows), sum(&self.stations));
        if shows + stations < HABIT { 0.0 } else { shows / (shows + stations) }
    }

    /// Gehörte Podcasts, der zu dieser Tageszeit liebste zuerst.
    pub fn shows(&self, now: Moment) -> Vec<(String, String)> {
        let mut list: Vec<_> = self.shows.iter().filter(|(_, r)| !r.less && r.total(now.day) >= 1.0).collect();
        list.sort_by(|a, b| b.1.pull(now).total_cmp(&a.1.pull(now)));
        list.into_iter().map(|(id, r)| (id.clone(), r.name.clone())).collect()
    }

    /// Podcasts, die in denselben Ranglisten stehen wie gemerkte und gehörte.
    pub fn similar(&self, charts: &[Vec<String>], followed: &[String], limit: usize, day: i32) -> Vec<String> {
        let mut liked: HashMap<&str, f32> = followed.iter().map(|id| (id.as_str(), 1.0)).collect();
        for (id, r) in self.shows.iter().filter(|(_, r)| !r.less) {
            *liked.entry(id).or_default() += (r.total(day) / 60.0).min(3.0);
        }
        let mut scores: HashMap<&str, f32> = HashMap::new();
        for chart in charts {
            let weight: f32 = chart.iter().filter_map(|id| liked.get(id.as_str())).sum();
            for (i, id) in chart.iter().enumerate() {
                *scores.entry(id).or_default() += weight * (1.0 - 0.8 * i as f32 / chart.len() as f32);
            }
        }
        let mut list: Vec<(&str, f32)> = scores
            .into_iter()
            .filter(|(id, v)| *v > 0.0 && !followed.iter().any(|f| f == id) && !self.shows.contains_key(*id))
            .collect();
        list.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(b.0)));
        list.into_iter().take(limit).map(|(id, _)| id.to_string()).collect()
    }

    /// Was gelernt wurde: je Tageszeit der liebste Sender und das stärkste Genre.
    pub fn habits(&self, stations: &[Station], day: i32) -> Vec<Habit> {
        (0..PARTS)
            .filter_map(|part| {
                let now = Moment { day, slot: part };
                // Werktag und Wochenende hier gleich stark.
                let both = |r: &Row| (r.minutes[part] + r.minutes[part + PARTS]) * r.fade(day);
                let (id, _) = self
                    .stations
                    .iter()
                    .filter(|(_, r)| !r.less && both(r) >= 2.0)
                    .max_by(|a, b| both(a.1).total_cmp(&both(b.1)))?;
                let mut sums: BTreeMap<&str, f32> = BTreeMap::new();
                for s in stations {
                    let Some(row) = self.stations.get(&s.id) else { continue };
                    for g in &s.genres {
                        *sums.entry(g).or_default() += both(row);
                    }
                }
                let genre = sums.into_iter().filter(|(_, v)| *v > 0.0).max_by(|a, b| a.1.total_cmp(&b.1));
                Some(Habit { part: now.slot, station: id.clone(), genre: genre.map(|(g, _)| g.to_string()) })
            })
            .collect()
    }
}

/// Gemeinsamer Name von Ablegern wie "1.FM - Blues Radio"; gleich wie `Station.family` in Kotlin.
fn family(name: &str) -> String {
    let start = name.split(" - ").next().unwrap_or(name);
    if start.to_lowercase().starts_with("1.fm") { "1.FM".into() } else { start.into() }
}

/// Jeder fünfte Platz gehört einem noch nie gehörten Sender. Er wechselt täglich, nicht bei jedem Blick.
fn weave(picks: Vec<(bool, &Station)>, limit: usize, day: i32, learned: bool) -> Vec<&Station> {
    let mut rest: Vec<(bool, &Station)> = picks;
    let mut out = Vec::with_capacity(limit.min(rest.len()));
    while out.len() < limit && !rest.is_empty() {
        let mut index = 0;
        if learned && out.len() % FRESH == FRESH - 1 {
            // Aus den passendsten Unbekannten, die ohnehin erst später kämen.
            let new: Vec<usize> = rest.iter().enumerate().skip(limit).filter(|(_, p)| p.0).map(|(i, _)| i).take(12).collect();
            if !new.is_empty() {
                index = new[(day as usize).wrapping_add(out.len()) % new.len()];
            }
        }
        out.push(rest.remove(index).1);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const DAY: i32 = 20_000;

    fn at(hour: u32) -> Moment {
        Moment::new(DAY, hour, false)
    }

    fn catalog() -> Vec<Station> {
        let mut list: Vec<Station> = Vec::new();
        for (genre, region) in [("Pop", Region::De), ("Jazz", Region::De), ("Klassik", Region::Fr), ("Rock", Region::It)] {
            for i in 0..20 {
                let id = format!("{}{i}", genre.to_lowercase());
                list.push(Station { name: id.clone(), id, region, genres: vec![genre.into()], ..Default::default() });
            }
        }
        list
    }

    fn wish(limit: usize) -> Wish {
        Wish { region: Some(Region::De), limit, ..Default::default() }
    }

    fn ids(list: Vec<&Station>) -> Vec<String> {
        list.into_iter().map(|s| s.id.clone()).collect()
    }

    #[test]
    fn day_parts() {
        let slots: Vec<_> = [4, 5, 9, 10, 16, 17, 21, 22].iter().map(|h| at(*h).slot).collect();
        assert_eq!(slots, [3, 0, 0, 1, 1, 2, 2, 3]);
        assert_eq!(Moment::new(DAY, 7, true).slot, 4);
    }

    #[test]
    fn without_learning_region_genre_and_rank_decide() {
        let l = catalog();
        let w = Wish { genres: vec!["Jazz".into()], ..wish(80) };
        let got = ids(Profile::default().suggest(&l, &w, at(8)));
        assert_eq!(got[..2], ["jazz0", "jazz1"]);
        assert_eq!(got[20], "pop0");
        assert_eq!(got[40], "klassik0");
        assert_eq!(got.len(), 80);
    }

    #[test]
    fn morning_listener_gets_the_morning_station_first() {
        let l = catalog();
        let mut p = Profile::default();
        for day in DAY - 10..DAY {
            p.listen(Kind::Station, "pop7", "", 40.0, Moment::new(day, 7, false));
            p.listen(Kind::Station, "jazz3", "", 40.0, Moment::new(day, 20, false));
        }
        // Beide stehen schon anderswo auf der Seite; als Gewohnheit kommen sie trotzdem zuerst.
        let w = Wish { hidden: ["pop7", "jazz3", "pop0"].map(String::from).into(), ..wish(14) };
        assert_eq!(ids(p.suggest(&l, &w, at(7)))[0], "pop7");
        assert_eq!(ids(p.suggest(&l, &w, at(20)))[0], "jazz3");
        assert!(!ids(p.suggest(&l, &w, at(7))).contains(&"jazz3".to_string()));
        assert!(!ids(p.suggest(&l, &w, at(7))).contains(&"pop0".to_string()));
        assert_eq!(p.habit(at(7)), Some("pop7"));
        assert_eq!(p.habit(at(2)), None);
    }

    #[test]
    fn jazz_fan_gets_more_jazz_even_from_a_pop_region() {
        let l = catalog();
        let mut p = Profile::default();
        for i in 0..4 {
            p.listen(Kind::Station, &format!("klassik{i}"), "", 300.0, at(20));
        }
        let got = ids(p.suggest(&l, &wish(10), at(20)));
        assert!(got.iter().filter(|s| s.starts_with("klassik")).count() >= 7, "{got:?}");
    }

    #[test]
    fn little_listening_changes_little() {
        let l = catalog();
        let mut p = Profile::default();
        p.listen(Kind::Station, "rock5", "", 3.0, at(8));
        assert_eq!(ids(p.suggest(&l, &wish(5), at(8)))[0], "pop0");
    }

    #[test]
    fn every_fifth_place_is_new_and_stays_for_the_day() {
        let l = catalog();
        let mut p = Profile::default();
        for i in 0..20 {
            p.listen(Kind::Station, &format!("pop{i}"), "", 60.0, at(8));
        }
        let got = ids(p.suggest(&l, &wish(14), at(8)));
        assert!(!got[4].starts_with("pop") && !got[9].starts_with("pop"), "{got:?}");
        assert_eq!(got.iter().filter(|s| s.starts_with("pop")).count(), 12);
        assert_eq!(got, ids(p.suggest(&l, &wish(14), at(8))));
        assert_eq!(got.iter().collect::<HashSet<_>>().len(), 14);
    }

    #[test]
    fn old_habits_fade() {
        let mut p = Profile::default();
        p.listen(Kind::Station, "a", "", 100.0, at(8));
        let later = |d| Moment::new(DAY + d, 8, false);
        assert!((p.stations["a"].at(later(30)) - 50.0).abs() < 0.1);
        assert!(p.stations["a"].at(later(180)) < 2.0);
        // Eine zurückgestellte Uhr lässt nichts wachsen.
        assert!((p.stations["a"].at(later(-90)) - 100.0).abs() < 0.1);
        p.listen(Kind::Station, "b", "", 5.0, later(400));
        assert!(!p.stations.contains_key("a"));
    }

    #[test]
    fn skipping_counts_only_when_repeated() {
        let l = catalog();
        let mut p = Profile::default();
        p.skip("pop0", DAY);
        p.skip("pop0", DAY);
        assert_eq!(ids(p.suggest(&l, &wish(3), at(8)))[0], "pop0");
        p.skip("pop0", DAY);
        assert!(!ids(p.suggest(&l, &wish(10), at(8))).contains(&"pop0".to_string()));
        // Wer ihn sonst lange hört, meint es nicht so.
        p.listen(Kind::Station, "pop0", "", 200.0, at(8));
        assert_eq!(ids(p.suggest(&l, &wish(3), at(8)))[0], "pop0");
    }

    #[test]
    fn less_hides_until_taken_back() {
        let l = catalog();
        let mut p = Profile::default();
        p.set_less(Kind::Station, "pop0", "", true, DAY);
        assert!(!ids(p.suggest(&l, &wish(80), at(8))).contains(&"pop0".to_string()));
        assert_eq!(p.less(Kind::Station), [("pop0".to_string(), String::new())]);
        p.set_less(Kind::Station, "pop0", "", false, DAY);
        assert!(p.is_empty());
        assert_eq!(ids(p.suggest(&l, &wish(3), at(8)))[0], "pop0");
    }

    #[test]
    fn podcast_listener() {
        let mut p = Profile::default();
        assert_eq!(p.podcast_share(at(18)), 0.0);
        p.listen(Kind::Show, "itunes:1", "Echo", 90.0, at(18));
        p.listen(Kind::Show, "itunes:2", "Zwei", 30.0, at(8));
        p.listen(Kind::Station, "pop0", "", 30.0, at(18));
        assert!((p.podcast_share(at(18)) - 0.75).abs() < 0.01);
        assert_eq!(p.shows(at(18))[0].1, "Echo");
        assert_eq!(p.shows(at(8))[0].1, "Zwei");
    }

    #[test]
    fn similar_shows_come_from_the_same_charts() {
        let chart = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let charts = [chart(&["n1", "n2", "n3"]), chart(&["s1", "s2", "s3"]), chart(&["k1", "k2"])];
        let mut p = Profile::default();
        p.listen(Kind::Show, "s3", "", 180.0, at(8));
        let got = p.similar(&charts, &chart(&["n2"]), 10, DAY);
        assert_eq!(got, ["s1", "s2", "n1", "n3"]);
        p.set_less(Kind::Show, "s1", "Eins", true, DAY);
        assert_eq!(p.similar(&charts, &chart(&["n2"]), 1, DAY), ["s2"]);
        assert!(Profile::default().similar(&charts, &[], 10, DAY).is_empty());
    }

    #[test]
    fn storage_holds_sums_only_and_survives() {
        let mut p = Profile::default();
        p.listen(Kind::Station, "a", "", 12.0, at(8));
        let json = p.to_json();
        assert!(!json.contains("name"));
        let back = Profile::from_json(&json).unwrap();
        assert_eq!(back.to_json(), json);
        assert!(Profile::from_json("kaputt").is_err());
        assert!(Profile::from_json("{}").unwrap().is_empty());
    }

    #[test]
    fn habits_for_display() {
        let l = catalog();
        let mut p = Profile::default();
        p.listen(Kind::Station, "pop1", "", 50.0, at(7));
        p.listen(Kind::Station, "jazz1", "", 50.0, Moment::new(DAY, 19, true));
        let got = p.habits(&l, DAY);
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].part, got[0].station.as_str(), got[0].genre.as_deref()), (0, "pop1", Some("Pop")));
        assert_eq!((got[1].part, got[1].station.as_str()), (2, "jazz1"));
    }
}
