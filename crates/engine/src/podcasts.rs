//! Holt Ranglisten, Podcasts, ihre Folgen und Bilder. Keine Anfrage enthält etwas über den Nutzer ausser seinen Suchworten.
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{Duration, Instant, SystemTime};

use swissecho_core::capped::Capped;
use swissecho_core::feeds::{EPISODES, Episode, FEED_BYTES, parse_feed};
use swissecho_core::library::Show;
use swissecho_core::podcasts::{self, CHART, Hit, Topic};
use swissecho_core::{Station, programme};
use ureq::Agent;
use url::Url;

use crate::store;
use crate::stream::{Response, header};

const TEXT: u64 = 5_000_000;
const PICTURE: u64 = 8_000_000;
/// So lange gilt eine Rangliste als frisch; danach dient sie nur noch, wenn das Netz fehlt.
const CHARTED: Duration = Duration::from_hours(6);
/// Wer eine Sendung öffnet, will Neues sehen; der Posteingang fragt alle auf einmal und darum seltener.
const FRESH: Duration = Duration::from_mins(15);
const CALM: Duration = Duration::from_hours(1);
/// So viele Folgen je Podcast holt der Posteingang.
const NEWEST: usize = 8;
/// So viele Anfragen laufen zugleich.
const CROWD: usize = 8;
const REDIRECTS: usize = 6;

type Episodes = (Show, Vec<Episode>);

struct Kept {
    time: Instant,
    limit: usize,
    list: Episodes,
}

pub struct Podcasts {
    agent: Agent,
    folder: PathBuf,
    /// Wo der Feed eines Podcasts aus dem Verzeichnis steht.
    feeds: Mutex<HashMap<String, String>>,
    lists: Mutex<HashMap<String, Kept>>,
}

fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|e| e.into_inner())
}

/// Erledigt vieles zugleich, aber nicht alles auf einmal, und behält die Reihenfolge.
fn together<T: Sync, R: Send>(list: &[T], job: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let mut out = Vec::with_capacity(list.len());
    for part in list.chunks(CROWD) {
        std::thread::scope(|scope| {
            let asked: Vec<_> = part.iter().map(|one| scope.spawn(|| job(one))).collect();
            out.extend(asked.into_iter().filter_map(|answer| answer.join().ok()));
        });
    }
    out
}

impl Podcasts {
    /// `folder` nimmt auf, was sich jederzeit neu holen lässt.
    pub fn new(folder: PathBuf) -> Self {
        let agent = Agent::config_builder()
            .user_agent(concat!("SwissEcho/", env!("CARGO_PKG_VERSION")))
            .max_redirects(0)
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into();
        Podcasts { agent, folder, feeds: Mutex::default(), lists: Mutex::default() }
    }

    fn open(&self, url: &str) -> Result<Response, String> {
        self.follow(url).map(|(_, r)| r)
    }

    /// Folgt Weiterleitungen selbst: Wer mit https beginnt, bleibt dabei, auch wenn der Server auf http zeigt.
    /// Nennt dazu die Adresse, an der die Antwort am Ende lag.
    fn follow(&self, url: &str) -> Result<(Url, Response), String> {
        let mut url = Url::parse(url).map_err(|e| e.to_string())?;
        for _ in 0..REDIRECTS {
            let response = self.agent.get(url.as_str()).call().map_err(|e| e.to_string())?;
            if !response.status().is_redirection() {
                return Ok((url, response));
            }
            let mut next = url.join(header(&response, "location")).map_err(|e| e.to_string())?;
            if url.scheme() == "https" && next.scheme() == "http" {
                next.set_scheme("https").map_err(|()| "Weiterleitung".to_owned())?;
            }
            url = next;
        }
        Err("zu viele Weiterleitungen".into())
    }

    fn get(&self, url: &str, limit: u64) -> Result<Vec<u8>, String> {
        let mut data = Vec::new();
        Capped::new(self.open(url)?.into_body().into_reader(), limit).read_to_end(&mut data).map_err(|e| e.to_string())?;
        Ok(data)
    }

    fn ask<T>(&self, url: &str, read: impl Fn(&str) -> Result<T, serde_json::Error>) -> Option<T> {
        let found = self.get(url, TEXT).and_then(|data| read(&String::from_utf8_lossy(&data)).map_err(|e| e.to_string()));
        found.inspect_err(|e| tracing::info!("{}: {e}", url.split('?').next().unwrap_or_default())).ok()
    }

