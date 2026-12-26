//! HLS: Der Sender liegt als Kette kurzer Stücke bereit, eine Liste nennt die neusten. Hier wird daraus ein Strom.
use std::collections::VecDeque;
use std::io::{self, Read};
use std::time::Duration;

use swissecho_audio::Demuxer;
use swissecho_core::capped::Capped;
use ureq::Agent;

use crate::stream::{LIST, get, resolve};

/// So weit hinter dem neusten Stück beginnen wir; näher am Rand risse der Ton bei jedem Zögern des Servers ab.
const BEHIND: usize = 3;
/// Ein Stück dauert einige Sekunden; was weit darüber liegt, ist keines.
const PIECE: u64 = 20_000_000;
/// So oft darf die Liste ohne neues Stück kommen, bevor die Verbindung als tot gilt.
const PATIENCE: usize = 10;

/// Ob es eine echte HLS-Liste ist und nicht nur eine mit Adressen.
pub fn is_hls(list: &str) -> bool {
    list.contains("#EXT-X-STREAM-INF") || list.contains("#EXT-X-TARGETDURATION")
}

/// Die sparsamste Fassung. Bei Sendern mit Bild ist der Ton meist überall gleich, das Bild brauchen wir nicht.
fn variant(list: &str) -> Option<&str> {
    let mut best: Option<(u64, &str)> = None;
    let mut lines = list.lines().map(str::trim);
    while let Some(line) = lines.next() {
        let Some(about) = line.strip_prefix("#EXT-X-STREAM-INF:") else { continue };
        let bandwidth = about.split(',').find_map(|part| part.trim().strip_prefix("BANDWIDTH=")?.parse().ok()).unwrap_or(u64::MAX);
        let address = lines.by_ref().find(|line| !line.is_empty() && !line.starts_with('#'))?;
        if best.is_none_or(|(old, _)| bandwidth < old) {
            best = Some((bandwidth, address));
        }
    }
    best.map(|(_, address)| address)
}

/// Was in einer Liste steht.
#[derive(Debug, PartialEq)]
struct Pieces<'a> {
    first: u64,
    addresses: Vec<&'a str>,
    pause: Duration,
    ended: bool,
}

fn pieces(list: &str) -> Result<Pieces<'_>, String> {
    let value = |name: &str| list.lines().find_map(|line| line.trim().strip_prefix(name)?.trim().parse::<u64>().ok());
    if list.lines().any(|line| line.starts_with("#EXT-X-KEY:") && !line.contains("METHOD=NONE")) {
        return Err("Sender ist verschlüsselt".into());
    }
    Ok(Pieces {
        first: value("#EXT-X-MEDIA-SEQUENCE:").unwrap_or(0),
        addresses: list.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')).collect(),
        pause: Duration::from_millis(value("#EXT-X-TARGETDURATION:").unwrap_or(4).clamp(1, 20) * 500),
        ended: list.contains("#EXT-X-ENDLIST"),
    })
}

pub struct Hls {
    agent: Agent,
    list: String,
    /// Schon geholter Ton.
    ready: io::Cursor<Vec<u8>>,
    waiting: VecDeque<String>,
    /// Nummer des nächsten Stücks, das noch nicht bekannt ist.
    next: Option<u64>,
    demuxer: Demuxer,
    pause: Duration,
    ended: bool,
}

impl Hls {
    /// `text` ist die schon geladene Liste unter `address`.
    pub fn open(agent: &Agent, address: &str, text: &str) -> Result<Self, String> {
        let mut hls = Hls {
            agent: agent.clone(),
            list: address.into(),
            ready: io::Cursor::default(),
            waiting: VecDeque::new(),
            next: None,
            demuxer: Demuxer::default(),
            pause: Duration::ZERO,
            ended: false,
        };
        match variant(text) {
            Some(variant) => {
                let (address, text) = load(agent, &resolve(address, variant)?)?;
                hls.list = address;
                hls.learn(&text)?;
            }
            None => hls.learn(text)?,
        }
        Ok(hls)
    }

