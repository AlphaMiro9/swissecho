//! Holt einen Sender aus dem Netz und macht Ton daraus, bis niemand mehr zuhört.
use std::io::{self, Read};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, SyncSender, sync_channel};
use std::time::{Duration, Instant};

use swissecho_audio::{Decoder, Icy};
use swissecho_core::Station;
use swissecho_core::capped::Capped;
use swissecho_core::playback::{addresses, retry_delay};
use ureq::{Agent, ResponseExt};
use url::Url;

use crate::episode::Over;
use crate::hls::{Hls, is_hls};
use crate::tape::Tape;

/// Kommt so lange nichts, ist die Verbindung tot, auch wenn es niemand gesagt hat.
pub const SILENCE: Duration = Duration::from_secs(12);
/// Eine Senderliste ist wenige Zeilen lang; mehr lesen wir von einer fremden Adresse nicht.
pub const LIST: u64 = 1_000_000;
/// Lief ein Sender so lange, war die Adresse gut: Ein Aussetzer beginnt wieder von vorn zu zählen.
const STEADY: Duration = Duration::from_secs(10);

pub enum Event {
    /// Ab hier klingt, was zu dieser Sekunde des Vorrats gehört.
    At(f64),
    /// Stereo mit seiner Abtastrate.
    Sound(Vec<f32>, u32),
    /// Länge einer Folge in Sekunden.
    Length(f64),
    /// Eine Folge ist aus; ein Sender endet nie von selbst.
    End(Over),
}

pub fn agent() -> Agent {
    Agent::config_builder()
        .user_agent(concat!("SwissEcho/", env!("CARGO_PKG_VERSION")))
        .timeout_connect(Some(Duration::from_secs(8)))
        .timeout_recv_response(Some(Duration::from_secs(10)))
        .build()
        .into()
}

/// Füllt den Vorrat eines Senders. Läuft im eigenen Faden, verbindet nach Aussetzern neu und endet, sobald er geschlossen ist.
pub fn load(agent: &Agent, station: &Station, thrifty: bool, tape: &Arc<Tape>) {
    let list = addresses(station, thrifty);
    if list.is_empty() {
        return tape.set_trouble();
    }
    let mut attempt = 0;
    loop {
        // Beim ersten Mal dieselbe Adresse, danach reihum die anderen.
        let address = list[(attempt as usize).saturating_sub(1) % list.len()];
        let start = Instant::now();
        if let Err(why) = connect(agent, address, tape) {
            tracing::info!("Verbindung zu Ende: {why}");
        }
        if tape.closed() {
            return;
        }
        if start.elapsed() > STEADY {
            attempt = 0;
        }
        tape.set_trouble();
        std::thread::sleep(retry_delay(attempt));
        if tape.closed() {
            return;
        }
        attempt += 1;
    }
}

/// Holt einen Sender, bis die Verbindung endet.
fn connect(agent: &Agent, address: &str, tape: &Arc<Tape>) -> Result<(), String> {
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
            return fill(Watched::new(Hls::open(agent, &from, &text)?), tape);
        };
        response = get(agent, next)?;
        if is_list(next, &response) {
            return Err("Liste verweist auf eine Liste".into());
        }
    }
    let interval = header(&response, "icy-metaint").parse().unwrap_or(0);
    let titles = tape.clone();
    let body = Watched::new(response.into_body().into_reader());
    fill(Icy::new(body, interval, move |title| titles.title(title)), tape)
}

fn fill(mut source: impl Read, tape: &Tape) -> Result<(), String> {
    tape.split();
    let mut part = vec![0; 8192];
    loop {
        match source.read(&mut part) {
            Ok(0) => return Err("Der Stream ist zu Ende".into()),
            Ok(n) if !tape.write(&part[..n]) => return Err("nicht mehr gebraucht".into()),
            Ok(_) => {}
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// Macht ab der Stelle `from` Ton aus dem Vorrat, bis `stop` gilt oder niemand mehr zuhört.
pub fn decode(tape: &Arc<Tape>, mut from: u64, stop: &Arc<AtomicBool>, out: &SyncSender<Event>) {
    loop {
        if let Err(why) = play(tape, from, stop, out) {
            tracing::info!("{why}");
            // Endet der Ton mitten in einer Verbindung, taugt sie nichts; sonst steht die nächste schon bereit.
            // Wer angehalten wurde, sagt nichts über die Verbindung.
            if !stop.load(Ordering::Relaxed) && !tape.replaced(from) {
                tape.spoil();
            }
        }
        let Some(next) = tape.next_split(from, stop) else { return };
        from = next;
    }
}

fn play(tape: &Arc<Tape>, from: u64, stop: &Arc<AtomicBool>, out: &SyncSender<Event>) -> Result<(), String> {
    let mut decoder = Decoder::open(Box::new(tape.reader(from, stop.clone()))).map_err(|e| e.to_string())?;
    let mut first = Some(tape.time(from));
    loop {
        let mut sound = Vec::new();
        let rate = decoder.next(&mut sound).map_err(|e| e.to_string())?;
        if stop.load(Ordering::Relaxed) || first.take().is_some_and(|time| out.send(Event::At(time)).is_err()) || out.send(Event::Sound(sound, rate)).is_err() {
            return Ok(());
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

pub fn header<'a>(response: &'a Response, name: &str) -> &'a str {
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
pub struct Watched {
    parts: Receiver<io::Result<Vec<u8>>>,
    part: Vec<u8>,
    at: usize,
}

impl Watched {
    pub fn new(mut from: impl Read + Send + 'static) -> Self {
        let (send, parts) = sync_channel(64);
        std::thread::spawn(move || {
            loop {
                let mut part = vec![0; 8192];
                match from.read(&mut part) {
                    Ok(0) => return,
                    Ok(n) => part.truncate(n),
                    Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                    // Abgerissen ist etwas anderes als zu Ende.
                    Err(e) => return drop(send.send(Err(e))),
                }
                if send.send(Ok(part)).is_err() {
                    return;
                }
            }
        });
        Watched { parts, part: Vec::new(), at: 0 }
    }
}

impl Read for Watched {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.wait(out, SILENCE)
    }
}

impl Watched {
    pub fn wait(&mut self, out: &mut [u8], most: Duration) -> io::Result<usize> {
        if self.at == self.part.len() {
            match self.parts.recv_timeout(most) {
                Ok(Err(e)) => return Err(e),
                Ok(Ok(part)) => (self.part, self.at) = (part, 0),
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
