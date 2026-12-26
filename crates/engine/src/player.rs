//! Der Faden, der alles zusammenhält. Er wartet nie auf das Netz, das tut der Faden des Senders.
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use swissecho_audio::{CHANNELS, Limiter, Output, Resample, Tone, Volume};
use swissecho_core::Station;
use swissecho_core::library::Buffer;
use swissecho_core::playback::BANDS;
use ureq::Agent;

use crate::pulse::{Meter, Pulse};
use crate::record::Recording;
use crate::stream::{self, Event};
use crate::tape::Tape;

/// So oft wird nachgefüllt; der Puffer der Ausgabe reicht für ein Vielfaches davon.
const TICK: Duration = Duration::from_millis(10);
/// Ohne Lautsprecher nicht ständig neu suchen.
const SEARCH: Duration = Duration::from_secs(2);
/// So weit lässt sich zurückspulen, und so lange lädt eine Pause weiter.
const REWIND: f64 = 30.0 * 60.0;
/// Näher an Live gilt als live.
const LIVE: f64 = 2.0;
/// So lange klingt der Ton am Schluss des Schlaftimers aus, in Sekunden.
const FADE: f32 = 30.0;
/// Erst nach so viel Stille ist ein Aussetzer hörbar; bis dahin hilft der Vorrat der Ausgabe.
const DRY: Duration = Duration::from_millis(250);

#[derive(Clone, Debug)]
pub enum Command {
    Play(Box<Station>),
    Stop,
    /// Anhalten; der Sender läuft im Vorrat weiter.
    Pause,
    Resume,
    /// Um so viele Sekunden springen, zurück mit Minus.
    Jump(f32),
    /// So viele Sekunden hinter Live, 0 heisst live.
    Behind(f32),
    Record(bool),
    /// Minuten bis zum Ausschalten, 0 hebt es auf.
    Sleep(u16),
    /// Verstärkung der fünf Regler in Dezibel.
    Tone([f32; BANDS.len()]),
    Volume(f32),
    /// Gilt ab dem nächsten Sender.
    Prefer(Prefer),
}

/// Wie gestreamt wird.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Prefer {
    /// Lieber den Stream mit weniger Datenverbrauch.
    pub thrifty: bool,
    pub buffer: Buffer,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    #[default]
    Idle,
    /// Unterwegs zum ersten Ton.
    Connecting,
    Playing,
    /// Abgerissen; die App versucht es selbst weiter.
    Reconnecting,
    /// Kein Lautsprecher da. Sobald einer kommt, geht es weiter.
    Mute,
    Paused,
}

/// Was aus einer Aufnahme geworden ist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recorded {
    Saved(PathBuf),
    Failed,
}

/// Ordner, in die die Wiedergabe schreibt.
#[derive(Clone, Debug)]
pub struct Places {
    pub cache: PathBuf,
    pub recordings: PathBuf,
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub phase: Phase,
    pub station: Option<Station>,
    /// Laufender Titel laut Sender, sonst leer.
    pub title: String,
    /// So viele Sekunden lässt sich insgesamt zurückspulen, 0 wenn gar nicht.
    pub available: u32,
    /// Sekunden hinter Live.
    pub behind: u32,
    /// Dauer der laufenden Aufnahme in Sekunden.
    pub recording: Option<u32>,
    /// Ergebnis der letzten Aufnahme, bis die nächste beginnt.
    pub recorded: Option<Recorded>,
    /// Angefangene Minuten bis zum Ausschalten, 0 ohne Schlaftimer.
    pub sleep: u16,
}

/// Wohin der Ton geht. Tests setzen hier ein eigenes Gerät ein.
pub trait Speaker {
    fn rate(&self) -> u32;
    fn lost(&self) -> bool;
    fn push(&mut self, samples: &[f32]) -> usize;
}

impl Speaker for Output {
    fn rate(&self) -> u32 {
        Output::rate(self)
    }
    fn lost(&self) -> bool {
        Output::lost(self)
    }
    fn push(&mut self, samples: &[f32]) -> usize {
        Output::push(self, samples)
    }
}

