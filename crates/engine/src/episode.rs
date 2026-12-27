//! Spielt eine Folge: aus dem Netz oder von der Platte, von jeder Stelle aus.
use std::fs::File;
use std::path::PathBuf;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{Receiver, Sender, SyncSender, channel, sync_channel};
use std::time::Instant;

use swissecho_audio::{Decoder, Fault};
use ureq::Agent;

use crate::film::{self, Screen, Sound};
use crate::remote::{Link, Remote};
use crate::stream::Event;
use crate::voice::Voice;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Clip {
    pub url: String,
    /// Die geladene Datei; fehlt sie, spielt die Folge aus dem Netz.
    pub file: Option<PathBuf>,
    /// Ab dieser Sekunde.
    pub from: f64,
    /// Was ein Chromecast dazu anzeigt.
    pub title: String,
    pub show: String,
    pub image: String,
    /// Adresse des Videos, wenn es zu sehen sein soll. Dann kommt auch der Ton von dort, sonst liefen beide auseinander.
    pub film: String,
    /// Für das Bild wenig Daten verbrauchen.
    pub thrifty: bool,
}

/// Wie eine Folge ausging.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Over {
    Finished,
    /// Die Datei gibt es nicht oder sie ist unlesbar.
    Broken,
}

/// Der Wunsch, ab einer Stelle zu hören. Jeder hat seinen eigenen Kanal: Von der alten Stelle kommt nichts mehr nach.
struct Wish {
    number: u64,
    at: f64,
    out: SyncSender<Event>,
}

pub struct Episode {
    pub voice: Voice,
    pub paused: bool,
    /// Länge laut Datei in Sekunden.
    pub length: Option<f64>,
    /// Alles ist gelesen; der Rest klingt noch aus der Ausgabe.
    pub over: Option<(Instant, Over)>,
    pub link: Link,
    wishes: Sender<Wish>,
}

impl Episode {
    pub fn start(agent: &Agent, clip: Clip, speed: f64, screen: &Screen) -> Self {
        let link = Link::default();
        let (wishes, inbox) = channel();
        let (out, events) = sync_channel(32);
        let mut voice = Voice::new(events, speed);
        voice.position = clip.from;
        let first = Wish { number: 0, at: clip.from, out };
        let (agent, own, screen) = (agent.clone(), link.clone(), screen.clone());
        std::thread::spawn(move || serve(&agent, &clip, &own, &screen, first, &inbox));
        Episode { voice, paused: false, length: None, over: None, link, wishes }
    }

    /// Springt und nennt die Stelle, die gilt.
    pub fn seek(&mut self, seconds: f64) -> f64 {
        // Knapp vor dem Schluss bleibt etwas zu hören.
        let end = self.length.map_or(f64::MAX, |length| (length - 1.0).max(0.0));
        let at = seconds.clamp(0.0, end);
        let (out, events) = sync_channel(32);
        let number = self.link.wish.fetch_add(1, Ordering::AcqRel) + 1;
        let _ = self.wishes.send(Wish { number, at, out });
        self.voice.jump(events, at);
        self.over = None;
        at
    }
}

impl Drop for Episode {
    fn drop(&mut self) {
        self.link.wish.store(u64::MAX, Ordering::Release);
    }
}

/// Erfüllt Wünsche, bis die Folge verlassen wird.
fn serve(agent: &Agent, clip: &Clip, link: &Link, screen: &Screen, first: Wish, inbox: &Receiver<Wish>) {
    let mut decoder = None;
    let mut wish = first;
    loop {
        link.serving.store(wish.number, Ordering::Release);
        let end = play(agent, clip, link, screen, &mut decoder, &wish);
        if !link.interrupted() {
            if let Err(why) = &end {
                tracing::warn!("Folge: {why}");
                decoder = None;
            }
            let _ = wish.out.send(Event::End(if end.is_ok() { Over::Finished } else { Over::Broken }));
        }
        let Ok(next) = inbox.recv() else { return };
        wish = inbox.try_iter().last().unwrap_or(next);
    }
}

