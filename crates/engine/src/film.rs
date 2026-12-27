//! Das Video zu einer Folge. Sein Ton spielt wie jede Folge; ein eigener Faden rechnet die Bilder dazu voraus, und
//! [`Screen`] zeigt immer jenes, zu dem gerade der Ton klingt.
use std::collections::VecDeque;
use std::io::{self, Read};
use std::sync::atomic::Ordering;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use swissecho_audio::{CHANNELS, Decoder, Demuxer, Fault};
use swissecho_core::capped::Capped;
use swissecho_core::playback::retry_delay;
use swissecho_video::{File, Picture, Unit, units};
use ureq::Agent;

use crate::remote::{Link, Remote};
use crate::stream::{LIST, get, landed, resolve};

/// So viele Bilder liegen bereit. Bei 1080p sind das 75 MB.
const READY: usize = 24;
/// So lange wartet der Ton höchstens auf das erste Bild; danach geht er ohne weiter.
const PATIENCE: Duration = Duration::from_secs(6);
/// Ein Stück dauert einige Sekunden; was weit darüber liegt, ist keines.
const PIECE: u64 = 60_000_000;
/// Mit so vielen Zeilen beginnt es: scharf genug für jedes Fenster und schnell da.
const START: u32 = 720;
/// Mehr rechnet nicht jeder Computer flüssig.
const MOST: u32 = 1080;
/// Wer Daten sparen will, sieht es kleiner.
const THRIFTY: u32 = 480;
/// In einer Datei liegen ganze Bilder höchstens etwa so viele Sekunden auseinander.
const KEYS: f64 = 10.0;
/// So oft wird ein Stück versucht, bevor es fehlt.
const TRIES: u32 = 3;

/// Zu welcher Sekunde des Videos der Ton klingt, der in diesem Moment zu hören ist.
#[derive(Clone, Copy)]
struct Clock {
    at: Instant,
    place: f64,
    /// 0 heisst angehalten.
    speed: f64,
}

impl Clock {
    fn now(&self) -> f64 {
        let past = Instant::now().saturating_duration_since(self.at).as_secs_f64();
        let ahead = self.at.saturating_duration_since(Instant::now()).as_secs_f64();
        self.place + (past - ahead) * self.speed
    }
}

struct Inner {
    /// Wechselt mit jedem Sprung und am Ende: Bilder der alten Stelle kommen dann nicht mehr an.
    turn: u64,
    open: bool,
    clock: Clock,
    since: Instant,
    frames: VecDeque<Arc<Picture>>,
    /// Was zuletzt zu sehen war.
    last: Option<Arc<Picture>>,
    /// Ob seit dem letzten Sprung ein Bild kam oder keines mehr kommt.
    begun: bool,
    failed: bool,
}

/// Der gemeinsame Ort für Wiedergabe, Bilder und Fenster.
#[derive(Clone)]
pub struct Screen(Arc<(Mutex<Inner>, Condvar)>);

impl Default for Screen {
    fn default() -> Self {
        let now = Instant::now();
        let clock = Clock { at: now, place: 0.0, speed: 0.0 };
        Screen(Arc::new((Mutex::new(Inner { turn: 0, open: false, clock, since: now, frames: VecDeque::new(), last: None, begun: true, failed: false }), Condvar::new())))
    }
}

impl Screen {
    fn inner(&self) -> MutexGuard<'_, Inner> {
        self.0.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Das Bild zu dem, was in diesem Moment aus dem Lautsprecher kommt.
    pub fn now(&self) -> Option<Arc<Picture>> {
        let mut inner = self.inner();
        // Um ein halbes Bild zu früh stört niemanden, ein ruckelndes schon.
        let place = inner.clock.now() + 0.02;
        while inner.frames.front().is_some_and(|picture| picture.time <= place) {
            inner.last = inner.frames.pop_front();
            self.0.1.notify_all();
        }
        inner.last.clone()
    }