pub struct Engine {
    commands: Option<Sender<Command>>,
    pub pulse: Pulse,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    /// `changed` läuft im Faden der Wiedergabe und soll nur weitergeben.
    pub fn start(places: Places, changed: impl FnMut(Snapshot) + Send + 'static) -> Self {
        Self::with(places, changed, |volume| match Output::open(volume) {
            Ok(output) => Some(Box::new(output) as Box<dyn Speaker>),
            Err(e) => {
                tracing::warn!("{e}");
                None
            }
        })
    }

    pub fn with(
        places: Places,
        changed: impl FnMut(Snapshot) + Send + 'static,
        speaker: impl FnMut(Volume) -> Option<Box<dyn Speaker>> + Send + 'static,
    ) -> Self {
        let (send, commands) = channel();
        let pulse = Pulse::default();
        let shared = pulse.clone();
        let thread = std::thread::spawn(move || {
            // Die Ausgabe darf den Faden nicht wechseln, darum entsteht sie erst hier.
            let mut player = Player {
                changed,
                places,
                open: speaker,
                agent: stream::agent(),
                volume: Volume::default(),
                level: 1.0,
                gains: [0.0; BANDS.len()],
                prefer: Prefer::default(),
                meter: Meter::new(shared),
                sleep: None,
                state: Snapshot::default(),
                speaker: None,
                searched: None,
                track: None,
            };
            player.tidy();
            player.run(&commands);
        });
        Engine { commands: Some(send), pulse, thread: Some(thread) }
    }

