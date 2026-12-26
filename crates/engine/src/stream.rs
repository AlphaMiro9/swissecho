//! Holt einen Sender aus dem Netz und macht Ton daraus, bis niemand mehr zuhört.
use std::io::{self, Read};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use swissecho_audio::{Decoder, Icy};
use swissecho_core::Station;
use swissecho_core::capped::Capped;
use swissecho_core::playback::{addresses, retry_delay};
use ureq::{Agent, ResponseExt};
use url::Url;

use crate::hls::{Hls, is_hls};

/// Kommt so lange nichts, ist die Verbindung tot, auch wenn es niemand gesagt hat.
const SILENCE: Duration = Duration::from_secs(12);
/// Eine Senderliste ist wenige Zeilen lang; mehr lesen wir von einer fremden Adresse nicht.
pub const LIST: u64 = 1_000_000;
/// Lief ein Sender so lange, war die Adresse gut: Ein Aussetzer beginnt wieder von vorn zu zählen.
const STEADY: Duration = Duration::from_secs(10);

pub enum Event {
    /// Stereo mit seiner Abtastrate.
    Sound(Vec<f32>, u32),
    Title(String),
    /// Die Verbindung ist weg, der nächste Versuch läuft.
    Trouble,
}

pub fn agent() -> Agent {
    Agent::config_builder()
        .user_agent(concat!("SwissEcho/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_recv_response(Some(Duration::from_secs(10)))
        .build()
        .into()
}

/// Läuft im eigenen Faden und endet von selbst, sobald der Empfänger weg ist.
pub fn run(agent: &Agent, station: &Station, out: &SyncSender<Event>) {
    let list = addresses(station, false);
    if list.is_empty() {
        let _ = out.send(Event::Trouble);
        return;
    }
    let mut attempt = 0;
    loop {
        // Beim ersten Mal dieselbe Adresse, danach reihum die anderen.
        let address = list[(attempt as usize).saturating_sub(1) % list.len()];
        let start = Instant::now();
        match play(agent, address, out) {
            Ok(Gone) => return,
            Err(why) => tracing::info!("Verbindung zu Ende: {why}"),
        }
        if start.elapsed() > STEADY {
            attempt = 0;
        }
        if out.send(Event::Trouble).is_err() {
            return;
        }
        std::thread::sleep(retry_delay(attempt));
        attempt += 1;
    }
}

/// Niemand hört mehr zu.
struct Gone;

fn play(agent: &Agent, address: &str, out: &SyncSender<Event>) -> Result<Gone, String> {
    let mut response = get(agent, address)?;
    if is_list(address, &response) {
        let from = landed(&response, address);
        let mut text = String::new();
        Capped::new(response.into_body().into_reader(), LIST).read_to_string(&mut text).map_err(|e| e.to_string())?;
        // Manche verpacken einen gewöhnlichen Strom als HLS; ohne Umweg über Stücke spielt er sofort.
        let Some(next) = first_address(&text) else {
            if !is_hls(&text) {
                return Err("Liste ohne lesbare Adresse".into());
            }
            return sound(Watched::new(Hls::open(agent, &from, &text)?), out);
        };
        response = get(agent, next)?;
        if is_list(next, &response) {
            return Err("Liste verweist auf eine Liste".into());
        }
    }
    let interval = header(&response, "icy-metaint").parse().unwrap_or(0);
    let titles = out.clone();
    let body = Watched::new(response.into_body().into_reader());
    sound(Icy::new(body, interval, move |title| drop(titles.send(Event::Title(title)))), out)
}

fn sound(source: impl Read + Send + 'static, out: &SyncSender<Event>) -> Result<Gone, String> {
    let mut decoder = Decoder::open(Box::new(source)).map_err(|e| e.to_string())?;
    loop {
        let mut sound = Vec::new();
        match decoder.next(&mut sound) {
            Ok(rate) if out.send(Event::Sound(sound, rate)).is_err() => return Ok(Gone),
            Ok(_) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}

pub type Response = ureq::http::Response<ureq::Body>;

pub fn get(agent: &Agent, address: &str) -> Result<Response, String> {
    agent.get(address).header("Icy-MetaData", "1").call().map_err(|e| e.to_string())
}

/// Wo die Anfrage nach Weiterleitungen gelandet ist; darauf beziehen sich die Adressen in einer Liste.
pub fn landed(response: &Response, asked: &str) -> String {
    let uri = response.get_uri().to_string();
    if uri.starts_with("http") { uri } else { asked.into() }
}

pub fn resolve(base: &str, address: &str) -> Result<String, String> {
    Url::parse(base).and_then(|base| base.join(address)).map(Into::into).map_err(|e| e.to_string())
}

fn header<'a>(response: &'a Response, name: &str) -> &'a str {
    response.headers().get(name).and_then(|v| v.to_str().ok()).unwrap_or("").trim()
}

fn is_list(address: &str, response: &Response) -> bool {
    let path = address.split(['?', '#']).next().unwrap_or(address);
    header(response, "content-type").contains("mpegurl") || [".m3u", ".m3u8"].iter().any(|end| path.ends_with(end))
}

/// Die erste Adresse einer Liste, sofern sie selbst ein Strom ist und kein Stück eines HLS-Senders.
fn first_address(list: &str) -> Option<&str> {
    let line = list.lines().map(str::trim).find(|line| !line.is_empty() && !line.starts_with('#'))?;
    let path = line.split('?').next()?;
    let plain = ["http://", "https://"].iter().any(|start| line.starts_with(start));
    let piece = [".m3u8", ".ts", ".m4s"].iter().any(|end| path.ends_with(end)) || (path.ends_with(".aac") && is_hls(list));
    (plain && !piece).then_some(line)
}

/// Liest in einem eigenen Faden vor und merkt, wenn die Leitung still wird. Der Vorrat ist begrenzt, damit ein
/// schneller Server weder Speicher noch Datenvolumen füllt.
struct Watched {
    parts: Receiver<Vec<u8>>,
    part: Vec<u8>,
    at: usize,
}

impl Watched {
    fn new(mut from: impl Read + Send + 'static) -> Self {
        let (send, parts) = sync_channel(64);
        std::thread::spawn(move || {
            loop {
                let mut part = vec![0; 8192];
                match from.read(&mut part) {
                    Ok(0) => return,
                    Ok(n) => part.truncate(n),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    Err(_) => return,
                }
                if send.send(part).is_err() {
                    return;
                }
            }
        });
        Watched { parts, part: Vec::new(), at: 0 }
    }
}

impl Read for Watched {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        if self.at == self.part.len() {
            match self.parts.recv_timeout(SILENCE) {
                Ok(part) => (self.part, self.at) = (part, 0),
                Err(RecvTimeoutError::Disconnected) => return Ok(0),
                Err(RecvTimeoutError::Timeout) => return Err(io::ErrorKind::TimedOut.into()),
            }
        }
        let n = out.len().min(self.part.len() - self.at);
        out[..n].copy_from_slice(&self.part[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_lead_to_a_stream_but_not_to_pieces() {
        assert_eq!(Some("https://a/x.mp3"), first_address("#EXTM3U\r\n#EXTINF:-1,T\r\nhttps://a/x.mp3\r\nhttps://b\r\n"));
        assert_eq!(Some("https://a/x.aac"), first_address("https://a/x.aac"));
        for wrong in ["", "#EXTM3U", "teil1.ts", "https://a/1.ts?x", "https://a/b.m3u8", "file:///etc/passwd", "#EXT-X-TARGETDURATION:4\nhttps://a/1.aac"] {
            assert_eq!(None, first_address(wrong), "{wrong}");
        }
    }
}
