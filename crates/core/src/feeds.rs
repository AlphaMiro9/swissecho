//! Liest Podcast-Feeds (RSS). Sie schreibt irgendwer im Netz: Nichts darin darf den Speicher füllen oder abstürzen.
use std::collections::HashSet;
use std::io::{BufReader, Read};

use encoding_rs::Encoding;
use encoding_rs_io::DecodeReaderBytesBuilder;
use jiff::Timestamp;
use quick_xml::escape::resolve_predefined_entity;
use quick_xml::events::{BytesStart, Event};
use quick_xml::{Reader, XmlVersion};

use crate::library::Show;

/// Mehr Folgen zeigt keine Seite.
pub const EPISODES: usize = 40;
/// Feeds sind bis zu einigen Megabyte gross; was weit darüber liegt, füllte nur den Speicher.
pub const FEED_BYTES: u64 = 20_000_000;
/// Längere Shownotes werden gekürzt.
const NOTES: usize = 20_000;
/// So viele Folgen lesen wir höchstens, wenn ein Feed mit der ältesten beginnt.
const RISING: usize = 5000;

/// Eine Folge. Zeiten in Millisekunden, 0 heisst unbekannt. Ohne Adresse schlägt man sie über die Kennung nach.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Episode {
    pub id: String,
    pub title: String,
    pub show: String,
    pub time: i64,
    pub duration: i64,
    pub url: String,
    pub image: String,
    pub notes: String,
    /// Dieselbe Folge zum Anschauen; meist leer.
    pub video: String,
}

impl Episode {
    /// Woran die App erkennt, ob sie schon einmal lief.
    pub fn key(&self) -> &str {
        if self.url.is_empty() { &self.id } else { &self.url }
    }
}

/// Zeitangabe aus Feed oder Schnittstelle in Millisekunden, 0 wenn unlesbar.
pub fn parse_time(text: &str) -> i64 {
    let text = text.trim();
    let iso = || text.parse::<Timestamp>().ok();
    let mail = || jiff::fmt::rfc2822::parse(text).ok().map(|time| time.timestamp());
    // laut.fm schreibt "2026-12-25 01:00:00 +0100".
    let spaced = || Timestamp::strptime("%Y-%m-%d %H:%M:%S %z", text).ok();
    iso().or_else(mail).or_else(spaced).map_or(0, |time| time.as_millisecond())
}

/// "1:02:03", "62:03" oder Sekunden, in Millisekunden.
pub fn parse_duration(text: &str) -> i64 {
    let parts: Option<Vec<i64>> =
        text.trim().split(':').map(|part| part.parse::<f64>().ok().filter(|n| (0.0..1e9).contains(n)).map(|n| n as i64)).collect();
    match parts {
        Some(parts) if parts.len() <= 3 => parts.iter().fold(0, |sum, n| sum * 60 + n) * 1000,
        _ => 0,
    }
}

/// Eine Folge, während sie gelesen wird.
#[derive(Default)]
struct Item {
    guid: String,
    title: String,
    time: String,
    duration: String,
    url: String,
    image: String,
    notes: String,
    video: String,
    /// Gerade geht es um eine zweite Fassung mit Bild.
    filmed: bool,
}