    /// Wann das nächste Bild fällig ist. Steht das Video, gibt es keines.
    pub fn due(&self) -> Option<Instant> {
        let inner = self.inner();
        let now = Instant::now();
        if inner.open && !inner.begun {
            return Some(now + Duration::from_millis(40));
        }
        // Nicht öfter als ein Bildschirm es zeigt, und auch ohne Vorrat bald wieder.
        let wait = inner.frames.front().map_or(0.04, |next| (next.time - inner.clock.now()) / inner.clock.speed.max(0.1));
        (inner.clock.speed > 0.0).then(|| now + Duration::from_secs_f64(wait.clamp(0.008, 0.04)))
    }

    /// Ein stehendes Bild, zum Anschauen ohne Wiedergabe.
    pub fn still(picture: Picture) -> Self {
        let screen = Screen::default();
        screen.inner().last = Some(Arc::new(picture));
        screen
    }

    /// Ob noch das erste Bild einer Stelle fehlt.
    pub fn loading(&self) -> bool {
        let inner = self.inner();
        inner.open && !inner.begun
    }

    /// Ob der Ton auf das Bild warten soll.
    pub(crate) fn holds(&self) -> bool {
        let inner = self.inner();
        inner.open && !inner.begun && inner.since.elapsed() < PATIENCE
    }

    fn renew(&self, open: bool, place: f64) {
        let mut inner = self.inner();
        inner.turn += 1;
        inner.open = open;
        inner.clock = Clock { at: Instant::now(), place, speed: 0.0 };
        inner.since = Instant::now();
        inner.frames.clear();
        (inner.begun, inner.failed) = (false, false);
        if !open {
            inner.last = None;
        }
        self.0.1.notify_all();
    }

    pub(crate) fn start(&self, place: f64) {
        self.renew(false, place);
        self.renew(true, place);
    }

    pub(crate) fn seek(&self, place: f64) {
        if self.inner().open {
            self.renew(true, place);
        }
    }

    pub(crate) fn stop(&self) {
        if self.inner().open {
            self.renew(false, 0.0);
        }
    }

    /// `place` klingt zur Zeit `at`.
    pub(crate) fn follow(&self, at: Instant, place: f64, speed: f64) {
        self.inner().clock = Clock { at, place, speed };
    }

    pub(crate) fn freeze(&self) {
        let mut inner = self.inner();
        inner.clock = Clock { at: Instant::now(), place: inner.clock.now(), speed: 0.0 };
    }

    fn turn(&self) -> u64 {
        self.inner().turn
    }

    fn place(&self) -> f64 {
        self.inner().clock.now()
    }

    /// Legt ein Bild bereit und wartet, bis Platz ist. `false`: Es gilt inzwischen eine andere Stelle.
    fn put(&self, turn: u64, picture: Picture) -> bool {
        let mut inner = self.inner();
        while inner.turn == turn && inner.frames.len() >= READY {
            inner = self.0.1.wait(inner).unwrap_or_else(|e| e.into_inner());
        }
        if inner.turn != turn {
            return false;
        }
        inner.frames.push_back(Arc::new(picture));
        inner.begun = true;
        true
    }

    /// Ob zu dieser Stelle gar kein Bild kam.
    pub(crate) fn failed(&self) -> bool {
        self.inner().failed
    }

    /// Es kommt kein Bild mehr. Wartet auf eine neue Stelle; `false` heisst Schluss.
    fn rest(&self, turn: u64) -> bool {
        let mut inner = self.inner();
        if inner.turn == turn {
            inner.failed = !inner.begun;
            inner.begun = true;
        }
        while inner.turn == turn {
            inner = self.0.1.wait(inner).unwrap_or_else(|e| e.into_inner());
        }
        inner.open
    }
}

/// Ein Teil einer Datei: erstes und letztes Byte.
type Range = Option<(u64, u64)>;

#[derive(Clone, Debug, PartialEq)]
struct Piece {
    start: f64,
    length: f64,
    address: String,
    range: Range,
    /// Bei MP4 gehört vor jedes Stück derselbe Kopf.
    head: Option<(String, Range)>,
}

/// Wert einer Angabe wie `BANDWIDTH=5` oder `URI="…"`.
fn value<'a>(line: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = line.split_once(':')?.1;
    loop {
        let (key, tail) = rest.split_once('=')?;
        let (found, next) = match tail.strip_prefix('"') {
            Some(quoted) => quoted.split_once('"').map(|(found, next)| (found, next.trim_start_matches(',')))?,
            None => tail.split_once(',').unwrap_or((tail, "")),
        };
        if key.trim() == name {
            return Some(found);
        }
        rest = next;
    }
}

