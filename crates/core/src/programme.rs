//! Was gerade gesendet wird: Adressen und Antworten der SRG und von laut.fm. Geholt wird anderswo.
use crate::feeds::{parse_time, unique, Episode};
use crate::library::Show;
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

/// Sendungen der SRG heissen «Haus:Kennung».
fn split(id: &str) -> Option<(&str, &str)> {
    id.split_once(':').filter(|(house, id)| ["srf", "rts", "rsi", "rtr", "swi"].contains(house) && plain(id))
}

/// Wo die Sendungen eines Senders zum Nachhören stehen; andere als die SRG nennen dafür Feeds.
pub fn shows_address(station: &Station) -> Option<String> {
    let (house, channel) = split(&station.channel)?;
    Some(format!("{SRG}/{house}/showList/radio/alphabeticalByChannel/{channel}?pageSize=200"))
}

/// Ob es von diesem Sender etwas zum Nachhören gibt.
pub fn has_shows(station: &Station) -> bool {
    !station.feeds.is_empty() || shows_address(station).is_some()
}

/// Wo die Folgen einer Sendung der SRG stehen.
pub fn episodes_address(show: &str, limit: usize) -> Option<String> {
    let (house, id) = split(show)?;
    Some(format!("{SRG}/{house}/episodeComposition/latestByShow/radio/{id}?pageSize={limit}"))
}

/// Wo die Tondatei einer Folge steht, wenn die Liste sie nicht nennt.
pub fn sound_address(episode: &str) -> Option<String> {
    let good = episode.starts_with("urn:") && episode.split(':').all(plain);
    good.then(|| format!("{SRG}/mediaComposition/byUrn/{episode}.json"))
}

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().trim().to_owned()
}

fn or(first: String, second: impl FnOnce() -> String) -> String {
    if first.is_empty() { second() } else { first }
}

/// Vorschaubild in passender Grösse; die Originale sind mehrere hundert Kilobyte gross.
fn small(image: &str) -> String {
    if image.is_empty() {
        return String::new();
    }
    let encoded: String = image.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_.".contains(&b) { char::from(b).to_string() } else { format!("%{b:02X}") }).collect();
    format!("https://il.srgssr.ch/images/?imageUrl={encoded}&format=jpg&width=480")
}

/// Die Sendungen aus der Antwort von [`shows_address`].
pub fn shows(station: &Station, json: &str) -> Result<Vec<Show>, serde_json::Error> {
    let json: Value = serde_json::from_str(json)?;
    let house = station.channel.split(':').next().unwrap_or_default();
    let list = json["showList"].as_array().into_iter().flatten().filter(|s| s["numberOfEpisodes"].as_i64().unwrap_or(1) > 0);
    Ok(list
        .map(|s| Show {
            id: format!("{house}:{}", text(s, "id")),
            title: text(s, "title"),
            lead: or(text(s, "lead"), || text(s, "description")),
            image: small(&or(text(s, "podcastImageUrl"), || text(s, "imageUrl"))),
        })
        .collect())
}

/// Die Folgen aus der Antwort von [`episodes_address`], die neuste zuerst.
pub fn episodes(show: &Show, json: &str) -> Result<Vec<Episode>, serde_json::Error> {
    let json: Value = serde_json::from_str(json)?;
    let list = json["episodeList"].as_array().into_iter().flatten().filter_map(|e| {
        let media = e["mediaList"].get(0)?;
        let mut notes = vec![text(e, "lead"), text(e, "description")];
        notes.dedup();
        notes.retain(|n| !n.is_empty());
        Some(Episode {
            id: text(media, "urn"),
            title: or(text(e, "title"), || text(media, "title")),
            show: show.title.clone(),
            time: parse_time(&text(media, "date")),
            duration: media["duration"].as_i64().unwrap_or(0),
            url: or(text(media, "podcastHdUrl"), || text(media, "podcastSdUrl")),
            // Das Bild der Sendung ist quadratisch, die der Folgen sind Breitbilder.
            image: or(show.image.clone(), || small(&text(e, "imageUrl"))),
            notes: notes.join("\n\n"),
            video: String::new(),
        })
    });
    Ok(unique(list.collect()))
}

/// Die Tondatei aus der Antwort von [`sound_address`].
pub fn sound(json: &str) -> Result<Option<String>, serde_json::Error> {
    let json: Value = serde_json::from_str(json)?;
    let sources: Vec<_> = json["chapterList"][0]["resourceList"].as_array().into_iter().flatten().collect();
    let best = sources.iter().find(|s| s["protocol"] == "HTTPS").or(sources.first());
    Ok(best.map(|s| text(s, "url")).filter(|url| url.starts_with("http")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_and_episodes_of_the_srg() {
        let station = Station { channel: "srf:69e8ac16-4327".into(), ..Default::default() };
        assert!(shows_address(&station).unwrap().contains("/srf/showList/radio/alphabeticalByChannel/69e8ac16-4327?"));
        for wrong in ["srf:a/b", "https://a.ch/f", "itunes:12", "srf:"] {
            assert_eq!(None, episodes_address(wrong, 8), "{wrong}");
        }
        let list = shows(&station, r#"{"showList":[{"id":"1","title":"Echo","description":"Abend","imageUrl":"https://a/b.jpg"},{"id":"2","title":"Leer","numberOfEpisodes":0}]}"#).unwrap();
        assert_eq!(("srf:1", "Abend", "https://il.srgssr.ch/images/?imageUrl=https%3A%2F%2Fa%2Fb.jpg&format=jpg&width=480"), (&*list[0].id, &*list[0].lead, &*list[0].image));
        assert_eq!(1, list.len());
        let found = episodes(&list[0], r#"{"episodeList":[{"title":"Heute","lead":"L","description":"L","mediaList":[{"urn":"urn:srf:audio:1","date":"2026-12-26T18:00:00+01:00","duration":1800000}]},{"title":"ohne Ton"}]}"#).unwrap();
        assert_eq!((1, "urn:srf:audio:1", "L", "Echo"), (found.len(), found[0].key(), &*found[0].notes, &*found[0].show));
        assert!(sound_address(found[0].key()).unwrap().ends_with("/urn:srf:audio:1.json"));
        assert_eq!(None, sound_address("urn:../x"));
        let media = r#"{"chapterList":[{"resourceList":[{"protocol":"HTTP","url":"http://a"},{"protocol":"HTTPS","url":"https://a"}]}]}"#;
        assert_eq!((Some("https://a".into()), None), (sound(media).unwrap(), sound("{}").unwrap()));
    }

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
