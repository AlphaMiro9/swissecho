//! Baut den Senderkatalog aus radio-browser.info und der Kurationsdatei.
//!
//! swissecho-catalog <ausgabe.json> [--check] [--shipped <katalog der App>] [--dab <ordner>] [--report <datei>]
mod logos;
mod low;
mod signing;
mod sources;
mod trust;

use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::error::Error;
use swissecho_core::{search::fold, Catalog, Region, Station};

#[derive(Default, Deserialize)]
struct Curation {
    #[serde(default)]
    block: Vec<Block>,
    #[serde(default)]
    fix: Vec<Fix>,
    #[serde(default)]
    add: Vec<Station>,
    #[serde(default)]
    programme: Vec<Programme>,
    #[serde(default)]
    site: Vec<Site>,
    #[serde(default)]
    host: Vec<trust::Host>,
    /// Hörerzahlen pro Tag nach Sendername.
    #[serde(default)]
    listeners: HashMap<String, u32>,
}

/// Ort und Art aller Sender einer Website; füllt nur Lücken.
#[derive(Deserialize)]
struct Site {
    r#match: Vec<String>,
    region: Option<Region>,
    canton: Option<String>,
    #[serde(default)]
    genres: Vec<String>,
}

fn apply_sites(list: &mut [Station], sites: &[Site]) {
    for s in &mut *list {
        let hit = sites.iter().find(|x| {
            x.r#match.iter().any(|m| s.homepage.contains(m.as_str()) || s.url.contains(m.as_str()) || s.name == *m)
        });
        let Some(site) = hit else { continue };
        if s.region == Region::Other {
            s.region = site.region.unwrap_or_default();
        }
        if s.canton.is_empty() {
            s.canton = site.canton.clone().unwrap_or_default();
        }
        if s.genres.is_empty() {
            s.genres.clone_from(&site.genres);
        }
    }
    // Nebenprogramme sitzen dort, wo der Anbieter sitzt, sofern die Quelle nur einen Ort nennt.
    let mut places: HashMap<String, HashSet<(String, Region)>> = HashMap::new();
    for s in list.iter().filter(|s| !s.canton.is_empty()) {
        if let Some(p) = s.provider() {
            places.entry(p.into()).or_default().insert((s.canton.clone(), s.region));
        }
    }
    for s in list {
        let Some(found) = s.provider().and_then(|p| places.get(p)) else { continue };
        let cantons: HashSet<_> = found.iter().map(|f| &f.0).collect();
        let regions: HashSet<_> = found.iter().map(|f| f.1).filter(|r| *r != Region::Other).collect();
        if let (true, Some(canton)) = (s.canton.is_empty() && cantons.len() == 1, cantons.iter().next()) {
            s.canton.clone_from(canton);
        }
        if let (true, Some(region)) = (s.region == Region::Other && regions.len() == 1, regions.iter().next()) {
            s.region = *region;
        }
    }
}

/// Trägt die Hörerzahlen ein und nennt Namen, die im Katalog fehlen.
fn apply_listeners(list: &mut [Station], listeners: &HashMap<String, u32>) -> Vec<String> {
    for s in &mut *list {
        s.listeners = listeners.get(&s.name).copied().unwrap_or(0);
    }
    listeners.keys().filter(|n| !list.iter().any(|s| s.name == **n)).cloned().collect()
}

/// Sendungsdaten und Podcasts für alle Sender, deren Stream-Adresse einen der Texte enthält.
#[derive(Deserialize)]
struct Programme {
    url: Vec<String>,
    #[serde(default)]
    channel: String,
    #[serde(default)]
    feeds: Vec<String>,
}

fn apply_programmes(list: &mut [Station], programmes: &[Programme]) {
    for s in list {
        let hit = programmes.iter().find(|p| p.url.iter().any(|u| s.url.contains(u)));
        (s.channel, s.feeds) = hit.map(|p| (p.channel.clone(), p.feeds.clone())).unwrap_or_default();
    }
}

#[derive(Deserialize)]
struct Block {
    r#match: String,
}

#[derive(Deserialize)]
struct Fix {
    r#match: String,
    /// Nur bei genau diesem Namen statt bei jedem, der den Text enthält.
    #[serde(default)]
    exact: bool,
    name: Option<String>,
    region: Option<Region>,
    canton: Option<String>,
    genres: Option<Vec<String>>,
    url: Option<String>,
    homepage: Option<String>,
    /// Adresse eines von Hand geprüften Logos.
    icon: Option<String>,
}