/// Woher der Ton kommt.
enum Source {
    // Der Decoder ist gross; so bleibt die Auswahl selbst klein.
    File(Box<Decoder>),
    Film(Box<Sound>),
}

impl Source {
    fn duration(&self) -> Option<f64> {
        match self {
            Source::File(file) => file.duration(),
            Source::Film(film) => Some(film.duration()),
        }
    }

    fn seek(&mut self, seconds: f64) -> Result<f64, Fault> {
        match self {
            Source::File(file) => file.seek(seconds),
            Source::Film(film) => film.seek(seconds),
        }
    }

    fn next(&mut self, out: &mut Vec<f32>) -> Result<u32, Fault> {
        match self {
            Source::File(file) => file.next(out),
            Source::Film(film) => film.next(out),
        }
    }
}

fn open(agent: &Agent, clip: &Clip, link: &Link, screen: &Screen) -> Result<Source, String> {
    if !clip.film.is_empty() {
        if let Some(sound) = film::play(agent, &clip.film, link, screen, clip.thrifty)? {
            return Ok(Source::Film(Box::new(sound)));
        }
        let remote = Remote::open(agent, &clip.film, link.clone()).map_err(|e| e.to_string())?;
        return Decoder::file(Box::new(remote)).map(|file| Source::File(Box::new(file))).map_err(|e| e.to_string());
    }
    file(agent, clip, link).map(|file| Source::File(Box::new(file)))
}

fn file(agent: &Agent, clip: &Clip, link: &Link) -> Result<Decoder, String> {
    if let Some(file) = &clip.file {
        match File::open(file) {
            Ok(file) => return Decoder::file(Box::new(file)).map_err(|e| e.to_string()),
            Err(e) => tracing::warn!("{}: {e}", file.display()),
        }
    }
    let remote = Remote::open(agent, &clip.url, link.clone()).map_err(|e| e.to_string())?;
    Decoder::file(Box::new(remote)).map_err(|e| e.to_string())
}

/// Endet mit der Folge, mit einem Fehler oder sobald ein neuer Wunsch wartet.
fn play(agent: &Agent, clip: &Clip, link: &Link, screen: &Screen, decoder: &mut Option<Source>, wish: &Wish) -> Result<(), String> {
    let fresh = decoder.is_none();
    if fresh {
        *decoder = Some(open(agent, clip, link, screen)?);
    }
    let Some(decoder) = decoder else { return Ok(()) };
    if let Some(length) = decoder.duration() {
        let _ = wish.out.send(Event::Length(length));
    }
    let mut at = 0.0;
    // Ein Video aus Stücken weiss erst mit der Stelle, womit es beginnt.
    if !fresh || wish.at > 0.0 || matches!(decoder, Source::Film(_)) {
        let last = decoder.duration().map_or(wish.at, |length| wish.at.min((length - 1.0).max(0.0)));
        match decoder.seek(last) {
            Ok(there) => at = there,
            // Ohne Längenangabe des Servers lässt sich nicht springen; dann beginnt die Folge von vorn.
            Err(why) if fresh && !link.interrupted() => tracing::warn!("Springen: {why}"),
            Err(why) => return Err(why.to_string()),
        }
    }
    if wish.out.send(Event::At(at)).is_err() {
        return Ok(());
    }
    let mut heard = false;
    loop {
        let mut sound = Vec::new();
        match decoder.next(&mut sound) {
            Ok(rate) if wish.out.send(Event::Sound(sound, rate)).is_err() => return Ok(()),
            Ok(_) => heard = true,
            Err(Fault::Ended) if heard && !link.gone.load(Ordering::Relaxed) => return Ok(()),
            Err(why) => return Err(why.to_string()),
        }
    }
}