/// Liest Kopf und neuste Folgen. Sobald genug da ist, hört es auf und spart so Daten.
pub fn parse_feed(url: &str, input: impl Read, limit: usize) -> Result<(Show, Vec<Episode>), String> {
    let mut reader = Reader::from_reader(BufReader::new(decoded(input)?));
    // Viele Feeds sind nicht ganz sauber; lieber das Lesbare zeigen als nichts.
    reader.config_mut().check_end_names = false;
    reader.config_mut().allow_dangling_amp = true;
    reader.config_mut().allow_unmatched_ends = true;
    let mut show = Show { id: url.into(), ..Default::default() };
    let mut episodes: Vec<Episode> = Vec::new();
    let mut count = 0;
    let mut first = 0;
    let mut item: Option<Item> = None;
    let mut in_image = false;
    let mut text = String::new();
    let mut buffer = Vec::new();
    loop {
        // Manche Feeds beginnen mit der ältesten Folge; dann steht das Neuste ganz am Schluss.
        let rising = first > 0 && episodes.last().is_some_and(|e| first < e.time);
        if count >= limit && (!rising || count >= RISING) {
            break;
        }
        buffer.clear();
        match reader.read_event_into(&mut buffer).map_err(|e| e.to_string())? {
            Event::Eof => break,
            Event::Start(tag) => {
                text.clear();
                match tag.name().as_ref() {
                    "item" => item = Some(Item::default()),
                    "image" => in_image = true,
                    _ => attributes(&tag, &mut item, &mut show),
                }
            }
            Event::Empty(tag) => attributes(&tag, &mut item, &mut show),
            Event::Text(part) => text.push_str(&part),
            Event::CData(part) => text.push_str(&part),
            Event::GeneralRef(part) => {
                if let Ok(Some(letter)) = part.resolve_char_ref() {
                    text.push(letter);
                } else if let Some(known) = resolve_predefined_entity(&part) {
                    text.push_str(known);
                }
            }
            Event::End(tag) => {
                let content = std::mem::take(&mut text);
                let content = content.trim();
                match (tag.name().as_ref(), &mut item) {
                    ("image", _) => in_image = false,
                    ("item", _) => {
                        let Some(done) = item.take().filter(|i| i.url.starts_with("http")) else { continue };
                        // Nur das Neuste behalten, auch wenn der Feed mit dem Ältesten beginnt.
                        if episodes.len() >= 2 * limit {
                            episodes.sort_by_key(|e| e.time);
                            episodes.drain(..episodes.len() - limit);
                        }
                        let episode = done.finish(&show);
                        if count == 0 {
                            first = episode.time;
                        }
                        count += 1;
                        episodes.push(episode);
                    }
                    ("title", Some(i)) => i.title = content.into(),
                    ("pubDate", Some(i)) => i.time = content.into(),
                    ("itunes:duration", Some(i)) => i.duration = content.into(),
                    ("guid", Some(i)) => i.guid = content.into(),
                    // Von mehreren Beschreibungen zählt die ausführlichste.
                    ("description" | "content:encoded" | "itunes:summary", Some(i)) if content.len() > i.notes.len() => {
                        i.notes = content.chars().take(NOTES).collect();
                    }
                    (_, Some(_)) => {}
                    ("url", None) if in_image && show.image.is_empty() => show.image = content.into(),
                    (_, None) if in_image => {}
                    ("title", None) if show.title.is_empty() => show.title = content.into(),
                    ("description", None) if show.lead.is_empty() => show.lead = plain(content),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    for episode in &mut episodes {
        episode.show.clone_from(&show.title);
        if episode.image.is_empty() {
            episode.image.clone_from(&show.image);
        }
    }
    episodes.sort_by_key(|e| std::cmp::Reverse(e.time));
    episodes.truncate(limit);
    Ok((show, unique(episodes)))
}

/// Übersetzt nach UTF-8. Ein einzelnes falsches Zeichen wird ersetzt und verdirbt nicht den ganzen Feed.
fn decoded(mut input: impl Read) -> Result<impl Read, String> {
    let mut head = Vec::new();
    input.by_ref().take(256).read_to_end(&mut head).map_err(|e| e.to_string())?;
    let declaration = head.split(|b| *b == b'>').next().unwrap_or_default();
    let declaration = String::from_utf8_lossy(declaration);
    let label = declaration.split_once("encoding=").and_then(|(_, rest)| rest.split(['"', '\'']).nth(1));
    // UTF-16 verrät sich durch seine ersten zwei Bytes; steht es nur im Text, stimmt es nicht.
    let encoding = label.and_then(|l| Encoding::for_label(l.as_bytes())).filter(|e| e.is_ascii_compatible()).unwrap_or(encoding_rs::UTF_8);
    Ok(DecodeReaderBytesBuilder::new().encoding(Some(encoding)).bom_override(true).build(std::io::Cursor::new(head).chain(input)))
}

/// Bild und Tondatei stehen als Angabe im Element, nicht als Text darin.
fn attributes(tag: &BytesStart, item: &mut Option<Item>, show: &mut Show) {
    let value = |name: &str| {
        let found = tag.attributes().with_checks(false).flatten().find(|a| a.key.as_ref() == name)?;
        found.normalized_value(XmlVersion::Implicit1_0).ok().map(|v| v.trim().to_owned())
    };
    match (tag.name().as_ref(), item) {
        ("itunes:image", Some(item)) => item.image = value("href").unwrap_or_default(),
        ("itunes:image", None) => show.image = value("href").unwrap_or_default(),
        ("enclosure", Some(item)) => {
            item.url = value("url").unwrap_or_default();
            if item.video.is_empty() && value("type").is_some_and(|kind| kind.starts_with("video/")) {
                item.video = item.url.clone();
            }
        }
        ("podcast:alternateEnclosure", Some(item)) => {
            let kind = value("type").unwrap_or_default().to_lowercase();
            // Eine Liste kann auch nur Ton enthalten; erst die Höhe verrät ein Bild.
            item.filmed = kind.starts_with("video/") || kind.contains("mpegurl") && value("height").is_some();
        }
        ("podcast:source", Some(item)) if item.filmed && item.video.is_empty() => {
            item.video = value("uri").filter(|at| at.starts_with("https://")).unwrap_or_default();
        }
        _ => {}
    }
}

impl Item {
    fn finish(self, show: &Show) -> Episode {
        Episode {
            id: if self.guid.is_empty() { self.url.clone() } else { self.guid },
            title: self.title,
            show: String::new(),
            time: parse_time(&self.time),
            duration: parse_duration(&self.duration),
            url: self.url,
            image: if self.image.is_empty() { show.image.clone() } else { self.image },
            notes: self.notes,
            video: self.video,
        }
    }
}

/// Text ohne Auszeichnung.
fn plain(html: &str) -> String {
    let mut out = String::new();
    let mut rest = html;
    while let Some((before, tag)) = rest.split_once('<') {
        out.push_str(before);
        match tag.split_once('>') {
            Some((_, after)) => rest = after,
            None => {
                rest = "";
                out.push('<');
                out.push_str(tag);
            }
        }
    }
    out + rest
}

/// Manche Podcasts vergeben eine Kennung mehrfach; Listen vertragen das nicht. Dann zählt die Adresse.
pub(crate) fn unique(list: Vec<Episode>) -> Vec<Episode> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for mut episode in list {
        if !seen.insert(episode.id.clone()) {
            episode.id.clone_from(&episode.url);
            if !seen.insert(episode.id.clone()) {
                continue;
            }
        }
        out.push(episode);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::capped::Capped;

    fn read(xml: &str) -> (Show, Vec<Episode>) {
        parse_feed("https://e.org/f", xml.as_bytes(), EPISODES).unwrap()
    }

    #[test]
    fn a_video_is_found_only_where_there_is_a_picture() {
        let item = |inside: &str| format!("<item><title>A</title><enclosure url=\"https://e.org/1.mp3\"/>{inside}</item>");
        let other = |about: &str| item(&format!("<podcast:alternateEnclosure {about}><podcast:source uri=\"https://e.org/v\"/></podcast:alternateEnclosure>"));
        let video = |item: String| read(&format!("<rss><channel>{item}</channel></rss>")).1.remove(0).video;
        assert_eq!("https://e.org/v", video(other("type=\"application/x-mpegURL\" height=\"1080\"")));
        assert_eq!("https://e.org/v", video(other("type=\"video/mp4\"")));
        assert_eq!("", video(other("type=\"application/x-mpegURL\"")));
        assert_eq!("", video(other("type=\"audio/opus\"")));
        assert_eq!("", video(item("")));
        assert_eq!("https://e.org/1.mp4", video("<item><enclosure url=\"https://e.org/1.mp4\" type=\"video/mp4\"/></item>".into()));
    }

    /// Erzeugt den Feed erst beim Lesen und zählt, wie viel davon geholt wurde.
    struct Source<F> {
        next: usize,
        count: usize,
        part: Vec<u8>,
        read: u64,
        piece: F,
    }

    impl<F: Fn(usize) -> String> Source<F> {
        fn new(count: usize, piece: F) -> Self {
            Source { next: 0, count, part: b"<rss><channel><title>S</title>".to_vec(), read: 0, piece }
        }
    }

    impl<F: Fn(usize) -> String> Read for Source<F> {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            while self.part.is_empty() && self.next < self.count {
                self.part = (self.piece)(self.next).into_bytes();
                self.next += 1;
            }
            let n = out.len().min(self.part.len());
            out[..n].copy_from_slice(&self.part[..n]);
            self.part.drain(..n);
            self.read += n as u64;
            Ok(n)
        }
    }

    fn item(day: usize) -> String {
        let time = Timestamp::from_second(1_420_070_400 + day as i64 * 86_400).unwrap();
        format!("<item><title>{day}</title><pubDate>{time}</pubDate><enclosure url=\"https://e.org/{day}\"/></item>")
    }

    #[test]
    fn times_and_durations() {
        let expected = 1_766_617_200_000;
        for text in
            ["2025-12-25T00:00:00+01:00", "2025-12-25 00:00:00 +0100", "Thu, 25 Dec 2025 00:00:00 +0100", "Wed, 24 Dec 2025 23:00:00 GMT"]
        {
            assert_eq!(expected, parse_time(text), "{text}");
        }
        assert_eq!(0, parse_time("gestern"));
        for (text, time) in [("1:02:03", 3_723_000), ("90", 90_000), ("lang", 0), ("1:2:3:4", 0), ("-5", 0), ("1e300", 0)] {
            assert_eq!(time, parse_duration(text), "{text}");
        }
    }

    #[test]
    fn reads_a_podcast_feed() {
        let (show, episodes) = read(
            r#"<?xml version="1.0"?><rss xmlns:itunes="x"><channel><title>Morgenshow</title><description>&lt;b&gt;Das&lt;/b&gt; Beste</description>
            <image><url>https://e.org/k.jpg</url><title>Bild</title></image>
            <item><title>Alt</title><guid>1</guid><pubDate>Wed, 24 Dec 2025 23:00:00 GMT</pubDate><enclosure url="https://e.org/1.mp3?a=1&amp;b=2"/><itunes:duration>90</itunes:duration></item>
            <item><title>Ohne Ton</title></item>
            <item><title><![CDATA[Neu & frisch]]></title><pubDate>Thu, 25 Dec 2025 23:00:00 GMT</pubDate><enclosure url="https://e.org/2.mp3"/><itunes:image href="https://e.org/2.jpg"/></item>
            </channel></rss>"#,
        );
        assert_eq!(("Morgenshow", "Das Beste", "https://e.org/k.jpg"), (&*show.title, &*show.lead, &*show.image));
        let seen: Vec<_> = episodes.iter().map(|e| (&*e.title, &*e.image, &*e.show)).collect();
        assert_eq!(
            vec![("Neu & frisch", "https://e.org/2.jpg", "Morgenshow"), ("Alt", "https://e.org/k.jpg", "Morgenshow")],
            seen
        );
        assert_eq!((90_000, "https://e.org/1.mp3?a=1&b=2"), (episodes[1].duration, &*episodes[1].url));
    }

    #[test]
    fn longest_notes_win_and_umlauts_survive() {
        let (_, episodes) = read(
            "<rss><channel><item><title>B&#252;mpliz &amp; Co & mehr</title><description>Kurz</description><content:encoded><![CDATA[<p>Die ganze Geschichte</p>]]></content:encoded><itunes:summary>Mittel lang</itunes:summary><enclosure url='https://e.org/1.mp3'/></item></channel></rss>",
        );
        assert_eq!(("Bümpliz & Co & mehr", "<p>Die ganze Geschichte</p>"), (&*episodes[0].title, &*episodes[0].notes));
        let old = b"<?xml version=\"1.0\" encoding=\"ISO-8859-1\"?><rss><channel><title>Z\xFCri</title></channel></rss>";
        assert_eq!("Züri", parse_feed("x", &old[..], 8).unwrap().0.title);
        let wrong = b"<rss><channel><title>Z\xFCri</title></channel></rss>";
        assert_eq!("Z\u{fffd}ri", parse_feed("x", &wrong[..], 8).unwrap().0.title);
    }

    #[test]
    fn repeated_ids_become_unique() {
        let item = |guid: &str, file: &str| {
            format!("<item><title>{file}</title><guid>{guid}</guid><enclosure url=\"https://e.org/{file}\"/></item>")
        };
        let items = [item("gleich", "a"), item("gleich", "b"), item("gleich", "b"), item("eigen", "c")].concat();
        let (_, list) = read(&format!("<rss><channel>{items}</channel></rss>"));
        assert_eq!(vec!["a", "b", "c"], list.iter().map(|e| &*e.title).collect::<Vec<_>>());
    }

    #[test]
    fn newest_first_stops_early_and_oldest_first_reads_on() {
        let titles = |list: Vec<Episode>| list.into_iter().map(|e| e.title.parse::<usize>().unwrap()).collect::<Vec<_>>();
        let mut falling = Source::new(1500, |i| item(1500 - i));
        assert_eq!((1493..=1500).rev().collect::<Vec<_>>(), titles(parse_feed("x", &mut falling, 8).unwrap().1));
        assert!(falling.read < 100_000, "{}", falling.read);
        let rising = Source::new(1500, item);
        assert_eq!((1492..1500).rev().collect::<Vec<_>>(), titles(parse_feed("x", rising, 8).unwrap().1));
    }

    #[test]
    fn endless_feeds_are_cut_off() {
        let mut silent = Source::new(usize::MAX, |_| "<item><title>ohne Ton</title></item>".into());
        assert!(parse_feed("x", Capped::new(&mut silent, 1_000_000), 8).is_err());
        let mut text = Source::new(usize::MAX, |i| if i == 0 { "<item><description>x".into() } else { "x".repeat(1000) });
        assert!(parse_feed("x", Capped::new(&mut text, 1_000_000), 8).is_err());
        assert!(silent.read < 1_100_000 && text.read < 1_100_000);
    }

    #[test]
    fn broken_feeds_do_not_crash() {
        for xml in ["", "kein XML", "<rss><channel><item>", "</item></channel>", "<a <b", "<item><enclosure url=\"ftp://x\"/></item>", "&&&;<>"] {
            if let Ok((_, list)) = parse_feed("x", xml.as_bytes(), 8) {
                assert!(list.is_empty(), "{xml}");
            }
        }
    }
}
