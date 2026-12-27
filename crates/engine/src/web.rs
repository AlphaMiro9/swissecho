//! Fragt nach, was sich ändert: Rangliste, laufende Sendung, Titel und neue Senderlisten. Keine Anfrage enthält etwas über den Nutzer.
use std::io::Read;
use std::path::Path;
use std::time::Duration;

use jiff::Timestamp;
use swissecho_core::capped::Capped;
use swissecho_core::programme::{self, Airing};
use swissecho_core::release::{self, Package};
use swissecho_core::{Catalog, Station, charts, update};
use ureq::Agent;

use crate::store;

const HOSTS: [&str; 3] = ["all.api.radio-browser.info", "de1.api.radio-browser.info", "fi1.api.radio-browser.info"];
const QUERY: &str = "/json/stations/bycountrycodeexact/CH?order=clickcount&reverse=true&hidebroken=true&limit=120";
/// Dieselbe Quelle und derselbe öffentliche Schlüssel wie in der Android-App.
const PROPERTIES: &str = include_str!("../../../android/gradle.properties");
const TEXT: u64 = 5_000_000;
/// So lange darf das Laden einer neuen Version höchstens dauern.
const PATIENCE: Duration = Duration::from_secs(20 * 60);

#[derive(Clone)]
pub struct Web {
    agent: Agent,
}

impl Default for Web {
    fn default() -> Self {
        let agent = Agent::config_builder()
            .user_agent(concat!("SwissEcho/", env!("CARGO_PKG_VERSION")))
            .https_only(true)
            .timeout_connect(Some(Duration::from_secs(8)))
            .timeout_global(Some(Duration::from_secs(30)))
            .build()
            .into();
        Web { agent }
    }
}

fn property(name: &str) -> &'static str {
    PROPERTIES.lines().find_map(|line| line.strip_prefix(name)?.strip_prefix('=')).unwrap_or_default().trim()
}

impl Web {
    fn get(&self, url: &str, limit: u64) -> Result<Vec<u8>, String> {
        let response = self.agent.get(url).call().map_err(|e| e.to_string())?;
        let mut data = Vec::new();
        Capped::new(response.into_body().into_reader(), limit).read_to_end(&mut data).map_err(|e| e.to_string())?;
        Ok(data)
    }

    fn text(&self, url: &str) -> Result<String, String> {
        String::from_utf8(self.get(url, TEXT)?).map_err(|e| e.to_string())
    }

    /// Fehler sind hier normal, etwa ohne Netz, und kein Grund für mehr als einen Eintrag im Protokoll.
    fn ask<T>(&self, url: &str, read: impl Fn(&str) -> Result<T, serde_json::Error>) -> Option<T> {
        let found = self.text(url).and_then(|text| read(&text).map_err(|e| e.to_string()));
        found.inspect_err(|e| tracing::info!("{url}: {e}")).ok()
    }

    /// Kennungen der im Moment meistgewählten Sender.
    pub fn popular(&self, stations: &[Station]) -> Option<Vec<String>> {
        HOSTS.iter().find_map(|host| {
            let ids = self.ask(&format!("https://{host}{QUERY}"), |json| charts::rank(json, stations))?;
            (ids.len() >= 5).then_some(ids)
        })
    }

    /// Die laufende und die nächste Sendung.
    pub fn airings(&self, station: &Station) -> Option<[Option<Airing>; 2]> {
        self.ask(&programme::address(station)?, programme::airings)
    }

    /// Der laufende Titel; ihn nennt nur SRF.
    pub fn song(&self, station: &Station) -> Option<String> {
        self.ask(&programme::song_address(station)?, programme::song)?
    }

    /// Holt eine neuere Senderliste. `current` ist die geltende.
    pub fn catalog(&self, current: &Catalog) -> Result<(Catalog, Vec<u8>), String> {
        let url = property("swissecho.catalogUrl");
        let data = self.get(url, TEXT)?;
        let signature = String::from_utf8(self.get(&format!("{url}.sig"), 1000)?).map_err(|e| e.to_string())?;
        let next = accept(&data, &signature, property("swissecho.catalogKey"), current, Timestamp::now())?;
        Ok((next, data))
    }

    /// Die neuste Version der App als Datei mit dieser Endung.
    pub fn package(&self, own: &str, ending: &str) -> Result<Package, String> {
        release::package(&self.text(release::LATEST)?, own, ending)
    }

    /// Lädt sie nach `path` und prüft sie. `go` bekommt den Fortschritt und sagt, ob es weitergehen soll; sonst kommt `false` zurück.
    pub fn fetch(&self, package: &Package, path: &Path, go: impl Fn(f32) -> bool) -> Result<bool, String> {
        let request = self.agent.get(&package.url).config().timeout_global(Some(PATIENCE)).build();
        let response = request.call().map_err(|e| e.to_string())?;
        fetch(response.into_body().into_reader(), package, path, go)
    }
}

