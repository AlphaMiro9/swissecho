//! Was gerade gesendet wird: Adressen und Antworten der SRG und von laut.fm. Geholt wird anderswo.
use crate::feeds::parse_time;
use crate::Station;
use serde_json::Value;

const SRG: &str = "https://il.srgssr.ch/integrationlayer/2.0";
/// Ein Mix, der länger läuft, ist keine Sendung.
const DAY: i64 = 86_400_000;

/// Eine laufende Sendung, Zeiten in Millisekunden seit 1970, 0 heisst unbekannt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Airing {
    pub title: String,
    pub start: i64,
    pub end: i64,
}

/// Kennungen kommen aus dem Katalog; in eine Adresse gehört trotzdem nur, was keine andere daraus macht.
fn plain(part: &str) -> bool {
    !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
}

fn lautfm(station: &Station) -> Option<&str> {
    let (host, path) = station.url.split_once("//")?.1.split_once('/')?;
    let name = path.split(['/', '?', '.']).next()?;
    ((host == "laut.fm" || host.ends_with(".laut.fm")) && plain(name)).then_some(name)
}

/// Wo die laufende Sendung steht; nichts, wenn der Sender keine nennt.
pub fn address(station: &Station) -> Option<String> {
    if let Some(name) = lautfm(station) {
        return Some(format!("https://api.laut.fm/station/{name}"));
    }
    let (house, channel) = station.channel.split_once(':')?;
    (plain(house) && plain(channel)).then(|| format!("{SRG}/{house}/channel/{channel}/radio/nowAndNext"))
}

/// Wo der laufende Titel steht; das gibt es nur bei SRF.
pub fn song_address(station: &Station) -> Option<String> {
    let channel = station.channel.strip_prefix("srf:").filter(|channel| plain(channel))?;
    Some(format!("{SRG}/srf/songList/radio/byChannel/{channel}?pageSize=1"))
}

/// Die laufende und die nächste Sendung aus der Antwort von [`address`].
pub fn airings(json: &str) -> Result<[Option<Airing>; 2], serde_json::Error> {
    let json: Value = serde_json::from_str(json)?;
    let text = |value: &Value, key: &str| value[key].as_str().unwrap_or_default().trim().to_owned();
    let airing = |srg: &str, laut: &str| {
        let (value, keys) = if json[srg].is_object() {
            (&json[srg], ["title", "startTime", "endTime"])
        } else {
            (&json[laut], ["name", "started_at", "ends_at"])
        };
        let found = Airing { title: text(value, keys[0]), start: parse_time(&text(value, keys[1])), end: parse_time(&text(value, keys[2])) };
        (!found.title.is_empty() && found.end - found.start <= DAY).then_some(found)
    };
    Ok([airing("now", "current_playlist"), airing("next", "next_playlist")])
}

/// «Interpret - Titel» aus der Antwort von [`song_address`], sofern gerade einer läuft.
pub fn song(json: &str) -> Result<Option<String>, serde_json::Error> {
    let json: Value = serde_json::from_str(json)?;
    let list = json["songList"].as_array();
    let Some(song) = list.into_iter().flatten().find(|song| song["isPlayingNow"] == true) else { return Ok(None) };
    let parts = [&song["artist"]["name"], &song["title"]].map(|part| part.as_str().unwrap_or_default().trim());
    let parts: Vec<_> = parts.into_iter().filter(|part| !part.is_empty()).collect();
    Ok((!parts.is_empty()).then(|| parts.join(" - ")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_known_houses_are_asked() {
        let station = |url: &str, channel: &str| Station { url: url.into(), channel: channel.into(), ..Default::default() };
        let laut = station("https://stream.laut.fm/1000-indie?x=1", "");
        assert_eq!(Some("https://api.laut.fm/station/1000-indie"), address(&laut).as_deref());
        let srf = station("https://a.ch/x", "srf:69e8ac16-4327-4af4-b873-fd5cd6e895a7");
        assert!(address(&srf).unwrap().ends_with("/srf/channel/69e8ac16-4327-4af4-b873-fd5cd6e895a7/radio/nowAndNext"));
        assert!(song_address(&srf).is_some());
        for other in [station("https://a.ch/laut.fm/x", ""), station("https://boeselaut.fm/x", ""), station("https://a.ch/x", "srf:../../x")] {
            assert_eq!((None, None), (address(&other), song_address(&other)));
        }
    }

    #[test]
    fn shows_come_from_both_services() {
        let srg = r#"{"now":{"title":"Echo der Zeit","startTime":"2026-12-26T18:00:00+01:00","endTime":"2026-12-26T18:30:00+01:00"},"next":null}"#;
        let [now, next] = airings(srg).unwrap();
        assert_eq!(1_800_000, now.as_ref().map(|a| a.end - a.start).unwrap());
        assert_eq!(("Echo der Zeit", None), (now.unwrap().title.as_str(), next));
        let laut = r#"{"current_playlist":{"name":"Endlos","started_at":"2026-12-20 01:00:00 +0100","ends_at":"2026-12-27 01:00:00 +0100"},
            "next_playlist":{"name":"Abend","started_at":"2026-12-26 18:00:00 +0100","ends_at":"2026-12-26 20:00:00 +0100"}}"#;
        let [now, next] = airings(laut).unwrap();
        assert_eq!((None, "Abend"), (now, next.unwrap().title.as_str()));
        assert!(airings("<html>").is_err());
    }

    #[test]
    fn a_song_counts_only_while_it_plays() {
        let list = |now: bool| format!(r#"{{"songList":[{{"isPlayingNow":{now},"title":"Bälpmoos","artist":{{"name":"Patent Ochsner"}}}}]}}"#);
        assert_eq!(Some("Patent Ochsner - Bälpmoos"), song(&list(true)).unwrap().as_deref());
        assert_eq!(None, song(&list(false)).unwrap());
        assert_eq!(None, song("{}").unwrap());
    }
}
