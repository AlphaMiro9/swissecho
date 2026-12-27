//! Findet in der Antwort von GitHub die neuste Version der App. Dass es eine gibt, sagt schon die signierte Senderliste.
use serde::Deserialize;
use sha2::{Digest, Sha256};

pub const LATEST: &str = "https://api.github.com/repos/AlphaMiro9/swissecho/releases/latest";
/// Nur von hier wird etwas eingerichtet.
const FILES: &str = "https://github.com/AlphaMiro9/swissecho/releases/download/";
/// Grösser ist keine Version; heute sind es unter 20 MB.
const MOST: u64 = 200_000_000;

#[derive(Clone, Debug, PartialEq)]
pub struct Package {
    pub url: String,
    pub size: u64,
    /// Hexadezimal und klein geschrieben.
    pub sha256: String,
}

impl Package {
    pub fn matches(&self, data: &[u8]) -> bool {
        data.len() as u64 == self.size && digest(data) == self.sha256
    }
}

pub fn digest(data: &[u8]) -> String {
    Sha256::digest(data).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Ob die Version `app` neuer ist als `own`.
pub fn newer(app: &str, own: &str) -> bool {
    let numbers = |version: &str| version.split('.').map(|n| n.parse::<u32>().ok()).collect::<Option<Vec<_>>>();
    matches!((numbers(app), numbers(own)), (Some(app), Some(own)) if app > own)
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

/// Die Datei mit dieser Endung, wenn sie neuer ist als `own`. Ohne Prüfsumme gibt es keine.
pub fn package(answer: &str, own: &str, ending: &str) -> Result<Package, String> {
    let release: Release = serde_json::from_str(answer).map_err(|e| e.to_string())?;
    if !newer(release.tag_name.trim_start_matches('v'), own) {
        return Err(format!("{} ist nicht neuer", release.tag_name));
    }
    let asset = release.assets.into_iter().find(|a| a.name.ends_with(ending)).ok_or("die Datei fehlt")?;
    let sum = asset.digest.as_deref().and_then(|d| d.strip_prefix("sha256:")).ok_or("die Prüfsumme fehlt")?;
    if !asset.browser_download_url.starts_with(FILES) || !(1..=MOST).contains(&asset.size) {
        return Err(format!("unerwartete Datei: {}", asset.browser_download_url));
    }
    Ok(Package { sha256: sum.to_lowercase(), size: asset.size, url: asset.browser_download_url })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(digest: &str, url: &str) -> String {
        format!(
            r#"{{"tag_name":"v1.10.0","assets":[
            {{"name":"SwissEcho-1.10.0.apk","size":9,"digest":"sha256:00","browser_download_url":"{FILES}v1.10.0/a.apk"}},
            {{"name":"swissecho_1.10.0_amd64.deb","size":3,"digest":{digest},"browser_download_url":"{url}"}}]}}"#
        )
    }

    #[test]
    fn finds_the_right_file_and_its_checksum() {
        let url = format!("{FILES}v1.10.0/a.deb");
        let sum = digest(b"abc");
        let found = package(&answer(&format!("\"sha256:{}\"", sum.to_uppercase()), &url), "1.9.0", "_amd64.deb").unwrap();
        assert_eq!(found, Package { url, size: 3, sha256: sum });
        assert!(found.matches(b"abc"));
        assert!(!found.matches(b"abd") && !found.matches(b"abcd"));
    }

    #[test]
    fn refuses_what_is_old_unknown_or_without_a_checksum() {
        let url = format!("{FILES}v1.10.0/a.deb");
        let good = answer("\"sha256:00\"", &url);
        assert!(package(&good, "1.9.0", "_amd64.deb").is_ok());
        assert!(package(&good, "1.10.0", "_amd64.deb").is_err());
        assert!(package(&good, "1.9.0", "-Windows.exe").is_err());
        assert!(package(&answer("null", &url), "1.9.0", "_amd64.deb").is_err());
        assert!(package(&answer("\"sha256:00\"", "https://example.org/a.deb"), "1.9.0", "_amd64.deb").is_err());
        assert!(package("{}", "1.9.0", ".apk").is_err());
    }
}