    /// Merkt sich die Feeds, die schon in der Antwort stehen.
    fn known(&self, hits: Vec<Hit>) -> Vec<Show> {
        let mut feeds = locked(&self.feeds);
        hits.into_iter()
            .map(|hit| {
                if let Some(feed) = hit.feed {
                    feeds.insert(hit.show.id.clone(), feed);
                }
                hit.show
            })
            .collect()
    }

    /// Ein Thema des Verzeichnisses; ohne Netz die letzte Fassung. `now` in Millisekunden.
    pub fn topic(&self, topic: Topic, now: i64) -> Option<Vec<Show>> {
        let path = self.folder.join("themen").join(format!("{topic:?}.json").to_lowercase());
        let read = |data: &[u8]| topic.read(&String::from_utf8_lossy(data), now).ok().filter(|hits| !hits.is_empty());
        let old = || std::fs::read(&path).ok().and_then(|data| read(&data));
        let age = std::fs::metadata(&path).and_then(|m| m.modified()).ok().and_then(|time| SystemTime::now().duration_since(time).ok());
        let fresh = age.is_some_and(|age| age < CHARTED).then(old).flatten();
        let hits = fresh.or_else(|| {
            let new = self.get(&topic.address(), TEXT).inspect_err(|e| tracing::info!("{topic:?}: {e}")).ok();
            let hits = new.and_then(|data| {
                let hits = read(&data)?;
                if let Err(e) = store::write(&path, &data) {
                    tracing::warn!("{}: {e}", path.display());
                }
                Some(hits)
            });
            hits.or_else(old)
        });
        hits.map(|hits| self.known(hits))
    }

    pub fn search(&self, text: &str) -> Option<Vec<Show>> {
        self.ask(&podcasts::search(text), podcasts::results).map(|hits| self.known(hits))
    }

    fn feed(&self, id: &str) -> Option<String> {
        if !id.starts_with(CHART) {
            return id.starts_with("http").then(|| id.to_owned());
        }
        if let Some(feed) = locked(&self.feeds).get(id) {
            return Some(feed.clone());
        }
        self.known(self.ask(&podcasts::lookup(id)?, podcasts::results)?);
        locked(&self.feeds).get(id).cloned()
    }

    fn read(&self, show: &Show, limit: usize) -> Option<Episodes> {
        if let Some(address) = programme::episodes_address(&show.id, limit) {
            return Some((show.clone(), self.ask(&address, |json| programme::episodes(show, json))?));
        }
        let url = self.feed(&show.id)?;
        let feed = self.open(&url).and_then(|r| parse_feed(&url, Capped::new(r.into_body().into_reader(), FEED_BYTES), limit));
        let (found, mut episodes) = feed.inspect_err(|e| tracing::info!("{url}: {e}")).ok()?;
        // Was das Verzeichnis nannte, bleibt, sonst hiesse derselbe Podcast an zwei Orten verschieden.
        let or = |known: &str, new: String| if known.is_empty() { new } else { known.to_owned() };
        let show = Show { id: show.id.clone(), title: or(&show.title, found.title), lead: or(&found.lead, show.lead.clone()), image: or(&show.image, found.image) };
        for episode in &mut episodes {
            episode.show.clone_from(&show.title);
        }
        Some((show, episodes))
    }

    /// Die neusten Folgen, die jüngste zuerst.
    pub fn episodes(&self, show: &Show) -> Option<Episodes> {
        self.kept(show, EPISODES, FRESH)
    }

    fn kept(&self, show: &Show, limit: usize, age: Duration) -> Option<Episodes> {
        let good = |kept: &&Kept| kept.limit >= limit && kept.time.elapsed() < age;
        if let Some(kept) = locked(&self.lists).get(&show.id).filter(good) {
            return Some(kept.list.clone());
        }
        let list = self.read(show, limit)?;
        locked(&self.lists).insert(show.id.clone(), Kept { time: Instant::now(), limit, list: list.clone() });
        Some(list)
    }

    /// Neues aus allen abonnierten Podcasts; nichts, wenn keiner antwortet.
    pub fn inbox(&self, shows: &[Show]) -> Option<Vec<Episodes>> {
        let found: Vec<_> = together(shows, |show| self.kept(show, NEWEST, CALM)).into_iter().flatten().collect();
        (!found.is_empty()).then_some(found)
    }

    /// Was es von einem Sender zum Nachhören gibt.
    pub fn shows(&self, station: &Station) -> Option<Vec<Show>> {
        if let Some(address) = programme::shows_address(station) {
            return self.ask(&address, |json| programme::shows(station, json));
        }
        let feeds: Vec<_> = station.feeds.iter().map(|feed| Show { id: feed.clone(), ..Default::default() }).collect();
        self.inbox(&feeds).map(|found| found.into_iter().map(|(show, _)| show).collect())
    }

