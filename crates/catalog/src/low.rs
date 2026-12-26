//! Sucht zu jedem Sender einen Stream mit deutlich weniger Datenverbrauch.
use crate::{clean_name, name_key, sources::agent};
use std::sync::Mutex;
use swissecho_core::Station;
use ureq::Agent;

/// Sparsam heisst: höchstens zwei Drittel der normalen Datenrate.
fn saves(low: u32, normal: u32) -> bool {
    (16..=112).contains(&low) && low * 3 <= normal * 2
}

/// Datenrate aus der Antwort des Servers; `None`, wenn er nicht antwortet oder keine nennt.
fn rate(agent: &Agent, url: &str) -> Option<u32> {
    let answer = agent.get(url).call().ok()?;
    let value = answer.headers().get("icy-br")?.to_str().ok()?;
    value.split([',', ' ']).next()?.parse().ok()
}

/// Adressen, unter denen Schweizer Anbieter erfahrungsgemäss kleinere Fassungen führen.
fn guesses(url: &str) -> Vec<String> {
    let mut found = Vec::new();
    if let Some(rest) = url.strip_prefix("https://stream.srg-ssr.ch/") {
        let mut parts = rest.split('/');
        if let (Some("m" | "srgssr"), Some(name)) = (parts.next(), parts.next()) {
            found.push(format!("https://stream.srg-ssr.ch/srgssr/{name}/aac/96"));
            found.push(format!("https://stream.srg-ssr.ch/m/{name}/aacp_96"));
        }
    }
    if url.contains("infomaniak.ch/") {
        for (from, to) in [("-high.", "-low."), ("-128.mp3", "-64.aac"), ("-128.mp3", "-64.mp3"), ("-128.aac", "-64.aac")] {
            if url.contains(from) {
                found.push(url.replace(from, to));
            }
        }
        if url.contains("-high.mp3") {
            found.push(url.replace("-high.mp3", "-64.aac"));
        }
    }
    if url.contains("/mp3-192/") {
        found.push(url.replace("/mp3-192/", "/aac-64/"));
        found.push(url.replace("/mp3-192/", "/mp3-128/"));
    }
    found
}

fn best(agent: &Agent, s: &Station, entries: &[(String, String, u32)], fits: impl Fn(&Station, &str) -> bool) -> Option<String> {
    if s.hls || s.url.ends_with(".ogg") {
        return None;
    }
    let key = name_key(&clean_name(&s.name));
    let mut candidates: Vec<String> =
        entries.iter().filter(|e| e.0 == key && e.1 != s.url && e.2 > 0 && e.2 <= 112).map(|e| e.1.clone()).collect();
    candidates.extend(guesses(&s.url));
    candidates.retain(|c| *c != s.url && fits(s, c));
    if candidates.is_empty() {
        return None;
    }
    // Die Angaben im Verzeichnis stimmen oft nicht, darum zählt, was der Server sagt.
    let normal = rate(agent, &s.url).unwrap_or(s.bitrate);
    candidates.into_iter().filter_map(|c| Some((rate(agent, &c)?, c))).filter(|c| saves(c.0, normal)).min().map(|c| secure(agent, c.1))
}

/// Nutzt HTTPS, wo der Server es anbietet.
fn secure(agent: &Agent, url: String) -> String {
    let https = url.strip_prefix("http://").map(|r| format!("https://{r}"));
    https.filter(|u| rate(agent, u).is_some()).unwrap_or(url)
}

/// `raw` sind die unbereinigten Einträge der Quelle mit allen Fassungen eines Senders; `fits` sagt, ob eine Adresse zu ihm gehören darf.
pub fn find(stations: &mut [Station], raw: &[Station], fits: impl Fn(&Station, &str) -> bool + Sync) {
    let entries: Vec<_> =
        raw.iter().filter(|r| !r.hls).map(|r| (name_key(&clean_name(&r.name)), r.url.clone(), r.bitrate)).collect();
    let queue = Mutex::new(stations.iter().cloned().enumerate().collect::<Vec<_>>());
    let done = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for _ in 0..16 {
            scope.spawn(|| {
                let agent = agent(8);
                loop {
                    let Some((index, station)) = queue.lock().unwrap().pop() else { break };
                    let low = best(&agent, &station, &entries, &fits).unwrap_or_default();
                    done.lock().unwrap().push((index, low));
                }
            });
        }
    });
    for (index, low) in done.lock().unwrap().drain(..) {
        stations[index].low = low;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_means_at_most_two_thirds() {
        assert!(saves(96, 192) && saves(64, 128));
        assert!(!saves(96, 128) && !saves(128, 320) && !saves(0, 128));
    }

    #[test]
    fn guesses_known_providers_only() {
        assert_eq!(guesses("https://stream.srg-ssr.ch/srgssr/srf3/aac/192")[0], "https://stream.srg-ssr.ch/srgssr/srf3/aac/96");
        assert_eq!(guesses("https://a.ice.infomaniak.ch/a-high.mp3")[0], "https://a.ice.infomaniak.ch/a-low.mp3");
        assert!(guesses("https://example.org/x-128.mp3").is_empty());
    }
}