    fn learn(&mut self, text: &str) -> Result<(), String> {
        let list = pieces(text)?;
        let end = list.first + list.addresses.len() as u64;
        // Beginnt der Server neu zu zählen, fangen auch wir von vorn an.
        let known = self.next.filter(|next| *next <= end);
        let live = if list.ended { list.first } else { end.saturating_sub(BEHIND as u64) };
        let from = known.unwrap_or(live).max(list.first);
        for address in &list.addresses[(from - list.first) as usize..] {
            self.waiting.push_back(resolve(&self.list, address)?);
        }
        self.next = Some(end);
        self.pause = list.pause;
        self.ended = list.ended;
        Ok(())
    }

    /// Holt das nächste Stück; leer heisst zu Ende.
    fn fetch(&mut self) -> Result<Vec<u8>, String> {
        for _ in 0..PATIENCE {
            if let Some(address) = self.waiting.pop_front() {
                let mut data = Vec::new();
                let body = get(&self.agent, &address)?.into_body().into_reader();
                Capped::new(body, PIECE).read_to_end(&mut data).map_err(|e| e.to_string())?;
                // Reine Tonstücke brauchen keinen Umweg; der Decoder überspringt, was davor steht.
                if data.first() != Some(&0x47) {
                    return Ok(data);
                }
                let mut sound = Vec::new();
                self.demuxer.push(&data, &mut sound);
                if !sound.is_empty() {
                    return Ok(sound);
                }
                continue;
            }
            if self.ended {
                return Ok(Vec::new());
            }
            std::thread::sleep(self.pause);
            let (_, text) = load(&self.agent, &self.list)?;
            self.learn(&text)?;
        }
        Err("HLS ohne neuen Ton".into())
    }
}

fn load(agent: &Agent, address: &str) -> Result<(String, String), String> {
    let response = get(agent, address)?;
    let address = crate::stream::landed(&response, address);
    let mut text = String::new();
    Capped::new(response.into_body().into_reader(), LIST).read_to_string(&mut text).map_err(|e| e.to_string())?;
    Ok((address, text))
}

impl Read for Hls {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.ready.read(out)?;
        if n > 0 || out.is_empty() {
            return Ok(n);
        }
        self.ready = io::Cursor::new(self.fetch().map_err(io::Error::other)?);
        self.ready.read(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn picks_the_smallest_version() {
        let list = "#EXTM3U\n#EXT-X-STREAM-INF:PROGRAM-ID=1,BANDWIDTH=2628000,RESOLUTION=1280x720\nhoch.m3u8\n#EXT-X-STREAM-INF:AVERAGE-BANDWIDTH=9,BANDWIDTH=350000\n\ntief.m3u8\n";
        assert_eq!(Some("tief.m3u8"), variant(list));
        assert_eq!(None, variant("#EXTM3U\n#EXTINF:1,\na.ts"));
        assert_eq!(None, variant("#EXT-X-STREAM-INF:BANDWIDTH=1"));
    }

    fn known(hls: &mut Hls, text: &str) -> Vec<String> {
        hls.learn(text).unwrap();
        hls.waiting.drain(..).map(|a| a.replace("https://a/b/", "")).collect()
    }

    #[test]
    fn follows_the_list_without_gaps_or_repeats() {
        let list = |first: u64, count: u64| {
            let lines: String = (first..first + count).map(|n| format!("#EXTINF:1,\n{n}.ts\n")).collect();
            format!("#EXTM3U\n#EXT-X-TARGETDURATION:2\n#EXT-X-MEDIA-SEQUENCE:{first}\n{lines}")
        };
        let mut hls = Hls::open(&crate::stream::agent(), "https://a/b/liste.m3u8", &list(10, 6)).unwrap();
        assert_eq!(Duration::from_secs(1), hls.pause);
        assert_eq!(["13.ts", "14.ts", "15.ts"], &known(&mut hls, &list(10, 6))[..]);
        assert!(known(&mut hls, &list(10, 6)).is_empty());
        assert_eq!(["16.ts"], &known(&mut hls, &list(11, 6))[..]);
        // Nach einer langen Pause fehlen Stücke, und nach einem Neustart zählt der Server von vorn.
        assert_eq!(["30.ts", "31.ts"], &known(&mut hls, &list(30, 2))[..]);
        assert_eq!(["2.ts", "3.ts", "4.ts"], &known(&mut hls, &list(0, 5))[..]);
        assert!(hls.learn("#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\na.ts").is_err());
        assert!(known(&mut hls, "").is_empty());
    }
}
