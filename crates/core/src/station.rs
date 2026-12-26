use serde::{Deserialize, Serialize};

/// Sprachregion eines Senders.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Region {
    De,
    Fr,
    It,
    Rm,
    #[default]
    Other,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Station {
    pub id: String,
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub homepage: String,
    #[serde(default)]
    pub genres: Vec<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub region: Region,
    #[serde(default)]
    pub canton: String,
    #[serde(default)]
    pub codec: String,
    #[serde(default)]
    pub bitrate: u32,
    #[serde(default)]
    pub hls: bool,
    #[serde(default)]
    pub lat: Option<f64>,
    #[serde(default)]
    pub lon: Option<f64>,
    #[serde(default)]
    pub popularity: u32,
    /// Gemessene Hörerinnen und Hörer pro Tag, 0 ohne Messung.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub listeners: u32,
    /// Weitere Adressen desselben Programms, falls die erste ausfällt.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alternates: Vec<String>,
    /// Kennungen zusammengeführter Einträge, damit alte Favoriten den Sender noch finden.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// Adresse des Icons laut Quelle.
    #[serde(default)]
    pub favicon: String,
    /// Dateiname des mitgelieferten Icons, leer ohne Icon.
    #[serde(default)]
    pub logo: String,
    /// So viele Nächte in Folge war der Sender beim Bau des Katalogs nicht erreichbar.
    #[serde(default, skip_serializing_if = "is_zero")]
    pub missed: u32,
    /// Stream mit weniger Datenverbrauch, leer ohne.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub low: String,
    /// Programm der SRG als "srf:kennung", leer ohne.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub channel: String,
    /// Podcast-Feeds (RSS) des Senders.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub feeds: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Catalog {
    /// Datum des Katalog-Baus (JJJJ-MM-TT).
    pub built: String,
    pub stations: Vec<Station>,
    /// Neuste veröffentlichte Version der App. Steht hier, damit die Frage danach keine eigene Anfrage braucht.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app: String,
}

impl Station {
    /// Gemeinsamer Name von Ablegern wie "1.FM - Blues Radio"; gleich wie `Station.family` in Kotlin.
    pub fn family(&self) -> &str {
        let name = self.name.split(" - ").next().unwrap_or(&self.name);
        if name.get(..4).is_some_and(|start| start.eq_ignore_ascii_case("1.FM")) { "1.FM" } else { name }
    }

    /// Anbieter nach der Website; `None`, wenn sie fehlt oder nur eine Plattform nennt.
    pub fn provider(&self) -> Option<&str> {
        const PLATFORMS: [&str; 8] =
            ["laut.fm", "facebook.com", "instagram.com", "zeno.fm", "radioking.com", "radio.co", "tunein.com", "youtube.com"];
        let host = self.homepage.split_once("://")?.1.split(['/', ':', '?']).next()?;
        let host = host.strip_prefix("www.").unwrap_or(host);
        (!host.is_empty() && !PLATFORMS.iter().any(|p| host.ends_with(p))).then_some(host)
    }
}

impl Catalog {
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        serde_json::from_str(json)
    }

    /// Die neuste Version der App, falls sie neuer ist als [own].
    pub fn newer(&self, own: &str) -> Option<&str> {
        let numbers = |version: &str| version.split('.').map(|n| n.parse::<u32>().ok()).collect::<Option<Vec<_>>>();
        (numbers(&self.app)? > numbers(own)?).then_some(self.app.as_str())
    }
}

/// Wörter, die in so vielen Namen stehen, dass sie nichts unterscheiden.
const FILLER: [&str; 12] = ["radio", "fm", "the", "la", "le", "die", "der", "das", "swiss", "webradio", "music", "musique"];

/// Kürzel für Sender ohne eigenes Logo: "Radio Bärner Schlagerwelt" wird "BS", "1000 Indie" wird "1000".
pub fn initials(name: &str) -> String {
    let all: Vec<&str> = name.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).collect();
    let mut words: Vec<&str> = all.iter().copied().filter(|w| !FILLER.contains(&w.to_lowercase().as_str())).collect();
    if words.is_empty() {
        words = all;
    }
    let Some(first) = words.first() else { return "♪".into() };
    if first.chars().any(|c| c.is_ascii_digit()) {
        return first.chars().take(4).collect::<String>().to_uppercase();
    }
    // Kurze Eigennamen in Grossbuchstaben ("KFM") sind selbst schon das Kürzel.
    if (2..=4).contains(&first.chars().count()) && first.chars().all(char::is_uppercase) {
        return (*first).into();
    }
    words.iter().take(2).filter_map(|w| w.chars().next()).collect::<String>().to_uppercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_newer_versions_are_worth_a_word() {
        let newer = |app: &str| Catalog { app: app.into(), ..Catalog::default() }.newer("1.9.0").map(str::to_owned);
        assert_eq!(newer("1.10.0").as_deref(), Some("1.10.0"));
        for old in ["1.9.0", "1.8.5", "", "neu", "2.x"] {
            assert_eq!(newer(old), None, "{old}");
        }
        assert_eq!(Catalog::from_json(r#"{"built":"2026-12-26","stations":[]}"#).unwrap().app, "");
    }

    #[test]
    fn initials_are_short_and_never_empty() {
        for (name, short) in
            [("Radio Bärner Schlagerwelt", "BS"), ("1000 Indie", "1000"), ("KFM Radio", "KFM"), ("Radio", "R"), ("***", "♪")]
        {
            assert_eq!(short, initials(name));
        }
    }
}
