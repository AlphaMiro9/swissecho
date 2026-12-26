use serde::Deserialize;
use std::collections::BTreeSet;
use std::error::Error;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use swissecho_core::{search::fold, Region, Station};
use ureq::config::Config;
use ureq::http::Uri;
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{DefaultConnector, NextTimeout};
use ureq::Agent;
use std::net::IpAddr;

const USER_AGENT: &str = "SwissEcho-Catalog/0.1";
const HOSTS: [&str; 3] = ["all.api.radio-browser.info", "de1.api.radio-browser.info", "fi1.api.radio-browser.info"];

#[derive(Deserialize)]
struct Raw {
    stationuuid: String,
    name: String,
    url: String,
    #[serde(default)]
    url_resolved: String,
    #[serde(default)]
    homepage: String,
    #[serde(default)]
    favicon: String,
    #[serde(default)]
    tags: String,
    #[serde(default)]
    state: String,
    #[serde(default)]
    language: String,
    #[serde(default)]
    codec: String,
    #[serde(default)]
    bitrate: u32,
    #[serde(default)]
    hls: u8,
    geo_lat: Option<f64>,
    geo_long: Option<f64>,
    #[serde(default)]
    clickcount: u32,
    #[serde(default)]
    lastcheckok: u8,
    #[serde(default)]
    countrycode: String,
}

pub(crate) fn agent(seconds: u64) -> Agent {
    let config = Agent::config_builder().timeout_global(Some(Duration::from_secs(seconds))).user_agent(USER_AGENT).build();
    Agent::with_parts(config, DefaultConnector::default(), PublicOnly::default())
}

/// Die Adressen im Verzeichnis trägt irgendwer ein. Sie sollen nicht ins eigene Netz zeigen, auch nicht über einen
/// Namen oder eine Weiterleitung; geprüft wird darum erst, wohin wirklich verbunden wird.
#[derive(Debug, Default)]
struct PublicOnly(DefaultResolver);

impl Resolver for PublicOnly {
    fn resolve(&self, uri: &Uri, config: &Config, timeout: NextTimeout) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.0.resolve(uri, config, timeout)?;
        let mut kept = self.empty();
        found.iter().filter(|a| public(a.ip())).for_each(|a| kept.push(*a));
        if kept.is_empty() { Err(ureq::Error::HostNotFound) } else { Ok(kept) }
    }
}

fn public(ip: IpAddr) -> bool {
    match ip.to_canonical() {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            let shared = a == 100 && (64..128).contains(&b);
            !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || a == 0 || a >= 224 || shared)
        }
        IpAddr::V6(ip) => {
            let first = ip.segments()[0];
            let (local, link) = (first & 0xfe00 == 0xfc00, first & 0xffc0 == 0xfe80);
            !(ip.is_loopback() || ip.is_unspecified() || ip.is_multicast() || local || link)
        }
    }
}

fn query(path: &str) -> Result<Vec<Raw>, Box<dyn Error>> {
    let mut last: Box<dyn Error> = "kein Server erreichbar".into();
    for host in HOSTS {
        let url = format!("https://{host}/json/stations/{path}");
        match agent(60).get(&url).call().and_then(|mut r| r.body_mut().with_config().limit(20_000_000).read_to_string()) {
            Ok(text) => {
                let raw: Vec<Raw> = serde_json::from_str(&text)?;
                return Ok(raw.into_iter().filter(|r| r.lastcheckok == 1).collect());
            }
            Err(e) => last = e.into(),
        }
    }
    Err(last)
}

pub fn radio_browser() -> Result<Vec<Station>, Box<dyn Error>> {
    Ok(query("bycountrycodeexact/CH?hidebroken=true")?.into_iter().filter_map(convert).collect())
}

fn percent(text: &str) -> String {
    text.bytes()
        .map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") })
        .collect()
}

