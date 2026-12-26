//! Lädt die Sender-Icons und bringt sie auf ein einheitliches, kleines Format.
use crate::sources::agent;
use image::{DynamicImage, ImageReader, Limits};
use std::collections::HashMap;
use std::error::Error;
use std::io::Cursor;
use std::path::Path;
use std::sync::{Arc, Mutex};
use swissecho_core::Station;
use ureq::Agent;

const SIZE: u32 = 256;

/// Ab dieser Kantenlänge ist ein Bild gut genug, um nicht weiterzusuchen.
const GOOD: u32 = 180;
/// Portale und Streaming-Anbieter: Ihr Seitenlogo gehört nicht dem Sender.
const PORTALS: [&str; 16] = [
    "laut.fm", "zeno.fm", "infomaniak", "facebook.com", "instagram.com", "youtube.com", "tunein.com", "radio.net",
    "streema.com", "onlineradiobox.com", "radio.garden", "barix.com", "radiojar.com", "icecast.org", "shoutcast.com",
    "radio-browser.info",
];

fn host(url: &str) -> &str {
    let rest = url.split_once("://").map_or("", |p| p.1);
    let host = rest.split(['/', '?', '#', ':']).next().unwrap_or("");
    host.strip_prefix("www.").unwrap_or(host)
}

/// Website des Senders, sofern sie wirklich ihm gehört.
fn site(url: &str) -> Option<&str> {
    let h = host(url);
    (url.starts_with("http") && h.contains('.') && !PORTALS.iter().any(|p| h.contains(p))).then_some(url)
}

/// Löst einen Verweis aus einer Seite zur vollen Adresse auf.
fn absolute(page: &str, link: &str) -> String {
    let link = link.trim().replace("&amp;", "&");
    if link.contains("://") || link.starts_with("data:") {
        return link;
    }
    let (scheme, rest) = page.split_once("://").unwrap_or(("https", page));
    let base = rest.split(['?', '#']).next().unwrap_or(rest);
    if let Some(other) = link.strip_prefix("//") {
        return format!("{scheme}://{other}");
    }
    if link.starts_with('/') {
        return format!("{scheme}://{}{link}", base.split('/').next().unwrap_or(base));
    }
    let folder = base.rfind('/').map_or(base, |i| &base[..i]);
    format!("{scheme}://{folder}/{link}")
}

fn attribute(tag: &str, name: &str) -> Option<String> {
    // Kleinschreibung nur für die Suche; `to_ascii_lowercase` lässt die Positionen gleich.
    let lower = tag.to_ascii_lowercase();
    let mut from = 0;
    loop {
        let at = from + lower[from..].find(name)?;
        from = at + name.len();
        let before = lower[..at].chars().next_back();
        let rest = tag[from..].trim_start();
        if !before.is_some_and(char::is_whitespace) || !rest.starts_with('=') {
            continue;
        }
        let value = rest[1..].trim_start();
        return match value.chars().next()? {
            q @ ('"' | '\'') => value[1..].split(q).next().map(String::from),
            _ => value.split([' ', '>']).next().map(String::from),
        };
    }
}

/// Icon-Verweise einer HTML-Seite, die besten zuerst.
fn links(page: &str, html: &str) -> Vec<String> {
    let mut found: Vec<(u32, String)> = Vec::new();
    for tag in html.split('<').skip(1).filter_map(|t| t.split('>').next()) {
        let kind = tag.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
        if kind == "link" {
            let rel = attribute(tag, "rel").unwrap_or_default().to_ascii_lowercase();
            let Some(link) = attribute(tag, "href").filter(|_| rel.contains("icon") && !rel.contains("mask")) else { continue };
            let size = attribute(tag, "sizes").and_then(|v| v.split(['x', 'X']).next()?.parse().ok());
            let rank = size.unwrap_or(if rel.contains("apple") { 180 } else { 32 });
            found.push((rank, absolute(page, &link)));
        } else if kind == "meta" {
            let name = attribute(tag, "property").or_else(|| attribute(tag, "name")).unwrap_or_default();
            if let Some(link) = attribute(tag, "content").filter(|_| name == "og:image") {
                found.push((40, absolute(page, &link)));
            }
        }
    }
    found.sort_by_key(|f| std::cmp::Reverse(f.0));
    found.dedup();
    found.into_iter().map(|f| f.1).take(8).collect()
}

