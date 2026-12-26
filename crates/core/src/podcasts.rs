//! Podcast-Verzeichnis: Themen, Ranglisten und Suche. Angefragt wird nur das Thema, nie etwas über den Nutzer. Geholt wird anderswo.
use crate::feeds::{parse_time, Episode};
use crate::library::Show;
use serde::Deserialize;
use serde_json::Value;

/// Kennzeichnet Podcasts, deren Feed erst nachgeschlagen werden muss.
pub const CHART: &str = "itunes:";
const APPLE: &str = "https://itunes.apple.com";
const COUNT: usize = 50;
const DAY: i64 = 86_400_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Topic {
    Top,
    News,
    Sport,
    Comedy,
    Crime,
    Society,
    Science,
    History,
    Business,
    Bitcoin,
    Independent,
    Health,
    Music,
    Kids,
    Tech,
}

/// Feste Auswahl für «Unabhängig», dieselbe wie auf Android; ein Test vergleicht beide.
const PICKS: [u32; 23] = [
    1623077169, // {ungeskriptet}
    1740623521, // Jasmin Kosubek
    1728649446, // AUF1
    1611023702, // Daniele Ganser
    1622583996, // Weltwoche Daily
    860471185,  // Jung & Naiv
    1508590245, // Punkt.Preradovic
    1521017219, // De Weck: Im Gespräch (Republik)
    1092957894, // Lage der Nation
    605750505,  // NachDenkSeiten
    1168045239, // Hotel Matze
    1612024603, // Kontrafunk: Die Sonntagsrunde
    476856034,  // Logbuch:Netzpolitik
    1613537516, // Republik «Vorgelesen»
    1683129613, // Tsüri Stadtgespräch
    1582444562, // apolut: Standpunkte
    1658994001, // Kontrafunk aktuell
    1473344115, // Tichys Einblick
    1674370696, // Unipolar-Multipolar
    1588534030, // Nacktes Niveau
    847357386,  // Radio München
    1562192693, // Bern einfach
    1564872377, // Schweizer Monat
];

impl Topic {
    pub const ALL: [Topic; 15] = [
        Topic::Top, Topic::News, Topic::Sport, Topic::Comedy, Topic::Crime, Topic::Society, Topic::Science, Topic::History,
        Topic::Business, Topic::Bitcoin, Topic::Independent, Topic::Health, Topic::Music, Topic::Kids, Topic::Tech,
    ];

    /// Nummer des Themas bei Apple; Themen ohne eigene Rangliste haben keine.
    fn genre(self) -> Option<u32> {
        Some(match self {
            Topic::Top => 0,
            Topic::News => 1489,
            Topic::Sport => 1545,
            Topic::Comedy => 1303,
            Topic::Crime => 1488,
            Topic::Society => 1324,
            Topic::Science => 1533,
            Topic::History => 1487,
            Topic::Business => 1321,
            Topic::Health => 1512,
            Topic::Music => 1310,
            Topic::Kids => 1305,
            Topic::Tech => 1318,
            Topic::Bitcoin | Topic::Independent => return None,
        })
    }

    /// Ob die Reihenfolge eine Rangliste ist.
    pub fn ranked(self) -> bool {
        self.genre().is_some()
    }

    pub fn address(self) -> String {
        match (self, self.genre()) {
            (_, Some(0)) => format!("{APPLE}/ch/rss/toppodcasts/limit={COUNT}/json"),
            (_, Some(genre)) => format!("{APPLE}/ch/rss/toppodcasts/limit={COUNT}/genre={genre}/json"),
            (Topic::Independent, None) => format!("{APPLE}/lookup?country=ch&id={}", PICKS.map(|id| id.to_string()).join(",")),
            (_, None) => search("bitcoin"),
        }
    }

    /// Liest die Antwort von [`Topic::address`]; dazu kommen die Feeds, die schon darin stehen.
    pub fn read(self, json: &str, now: i64) -> Result<Vec<Hit>, serde_json::Error> {
        if self.ranked() {
            return chart(json);
        }
        // Eingeschlafene Podcasts, deren letzte Folge über ein halbes Jahr zurückliegt, fallen weg.
        let mut hits = results(json)?;
        hits.retain(|hit| hit.time > now - 180 * DAY);
        Ok(hits)
    }
}

/// Ein Podcast aus dem Verzeichnis, mit seinem Feed, sofern es ihn nennt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hit {
    pub show: Show,
    pub feed: Option<String>,
    /// Letzte Folge in Millisekunden, 0 wenn unbekannt.
    time: i64,
}

fn encoded(text: &str) -> String {
    text.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect()
}

/// Adresse für die Suche nach einem Text.
pub fn search(text: &str) -> String {
    format!("{APPLE}/search?media=podcast&country=ch&limit={COUNT}&term={}", encoded(text.trim()))
}

/// Wo der Feed eines Eintrags der Rangliste steht; nichts, wenn die Kennung keine von dort ist.
pub fn lookup(id: &str) -> Option<String> {
    let number = id.strip_prefix(CHART).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))?;
    Some(format!("{APPLE}/lookup?country=ch&id={number}"))
}

/// Liest die Antwort von [`search`] und [`lookup`].
pub fn results(json: &str) -> Result<Vec<Hit>, serde_json::Error> {
    #[derive(Deserialize)]
    struct Answer {
        results: Vec<Value>,
    }
    let answer: Answer = serde_json::from_str(json)?;
    let text = |value: &Value, key: &str| value[key].as_str().unwrap_or_default().to_owned();
    let hits = answer.results.iter().filter_map(|r| {
        let feed = text(r, "feedUrl");
        let show = Show { id: format!("{CHART}{}", r["collectionId"].as_u64()?), title: text(r, "collectionName"), lead: text(r, "artistName"), image: sized(&text(r, "artworkUrl600")) };
        feed.starts_with("http").then(|| Hit { show, feed: Some(feed), time: parse_time(&text(r, "releaseDate")) })
    });
    Ok(hits.collect())
}

