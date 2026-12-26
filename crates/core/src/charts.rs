//! Rangliste der im Moment meistgewählten Sender aus dem offenen Senderverzeichnis.
use crate::Station;
use serde::Deserialize;
use std::collections::HashMap;

#[derive(Default, Deserialize)]
#[serde(default)]
struct Entry {
    stationuuid: String,
    name: String,
    url_resolved: String,
    clickcount: u32,
}

/// "Radio SRF 3 (AAC 192)" und "SRF 3" sind derselbe Sender.
fn key(name: &str) -> String {
    let mut out = String::new();
    let mut inside = false;
    for c in name.chars().flat_map(char::to_lowercase) {
        match c {
            '(' => inside = true,
            ')' => inside = false,
            c if !inside && c.is_alphanumeric() => out.push(c),
            _ => {}
        }
    }
    out.strip_prefix("radio").map(str::to_owned).unwrap_or(out)
}

/// Kennungen nach Beliebtheit. Das Verzeichnis führt viele Sender mehrfach; ihre Abrufe zählen zusammen.
pub fn rank(json: &str, stations: &[Station]) -> Result<Vec<String>, serde_json::Error> {
    // Das Verzeichnis ist offen: Ein kaputter Eintrag darf nicht die ganze Liste kosten.
    let entries: Vec<serde_json::Value> = serde_json::from_str(json)?;
    let entries = entries.into_iter().filter_map(|e| serde_json::from_value::<Entry>(e).ok());
    let by_id: HashMap<_, _> = stations.iter().map(|s| (s.id.as_str(), s)).collect();
    let by_url: HashMap<_, _> = stations.iter().map(|s| (s.url.as_str(), s)).collect();
    // Bei gleichem Namen gilt der erste, also der beliebtere Eintrag.
    let by_name: HashMap<_, _> = stations.iter().rev().map(|s| (key(&s.name), s)).collect();
    let mut clicks: Vec<(&str, u32)> = Vec::new();
    for e in entries {
        let known = by_id.get(e.stationuuid.as_str()).or_else(|| by_url.get(e.url_resolved.as_str()));
        let Some(station) = known.or_else(|| by_name.get(&key(&e.name))) else { continue };
        match clicks.iter_mut().find(|c| c.0 == station.id) {
            Some(c) => c.1 = c.1.saturating_add(e.clickcount),
            None => clicks.push((&station.id, e.clickcount)),
        }
    }
    clicks.sort_by_key(|c| std::cmp::Reverse(c.1));
    Ok(clicks.into_iter().map(|c| c.0.to_owned()).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn duplicates_add_up_and_unknown_is_ignored() {
        let station = |id: &str, name: &str| Station { id: id.into(), name: name.into(), url: format!("https://x/{id}"), ..Default::default() };
        let all = [station("jazz", "Radio Swiss Jazz"), station("srf", "Radio SRF 3")];
        let json = r#"[
            {"stationuuid":"a","name":"Gibt es nicht","clickcount":900},
            {"stationuuid":"jazz","name":"Radio Swiss Jazz (AAC 192)","clickcount":200,"egal":null},
            {"stationuuid":"b","name":"Radio SRF 3 (AAC 192)","clickcount":150},
            {"stationuuid":"d","name":null,"clickcount":-1}, 7,
            {"stationuuid":"c","name":"SRF 3","clickcount":60}]"#;
        assert_eq!(vec!["srf", "jazz"], rank(json, &all).unwrap());
        assert!(rank("<html>", &all).is_err());
    }
}