    /// Die Tondatei einer Folge der SRG, wenn die Liste sie nicht nennt.
    pub fn sound(&self, episode: &str) -> Option<String> {
        self.ask(&programme::sound_address(episode)?, programme::sound)?
    }

    /// Ein Bild, wie es der Server schickt.
    pub fn picture(&self, url: &str) -> Option<Vec<u8>> {
        self.get(url, PICTURE).inspect_err(|e| tracing::info!("Bild: {e}")).ok()
    }

    /// Die Liste eines Videos für das Videoprogramm des Computers. Eine Adresse im Netz öffnete dort nur der Browser.
    pub fn film(&self, url: &str) -> Result<String, String> {
        let (base, answer) = self.follow(url)?;
        let mut text = String::new();
        Capped::new(answer.into_body().into_reader(), TEXT).read_to_string(&mut text).map_err(|e| e.to_string())?;
        film_list(&base, &text).ok_or_else(|| "keine Videoliste".into())
    }
}

/// Macht eine Liste von ihrem Ort unabhängig. Die Stufe ohne Bild fällt weg, sonst beginnt mancher Player nur mit Ton.
fn film_list(base: &Url, text: &str) -> Option<String> {
    let full = |to: &str| base.join(to).map_or_else(|_| to.to_owned(), String::from);
    let pictured = text.contains("RESOLUTION=");
    let mut out = String::new();
    let mut skip = false;
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    if lines.next()?.trim_start_matches('\u{feff}') != "#EXTM3U" {
        return None;
    }
    out.push_str("#EXTM3U\n");
    for line in lines {
        if !line.starts_with('#') {
            if !std::mem::take(&mut skip) {
                out.push_str(&full(line));
                out.push('\n');
            }
            continue;
        }
        skip = pictured && line.starts_with("#EXT-X-STREAM-INF") && !line.contains("RESOLUTION=");
        if skip {
            continue;
        }
        match line.split_once("URI=\"").and_then(|(head, rest)| Some((head, rest.split_once('"')?))) {
            Some((head, (to, tail))) => out.push_str(&format!("{head}URI=\"{}\"{tail}", full(to))),
            None => out.push_str(line),
        }
        out.push('\n');
    }
    Some(out)
}