fn fetch(mut from: impl Read, package: &Package, path: &Path, go: impl Fn(f32) -> bool) -> Result<bool, String> {
    let mut data = Vec::new();
    let mut chunk = vec![0; 256 * 1024];
    loop {
        if !go(data.len() as f32 / package.size as f32) {
            return Ok(false);
        }
        let read = from.read(&mut chunk).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        data.extend_from_slice(&chunk[..read]);
        if data.len() as u64 > package.size {
            return Err("grösser als angekündigt".into());
        }
    }
    if !package.matches(&data) {
        return Err("die Prüfsumme stimmt nicht".into());
    }
    // Erst was geprüft ist, kommt auf die Platte.
    store::write(path, &data).map_err(|e| e.to_string())?;
    Ok(true)
}

/// Übernimmt nur gültig signierte, nicht ältere Listen mit mindestens neun Zehnteln der bisherigen Sender.
fn accept(data: &[u8], signature: &str, key: &str, current: &Catalog, now: Timestamp) -> Result<Catalog, String> {
    if !update::verify(data, signature, key) {
        return Err("Signatur ungültig".into());
    }
    let next: Catalog = serde_json::from_slice(data).map_err(|e| e.to_string())?;
    if next.stations.len() * 10 < current.stations.len() * 9 {
        return Err(format!("zu wenige Sender: {}", next.stations.len()));
    }
    // Ein Datum in der Zukunft sperrte alle späteren Listen aus; zwei Tage Spielraum für falsch gestellte Uhren.
    let latest = (now + jiff::SignedDuration::from_hours(48)).to_string();
    let date = next.built.parse::<jiff::civil::Date>().map_err(|e| e.to_string())?.to_string();
    if date < current.built || date.as_str() > &latest[..10] {
        return Err(format!("Datum {date} passt nicht"));
    }
    Ok(next)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ed25519_dalek::{Signer, SigningKey};

    #[test]
    fn only_an_untouched_package_reaches_the_disk() {
        let data = vec![7; 300_000];
        let package = Package { url: String::new(), size: data.len() as u64, sha256: release::digest(&data) };
        let path = std::env::temp_dir().join(format!("swissecho-paket-{}", std::process::id()));
        assert!(fetch(&data[..data.len() - 1], &package, &path, |_| true).is_err());
        assert!(fetch(&[&data[1..], &[8]].concat()[..], &package, &path, |_| true).is_err());
        assert!(fetch(&vec![7; 300_001][..], &package, &path, |_| true).is_err());
        assert_eq!(fetch(&data[..], &package, &path, |part| part < 0.5), Ok(false));
        assert!(!path.exists());
        assert_eq!(fetch(&data[..], &package, &path, |_| true), Ok(true));
        assert_eq!(std::fs::read(&path).unwrap(), data);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn the_source_is_the_one_of_the_android_app() {
        assert!(property("swissecho.catalogUrl").starts_with("https://github.com/"));
        assert_eq!(64, property("swissecho.catalogKey").len());
    }

    #[test]
    fn only_a_signed_newer_and_complete_list_is_accepted() {
        let hex = |bytes: &[u8]| bytes.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let key = SigningKey::from_bytes(&[7; 32]);
        let list = |built: &str, count: usize| Catalog { built: built.into(), stations: vec![Station::default(); count], ..Catalog::default() };
        let now: Timestamp = "2026-12-26T12:00:00Z".parse().unwrap();
        let current = list("2026-12-20", 10);
        let check = |next: &Catalog, broken: bool| {
            let data = serde_json::to_vec(next).unwrap();
            let signature = hex(&key.sign(if broken { b"anders" } else { &data }).to_bytes());
            accept(&data, &signature, &hex(key.verifying_key().as_bytes()), &current, now).is_ok()
        };
        assert!(check(&list("2026-12-20", 9), false));
        assert!(check(&list("2026-12-28", 10), false));
        assert!(!check(&list("2026-12-25", 10), true));
        assert!(!check(&list("2026-12-25", 8), false));
        assert!(!check(&list("2026-12-19", 10), false));
        assert!(!check(&list("2026-12-29", 10), false));
        assert!(!check(&list("morgen", 10), false));
    }

    #[test]
    #[ignore = "braucht Netz"]
    fn live_sources_answer() {
        let stations = serde_json::from_str::<Catalog>(include_str!("../../../android/app/src/main/assets/catalog.json")).unwrap();
        let web = Web::default();
        println!("Rangliste: {}", web.popular(&stations.stations).unwrap().len());
        for name in ["Radio SRF 1", "Radio SRF 3"] {
            let station = stations.stations.iter().find(|s| s.name == name).unwrap();
            println!("{name}: {:?} {:?}", web.airings(station).unwrap(), web.song(station));
        }
        let laut = stations.stations.iter().find(|s| s.url.contains("laut.fm")).unwrap();
        println!("{}: {:?}", laut.name, web.airings(laut).unwrap());
        println!("Senderliste: {:?}", web.catalog(&stations).map(|(c, _)| (c.built, c.stations.len())));
        let path = std::env::temp_dir().join("swissecho-neu");
        for ending in [".apk", "_amd64.deb", "-Windows.exe"] {
            let package = web.package("1.0.0", ending).unwrap();
            assert_eq!(web.fetch(&package, &path, |_| true), Ok(true));
            println!("{}: {} Bytes", package.url, package.size);
        }
        std::fs::remove_file(path).unwrap();
    }
}