    pub fn send(&self, command: Command) {
        // Der Faden lebt bis zum Ende der Engine; scheitern kann das nur, wenn er abgestürzt ist.
        if self.commands.as_ref().is_none_or(|c| c.send(command).is_err()) {
            tracing::error!("Die Wiedergabe läuft nicht mehr");
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.commands.take();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Was gerade läuft. Jeder Sender hat seinen eigenen Vorrat und Kanal: Meldungen des vorigen kommen gar nicht mehr an.
struct Track {
    tape: Arc<Tape>,
    events: Receiver<Event>,
    /// Hält den Decoder an, wenn an anderer Stelle weitergespielt wird.
    stop: Arc<AtomicBool>,
    shape: Option<Shape>,
    /// Fertig gerechnet, aber noch ohne Platz in der Ausgabe.
    ready: Vec<f32>,
    /// Sekunde des Vorrats, die gerade klingt.
    position: f64,
    /// So weit liegt das Neuste voraus, wenn man live hört: der Schwall, den Server zu Beginn schicken.
    lead: f64,
    /// Ob niemand gesprungen ist oder angehalten hat; dann ist man live, was immer das Netz tut.
    live: bool,
    paused: Option<Instant>,
    /// Wann zuletzt Ton kam.
    fed: Instant,
    recording: Option<Recording>,
    /// Ob erst wieder ein Vorrat entstehen soll, und ob schon einmal Ton kam.
    waiting: bool,
    begun: bool,
}

struct Shape {
    from: u32,
    to: u32,
    resample: Resample,
    tone: Tone,
    limiter: Limiter,
}

struct Player<C, O> {
    changed: C,
    places: Places,
    open: O,
    agent: Agent,
    volume: Volume,
    /// Lautstärke nach Wunsch des Nutzers, ohne das Ausklingen des Schlaftimers.
    level: f32,
    gains: [f32; BANDS.len()],
    prefer: Prefer,
    meter: Meter,
    sleep: Option<Instant>,
    state: Snapshot,
    speaker: Option<Box<dyn Speaker>>,
    searched: Option<Instant>,
    track: Option<Track>,
}

impl<C: FnMut(Snapshot), O: FnMut(Volume) -> Option<Box<dyn Speaker>>> Player<C, O> {
    /// Räumt Vorräte weg, die ein Absturz liegen liess.
    fn tidy(&self) {
        let _ = std::fs::create_dir_all(&self.places.cache);
        for entry in std::fs::read_dir(&self.places.cache).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().starts_with("vorrat-") {
                let _ = std::fs::remove_file(entry.path());
            }
        }
    }

    fn run(&mut self, commands: &Receiver<Command>) {
        loop {
            let command = if self.track.is_some() {
                commands.recv_timeout(TICK)
            } else {
                commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match command {
                Ok(command) => self.obey(command),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return self.leave(),
            }
            self.doze();
            self.pump();
            self.measure();
        }
    }

    fn obey(&mut self, command: Command) {
        match command {
            Command::Play(station) => {
                self.leave();
                let tape = Arc::new(Tape::new(&self.places.cache));
                self.track = Some(Track::new(tape.clone()));
                self.state = Snapshot {
                    phase: Phase::Connecting,
                    station: Some((*station).clone()),
                    recorded: self.state.recorded.take(),
                    sleep: self.state.sleep,
                    ..Default::default()
                };
                let (agent, thrifty) = (self.agent.clone(), self.prefer.thrifty);
                std::thread::spawn(move || stream::load(&agent, &station, thrifty, &tape));
                self.publish();
            }
            Command::Stop => self.stop(),
            Command::Pause => self.pause(),
            Command::Resume => {
                if let Some(track) = &mut self.track {
                    track.paused = None;
                    track.fed = Instant::now();
                    self.searched = None;
                    self.enter(Phase::Playing);
                }
            }
            Command::Jump(seconds) => {
                if let Some(track) = &self.track {
                    let behind = track.behind() - f64::from(seconds);
                    self.go(behind);
                }
            }
            Command::Behind(seconds) => self.go(f64::from(seconds)),
            Command::Record(on) => self.record(on),
            Command::Sleep(minutes) => {
                self.sleep = (minutes > 0 && self.track.is_some()).then(|| Instant::now() + Duration::from_secs(u64::from(minutes) * 60));
                self.volume.set(self.level);
            }
            Command::Tone(gains) => {
                self.gains = gains;
                if let Some(shape) = self.track.as_mut().and_then(|t| t.shape.as_mut()) {
                    shape.tone = tone(shape.to, gains);
                }
            }
            Command::Volume(level) => {
                self.level = level;
                self.volume.set(level);
            }
            Command::Prefer(prefer) => self.prefer = prefer,
        }
    }

    /// Verlässt den Sender. Erst alles leeren: Sonst klingt der alte noch in den neuen hinein.
    fn leave(&mut self) {
        self.finish();
        self.track = None;
        self.speaker = None;
        self.searched = None;
    }

    fn stop(&mut self) {
        self.leave();
        self.sleep = None;
        self.volume.set(self.level);
        self.state = Snapshot { station: self.state.station.take(), recorded: self.state.recorded.take(), ..Default::default() };
        self.publish();
    }

    fn pause(&mut self) {
        let Some(track) = &mut self.track else { return };
        // Vor dem ersten Ton gibt es nichts anzuhalten.
        if self.state.phase == Phase::Connecting {
            return self.stop();
        }
        track.paused.get_or_insert_with(Instant::now);
        track.live = false;
        self.finish();
        self.speaker = None;
        // Wer pausiert, braucht keinen Schlaftimer mehr.
        self.sleep = None;
        self.volume.set(self.level);
        self.enter(Phase::Paused);
    }

    /// Spielt so viele Sekunden hinter Live weiter, soweit der Vorrat reicht.
    fn go(&mut self, behind: f64) {
        let Some(track) = &mut self.track else { return };
        let Some((oldest, newest)) = track.tape.span() else { return };
        let live = behind < LIVE;
        if live && track.live {
            return;
        }
        // Ein wenig Vorrat bleibt auch live, damit der Ton ohne Pause einsetzt.
        let lead = track.lead.max(LIVE);
        let target = (newest - lead - behind.clamp(0.0, REWIND)).max(oldest);
        let Some(offset) = track.tape.offset(target) else { return };
        let at = track.tape.offset(track.position);
        if let (Some(recording), Some(at)) = (&mut track.recording, at) {
            // Fehler meldet der nächste Durchgang.
            let _ = recording.follow(&track.tape, at, true);
            recording.jump(offset);
        }
        track.jump(offset, target);
        track.live = live;
        track.paused = None;
        self.speaker = None;
        self.searched = None;
        self.enter(Phase::Playing);
    }

    fn record(&mut self, on: bool) {
        if !on {
            return self.finish();
        }
        let Some(track) = &mut self.track else { return };
        if track.recording.is_some() || self.state.phase != Phase::Playing {
            return;
        }
        let name = self.state.station.as_ref().map_or("", |s| &s.name);
        let start = track.tape.kind().zip(track.tape.offset(track.position));
        track.recording = start.and_then(|(kind, at)| {
            Recording::start(&self.places.recordings, name, kind, at, track.position).inspect_err(|e| tracing::warn!("Aufnahme: {e}")).ok()
        });
        self.state.recorded = track.recording.is_none().then_some(Recorded::Failed);
        self.state.recording = track.recording.is_some().then_some(0);
        self.publish();
    }

    /// Schliesst eine laufende Aufnahme ab.
    fn finish(&mut self) {
        let Some(track) = &mut self.track else { return };
        let Some(mut recording) = track.recording.take() else { return };
        if let Some(at) = track.tape.offset(track.position)
            && let Err(e) = recording.follow(&track.tape, at, true)
        {
            tracing::warn!("Aufnahme: {e}");
        }
        self.state.recording = None;
        self.state.recorded = Some(recording.finish().map_or(Recorded::Failed, Recorded::Saved));
        self.publish();
    }

    fn doze(&mut self) {
        let Some(end) = self.sleep else {
            if self.state.sleep > 0 {
                self.state.sleep = 0;
                self.publish();
            }
            return;
        };
        let left = end.saturating_duration_since(Instant::now()).as_secs_f32();
        if left == 0.0 {
            return self.stop();
        }
        if left < FADE {
            self.volume.set(self.level * left / FADE);
        }
        let minutes = (left / 60.0).ceil() as u16;
        if minutes != self.state.sleep {
            self.state.sleep = minutes;
            self.publish();
        }
    }

    fn publish(&mut self) {
        (self.changed)(self.state.clone());
    }

    fn enter(&mut self, phase: Phase) {
        if self.state.phase != phase {
            self.state.phase = phase;
            self.publish();
        }
    }

    /// Schiebt so viel Ton weiter, wie die Ausgabe gerade nimmt.
    fn pump(&mut self) {
        if self.track.as_ref().is_none_or(|t| t.paused.is_some()) || !self.listen() {
            return;
        }
        loop {
            let (Some(track), Some(speaker)) = (&mut self.track, &mut self.speaker) else { return };
            if !track.ready.is_empty() {
                let done = speaker.push(&track.ready);
                self.meter.hear(&track.ready[..done], speaker.rate());
                track.ready.drain(..done);
                if !track.ready.is_empty() {
                    track.fed = Instant::now();
                    return;
                }
            }
            let event = if track.saving(self.prefer.buffer) { Err(TryRecvError::Empty) } else { track.events.try_recv() };
            match event {
                Ok(Event::At(time)) => track.position = time,
                Ok(Event::Sound(sound, rate)) => {
                    let to = speaker.rate();
                    if let Err(e) = track.add(&sound, rate, to, self.gains) {
                        tracing::warn!("Umrechnen: {e}");
                        continue;
                    }
                    track.position += (sound.len() / CHANNELS) as f64 / f64::from(rate);
                    track.fed = Instant::now();
                    self.enter(Phase::Playing);
                }
                Err(TryRecvError::Empty) => {
                    track.waiting |= track.fed.elapsed() > DRY;
                    if track.tape.trouble() && (self.state.phase == Phase::Connecting || track.fed.elapsed() > DRY) {
                        self.enter(Phase::Reconnecting);
                    }
                    return;
                }
                // Der Decoder endet erst mit dem Vorrat.
                Err(TryRecvError::Disconnected) => return self.stop(),
            }
        }
    }

    /// Hält Titel, Zeitleiste und Aufnahme auf dem Stand dessen, was gerade klingt.
    fn measure(&mut self) {
        let Some(track) = &mut self.track else { return };
        if track.paused.is_some_and(|since| since.elapsed().as_secs_f64() > REWIND) {
            return self.stop();
        }
        let span = track.tape.span();
        let (mut available, mut behind) = (0.0, 0.0);
        if let Some((oldest, newest)) = span {
            if track.live {
                track.lead = newest - track.position;
            }
            behind = track.behind();
            // Nach einer kurzen Pause ist man wieder live, nicht zwei Sekunden dahinter.
            track.live |= track.paused.is_none() && behind < LIVE;
            available = (newest - track.lead - oldest).clamp(behind, REWIND.max(behind));
        }
        let heard = span.and_then(|_| track.tape.offset(track.position));
        let title = track.tape.title_at(heard.unwrap_or_else(|| track.tape.cursor())).unwrap_or_default();
        let mut failed = false;
        if let (Some(recording), Some(at)) = (&mut track.recording, heard) {
            recording.seconds += track.position - std::mem::replace(&mut recording.last, track.position);
            failed = recording.follow(&track.tape, at, false).inspect_err(|e| tracing::warn!("Aufnahme: {e}")).is_err();
        }
        let recording = track.recording.as_ref().map(|r| r.seconds.max(0.0) as u32);
        let new = (title, available as u32, behind as u32, recording);
        let s = &mut self.state;
        if (&s.title, s.available, s.behind, s.recording) != (&new.0, new.1, new.2, new.3) {
            (s.title, s.available, s.behind, s.recording) = new;
            self.publish();
        }
        if failed {
            self.finish();
        }
    }

    /// Sorgt für einen Lautsprecher; auch wenn der Kopfhörer mitten im Hören verschwindet.
    fn listen(&mut self) -> bool {
        if self.speaker.as_ref().is_some_and(|s| !s.lost()) {
            return true;
        }
        self.speaker = None;
        if self.searched.is_some_and(|at| at.elapsed() < SEARCH) {
            return false;
        }
        self.searched = Some(Instant::now());
        self.speaker = (self.open)(self.volume.clone());
        let found = self.speaker.is_some();
        if !found {
            self.enter(Phase::Mute);
        }
        found
    }
}

fn tone(rate: u32, gains: [f32; BANDS.len()]) -> Tone {
    Tone::new(rate, BANDS.into_iter().zip(gains))
}

/// Startet den Decoder an der Stelle `from`.
fn decode(tape: &Arc<Tape>, from: u64) -> (Receiver<Event>, Arc<AtomicBool>) {
    let (send, events) = sync_channel(32);
    let stop = Arc::new(AtomicBool::new(false));
    let (tape, own) = (tape.clone(), stop.clone());
    std::thread::spawn(move || stream::decode(&tape, from, &own, &send));
    (events, stop)
}

impl Track {
    fn new(tape: Arc<Tape>) -> Self {
        let (events, stop) = decode(&tape, 0);
        Track {
            tape,
            events,
            stop,
            shape: None,
            ready: Vec::new(),
            position: 0.0,
            lead: 0.0,
            live: true,
            paused: None,
            fed: Instant::now(),
            recording: None,
            waiting: true,
            begun: false,
        }
    }

    /// Wartet zu Beginn und nach einem Aussetzer, bis so viel Vorrat da ist wie gewünscht.
    fn saving(&mut self, buffer: Buffer) -> bool {
        if !self.waiting {
            return false;
        }
        let (start, again) = buffer.seconds();
        let least = if self.begun { again } else { start };
        // Ohne genaue Stellen, etwa bei Ogg, entscheidet allein, ob Ton da ist.
        let ready = self.tape.span().map_or(self.tape.cursor() > 0, |(_, newest)| newest - self.position >= least);
        // Liefert ein Server knapp im Takt, wäre ewiges Warten schlimmer als ein kleiner Vorrat.
        self.waiting = !ready && self.fed.elapsed().as_secs_f64() < 2.0 * least + 3.0;
        self.begun |= !self.waiting;
        self.waiting
    }

    fn behind(&self) -> f64 {
        if self.live {
            return 0.0;
        }
        self.tape.span().map_or(0.0, |(_, newest)| (newest - self.lead - self.position).max(0.0))
    }

    fn jump(&mut self, offset: u64, time: f64) {
        self.stop.store(true, Ordering::Relaxed);
        (self.events, self.stop) = decode(&self.tape, offset);
        self.ready.clear();
        self.shape = None;
        self.position = time;
        self.fed = Instant::now();
        if let Some(recording) = &mut self.recording {
            recording.last = time;
        }
    }

    fn add(&mut self, sound: &[f32], from: u32, to: u32, gains: [f32; BANDS.len()]) -> Result<(), String> {
        debug_assert!(sound.len().is_multiple_of(CHANNELS));
        if self.shape.as_ref().is_none_or(|s| (s.from, s.to) != (from, to)) {
            self.shape = Some(Shape { from, to, resample: Resample::new(from, to)?, tone: tone(to, gains), limiter: Limiter::new(to) });
        }
        let Some(shape) = &mut self.shape else { return Ok(()) };
        let start = self.ready.len();
        shape.resample.process(sound, &mut self.ready)?;
        shape.tone.process(&mut self.ready[start..]);
        shape.limiter.process(&mut self.ready[start..]);
        Ok(())
    }
}

impl Drop for Track {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.tape.close();
    }
}