/// Behält nur die zuletzt benutzten Dateien eines Ordners.
pub fn tidy(folder: &Path, most: usize) {
    let mut files: Vec<_> = std::fs::read_dir(folder).into_iter().flatten().flatten().filter_map(|f| Some((f.metadata().ok()?.modified().ok()?, f.path()))).collect();
    files.sort();
    let old = files.len().saturating_sub(most);
    for (_, path) in &files[..old] {
        let _ = std::fs::remove_file(path);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::sync::Arc;

    /// Antwortet auf jeden Pfad, was `answer` sagt, und schreibt mit.
    fn server(answer: fn(&str, &str) -> String) -> (String, Arc<Mutex<Vec<String>>>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        let (log, own) = (Arc::new(Mutex::new(Vec::new())), base.clone());
        let asked = log.clone();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut lines = BufReader::new(stream.try_clone().unwrap()).lines();
                let path = lines.next().unwrap().unwrap().split(' ').nth(1).unwrap().to_owned();
                while lines.next().is_some_and(|l| l.is_ok_and(|l| !l.is_empty())) {}
                log.lock().unwrap().push(path.clone());
                let _ = stream.write_all(answer(&path, &own).as_bytes());
            }
        });
        (base, asked)
    }

    fn ok(body: &str) -> String {
        format!("HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len())
    }

    #[test]
    fn broken_feeds_hurt_nobody() {
        let (base, asked) = server(|path, base| match path {
            "/gut" => ok(r#"<rss><channel><title>Gut</title><item><title>Eins</title><enclosure url="https://a.ch/1.mp3"/></item></channel></rss>"#),
            "/leer" => ok(""),
            "/webseite" => ok("<!doctype html><html><body><p>Hier ist <b>nichts"),
            "/abgeschnitten" => "HTTP/1.1 200 OK\r\nContent-Length: 9999\r\n\r\n<rss><channel><item><tit".into(),
            "/muell" => ok("\u{0}\u{1}<<<>>>&&&]]>"),
            "/kreis" => format!("HTTP/1.1 302 Found\r\nLocation: {base}/kreis\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"),
            "/umweg" => "HTTP/1.1 301 Moved\r\nLocation: /gut\r\nConnection: close\r\nContent-Length: 0\r\n\r\n".into(),
            _ => "HTTP/1.1 404 Not Found\r\nConnection: close\r\nContent-Length: 0\r\n\r\n".into(),
        });
        let web = Podcasts::new(std::env::temp_dir());
        let show = |path: &str| Show { id: format!("{base}/{path}"), ..Default::default() };
        for path in ["leer", "webseite", "abgeschnitten", "muell", "kreis", "weg"] {
            let found = web.episodes(&show(path));
            assert!(found.is_none_or(|(_, list)| list.is_empty()), "{path}");
        }
        let (found, list) = web.episodes(&show("umweg")).unwrap();
        assert_eq!(("Gut", 1, "Gut"), (&*found.title, list.len(), &*list[0].show));
        assert_eq!(show("umweg").id, found.id, "Abos hängen an der Kennung");
        // Ein kaputter Podcast nimmt den anderen im Posteingang nichts weg, und Bekanntes wird nicht nochmals geholt.
        let before = asked.lock().unwrap().len();
        let all = web.inbox(&[show("kreis"), show("umweg"), show("weg")]).unwrap();
        assert!(all.iter().any(|(show, list)| show.title == "Gut" && list.len() == 1));
        assert!(!asked.lock().unwrap()[before..].contains(&"/umweg".to_owned()));
        assert!(web.inbox(&[show("weg")]).is_none());
        for wrong in ["", "itunes:x", "file:///etc/passwd", "http://"] {
            assert!(web.episodes(&Show { id: wrong.into(), ..Default::default() }).is_none(), "{wrong}");
        }
    }

    #[test]
    fn only_the_newest_files_stay() {
        let folder = std::env::temp_dir().join(format!("swissecho-bilder-{}", std::process::id()));
        for name in ["a", "b", "c"] {
            store::write(&folder.join(name), b"x").unwrap();
            std::thread::sleep(Duration::from_millis(20));
        }
        tidy(&folder, 2);
        assert!(!folder.join("a").exists() && folder.join("c").exists());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    #[ignore = "braucht Netz"]
    fn live_directory_answers() {
        let folder = std::env::temp_dir().join(format!("swissecho-themen-{}", std::process::id()));
        let web = Podcasts::new(folder.clone());
        let now = jiff::Timestamp::now().as_millisecond();
        for topic in Topic::ALL {
            println!("{topic:?}: {}", web.topic(topic, now).map_or(0, |list| list.len()));
        }
        let top = web.topic(Topic::Top, now).unwrap();
        println!("Bild: {} Bytes", web.picture(&top[0].image).unwrap().len());
        println!("Suche: {}", web.search("echo der zeit").unwrap().len());
        let stations: swissecho_core::Catalog = serde_json::from_str(include_str!("../../../android/app/src/main/assets/catalog.json")).unwrap();
        let mut all = top[..12].to_vec();
        for station in stations.stations.iter().filter(|s| programme::has_shows(s)) {
            let shows = web.shows(station);
            println!("{}: {:?} Sendungen", station.name, shows.as_ref().map(Vec::len));
            all.extend(shows.into_iter().flatten().take(1));
        }
        for show in all {
            let found = web.episodes(&show);
            let first = found.as_ref().and_then(|(_, list)| list.first());
            println!("{}: {:?} {:?}", show.title, found.as_ref().map(|(_, l)| l.len()), first.map(|e| (&e.title, &e.url, web.sound(&e.id).is_some())));
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_film_list_works_from_anywhere() {
        let list = "#EXTM3U\n\n#EXT-X-MEDIA:TYPE=AUDIO,URI=\"ton/a.m3u8\",NAME=\"x\"\n#EXT-X-STREAM-INF:BANDWIDTH=1\nton/a.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=9,RESOLUTION=1x1\n/hoch.m3u8\n";
        let base = Url::parse("https://e.org/film/liste.m3u8?x=1").unwrap();
        let wanted = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,URI=\"https://e.org/film/ton/a.m3u8\",NAME=\"x\"\n#EXT-X-STREAM-INF:BANDWIDTH=9,RESOLUTION=1x1\nhttps://e.org/hoch.m3u8\n";
        assert_eq!(Some(wanted.to_owned()), film_list(&base, list));
        assert_eq!(None, film_list(&base, "<html>Nicht gefunden</html>"));
    }

    /// Für den Blick von Hand: `ADRESSE=… ZIEL=….m3u8`.
    #[test]
    #[ignore = "braucht Netz"]
    fn film() {
        let list = Podcasts::new(std::env::temp_dir()).film(&std::env::var("ADRESSE").unwrap()).unwrap();
        std::fs::write(std::env::var("ZIEL").unwrap(), list).unwrap();
    }
}