/// Hier gibt es nie das Logo des Senders: cubeupload liefert auf fremden Seiten nur "Image not found", und das Icon
/// von wix.com zeigt den Website-Baukasten.
const USELESS: [&str; 2] = ["cubeupload.com", "wix.com/favicon"];

fn usable(url: &str) -> bool {
    url.starts_with("http") && !USELESS.iter().any(|u| url.contains(u))
}

/// Fremde Dateien: Grösse und Speicher begrenzen, nur echte Bilder annehmen.
fn fetch(agent: &Agent, url: &str) -> Option<DynamicImage> {
    if !usable(url) {
        return None;
    }
    let bytes = agent.get(url).call().ok()?.body_mut().with_config().limit(3_000_000).read_to_vec().ok()?;
    let mut reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(4096);
    limits.max_image_height = Some(4096);
    reader.limits(limits);
    let picture = reader.decode().ok()?;
    // Breite Banner taugen nicht als Icon.
    let (w, h) = (picture.width(), picture.height());
    (w.min(h) >= 32 && w.max(h) <= 3 * w.min(h)).then_some(picture)
}

fn json(agent: &Agent, url: &str) -> Option<serde_json::Value> {
    let text = agent.get(url).call().ok()?.body_mut().with_config().limit(1_000_000).read_to_string().ok()?;
    serde_json::from_str(&text).ok()
}

/// Senderprofil beim Anbieter, erkannt an der Stream-Adresse.
#[derive(Debug, PartialEq)]
enum Profile<'a> {
    Laut(&'a str),
    RadioKing(&'a str),
}

fn profile(stream: &str) -> Option<Profile<'_>> {
    let path = stream.split_once("://")?.1.split(['?', '#']).next()?;
    let mut parts = path.split('/').filter(|p| !p.is_empty());
    let host = parts.next()?;
    if host == "laut.fm" || host.ends_with(".laut.fm") {
        return parts.next().map(Profile::Laut);
    }
    (host == "listen.radioking.com" && parts.next()? == "radio").then(|| parts.next().map(Profile::RadioKing))?
}

fn profile_logo(agent: &Agent, stream: &str) -> Option<DynamicImage> {
    let link = match profile(stream)? {
        Profile::Laut(name) => {
            json(agent, &format!("https://api.laut.fm/station/{name}"))?["images"]["station_640x640"].as_str()?.to_string()
        }
        Profile::RadioKing(id) => {
            let data = json(agent, &format!("https://www.radioking.com/api/radio/{id}"))?;
            format!("https://www.radioking.com/api/track/cover/{}", data["data"]["idfile_logo"].as_str()?)
        }
    };
    fetch(agent, &link)
}

/// Website, die der Stream selbst nennt.
fn stream_site(agent: &Agent, url: &str) -> Option<String> {
    let answer = agent.get(url).call().ok()?;
    let mut link = answer.headers().get("icy-url")?.to_str().ok()?.trim().to_string();
    if !link.contains("://") {
        link = format!("https://{link}");
    }
    site(&link).map(String::from)
}

/// Bestes Bild aus allen Quellen eines Senders.
fn find(agent: &Agent, s: &Station) -> Option<DynamicImage> {
    let mut best: Option<DynamicImage> = None;
    let mut attempt = |url: &str| -> bool {
        if let Some(p) = fetch(agent, url) {
            if best.as_ref().is_none_or(|b| p.width().min(p.height()) > b.width().min(b.height())) {
                best = Some(p);
            }
        }
        best.as_ref().is_some_and(|b| b.width().min(b.height()) >= GOOD)
    };
    if s.favicon.starts_with("http") && attempt(&s.favicon) {
        return best;
    }
    if let Some(picture) = profile_logo(agent, &s.url) {
        return Some(picture);
    }
    let home = site(&s.homepage).map(String::from).or_else(|| stream_site(agent, &s.url));
    if let Some(page) = home {
        let html = agent
            .get(&page)
            .call()
            .ok()
            .and_then(|mut r| r.body_mut().with_config().limit(3_000_000).read_to_vec().ok())
            .map(|b| String::from_utf8_lossy(&b).into_owned())
            .unwrap_or_default();
        for link in links(&page, &html) {
            if attempt(&link) {
                return best;
            }
        }
        for path in ["/apple-touch-icon.png", "/favicon.ico"] {
            if attempt(&absolute(&page, path)) {
                return best;
            }
        }
    }
    best
}