/// Wendet die Korrekturen der Reihe nach an; spätere gewinnen.
fn apply_fixes(list: &mut [Station], fixes: &[Fix]) {
    for s in list {
        for f in fixes {
            let hit = if f.exact { s.name == f.r#match } else { s.name.contains(&f.r#match) };
            if !hit {
                continue;
            }
            if let Some(name) = &f.name {
                s.name.clone_from(name);
            }
            s.region = f.region.unwrap_or(s.region);
            if let Some(canton) = &f.canton {
                // Die Koordinaten der Quelle gehören dann nicht mehr dazu.
                s.canton.clone_from(canton);
                (s.lat, s.lon) = (None, None);
            }
            if let Some(genres) = &f.genres {
                s.genres.clone_from(genres);
            }
            if let Some(url) = &f.url {
                s.url.clone_from(url);
            }
            if let Some(icon) = &f.icon {
                s.favicon.clone_from(icon);
            }
            if let Some(homepage) = &f.homepage {
                s.homepage.clone_from(homepage);
            }
        }
    }
}

fn curate(mut list: Vec<Station>, c: &Curation) -> Vec<Station> {
    list.retain(|s| {
        !c.block.iter().any(|b| s.name.contains(&b.r#match) || s.url.contains(&b.r#match))
    });
    apply_fixes(&mut list, &c.fix);
    list.extend(c.add.iter().cloned());
    list
}

/// Adresse ohne Protokoll und Zählparameter; alle Fassungen eines SRG-Programms sind eine.
fn url_key(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |p| p.1);
    if let Some((_, path)) = rest.split_once("srg-ssr.ch/") {
        if let Some(name) = path.split('/').nth(1) {
            return format!("srg/{name}");
        }
    }
    let rest = match rest.split_once('?') {
        Some((path, query)) if !path.ends_with(".php") && !query.contains("id=") => path,
        _ => rest,
    };
    rest.trim_end_matches([';', '/']).trim_end_matches(".m3u").to_lowercase()
}

/// Name ohne Qualitätsangaben, damit "X 128k" und "X (AAC)" zusammenfallen.
fn clean_name(name: &str) -> String {
    let mut n = name.split(" | ").next().unwrap_or(name).trim().to_string();
    // Angehängte Klammern mit Qualitätsangaben entfernen: "X (AAC 192)".
    if let Some(start) = n.rfind(" (") {
        let inner = n[start..].to_lowercase();
        if inner.ends_with(')') && ["aac", "mp3", "kbps"].iter().any(|k| inner.contains(k)) {
            n.truncate(start);
        }
    }
    n
}

fn name_key(name: &str) -> String {
    let folded = fold(name);
    let short = folded.strip_prefix("radio ").filter(|r| ["srf", "rts", "rsi", "rtr"].iter().any(|p| r.starts_with(p)));
    short.unwrap_or(&folded)
        .split(' ')
        .filter(|w| {
            let number = w.trim_end_matches("kbps").trim_end_matches("kbit").trim_end_matches('k');
            !matches!(*w, "mp3" | "aac" | "hd" | "kbps" | "kbit")
                && !matches!(number, "64" | "96" | "128" | "192" | "256" | "320")
        })
        .collect::<Vec<_>>()
        .join("")
}

/// Studio-Streams mit weit über 320 kbit/s brauchen 15-mal so viele Daten und taugen nur als Ersatz.
fn quality(s: &Station) -> (bool, bool, u32, u32) {
    (s.bitrate <= 512, s.url.starts_with("https://"), s.bitrate.min(320), s.popularity)
}

/// Mehr Ersatzadressen brächten beim Zuhören nichts ausser Wartezeit.
const ALTERNATES: usize = 3;

/// Führt Einträge mit gleicher Adresse oder gleichem Namen zusammen.
/// `known` sind die Kennungen des letzten Katalogs. Sie bleiben beim Zusammenführen
/// erhalten, damit Favoriten eine Aktualisierung überstehen.
fn dedupe(mut list: Vec<Station>, known: &HashSet<String>) -> Vec<Station> {
    list.sort_by(|a, b| quality(b).cmp(&quality(a)).then_with(|| a.id.cmp(&b.id)));
    let mut out: Vec<Station> = Vec::new();
    let mut by_url = HashMap::new();
    let mut by_name = HashMap::new();
    for s in list {
        let (u, n) = (url_key(&s.url), name_key(&s.name));
        let found = by_url.get(&u).or_else(|| by_name.get(&n)).copied();
        let index = match found {
            Some(i) => {
                let kept: &mut Station = &mut out[i];
                kept.popularity += s.popularity;
                let mut other = s.id.clone();
                if !known.contains(&kept.id) && known.contains(&other) {
                    std::mem::swap(&mut kept.id, &mut other);
                }
                if other != kept.id && !kept.aliases.contains(&other) {
                    kept.aliases.push(other);
                }
                if s.url != kept.url && !kept.alternates.contains(&s.url) && kept.alternates.len() < ALTERNATES {
                    kept.alternates.push(s.url.clone());
                }
                if kept.canton.is_empty() {
                    kept.canton = s.canton;
                }
                if kept.lat.is_none() {
                    (kept.lat, kept.lon) = (s.lat, s.lon);
                }
                if kept.homepage.is_empty() {
                    kept.homepage = s.homepage;
                }
                if kept.favicon.is_empty() {
                    kept.favicon = s.favicon;
                }
                if kept.genres.is_empty() {
                    kept.genres = s.genres;
                }
                if kept.region == Region::Other {
                    kept.region = s.region;
                }
                i
            }
            None => {
                out.push(s);
                out.len() - 1
            }
        };
        by_url.insert(u, index);
        by_name.insert(n, index);
    }
    out
}

/// So viele Nächte darf ein bekannter Sender stumm sein, bevor er aus dem Katalog fällt.
const PATIENCE: u32 = 3;

/// Die Quelle ist offen: Ein gelöschtes Land oder ein neu angelegter Eintrag lässt Sender verschwinden, die weiter
/// senden. Bekanntes bleibt darum; ob es noch lebt, zeigt die Prüfung der Streams.
fn carry_over(list: &mut Vec<Station>, previous: &[Station], blocks: &[Block]) {
    for old in previous {
        if list.iter().any(|s| s.id == old.id || s.aliases.contains(&old.id)) {
            continue;
        }
        let (url, name) = (url_key(&old.url), name_key(&old.name));
        if let Some(same) = list.iter_mut().find(|s| url_key(&s.url) == url || name_key(&s.name) == name) {
            // Derselbe Sender unter neuer Kennung: Favoriten finden ihn über die alte.
            same.aliases.push(old.id.clone());
        } else if !blocks.iter().any(|b| old.name.contains(&b.r#match) || old.url.contains(&b.r#match)) {
            list.push(old.clone());
        }
    }
}

/// Ein stummer Sender, den die App schon kennt, bekommt noch ein paar Nächte.
fn forgive(silent: Vec<Station>, previous: &[Station]) -> Vec<Station> {
    let missed: HashMap<&str, u32> = previous.iter().map(|s| (s.id.as_str(), s.missed)).collect();
    silent
        .into_iter()
        .filter_map(|s| {
            let nights = missed.get(s.id.as_str())? + 1;
            (nights <= PATIENCE).then_some(Station { missed: nights, ..s })
        })
        .collect()
}

fn curation() -> Result<Curation, Box<dyn Error>> {
    // Pflicht: Ohne die Korrekturen entstünde unbemerkt ein schlechterer Katalog.
    let text = std::fs::read_to_string("curation.toml").map_err(|e| format!("curation.toml: {e}"))?;
    Ok(toml::from_str(&text)?)
}

/// Ergänzt nur die Icons eines fertigen Katalogs.
fn icons((path, dir): (&String, &String)) -> Result<(), Box<dyn Error>> {
    let mut catalog = Catalog::from_json(&std::fs::read_to_string(path)?)?;
    apply_fixes(&mut catalog.stations, &curation()?.fix);
    let count = logos::download(&mut catalog.stations, dir.as_ref())?;
    println!("Icons: {count} von {} Sendern", catalog.stations.len());
    std::fs::write(path, serde_json::to_string(&catalog)?)?;
    Ok(())
}

/// Ergänzt sparsame Streams, Sendungskanäle und Podcasts eines fertigen Katalogs.
fn enrich(path: &str) -> Result<(), Box<dyn Error>> {
    let mut catalog = Catalog::from_json(&std::fs::read_to_string(path)?)?;
    let curation = curation()?;
    apply_programmes(&mut catalog.stations, &curation.programme);
    let checked = catalog.stations.clone();
    let trust = trust::Trust::new(&checked, &[], &curation);
    low::find(&mut catalog.stations, &sources::radio_browser()?, |s, url| trust.accepts(s, url));
    let count = |f: fn(&Station) -> bool| catalog.stations.iter().filter(|s| f(s)).count();
    println!(
        "Sparsame Streams: {}, Sendungen: {}, Podcast-Feeds: {}",
        count(|s| !s.low.is_empty()), count(|s| !s.channel.is_empty()), count(|s| !s.feeds.is_empty()),
    );
    catalog.built = sources::today();
    std::fs::write(path, serde_json::to_string(&catalog)?)?;
    Ok(())
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let out = args.first().ok_or("Aufruf: swissecho-catalog <ausgabe.json> [--check] [--dab <ordner>] [--report <datei>]")?;
    match out.as_str() {
        "keygen" => return signing::keygen(args.get(1).ok_or("Aufruf: keygen <schlüsseldatei>")?),
        "icons" => return icons(args.get(1).zip(args.get(2)).ok_or("Aufruf: icons <katalog> <ordner>")?),
        "enrich" => return enrich(args.get(1).ok_or("Aufruf: enrich <katalog>")?),
        "sign" => return signing::sign(args.get(1).ok_or("Aufruf: sign <katalog>")?),
        _ => {}
    }
    let option = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1));

    let services = option("--dab").map(|dir| sources::dab_services(dir)).transpose()?;
    let mut raw = sources::radio_browser()?;
    if let Some(services) = &services {
        let extra = sources::supplement(&sources::dab_missing(services, &raw));
        println!("Über DAB+-Namen ergänzt: {}", extra.len());
        raw.extend(extra);
    }
    let curation = curation()?;
    let fetched = raw.len();
    let entries = raw.clone();
    let cleaned = raw.into_iter().map(|s| Station { name: clean_name(&s.name), ..s }).collect();
    let previous = match std::fs::read_to_string(out) {
        Ok(text) => Some(Catalog::from_json(&text)?),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
        Err(e) => return Err(e.into()),
    };
    let known: HashSet<String> = previous.iter().flat_map(|c| &c.stations).map(|s| s.id.clone()).collect();
    // Kennungen früherer Kataloge gehören weiter zum selben Sender.
    let old_aliases: HashMap<String, Vec<String>> =
        previous.iter().flat_map(|c| &c.stations).map(|s| (s.id.clone(), s.aliases.clone())).collect();
    let before = previous.as_ref().map_or(&[][..], |c| &c.stations);
    let mut stations = dedupe(curate(cleaned, &curation), &known);
    carry_over(&mut stations, before, &curation.block);
    // Auch der Katalog der App ist ein Gedächtnis, falls der letzte Lauf etwas verloren hat.
    let shipped = option("--shipped").map(|p| Ok::<_, Box<dyn Error>>(Catalog::from_json(&std::fs::read_to_string(p)?)?)).transpose()?;
    carry_over(&mut stations, shipped.as_ref().map_or(&[], |c| &c.stations), &curation.block);
    let trust = trust::Trust::new(shipped.as_ref().map_or(&[], |c| &c.stations), before, &curation);
    for line in trust.guard(&mut stations) {
        // So erscheint es in der Übersicht des Laufs auf GitHub.
        println!("::warning::Fremder Server, nicht übernommen (erlauben mit [[host]]): {line}");
    }
    // Nochmals, weil beim Zusammenführen Angaben von Dubletten nachrücken.
    apply_fixes(&mut stations, &curation.fix);
    apply_sites(&mut stations, &curation.site);
    for name in apply_listeners(&mut stations, &curation.listeners) {
        println!("Hörerzahl ohne Sender: {name}");
    }
    let unique = stations.len();
    let taken: HashSet<String> = stations.iter().map(|s| s.id.clone()).collect();
    for s in &mut stations {
        // Nur was die App schon einmal kannte, kann in Favoriten stehen.
        s.aliases.retain(|a| known.contains(a));
        s.aliases.extend(old_aliases.get(&s.id).into_iter().flatten().cloned());
        s.aliases.sort();
        s.aliases.dedup();
        s.aliases.retain(|a| !taken.contains(a));
    }
    let mut silent = Vec::new();
    if args.iter().any(|a| a == "--check") {
        for s in &mut stations {
            s.missed = 0;
        }
        (stations, silent) = sources::check(stations);
    }

    // Schutz vor kaputten Quelldaten: nie stillschweigend mehr als 10 % verlieren.
    if stations.len() * 10 < before.len() * 9 && !args.iter().any(|a| a == "--force") {
        return Err(format!("nur {} statt {} Sender, Abbruch (--force)", stations.len(), before.len()).into());
    }
    for s in &silent {
        println!("Stumm: {}", s.name);
    }
    stations.extend(forgive(silent, before));
    stations.sort_by(|a, b| b.popularity.cmp(&a.popularity).then_with(|| a.name.cmp(&b.name)));

    let summary = format!(
        "Quelle: {fetched} Einträge, nach Zusammenführen: {unique}, im Katalog: {}",
        stations.len()
    );
    println!("{summary}");
    if let Some(services) = &services {
        let missing = sources::dab_missing(services, &stations);
        let line = format!("DAB+: {} Schweizer Programme, davon {} ohne Namenstreffer im Katalog", services.len(), missing.len());
        println!("{line}");
        if let Some(path) = option("--report") {
            let list: String = missing.iter().map(|n| format!("- {n}\n")).collect();
            std::fs::write(path, format!("{summary}\n\n{line}\n{list}"))?;
        }
    }
    // Icons stecken in der App: Es gelten die Verweise ihres Katalogs, sonst die des letzten.
    let icons: HashMap<&str, &str> = before
        .iter()
        .chain(shipped.iter().flat_map(|c| &c.stations))
        .filter(|s| !s.logo.is_empty())
        .map(|s| (s.id.as_str(), s.logo.as_str()))
        .collect();
    for s in &mut stations {
        s.logo = icons.get(s.id.as_str()).unwrap_or(&"").to_string();
    }
    logos::family(&mut stations);
    if let Some(dir) = option("--logos") {
        let count = logos::download(&mut stations, dir.as_ref())?;
        println!("Icons: {count} von {} Sendern", stations.len());
    }
    apply_programmes(&mut stations, &curation.programme);
    low::find(&mut stations, &entries, |s, url| trust.accepts(s, url));
    let built = sources::today();
    let app = option("--app").cloned().unwrap_or_default();
    std::fs::write(out, serde_json::to_string(&Catalog { built, stations, app })?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(name: &str, url: &str, bitrate: u32) -> Station {
        Station { id: url.into(), name: name.into(), url: url.into(), bitrate, popularity: 1, ..Default::default() }
    }

    #[test]
    fn known_id_survives_a_better_duplicate() {
        let list = vec![st("Radio X", "http://alt", 64), st("Radio X", "http://neu", 320)];
        let out = dedupe(list, &HashSet::from(["http://alt".to_string()]));
        assert_eq!((out[0].id.as_str(), out[0].url.as_str()), ("http://alt", "http://neu"));
    }

    #[test]
    fn known_stations_survive_a_careless_source() {
        let block = [Block { r#match: "Gesperrt".into() }];
        let mut list = vec![st("Life Channel", "http://neu", 0)];
        let old = [st("Life  Channel", "http://alt", 0), st("Verschwunden", "http://weg", 0), st("Gesperrt", "http://g", 0)];
        carry_over(&mut list, &old, &block);
        assert_eq!(list.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(), ["Life Channel", "Verschwunden"]);
        assert_eq!(list[0].aliases, ["http://alt"]);
    }

    #[test]
    fn silence_is_forgiven_for_three_nights() {
        let mut known = st("X", "x", 0);
        for night in 1..=3 {
            let kept = forgive(vec![known.clone(), st("Neu", "neu", 0)], std::slice::from_ref(&known));
            assert_eq!(kept.iter().map(|s| s.missed).collect::<Vec<_>>(), [night]);
            known = kept[0].clone();
        }
        assert!(forgive(vec![known.clone()], &[known]).is_empty());
    }

    #[test]
    fn studio_stream_is_only_a_fallback() {
        let out = dedupe(vec![st("Radio X", "https://a.ch/x.ogg", 2000), st("Radio X", "http://a.ch/x.mp3", 192)], &HashSet::new());
        assert_eq!((out[0].url.as_str(), out[0].alternates[0].as_str()), ("http://a.ch/x.mp3", "https://a.ch/x.ogg"));
    }

    #[test]
    fn merges_same_url_and_same_name() {
        let out = dedupe(vec![
            st("Radio X 64k", "http://a.ch/x64", 64),
            st("Radio X (MP3)", "https://a.ch/x128", 128),
            st("Anderer Name", "http://a.ch/x128/", 0),
            st("Radio 1", "http://b.ch/1", 0),
            st("Radio 2", "http://b.ch/2", 0),
        ], &HashSet::new());
        assert_eq!(out.len(), 3);
        let x = out.iter().find(|s| s.name.contains('X')).unwrap();
        assert_eq!(x.url, "https://a.ch/x128");
        assert_eq!(x.popularity, 3);
    }

    #[test]
    fn duplicates_leave_a_fallback_and_their_id() {
        let list = vec![
            st("SRF 1", "https://stream.srg-ssr.ch/m/srf1/mp3_128", 128),
            st("Radio SRF Eins", "https://stream.srg-ssr.ch/srgssr/srf1/aac/192", 192),
            st("Radio SRF 2", "https://stream.srg-ssr.ch/m/srf2/mp3_128", 128),
        ];
        let out = dedupe(list, &HashSet::new());
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].alternates, ["https://stream.srg-ssr.ch/m/srf1/mp3_128"]);
        assert_eq!(out[0].aliases, ["https://stream.srg-ssr.ch/m/srf1/mp3_128"]);
        assert_eq!(url_key("https://a.ch/live?utm=1"), url_key("http://A.ch/live"));
        assert_ne!(url_key("https://a.ch/s?sid=1"), url_key("https://a.ch/s?sid=2"));
    }

    #[test]
    fn sites_fill_only_gaps_and_side_channels_follow() {
        let c: Curation = toml::from_str("listeners={'Haupt'=7,'Fehlt'=1}\n[[site]]\nmatch=['a.ch']\nregion='De'\ngenres=['Rock']").unwrap();
        let mut list = vec![st("Haupt", "u1", 0), st("Neben", "u2", 0)];
        for s in &mut list {
            s.homepage = "https://a.ch".into();
        }
        list[0].canton = "ZH".into();
        list[0].genres = vec!["Retro".into()];
        apply_sites(&mut list, &c.site);
        assert_eq!((list[1].canton.as_str(), list[1].region, list[0].genres[0].as_str()), ("ZH", Region::De, "Retro"));
        assert_eq!(list[1].genres, ["Rock"]);
        assert_eq!(apply_listeners(&mut list, &c.listeners), ["Fehlt"]);
        assert_eq!(list[0].listeners, 7);
    }

    #[test]
    fn strips_quality_suffixes_from_names() {
        assert_eq!(clean_name("Radio SRF 3 (AAC 192)"), "Radio SRF 3");
        assert_eq!(clean_name("RTR | 32k AAC+"), "RTR");
        assert_eq!(clean_name("Radio Top (Ostschweiz)"), "Radio Top (Ostschweiz)");
        assert_eq!(name_key("Radio SRF 1"), name_key("SRF 1"));
    }

    #[test]
    fn programmes_follow_the_stream_address() {
        let c: Curation = toml::from_str("[[programme]]\nurl=['/srf3/']\nchannel='srf:x'\nfeeds=['https://f']").unwrap();
        let mut list = vec![st("a", "https://s/srf3/aac", 0), st("b", "https://s/srf1/aac", 0)];
        apply_programmes(&mut list, &c.programme);
        assert_eq!((list[0].channel.as_str(), list[0].feeds.len(), list[1].channel.as_str()), ("srf:x", 1, ""));
    }

    #[test]
    fn curation_blocks_fixes_and_adds() {
        let c: Curation = toml::from_str(
            "[[block]]\nmatch='weg'\n[[fix]]\nmatch='RSI '\nregion='It'\n[[add]]\nid='n'\nname='Neu'\nurl='https://n'",
        )
        .unwrap();
        let out = curate(vec![st("weg", "u1", 0), st("RSI Rete", "u2", 0)], &c);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].region, Region::It);
        assert_eq!(out[1].name, "Neu");
    }
}