/// «Länge@Anfang»; ohne Anfang geht es dort weiter, wo das vorige aufhörte.
fn range(text: &str, after: u64) -> Range {
    let (length, start) = text.split_once('@').map_or((text, None), |(length, start)| (length, start.trim().parse().ok()));
    let start: u64 = start.unwrap_or(after);
    Some((start, start.checked_add(length.trim().parse::<u64>().ok()?)?.checked_sub(1)?))
}

fn pieces(base: &str, text: &str) -> Result<Vec<Piece>, String> {
    let (mut list, mut head, mut start, mut length, mut part, mut after) = (Vec::new(), None, 0.0, 0.0, None, 0);
    for line in text.lines().map(str::trim) {
        if let Some(info) = line.strip_prefix("#EXTINF:") {
            length = info.split(',').next().and_then(|n| n.trim().parse::<f64>().ok()).filter(|n| (0.0..600.0).contains(n)).unwrap_or(0.0);
        } else if let Some(bytes) = line.strip_prefix("#EXT-X-BYTERANGE:") {
            part = range(bytes, after);
        } else if line.starts_with("#EXT-X-MAP:") {
            let address = resolve(base, value(line, "URI").ok_or("Kopf ohne Adresse")?)?;
            head = Some((address, value(line, "BYTERANGE").and_then(|bytes| range(bytes, 0))));
        } else if line.starts_with("#EXT-X-KEY:") && !line.contains("METHOD=NONE") {
            return Err("Video ist verschlüsselt".into());
        } else if !line.is_empty() && !line.starts_with('#') {
            let range = part.take();
            after = range.map_or(0, |(_, last): (u64, u64)| last + 1);
            list.push(Piece { start, length, address: resolve(base, line)?, range, head: head.clone() });
            start += length;
        }
    }
    if list.is_empty() { Err("Liste ohne Stücke".into()) } else { Ok(list) }
}

/// Welches Stück diese Sekunde enthält.
fn at(list: &[Piece], place: f64) -> usize {
    list.partition_point(|piece| piece.start <= place).saturating_sub(1)
}

/// Eine Fassung des Videos. Ihre Liste kommt erst, wenn sie gebraucht wird.
struct Level {
    height: u32,
    address: String,
    pieces: OnceLock<Vec<Piece>>,
}

impl Level {
    fn new(height: u32, address: String) -> Self {
        Level { height, address, pieces: OnceLock::new() }
    }

    fn pieces(&self, agent: &Agent) -> Result<&[Piece], String> {
        if self.pieces.get().is_none() {
            let (base, text) = open(agent, &self.address)?.ok_or("Stücke statt einer Liste")?;
            let _ = self.pieces.set(pieces(&base, &text)?);
        }
        Ok(self.pieces.get().map_or(&[], Vec::as_slice))
    }
}

/// Die Liste hinter dieser Adresse und wo sie wirklich liegt; nichts, wenn dort schon das Video selbst beginnt.
fn open(agent: &Agent, address: &str) -> Result<Option<(String, String)>, String> {
    let answer = get(agent, address)?;
    let base = landed(&answer, address);
    let mut body = Capped::new(answer.into_body().into_reader(), LIST);
    let mut data = Vec::new();
    (&mut body).take(16).read_to_end(&mut data).map_err(|e| e.to_string())?;
    if !data.starts_with(b"#EXTM3U") && !data.starts_with("\u{feff}#EXTM3U".as_bytes()) {
        return Ok(None);
    }
    body.read_to_end(&mut data).map_err(|e| e.to_string())?;
    Ok(Some((base, String::from_utf8_lossy(&data).into_owned())))
}