fn chart(json: &str) -> Result<Vec<Hit>, serde_json::Error> {
    let json: Value = serde_json::from_str(json)?;
    let hits = json["feed"]["entry"].as_array().into_iter().flatten().filter_map(|e| {
        let label = |key: &str| e[key]["label"].as_str().unwrap_or_default().to_owned();
        let id = e["id"]["attributes"]["im:id"].as_str().filter(|id| !id.is_empty())?;
        let image = e["im:image"].as_array().and_then(|list| list.last()?["label"].as_str()).unwrap_or_default();
        Some(Hit { show: Show { id: format!("{CHART}{id}"), title: label("im:name"), lead: label("im:artist"), image: sized(image) }, feed: None, time: 0 })
    });
    Ok(hits.collect())
}

/// Das Verzeichnis liefert jede Bildgrösse; die Angabe «170x170bb.png» am Schluss wird durch eine scharfe ersetzt.
fn sized(image: &str) -> String {
    match image.rsplit_once('/') {
        Some((base, size)) if size.starts_with(|c: char| c.is_ascii_digit()) && size.contains("bb") => format!("{base}/600x600bb.jpg"),
        _ => image.into(),
    }
}

/// Folgen der letzten `days` Tage aus allen Podcasts, die neuste zuerst.
pub fn inbox(shows: Vec<(Show, Vec<Episode>)>, days: i64, now: i64) -> Vec<(Show, Episode)> {
    let mut seen = std::collections::HashSet::new();
    let all = shows.into_iter().flat_map(|(show, list)| list.into_iter().map(move |e| (show.clone(), e)));
    let mut list: Vec<_> = all.filter(|(_, e)| e.time > now - days * DAY && seen.insert(e.key().to_owned())).collect();
    list.sort_by_key(|(_, e)| std::cmp::Reverse(e.time));
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics_match_the_android_app() {
        let kotlin = include_str!("../../../android/app/src/main/java/ch/swissecho/Podcasts.kt");
        let list = kotlin.split("picks = listOf(").nth(1).unwrap().split("),").next().unwrap();
        let picks: Vec<u32> = list.lines().filter_map(|line| line.trim().split(',').next()?.parse().ok()).collect();
        assert_eq!(PICKS.to_vec(), picks);
        for topic in Topic::ALL {
            let name = format!("{topic:?}").to_uppercase();
            let genre = topic.genre().map_or(String::new(), |g| format!("{g},"));
            assert!(kotlin.contains(&format!("    {name}({genre}")), "{name}");
        }
        // Bitcoin steht nie zuoberst.
        assert!(Topic::ALL.iter().position(|t| *t == Topic::Bitcoin).unwrap() > 5);
    }

    #[test]
    fn reads_charts_and_search_results() {
        let chart = r#"{"feed":{"entry":[
            {"id":{"attributes":{"im:id":"12"}},"im:name":{"label":"Echo"},"im:artist":{"label":"SRF"},"im:image":[{"label":"https://a/55x55bb.png"},{"label":"https://a/x.jpg/170x170bb.png"}]},
            {"im:name":{"label":"ohne Nummer"}}]}}"#;
        let hits = Topic::News.read(chart, 0).unwrap();
        assert_eq!(1, hits.len());
        assert_eq!(("itunes:12", "SRF", "https://a/x.jpg/600x600bb.jpg"), (&*hits[0].show.id, &*hits[0].show.lead, &*hits[0].show.image));
        assert!(Topic::News.read(r#"{"feed":{}}"#, 0).unwrap().is_empty());
        let found = r#"{"results":[
            {"collectionId":1,"collectionName":"A","artistName":"B","feedUrl":"https://a/f","releaseDate":"2026-12-01T00:00:00Z"},
            {"collectionId":2,"collectionName":"Alt","feedUrl":"https://b/f","releaseDate":"2020-12-01T00:00:00Z"},
            {"collectionId":3,"collectionName":"Ohne Feed"}]}"#;
        assert_eq!(2, results(found).unwrap().len());
        let now = parse_time("2026-12-26T00:00:00Z");
        assert_eq!(vec![Some("https://a/f")], Topic::Bitcoin.read(found, now).unwrap().iter().map(|h| h.feed.as_deref()).collect::<Vec<_>>());
        assert!(Topic::Top.read("<html>", 0).is_err() && results("{}").is_err());
    }

    #[test]
    fn addresses_hold_only_what_they_should() {
        assert!(search(" züri & co ").ends_with("&term=z%C3%BCri%20%26%20co"));
        assert!(lookup("itunes:123").unwrap().ends_with("&id=123"));
        for wrong in ["itunes:", "itunes:1&x=2", "https://a/f"] {
            assert_eq!(None, lookup(wrong));
        }
    }

    #[test]
    fn the_inbox_holds_each_new_episode_once() {
        let episode = |url: &str, day: i64| Episode { url: url.into(), time: day * DAY, ..Default::default() };
        let show = |id: &str| Show { id: id.into(), ..Default::default() };
        let list = inbox(vec![(show("a"), vec![episode("1", 99), episode("2", 10)]), (show("b"), vec![episode("1", 99), episode("3", 100)])], 30, 100 * DAY);
        assert_eq!(vec!["3", "1"], list.iter().map(|(_, e)| &*e.url).collect::<Vec<_>>());
    }
}
