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
}