/// Alle Fassungen mit Bild, die kleinste zuerst, und die Liste des Tons.
fn levels(base: &str, text: &str) -> Result<(Vec<Level>, String), String> {
    let mut levels = Vec::new();
    let mut lines = text.lines().map(str::trim);
    while let Some(line) = lines.next() {
        if !line.starts_with("#EXT-X-STREAM-INF:") {
            continue;
        }
        let Some(address) = lines.by_ref().find(|line| !line.is_empty() && !line.starts_with('#')) else { break };
        let height = value(line, "RESOLUTION").and_then(|size| size.split_once('x')?.1.parse().ok());
        // Neuere Verfahren als H.264 kann der Decoder nicht.
        let known = value(line, "CODECS").is_none_or(|codecs| codecs.contains("avc1") || codecs.contains("avc3"));
        if let (Some(height), true) = (height, known) {
            levels.push(Level::new(height, resolve(base, address)?));
        }
    }
    levels.sort_by_key(|level| level.height);
    levels.dedup_by_key(|level| level.height);
    let voices = || text.lines().map(str::trim).filter(|line| line.starts_with("#EXT-X-MEDIA:") && value(line, "TYPE") == Some("AUDIO"));
    let voice = voices().find(|line| value(line, "DEFAULT") == Some("YES")).or_else(|| voices().next()).and_then(|line| value(line, "URI"));
    let small = levels.first().ok_or("Kein Bild, das sich zeigen lässt")?;
    // Ohne eigene Liste steckt der Ton in den Stücken mit dem Bild; in den kleinsten kostet er am wenigsten.
    let sound = voice.map_or_else(|| Ok(small.address.clone()), |voice| resolve(base, voice))?;
    Ok((levels, sound))
}

fn fetch(agent: &Agent, address: &str, range: Range) -> Result<Vec<u8>, String> {
    let request = agent.get(address);
    let request = if let Some((first, last)) = range { request.header("Range", format!("bytes={first}-{last}")) } else { request };
    let answer = request.call().map_err(|e| e.to_string())?;
    let whole = answer.status() != 206;
    let mut body = Capped::new(answer.into_body().into_reader(), PIECE);
    let mut data = Vec::new();
    match range {
        // Der Server kennt keine Teile und schickt alles.
        Some((first, last)) if whole => {
            io::copy(&mut (&mut body).take(first), &mut io::sink()).map_err(|e| e.to_string())?;
            body.take(last - first + 1).read_to_end(&mut data)
        }
        _ => body.read_to_end(&mut data),
    }
    .map_err(|e| e.to_string())?;
    Ok(data)
}

/// Der Ton der Liste ab einem Stück, als ein einziger Strom.
struct Chain {
    agent: Agent,
    list: Arc<[Piece]>,
    next: usize,
    link: Link,
    ready: io::Cursor<Vec<u8>>,
    demuxer: Demuxer,
    begun: bool,
}

impl Chain {
    /// Holt etwas, bis es klappt oder niemand mehr wartet.
    fn fetch(&self, address: &str, range: Range) -> io::Result<Vec<u8>> {
        let mut attempt = 0;
        loop {
            if self.link.interrupted() {
                return Err(io::Error::other("unterbrochen"));
            }
            match fetch(&self.agent, address, range) {
                Ok(data) => {
                    self.link.trouble.store(false, Ordering::Relaxed);
                    return Ok(data);
                }
                Err(why) => tracing::info!("Ton des Videos: {why}"),
            }
            self.link.trouble.store(true, Ordering::Relaxed);
            let end = Instant::now() + retry_delay(attempt);
            while Instant::now() < end && !self.link.interrupted() {
                std::thread::sleep(Duration::from_millis(100));
            }
            attempt += 1;
        }
    }
}

impl Read for Chain {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        loop {
            let n = self.ready.read(out)?;
            if n > 0 || out.is_empty() {
                return Ok(n);
            }
            let list = self.list.clone();
            let Some(piece) = list.get(self.next) else { return Ok(0) };
            let mut data = Vec::new();
            if let (false, Some((address, range))) = (self.begun, &piece.head) {
                data = self.fetch(address, *range)?;
            }
            data.extend(self.fetch(&piece.address, piece.range)?);
            self.begun = true;
            self.next += 1;
            if data.first() == Some(&0x47) {
                let mut sound = Vec::new();
                self.demuxer.push(&data, &mut sound);
                data = sound;
            }
            self.ready = io::Cursor::new(data);
        }
    }
}