fn store(picture: &DynamicImage, target: &Path) -> Option<()> {
    let small = if picture.width() > SIZE || picture.height() > SIZE { &picture.thumbnail(SIZE, SIZE) } else { picture };
    small.to_rgba8().save_with_format(target, image::ImageFormat::Png).ok()
}

fn safe_name(id: &str) -> bool {
    !id.is_empty() && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')
}

pub fn download(stations: &mut [Station], dir: &Path) -> Result<usize, Box<dyn Error>> {
    std::fs::create_dir_all(dir)?;
    let queue: Vec<(usize, Station)> = stations.iter().cloned().enumerate().filter(|p| safe_name(&p.1.id)).collect();
    let queue = Arc::new(Mutex::new(queue));
    let found = Arc::new(Mutex::new(Vec::new()));
    let workers: Vec<_> = (0..16)
        .map(|_| {
            let (queue, found, dir) = (queue.clone(), found.clone(), dir.to_path_buf());
            std::thread::spawn(move || {
                let agent = agent(10);
                loop {
                    let Some((index, station)) = queue.lock().unwrap().pop() else { break };
                    // Geprüfte Bilder bleiben; gleiche Zeichen teilen sich eine Datei.
                    if !station.logo.is_empty() && dir.join(&station.logo).exists() {
                        found.lock().unwrap().push((index, station.logo));
                        continue;
                    }
                    let file = format!("{}.png", station.id);
                    let target = dir.join(&file);
                    if target.exists() || find(&agent, &station).and_then(|p| store(&p, &target)).is_some() {
                        found.lock().unwrap().push((index, file));
                    }
                }
            })
        })
        .collect();
    for w in workers {
        let _ = w.join();
    }
    for (index, file) in found.lock().unwrap().iter() {
        stations[*index].logo.clone_from(file);
    }
    family(stations);
    Ok(stations.iter().filter(|s| !s.logo.is_empty()).count())
}

/// Spartenkanäle ohne eigenes Bild tragen das Logo ihres Hauses.
pub fn family(stations: &mut [Station]) {
    let mut family: HashMap<String, String> = HashMap::new();
    for s in stations.iter().filter(|s| !s.logo.is_empty()) {
        if let Some(page) = site(&s.homepage) {
            family.entry(host(page).to_string()).or_insert_with(|| s.logo.clone());
        }
    }
    for s in stations.iter_mut().filter(|s| s.logo.is_empty()) {
        if let Some(logo) = site(&s.homepage).and_then(|p| family.get(host(p))) {
            s.logo.clone_from(logo);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_largest_icon_first() {
        let html = r#"<html><LINK REL="icon" href=/klein.png><link rel="apple-touch-icon" sizes="180x180" href='img/gross.png?a=1&amp;b=2'>
            <link rel="stylesheet" href="x.css"><meta property="og:image" content="//cdn.ch/bild.jpg">"#;
        assert_eq!(
            links("https://radio.ch/de/start", html),
            ["https://radio.ch/de/img/gross.png?a=1&b=2", "https://cdn.ch/bild.jpg", "https://radio.ch/klein.png"]
        );
    }

    #[test]
    fn recognises_provider_profiles() {
        assert_eq!(profile("https://stream.laut.fm/4313"), Some(Profile::Laut("4313")));
        assert_eq!(profile("https://a.stream.laut.fm/a?x=1"), Some(Profile::Laut("a")));
        assert_eq!(profile("https://listen.radioking.com/radio/12/stream/3"), Some(Profile::RadioKing("12")));
        assert_eq!(profile("https://notlaut.fm/x"), None);
    }

    #[test]
    fn foreign_brands_are_no_station_logo() {
        assert!(!usable("https://www.wix.com/favicon.ico"));
        assert!(usable("https://static.wixstatic.com/media/logo.png"));
    }

    #[test]
    fn portals_are_not_the_stations_own_site() {
        assert!(site("https://www.radiox.ch/").is_some());
        assert!(site("https://laut.fm/irgendwas").is_none());
        assert!(site("radiox").is_none());
        assert_eq!(absolute("https://radiox.ch", "logo.png"), "https://radiox.ch/logo.png");
    }
}