/// Sucht DAB+-Programme, die unter dem Land Schweiz fehlen, weltweit nach Namen.
/// Übernommen wird nur, was gleich heisst und zur Schweiz passt.
pub fn supplement(missing: &[String]) -> Vec<Station> {
    let queue = Arc::new(Mutex::new(missing.to_vec()));
    let found = Arc::new(Mutex::new(Vec::new()));
    let workers: Vec<_> = (0..4)
        .map(|_| {
            let (queue, found) = (queue.clone(), found.clone());
            std::thread::spawn(move || loop {
                let Some(name) = queue.lock().unwrap().pop() else { break };
                let words = fold(&name);
                let path = format!("search?name={}&hidebroken=true&order=clickcount&reverse=true&limit=30", percent(&words));
                let hits = query(&path).unwrap_or_default();
                let swiss = |r: &Raw| {
                    let host = r.homepage.split("://").nth(1).unwrap_or("").split(['/', ':']).next().unwrap_or("");
                    matches!(r.countrycode.as_str(), "" | "CH" | "LI") || host.ends_with(".ch")
                };
                if let Some(hit) = hits.into_iter().find(|r| dab_key(&r.name) == dab_key(&name) && swiss(r)) {
                    found.lock().unwrap().extend(convert(hit));
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
    let mut result = found.lock().unwrap();
    std::mem::take(&mut *result)
}

const CANTONS: [(&str, &str, Region); 26] = [
    ("ZH", "zurich", Region::De), ("BE", "bern", Region::De), ("LU", "luzern", Region::De),
    ("UR", "uri", Region::De), ("SZ", "schwyz", Region::De), ("OW", "obwalden", Region::De),
    ("NW", "nidwalden", Region::De), ("GL", "glarus", Region::De), ("ZG", "zug", Region::De),
    ("FR", "fribourg", Region::Fr), ("SO", "solothurn", Region::De), ("BS", "basel stadt", Region::De),
    ("BL", "basel landschaft", Region::De), ("SH", "schaffhausen", Region::De),
    ("AR", "appenzell ausserrhoden", Region::De), ("AI", "appenzell innerrhoden", Region::De),
    ("SG", "sankt gallen", Region::De), ("GR", "graubunden", Region::De), ("AG", "aargau", Region::De),
    ("TG", "thurgau", Region::De), ("TI", "ticino", Region::It), ("VD", "vaud", Region::Fr),
    ("VS", "valais", Region::Fr), ("NE", "neuchatel", Region::Fr), ("GE", "geneve", Region::Fr),
    ("JU", "jura", Region::Fr),
];

fn canton(state: &str) -> Option<(&'static str, Region)> {
    let s = fold(state);
    let s = match s.as_str() {
        "berne" => "bern",
        "geneva" | "genf" => "geneve",
        "basel" => "basel stadt",
        "st gallen" => "sankt gallen",
        "lucerne" => "luzern",
        "tessin" => "ticino",
        "wallis" => "valais",
        "waadt" => "vaud",
        "grisons" => "graubunden",
        other => other,
    };
    CANTONS.iter().find(|c| c.1 == s).map(|c| (c.0, c.2))
}

fn region(language: &str, canton_region: Option<Region>) -> Region {
    let l = language.to_lowercase();
    let found: Vec<Region> = [
        ("romansh", Region::Rm), ("rumantsch", Region::Rm), ("german", Region::De),
        ("french", Region::Fr), ("italian", Region::It),
    ]
    .iter()
    .filter(|(k, _)| l.contains(k))
    .map(|p| p.1)
    .collect();
    match found.as_slice() {
        [one] => *one,
        _ => canton_region.unwrap_or_default(),
    }
}

/// Hauptorte (Breite, Länge) für die Zuordnung über Koordinaten.
const CAPITALS: [(&str, f64, f64); 26] = [
    ("ZH", 47.38, 8.54), ("BE", 46.95, 7.45), ("LU", 47.05, 8.31), ("UR", 46.88, 8.64), ("SZ", 47.02, 8.65),
    ("OW", 46.90, 8.25), ("NW", 46.96, 8.37), ("GL", 47.04, 9.07), ("ZG", 47.17, 8.52), ("FR", 46.81, 7.16),
    ("SO", 47.21, 7.54), ("BS", 47.56, 7.59), ("BL", 47.48, 7.73), ("SH", 47.70, 8.63), ("AR", 47.39, 9.28),
    ("AI", 47.33, 9.41), ("SG", 47.42, 9.38), ("GR", 46.85, 9.53), ("AG", 47.39, 8.05), ("TG", 47.56, 8.90),
    ("TI", 46.19, 9.02), ("VD", 46.52, 6.63), ("VS", 46.23, 7.36), ("NE", 46.99, 6.93), ("GE", 46.20, 6.14),
    ("JU", 47.37, 7.34),
];

/// Kanton nur, wenn die Koordinaten nahe (rund 10 km) beim Hauptort liegen;
/// die Landesmitte und andere Platzhalter bleiben so ohne Kanton.
fn canton_near(lat: f64, lon: f64) -> Option<(&'static str, Region)> {
    let distance = |c: &(&str, f64, f64)| ((c.1 - lat) * 111.0).hypot((c.2 - lon) * 76.0);
    let nearest = CAPITALS.iter().min_by(|a, b| distance(a).total_cmp(&distance(b)))?;
    if distance(nearest) > 10.0 {
        return None;
    }
    CANTONS.iter().find(|c| c.0 == nearest.0).map(|c| (c.0, c.2))
}

/// Viele Einträge tragen den geografischen Mittelpunkt der Schweiz statt eines Orts.
fn is_placeholder(lat: f64, lon: f64) -> bool {
    (lat - 46.8182).abs() < 0.02 && (lon - 8.2275).abs() < 0.02
}

/// Sprachregion aus Schlagworten und Namen, wenn sonst nichts darauf hinweist.
fn region_hint(name: &str, tags: &[String]) -> Region {
    let hay = format!(" {} {} ", fold(name), tags.iter().map(|t| fold(t)).collect::<Vec<_>>().join(" "));
    let has = |words: &[&str]| words.iter().any(|w| hay.contains(&format!(" {w} ")));
    if has(&["rumantsch", "romansh", "raetoromanisch"]) {
        Region::Rm
    } else if has(&["romandie", "suisse", "francais", "french", "geneve", "lausanne", "vaud", "valais", "neuchatel", "fribourg", "jura", "chanson"]) {
        Region::Fr
    } else if has(&["ticino", "svizzera", "italiano", "italian", "lugano", "bellinzona", "locarno"]) {
        Region::It
    } else if has(&["schweiz", "schweizer", "deutsch", "german", "mundart", "schlager", "volksmusik", "zurich", "zuri", "bern", "basel", "luzern", "winterthur", "ostschweiz", "aargau"]) {
        Region::De
    } else {
        Region::Other
    }
}

/// Grobe Genres aus den freien Schlagworten.
pub fn genres(tags: &[String], name: &str) -> Vec<String> {
    const MAP: [(&str, &[&str]); 11] = [
        ("Pop & Hits", &["pop", "hits", "hitradio", "charts", "love classics", "ballads", "top 40", "contemporary"]),
        ("Rock", &["rock", "metal", "indie", "alternative", "punk", "thrash"]),
        ("Electronic", &["electro", "house", "techno", "dance", "trance", "edm", "club", "lounge", "chill", "ambient", "psy", "dubstep", "elektro", "electron", "deep "]),
        ("Hip-Hop & Soul", &["hip hop", "hiphop", "rap ", "rnb", "soul", "funk", "reggae"]),
        ("Jazz & Blues", &["jazz", "blues", "swing"]),
        ("Klassik", &["classic fm", "classical", "klassik", "classique", "opera"]),
        ("Volksmusik & Schlager", &["volksmusik", "schlager", "folk", "landler", "country"]),
        ("News & Kultur", &["news", "talk", "information", "culture", "kultur", "public radio", "community radio", "freies radio", "multikulti"]),
        ("Retro", &["70s", "80s", "90s", "60s", "oldies", "retro", "classic hits", "disco", "vintage", "80ies", "2000s", "y2k", "nostalg"]),
        ("Latin & World", &["latin", "salsa", "bachata", "brazil", "samba", "world music", "tamil", "balkan", "africa", "fiesta", "reggaeton", "farsi", "iran", "timba", "exitos", "musica"]),
        ("Glaube", &["christian", "gospel", "worship", "bibel", "bible", "katholi", "catholic", "chretien", "louange"]),
    ];
    let hay = format!(" {} {} ", tags.iter().map(|t| fold(t)).collect::<Vec<_>>().join(" "), fold(name));
    MAP.iter()
        .filter(|(_, keys)| keys.iter().any(|k| hay.contains(&format!(" {k}")) || (*k == "70s" || *k == "80s" || *k == "90s" || *k == "60s") && hay.contains(k)))
        .map(|(g, _)| g.to_string())
        .collect()
}

/// Adresse ohne Anhängsel, die nur verfolgen, woher jemand kam; andere Angaben braucht mancher Server.
fn untracked(url: &str) -> String {
    let Some((path, query)) = url.split_once('?') else { return url.into() };
    let kept: Vec<&str> = query.split('&').filter(|p| !p.starts_with("utm_") && !p.starts_with("fbclid=") && !p.starts_with("gclid=")).collect();
    if kept.is_empty() { path.into() } else { format!("{path}?{}", kept.join("&")) }
}

fn convert(r: Raw) -> Option<Station> {
    let url = untracked(if r.url_resolved.is_empty() { &r.url } else { &r.url_resolved });
    let name = r.name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || !url.starts_with("http") {
        return None;
    }
    let tags: Vec<String> = r.tags.split(',').map(str::trim).filter(|t| !t.is_empty()).map(String::from).collect();
    let place = canton(&r.state);
    let in_switzerland = |lat: f64, lon: f64| (45.7..47.9).contains(&lat) && (5.8..10.6).contains(&lon);
    let geo = r.geo_lat.zip(r.geo_long).filter(|g| in_switzerland(g.0, g.1) && !is_placeholder(g.0, g.1));
    let place = place.or_else(|| geo.and_then(|g| canton_near(g.0, g.1)));
    let mut language_region = region(&r.language, place.map(|p| p.1));
    if language_region == Region::Other {
        language_region = region_hint(&name, &tags);
    }
    Some(Station {
        id: r.stationuuid,
        genres: genres(&tags, &name),
        region: language_region,
        canton: place.map(|p| p.0.to_string()).unwrap_or_default(),
        name,
        url,
        homepage: untracked(&r.homepage),
        favicon: r.favicon,
        logo: String::new(),
        tags,
        codec: r.codec,
        bitrate: r.bitrate,
        hls: r.hls == 1,
        lat: geo.map(|g| g.0),
        lon: geo.map(|g| g.1),
        popularity: r.clickcount,
        ..Default::default()
    })
}

/// Beim ersten Fehlschlag nochmals fragen: Mancher Server ist nur gerade überlaufen, und sonst rückte grundlos eine
/// unverschlüsselte Adresse nach.
fn reachable(agent: &Agent, url: &str) -> bool {
    alive(agent, url) || {
        std::thread::sleep(Duration::from_secs(1));
        alive(agent, url)
    }
}

/// Antwortet die Adresse? Nur der Kopf der Antwort wird abgewartet.
pub(crate) fn alive(agent: &Agent, url: &str) -> bool {
    match agent.get(url).call() {
        Ok(_) => true,
        // Alte Shoutcast-Server antworten mit "ICY 200 OK": kein gültiges HTTP, aber abspielbar.
        Err(ureq::Error::Protocol(_)) => url.starts_with("http://"),
        Err(_) => false,
    }
}

/// Ein Durchgang: liefert erreichbare und nicht erreichbare Sender.
fn probe(list: Vec<Station>, threads: usize, seconds: u64) -> (Vec<Station>, Vec<Station>) {
    let queue = Arc::new(Mutex::new(list));
    let done = Arc::new(Mutex::new((Vec::new(), Vec::new())));
    let workers: Vec<_> = (0..threads)
        .map(|_| {
            let (queue, done) = (queue.clone(), done.clone());
            std::thread::spawn(move || {
                let agent = agent(seconds);
                loop {
                    let Some(mut s) = queue.lock().unwrap().pop() else { break };
                    let secure = s.url.strip_prefix("http://").map(|r| format!("https://{r}"));
                    s.alternates.retain(|u| reachable(&agent, u));
                    let ok = match secure {
                        Some(https) if reachable(&agent, &https) => {
                            s.url = https;
                            true
                        }
                        _ if reachable(&agent, &s.url) => true,
                        // Die Hauptadresse ist tot, eine andere Fassung läuft: diese rückt nach.
                        _ if !s.alternates.is_empty() => {
                            s.url = s.alternates.remove(0);
                            true
                        }
                        _ => false,
                    };
                    let mut done = done.lock().unwrap();
                    if ok { done.0.push(s) } else { done.1.push(s) }
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
    let mut result = done.lock().unwrap();
    std::mem::take(&mut *result)
}

/// Prüft alle Streams; nutzt HTTPS, wo der Server es anbietet. Fehlschläge
/// werden langsam wiederholt, weil manche Server viele Anfragen abweisen.
/// Liefert erreichbare und stumme Sender.
pub fn check(list: Vec<Station>) -> (Vec<Station>, Vec<Station>) {
    let (mut good, failed) = probe(list, 16, 12);
    let (again, silent) = probe(failed, 4, 20);
    good.extend(again);
    (good, silent)
}

fn dab_key(name: &str) -> String {
    fold(name.trim_end_matches('+'))
        .replace("ue", "u")
        .replace("oe", "o")
        .split(' ')
        .filter(|w| !matches!(*w, "radio" | "fm"))
        .collect::<Vec<_>>()
        .join("")
}

/// Schweizer Programme aus den DAB+-Listen (CSV von dab-swiss.ch).
pub fn dab_services(dir: &str) -> Result<BTreeSet<String>, Box<dyn Error>> {
    let mut services = BTreeSet::new();
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.extension().is_none_or(|e| e != "csv") {
            continue;
        }
        let text = String::from_utf8_lossy(&std::fs::read(path)?).into_owned();
        let mut lines = text.trim_start_matches('\u{feff}').lines();
        let header: Vec<&str> = lines.next().unwrap_or_default().split(';').collect();
        let column = |name: &str| header.iter().position(|h| *h == name);
        let (Some(name), Some(country)) = (column("Service Name"), column("Service Country")) else { continue };
        services.extend(
            lines
                .map(|l| l.split(';').collect::<Vec<_>>())
                .filter(|f| f.get(country) == Some(&"Switzerland"))
                .filter_map(|f| f.get(name).map(|n| n.trim().trim_end_matches('+').trim().to_string()))
                .filter(|n| !n.is_empty() && !n.ends_with("SPI")),
        );
    }
    Ok(services)
}

/// Bedeutungstragende Wörter eines Namens, ohne Füllwörter und Kantonskürzel.
fn dab_words(name: &str) -> Vec<String> {
    let all: Vec<String> = fold(name).split(' ').filter(|w| !w.is_empty()).map(String::from).collect();
    let filler = |w: &String| matches!(w.as_str(), "radio" | "fm" | "la" | "mein" | "ch" | "on" | "air");
    let canton = |w: &String| CANTONS.iter().any(|c| c.0.eq_ignore_ascii_case(w));
    let words: Vec<String> =
        all.iter().enumerate().filter(|(i, w)| !filler(w) && (*i == 0 || !canton(w))).map(|(_, w)| w.clone()).collect();
    if words.is_empty() { all } else { words }
}

/// Programme ohne passenden Sender. Regionalausgaben ("MAXXIMA AG") gelten als
/// gedeckt, wenn das Programm selbst da ist.
pub fn dab_missing(services: &BTreeSet<String>, stations: &[Station]) -> Vec<String> {
    let names: Vec<(String, Vec<String>)> = stations.iter().map(|s| (dab_key(&s.name), dab_words(&s.name))).collect();
    services
        .iter()
        .filter(|s| {
            let key = dab_key(s);
            let words = dab_words(s);
            !names.iter().any(|(n, w)| {
                *n == key
                    || (key.len() >= 4 && n.contains(&key))
                    || (n.len() >= 6 && key.starts_with(n.as_str()))
                    || w.starts_with(&words)
                    || (words.len() >= 2 && words.iter().all(|x| w.contains(x)))
                    || (w.concat().len() >= 4 && words.starts_with(w))
            })
        })
        .cloned()
        .collect()
}

/// Heutiges Datum (UTC) ohne zusätzliche Bibliothek.
pub fn today() -> String {
    let days = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() / 86400) as i64;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    format!("{:04}-{month:02}-{day:02}", yoe + era * 400 + i64::from(month <= 2))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rapperswil_is_not_rap() {
        assert!(genres(&[], "Radio Rapperswil").is_empty());
        assert_eq!(genres(&["rap".into()], "X"), ["Hip-Hop & Soul"]);
    }

    #[test]
    fn the_own_network_stays_out_of_reach() {
        for ip in ["127.0.0.1", "10.1.2.3", "192.168.1.1", "172.16.0.1", "169.254.169.254", "100.64.0.1", "0.0.0.0", "::1", "fd00::1", "fe80::1", "::ffff:127.0.0.1"] {
            assert!(!public(ip.parse().unwrap()), "{ip}");
        }
        for ip in ["1.1.1.1", "146.159.7.1", "2a00:1450::1"] {
            assert!(public(ip.parse().unwrap()), "{ip}");
        }
        // Ein laufender Server auf diesem Rechner ist trotzdem nicht erreichbar.
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = server.local_addr().unwrap().port();
        for host in ["127.0.0.1", "localhost"] {
            assert!(matches!(agent(2).get(format!("http://{host}:{port}/")).call(), Err(ureq::Error::HostNotFound)));
        }
    }

    #[test]
    fn tracking_leaves_the_address_but_needed_parts_stay() {
        assert_eq!(untracked("https://a.ch/128k?utm_source=x"), "https://a.ch/128k");
        assert_eq!(untracked("https://a.ch/s?sid=1&utm_source=x&b=2"), "https://a.ch/s?sid=1&b=2");
        assert_eq!(untracked("https://a.ch/s"), "https://a.ch/s");
    }

    #[test]
    fn region_comes_from_place_language_or_hints() {
        assert_eq!(canton_near(46.95, 7.45).map(|c| c.0), Some("BE"));
        assert!(canton_near(46.80, 8.22).is_none(), "Landesmitte ist kein Kanton");
        assert!(is_placeholder(46.8182, 8.2275));
        assert!(!is_placeholder(46.90, 8.25), "Sarnen ist ein echter Ort");
        assert_eq!(region("german,swiss german", None), Region::De);
        assert_eq!(region_hint("Radio Lausanne FM", &[]), Region::Fr);
        assert_eq!(region_hint("Deep House", &["house".into()]), Region::Other);
    }

    #[test]
    fn regional_dab_editions_count_as_covered() {
        let have = ["Maxxima", "WRS", "RTS La Première", "Radio X Basel", "Radio SRF 1", "Neo1"]
            .map(|n| Station { name: n.into(), ..Default::default() });
        let services = ["MAXXIMA AG", "WRS GE", "RTS Première", "Radio X", "SRF 1 AG SO", "neo1 MEIN RADIO", "GRRIF", "Radio Gwen"];
        let services = BTreeSet::from(services.map(String::from));
        assert_eq!(dab_missing(&services, &have), ["GRRIF", "Radio Gwen"]);
    }
}