/// Der Ton eines Videos aus Stücken.
pub struct Sound {
    agent: Agent,
    list: Arc<[Piece]>,
    link: Link,
    decoder: Option<Decoder>,
    /// So viele Sekunden am Anfang des Stücks gehören noch nicht dazu.
    skip: f64,
}

impl Sound {
    pub fn duration(&self) -> f64 {
        self.list.last().map_or(0.0, |piece| piece.start + piece.length)
    }

    pub fn seek(&mut self, seconds: f64) -> Result<f64, Fault> {
        let next = at(&self.list, seconds);
        let chain = Chain { agent: self.agent.clone(), list: self.list.clone(), next, link: self.link.clone(), ready: io::Cursor::default(), demuxer: Demuxer::default(), begun: false };
        self.decoder = Some(Decoder::open(Box::new(chain))?);
        self.skip = seconds - self.list[next].start;
        Ok(seconds)
    }

    pub fn next(&mut self, out: &mut Vec<f32>) -> Result<u32, Fault> {
        let decoder = self.decoder.as_mut().ok_or(Fault::Ended)?;
        loop {
            let rate = decoder.next(out)?;
            let length = (out.len() / CHANNELS) as f64 / f64::from(rate);
            if self.skip < length {
                out.drain(..(self.skip.max(0.0) * f64::from(rate)) as usize * CHANNELS);
                self.skip = 0.0;
                return Ok(rate);
            }
            self.skip -= length;
        }
    }
}

/// Öffnet ein Video und beginnt, seine Bilder zu rechnen. Zurück kommt der Ton; nichts heisst, dass er in derselben Datei steckt.
pub fn play(agent: &Agent, url: &str, link: &Link, screen: &Screen, thrifty: bool) -> Result<Option<Sound>, String> {
    let Some((base, text)) = open(agent, url)? else {
        let (agent, url, screen) = (agent.clone(), url.to_owned(), screen.clone());
        std::thread::spawn(move || file(&agent, &url, &screen));
        return Ok(None);
    };
    let (levels, sound) = if text.contains("#EXT-X-STREAM-INF:") {
        levels(&base, &text)?
    } else {
        let only = Level::new(START, url.into());
        let _ = only.pieces.set(pieces(&base, &text)?);
        (vec![only], url.into())
    };
    let sound = Level::new(0, sound);
    let list = sound.pieces(agent)?.into();
    let film = Film { agent: agent.clone(), levels, most: if thrifty { THRIFTY } else { MOST } };
    let screen = screen.clone();
    std::thread::spawn(move || Arc::new(film).run(&screen));
    Ok(Some(Sound { agent: agent.clone(), list, link: link.clone(), decoder: None, skip: 0.0 }))
}

struct Film {
    agent: Agent,
    levels: Vec<Level>,
    /// Höchste Fassung in Zeilen.
    most: u32,
}

/// Ein geholtes Stück und wie lange das dauerte.
struct Got {
    level: usize,
    piece: Piece,
    units: Result<Vec<Unit>, String>,
    took: Duration,
}

impl Film {
    fn best(&self, height: u32) -> usize {
        self.levels.iter().rposition(|level| level.height <= height).unwrap_or(0)
    }

    /// Holt das Stück dieser Sekunde in einem eigenen Faden, während das vorige noch gerechnet wird.
    fn ask(self: &Arc<Self>, level: usize, place: f64) -> JoinHandle<Option<Got>> {
        let film = self.clone();
        std::thread::spawn(move || {
            let start = Instant::now();
            let mut found = Err(String::new());
            for attempt in 0..TRIES {
                if attempt > 0 {
                    std::thread::sleep(retry_delay(attempt - 1));
                }
                found = film.levels[level].pieces(&film.agent).and_then(|list| {
                    let piece = &list[at(list, place)];
                    let mut data = match &piece.head {
                        Some((address, range)) => fetch(&film.agent, address, *range)?,
                        None => Vec::new(),
                    };
                    data.extend(fetch(&film.agent, &piece.address, piece.range)?);
                    Ok((piece.clone(), data))
                });
                if found.is_ok() {
                    break;
                }
            }
            let took = start.elapsed();
            let (piece, data) = found.inspect_err(|why| tracing::warn!("Video: {why}")).ok()?;
            Some(Got { level, piece, units: units(data), took })
        })
    }

    fn run(self: Arc<Self>, screen: &Screen) {
        let most = self.best(self.most);
        let mut level = self.best(START.min(self.most));
        loop {
            let turn = screen.turn();
            level = self.show(screen, turn, level, most);
            if !screen.rest(turn) {
                return;
            }
        }
    }

    /// Rechnet ab der jetzigen Stelle, bis eine andere gilt oder das Video zu Ende ist. Zurück kommt die passende Fassung.
    fn show(self: &Arc<Self>, screen: &Screen, turn: u64, mut level: usize, most: usize) -> usize {
        let from = screen.place();
        let Ok(mut decoder) = swissecho_video::Decoder::new().inspect_err(|e| tracing::error!("Video: {e}")) else { return level };
        let mut shown = None;
        let mut waiting = Some(self.ask(level, from));
        while let Some(asked) = waiting.take() {
            let Ok(Some(got)) = asked.join() else { return level };
            if screen.turn() != turn {
                return level;
            }
            let end = got.piece.start + got.piece.length;
            // Kam das Bild ins Hintertreffen, etwa weil niemand hinsah, geht es dort weiter, wo der Ton ist.
            let next = screen.place().max(end + 0.001);
            if self.levels[level].pieces(&self.agent).is_ok_and(|list| list.last().is_some_and(|last| next < last.start + last.length)) {
                waiting = Some(self.ask(level, next));
            }
            if shown.is_some_and(|old| old != got.level) {
                for picture in decoder.rest() {
                    screen.put(turn, picture);
                }
                match swissecho_video::Decoder::new() {
                    Ok(new) => decoder = new,
                    Err(_) => return level,
                }
            }
            shown = Some(got.level);
            let mut work = Duration::ZERO;
            for mut unit in got.units.inspect_err(|e| tracing::warn!("Video: {e}")).unwrap_or_default() {
                unit.time += got.piece.start;
                let start = Instant::now();
                let picture = decoder.decode(&unit, from - 0.04);
                work += start.elapsed();
                if picture.is_some_and(|picture| !screen.put(turn, picture)) {
                    return level;
                }
            }
            // Reicht Netz oder Rechner nur knapp, wird das Bild kleiner; ist reichlich Luft, wird es schärfer.
            let load = got.took.max(work).as_secs_f64() / got.piece.length.max(1.0);
            if got.level == level {
                level = if load > 0.7 { level.saturating_sub(1) } else if load < 0.25 { (level + 1).min(most) } else { level };
            }
        }
        for picture in decoder.rest() {
            screen.put(turn, picture);
        }
        level
    }
}

/// Ein Video in einer einzigen Datei; sie wird ein zweites Mal gelesen, denn der Ton ist dem Bild immer voraus.
fn file(agent: &Agent, url: &str, screen: &Screen) {
    let link = Link::default();
    let mut film = match Remote::open(agent, url, link).map_err(|e| e.to_string()).and_then(|remote| File::open(Box::new(remote))) {
        Ok(film) => Some(film),
        Err(why) => {
            tracing::warn!("Video: {why}");
            None
        }
    };
    loop {
        let turn = screen.turn();
        let from = screen.place();
        if let (Some(film), Ok(mut decoder)) = (&mut film, swissecho_video::Decoder::new())
            && film.seek((from - KEYS).max(0.0)).inspect_err(|why| tracing::warn!("Video: {why}")).is_ok()
        {
            while screen.turn() == turn {
                let Some(unit) = film.next() else {
                    for picture in decoder.rest() {
                        screen.put(turn, picture);
                    }
                    break;
                };
                if decoder.decode(&unit, from - 0.04).is_some_and(|picture| !screen.put(turn, picture)) {
                    break;
                }
            }
        }
        if !screen.rest(turn) {
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MASTER: &str = "#EXTM3U
#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"audio\",NAME=\"Deutsch, Schweiz\",DEFAULT=YES,URI=\"ton.m3u8\"
#EXT-X-STREAM-INF:BANDWIDTH=128000,CODECS=\"mp4a.40.2\",AUDIO=\"audio\"
ton.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=3000000,RESOLUTION=1280x720,CODECS=\"avc1.640028,mp4a.40.2\",AUDIO=\"audio\"
/720.m3u8?a=1
#EXT-X-I-FRAME-STREAM-INF:BANDWIDTH=68995,RESOLUTION=426x240,CODECS=\"avc1.640028\",URI=\"i.m3u8\"
#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=640x360,CODECS=\"avc1.640028,mp4a.40.2\",AUDIO=\"audio\"
360.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=900000,RESOLUTION=3840x2160,CODECS=\"hvc1.2.4.L153\",AUDIO=\"audio\"
2160.m3u8
";

    #[test]
    fn finds_every_version_it_can_show() {
        let (found, sound) = levels("https://e.org/a/film.m3u8", MASTER).unwrap();
        let found: Vec<_> = found.iter().map(|level| (level.height, level.address.as_str())).collect();
        assert_eq!(vec![(360, "https://e.org/a/360.m3u8"), (720, "https://e.org/720.m3u8?a=1")], found);
        assert_eq!("https://e.org/a/ton.m3u8", sound);
        let mixed = MASTER.lines().filter(|line| !line.contains("TYPE=AUDIO")).collect::<Vec<_>>().join("\n");
        assert_eq!("https://e.org/a/360.m3u8", levels("https://e.org/a/film.m3u8", &mixed).unwrap().1);
        assert!(levels("https://e.org/", "#EXTM3U\n#EXT-X-STREAM-INF:BANDWIDTH=1,CODECS=\"mp4a.40.2\"\nton.m3u8").is_err());
    }

    #[test]
    fn cuts_a_list_into_pieces() {
        let list = "#EXTM3U\n#EXT-X-MAP:URI=\"f.mp4\",BYTERANGE=\"868@0\"\n#EXTINF:6.0,\n#EXT-X-BYTERANGE:100@868\nf.mp4\n#EXTINF:4.5,x\n#EXT-X-BYTERANGE:50\nf.mp4\n#EXT-X-ENDLIST";
        let found = pieces("https://e.org/a/l.m3u8", list).unwrap();
        let head = Some(("https://e.org/a/f.mp4".to_owned(), Some((0, 867))));
        let piece = |start, length, range| Piece { start, length, address: "https://e.org/a/f.mp4".into(), range: Some(range), head: head.clone() };
        assert_eq!(vec![piece(0.0, 6.0, (868, 967)), piece(6.0, 4.5, (968, 1017))], found);
        assert_eq!([0, 0, 1, 1], [0.0, 5.9, 6.0, 99.0].map(|place| at(&found, place)));
        for bad in ["", "#EXTM3U", "#EXT-X-KEY:METHOD=AES-128,URI=\"k\"\na.ts"] {
            assert!(pieces("https://e.org/", bad).is_err(), "{bad}");
        }
    }

    fn picture(time: f64) -> Picture {
        Picture { time, ..Default::default() }
    }

    #[test]
    fn shows_the_picture_that_belongs_to_the_sound() {
        let screen = Screen::default();
        assert!(!screen.holds() && screen.now().is_none());
        screen.start(10.0);
        assert!(screen.holds() && screen.loading());
        let turn = screen.turn();
        for i in 0..10 {
            assert!(screen.put(turn, picture(10.0 + f64::from(i) * 0.04)));
        }
        assert!(!screen.holds() && !screen.loading());
        let shown = || screen.now().unwrap().time;
        assert_eq!(10.0, shown());
        // Was erst in einer Fünftelsekunde klingt, ist noch nicht zu sehen.
        screen.follow(Instant::now() + Duration::from_millis(200), 10.3, 1.0);
        assert!((10.07..10.13).contains(&shown()), "{}", shown());
        screen.freeze();
        let still = shown();
        std::thread::sleep(Duration::from_millis(60));
        assert_eq!(still, shown());
        // Nach einem Sprung bleibt das alte Bild stehen, bis das neue da ist; das alte Rechnen hört auf.
        screen.seek(50.0);
        assert!(!screen.put(turn, picture(10.5)) && screen.loading());
        assert_eq!(still, shown());
        assert!(screen.put(screen.turn(), picture(50.0)));
        assert_eq!(50.0, shown());
        screen.stop();
        assert!(screen.now().is_none() && !screen.loading());
    }
}
