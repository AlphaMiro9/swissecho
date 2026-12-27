//! Der Faden, der alles zusammenhält. Er wartet nie auf das Netz, das tut der Faden des Senders.
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use swissecho_audio::{Output, SECONDS, Volume};
use swissecho_core::Station;
use swissecho_core::duet::Piece;
use swissecho_core::library::Buffer;
use ureq::Agent;

use crate::alarm::{self, Alarm};
use crate::away::{Away, Source, Turn};
use crate::cast::Device;
use crate::episode::{Clip, Episode, Over};
use crate::film::Screen;
use crate::pair::{LEAD, Pair, Partner};
use crate::pulse::{Meter, Pulse};
use crate::record::Recording;
use crate::stream::{self, Event};
use crate::tape::Tape;
use crate::voice::{Flow, Gains, Voice};

/// So oft wird nachgefüllt; der Puffer der Ausgabe reicht für ein Vielfaches davon.
const TICK: Duration = Duration::from_millis(10);
/// Spielt ein anderes Gerät, gibt es hier nur Meldungen abzuholen.
const AWAY: Duration = Duration::from_millis(50);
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
/// So lange klingt nach dem letzten Ton einer Folge noch der Vorrat der Ausgabe.
const ECHO: Duration = Duration::from_millis(700);

#[derive(Clone, Debug)]
pub enum Command {
    Play(Box<Station>),
    Episode(Box<Clip>),
    /// Die laufende Folge von dieser Adresse als Video zeigen; leer heisst wieder nur Ton.
    Watch(String),
    /// In einer Folge zu dieser Sekunde.
    Seek(f32),
    /// Tempo der Folgen, 1 ist das gewöhnliche.
    Speed(f32),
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
    Tone(Gains),
    Volume(f32),
    /// Gilt ab dem nächsten Sender.
    Prefer(Prefer),
    /// Auf diesem Chromecast weiterspielen, ohne Gerät wieder hier.
    Cast(Option<Device>),
    /// Lautstärke des Chromecasts.
    Level(f32),
    /// Mit diesem Sender wecken, ohne Sender mit dem eingebauten Ton.
    Wake(Option<Box<Station>>),
    /// Mit einem zweiten Gerät zugleich spielen, ohne Gerät wieder allein.
    Together(Option<Partner>),
}

/// Der Chromecast, auf dem es spielt.
#[derive(Clone, Debug, PartialEq)]
pub struct Remote {
    pub name: String,
    pub level: f32,
    /// Manche Geräte, etwa an Verstärkern, regeln ihre Lautstärke selbst.
    pub fixed: bool,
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
    /// Adresse der Folge, wenn statt eines Senders eine läuft.
    pub clip: Option<String>,
    /// Adresse des Videos, das dazu läuft; sonst leer.
    pub film: String,
    /// Stelle und Länge der Folge in Sekunden; ohne Länge 0.
    pub position: u32,
    pub duration: u32,
    /// Wie die letzte Folge ausging, bis etwas anderes spielt.
    pub over: Option<Over>,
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
    pub cast: Option<Remote>,
    /// Name des Chromecasts, der sich zuletzt verabschiedet hat, bis wieder etwas spielt.
    pub left: Option<String>,
    /// Ob der Wecker läutet.
    pub alarm: bool,
}

/// Wohin der Ton geht. Tests setzen hier ein eigenes Gerät ein.
pub trait Speaker {
    fn rate(&self) -> u32;
    fn lost(&self) -> bool;
    fn push(&mut self, samples: &[f32]) -> usize;
    /// Ein Wert, gezählt ab dem Öffnen, und wann er klingt.
    fn heard(&self) -> Option<(u64, Instant)> {
        None
    }
    /// So viel später als sonst klingt, was neu dazukommt.
    fn lead(&self) -> Duration {
        Duration::ZERO
    }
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
    fn heard(&self) -> Option<(u64, Instant)> {
        Output::heard(self)
    }
}

pub struct Engine {
    commands: Option<Sender<Command>>,
    pub pulse: Pulse,
    pub screen: Screen,
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    /// `changed` läuft im Faden der Wiedergabe und soll nur weitergeben.
    pub fn start(places: Places, changed: impl FnMut(Snapshot) + Send + 'static) -> Self {
        Self::with(places, changed, |volume, seconds| match Output::open(volume, seconds) {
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
        speaker: impl FnMut(Volume, f32) -> Option<Box<dyn Speaker>> + Send + 'static,
    ) -> Self {
        let (send, commands) = channel();
        let pulse = Pulse::default();
        let shared = pulse.clone();
        let screen = Screen::default();
        let shown = screen.clone();
        let thread = std::thread::spawn(move || {
            // Die Ausgabe darf den Faden nicht wechseln, darum entsteht sie erst hier.
            let mut player = Player {
                changed,
                places,
                open: speaker,
                agent: stream::agent(),
                volume: Volume::default(),
                level: 1.0,
                gains: Gains::default(),
                speed: 1.0,
                prefer: Prefer::default(),
                meter: Meter::new(shared),
                screen: shown,
                sent: 0,
                sleep: None,
                state: Snapshot::default(),
                speaker: None,
                searched: None,
                track: None,
                episode: None,
                source: None,
                away: None,
                alarm: None,
                bell: None,
                partner: None,
            };
            player.tidy();
            player.run(&commands);
        });
        Engine { commands: Some(send), pulse, screen, thread: Some(thread) }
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
    voice: Voice,
    /// Hält den Decoder an, wenn an anderer Stelle weitergespielt wird.
    stop: Arc<AtomicBool>,
    /// So weit liegt das Neuste voraus, wenn man live hört: der Schwall, den Server zu Beginn schicken.
    lead: f64,
    /// Ob niemand gesprungen ist oder angehalten hat; dann ist man live, was immer das Netz tut.
    live: bool,
    paused: Option<Instant>,
    recording: Option<Recording>,
    /// Ob erst wieder ein Vorrat entstehen soll, und ob schon einmal Ton kam.
    waiting: bool,
    begun: bool,
}

struct Player<C, O> {
    changed: C,
    places: Places,
    open: O,
    agent: Agent,
    volume: Volume,
    /// Lautstärke nach Wunsch des Nutzers, ohne das Ausklingen des Schlaftimers.
    level: f32,
    gains: Gains,
    speed: f64,
    prefer: Prefer,
    meter: Meter,
    /// Wo das Fenster die Bilder eines Videos holt.
    screen: Screen,
    /// So viele Werte je Kanal bekam der jetzige Lautsprecher.
    sent: u64,
    sleep: Option<Instant>,
    state: Snapshot,
    speaker: Option<Box<dyn Speaker>>,
    searched: Option<Instant>,
    /// Es läuft ein Sender oder eine Folge, nie beides.
    track: Option<Track>,
    episode: Option<Episode>,
    /// Woraus `track` oder `episode` entstand, für die Übergabe an einen Chromecast.
    source: Option<Source>,
    away: Option<Away>,
    alarm: Option<Alarm>,
    /// Der eingebaute Weckton, wenn der Sender nicht kommt.
    bell: Option<Voice>,
    /// Das Gerät, das mitspielt.
    partner: Option<Partner>,
}

impl<C: FnMut(Snapshot), O: FnMut(Volume, f32) -> Option<Box<dyn Speaker>>> Player<C, O> {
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
            let command = if self.away.is_some() {
                commands.recv_timeout(AWAY)
            } else if self.sounding() {
                commands.recv_timeout(TICK)
            } else {
                commands.recv().map_err(|_| RecvTimeoutError::Disconnected)
            };
            match command {
                Ok(command) => self.obey(command),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    self.leave();
                    if let Some(away) = self.away.take() {
                        away.close();
                    }
                    return;
                }
            }
            self.doze();
            self.follow();
            self.pump();
            self.measure();
            self.rouse();
        }
    }

    fn sounding(&self) -> bool {
        self.track.is_some() || self.episode.is_some() || self.bell.is_some()
    }

    fn obey(&mut self, command: Command) {
        match command {
            Command::Play(station) => self.begin(Source::Station(station)),
            Command::Episode(clip) => self.begin(Source::Clip(clip)),
            Command::Watch(film) => self.watch(film),
            Command::Seek(seconds) => self.seek(f64::from(seconds)),
            Command::Speed(speed) => {
                self.speed = f64::from(speed.clamp(0.5, 3.0));
                if let Some(away) = &mut self.away {
                    away.set_speed(self.speed);
                }
                if let Some(episode) = &mut self.episode {
                    episode.voice.set_speed(self.speed);
                }
            }
            Command::Stop => self.stop(),
            Command::Pause => self.pause(),
            Command::Resume => {
                if let Some(away) = &mut self.away {
                    away.resume();
                }
                if let Some(episode) = &mut self.episode {
                    episode.paused = false;
                    episode.voice.fed = Instant::now();
                    self.searched = None;
                    self.enter(Phase::Playing);
                }
                if let Some(track) = &mut self.track {
                    track.paused = None;
                    track.voice.fed = Instant::now();
                    self.searched = None;
                    self.enter(Phase::Playing);
                }
            }
            Command::Jump(seconds) => {
                if let Some(away) = &mut self.away {
                    away.seek(away.position() + f64::from(seconds));
                }
                if let Some(episode) = &self.episode {
                    let to = episode.voice.position + f64::from(seconds);
                    self.seek(to);
                }
                if let Some(track) = &self.track {
                    let behind = track.behind() - f64::from(seconds);
                    self.go(behind);
                }
            }
            Command::Behind(seconds) => self.go(f64::from(seconds)),
            Command::Record(on) => self.record(on),
            Command::Sleep(minutes) => {
                self.sleep = (minutes > 0 && self.source.is_some()).then(|| Instant::now() + Duration::from_secs(u64::from(minutes) * 60));
                self.balance();
            }
            Command::Tone(gains) => {
                self.gains = gains;
                if let Some(voice) = voice(&mut self.track, &mut self.episode, &mut self.bell) {
                    voice.set_tone(gains);
                }
            }
            Command::Volume(level) => {
                self.level = level;
                self.balance();
            }
            Command::Prefer(prefer) => self.prefer = prefer,
            Command::Cast(device) => self.hand_over(device),
            Command::Level(level) => {
                if let Some(away) = &mut self.away {
                    away.set_level(level);
                }
            }
            Command::Wake(station) => self.wake(station),
            Command::Together(partner) => {
                // Das andere Gerät bekommt nur den Ton; er kommt dann besser aus der Folge selbst.
                self.watch(String::new());
                self.partner = partner;
                // Der Lautsprecher kommt neu, mit oder ohne Vorsprung.
                self.speaker = None;
                self.searched = None;
            }
        }
    }

    /// Wechselt an derselben Stelle zwischen Ton und Video.
    fn watch(&mut self, film: String) {
        let Some(Source::Clip(clip)) = &self.source else { return };
        if clip.film == film || self.away.is_some() || (!film.is_empty() && self.partner.is_some()) {
            return;
        }
        let paused = self.state.phase == Phase::Paused;
        let from = self.episode.as_ref().map_or(clip.from, |episode| episode.voice.position);
        let clip = Clip { film, from, thrifty: self.prefer.thrifty, ..(**clip).clone() };
        self.begin(Source::Clip(Box::new(clip)));
        // Wer das Video öffnet, will es sehen; wer es angehalten verlässt, will Ruhe.
        if paused && self.state.film.is_empty() {
            self.pause();
        }
    }

    /// Stellt die Lautstärke auf das Gewünschte; ein Wecker beginnt leise und wird lauter.
    fn balance(&self) {
        self.volume.set(self.alarm.as_ref().map_or(self.level, |alarm| alarm.volume(self.level)));
    }

    fn wake(&mut self, station: Option<Box<Station>>) {
        // Geweckt wird hier, nicht im Wohnzimmer.
        self.partner = None;
        self.away = None;
        self.state.cast = None;
        // Ein Schlaftimer vom Vorabend soll den Wecker nicht abstellen.
        self.sleep = None;
        self.state.sleep = 0;
        match station {
            Some(station) => self.begin(Source::Station(station)),
            None => self.ring(),
        }
        self.alarm = Some(Alarm::new());
        self.state.alarm = true;
        self.balance();
        self.publish();
    }

    /// Der Sender kommt nicht: mit dem eingebauten Ton trotzdem wecken.
    fn ring(&mut self) {
        let alarm = self.alarm.take();
        self.leave();
        self.alarm = alarm;
        self.state = Snapshot { phase: Phase::Connecting, station: self.state.station.take(), recorded: self.state.recorded.take(), alarm: self.state.alarm, ..Default::default() };
        self.bell = Some(Voice::new(alarm::bell(), 1.0));
        self.publish();
    }

    fn rouse(&mut self) {
        let Some(alarm) = &mut self.alarm else { return };
        let heard = matches!(self.state.phase, Phase::Playing);
        match alarm.follow(heard, self.bell.is_some()) {
            alarm::Turn::Go => self.balance(),
            alarm::Turn::Ring => self.ring(),
            alarm::Turn::Stop => self.stop(),
        }
    }

    fn begin(&mut self, source: Source) {
        self.leave();
        let (station, clip) = match &source {
            Source::Station(station) => (Some((**station).clone()), None),
            Source::Clip(clip) => (None, Some(clip)),
        };
        self.state = Snapshot {
            phase: Phase::Connecting,
            station,
            position: clip.map_or(0, |clip| clip.from as u32),
            clip: clip.map(|clip| clip.url.clone()),
            film: clip.map(|clip| clip.film.clone()).unwrap_or_default(),
            recorded: self.state.recorded.take(),
            sleep: self.state.sleep,
            cast: self.state.cast.take(),
            ..Default::default()
        };
        self.source = Some(source.clone());
        if let Some(away) = &mut self.away {
            away.play(source, true, self.prefer.thrifty);
        } else {
            match source {
                Source::Station(station) => {
                    let tape = Arc::new(Tape::new(&self.places.cache));
                    self.track = Some(Track::new(tape.clone()));
                    let (agent, thrifty) = (self.agent.clone(), self.prefer.thrifty);
                    std::thread::spawn(move || stream::load(&agent, &station, thrifty, &tape));
                }
                Source::Clip(clip) => {
                    if !clip.film.is_empty() {
                        self.screen.start(clip.from);
                    }
                    self.episode = Some(Episode::start(&self.agent, *clip, self.speed, &self.screen));
                }
            }
        }
        self.publish();
    }

    /// Übergibt, was gerade läuft, samt Stelle.
    fn hand_over(&mut self, device: Option<Device>) {
        if device.is_none() && self.away.is_none() {
            return;
        }
        let playing = !matches!(self.state.phase, Phase::Idle | Phase::Paused);
        let place = self.away.as_ref().map(Away::position).or(self.episode.as_ref().map(|e| e.voice.position));
        let mut source = self.source.clone();
        if let (Some(Source::Clip(clip)), Some(place)) = (&mut source, place) {
            clip.from = place;
            clip.film.clear();
        }
        // Vorrat und Aufnahme gehören zum Stream auf dem Computer.
        self.leave();
        self.away = device.map(|device| Away::new(device, self.speed));
        self.state.cast = self.away.as_ref().map(Away::remote);
        self.state.left = None;
        match (source, &mut self.away) {
            (Some(source), _) if playing => self.begin(source),
            // Angehalten bleibt angehalten; die Stelle gilt auch dort.
            (Some(source), Some(away)) => {
                away.play(source.clone(), false, self.prefer.thrifty);
                self.source = Some(source);
                self.state.phase = Phase::Paused;
                (self.state.available, self.state.behind) = (0, 0);
                self.publish();
            }
            _ => self.stop(),
        }
    }

    /// Hält den Zustand auf dem Stand des Chromecasts.
    fn follow(&mut self) {
        let Some(away) = &mut self.away else { return };
        match away.follow() {
            Some(Turn::Over(over)) => self.end(over),
            Some(Turn::Stopped) => self.stop(),
            Some(Turn::Left) => {
                // Leise weiterwarten, statt unerwartet am Computer loszulegen.
                self.state.position = away.position() as u32;
                let name = away.remote().name;
                self.away = None;
                self.stop();
                self.state.left = Some(name);
                self.publish();
            }
            None => {
                let new = (away.phase(), Some(away.remote()));
                let place = if away.is_clip() { (away.position() as u32, away.length as u32) } else { (self.state.position, self.state.duration) };
                let s = &mut self.state;
                if (s.phase, &s.cast, (s.position, s.duration)) != (new.0, &new.1, place) {
                    (s.phase, s.cast) = new;
                    (s.position, s.duration) = place;
                    self.publish();
                }
            }
        }
    }

    /// Verlässt den Sender. Erst alles leeren: Sonst klingt der alte noch in den neuen hinein.
    fn leave(&mut self) {
        self.finish();
        self.track = None;
        self.episode = None;
        self.screen.stop();
        self.source = None;
        self.bell = None;
        self.alarm = None;
        self.speaker = None;
        self.searched = None;
    }

    fn stop(&mut self) {
        self.leave();
        if let Some(away) = &mut self.away {
            away.stop();
        }
        self.sleep = None;
        self.balance();
        let old = std::mem::take(&mut self.state);
        self.state = Snapshot { station: old.station, clip: old.clip, position: old.position, duration: old.duration, recorded: old.recorded, cast: self.away.as_ref().map(Away::remote), ..Default::default() };
        self.publish();
    }

    fn seek(&mut self, seconds: f64) {
        if let Some(away) = &mut self.away {
            return away.seek(seconds);
        }
        let Some(episode) = &mut self.episode else { return };
        let at = episode.seek(seconds);
        self.screen.seek(at);
        // Was noch in der Ausgabe liegt, klänge nach dem Sprung nach.
        self.speaker = None;
        self.searched = None;
    }

    fn pause(&mut self) {
        if let Some(episode) = &mut self.episode {
            episode.paused = true;
            self.screen.freeze();
        }
        // Wer den Wecker anhält, ist wach; der Vorrat muss nicht weiterladen.
        if self.alarm.is_some() {
            return self.stop();
        }
        if let Some(track) = &mut self.track {
            // Vor dem ersten Ton gibt es nichts anzuhalten.
            if self.state.phase == Phase::Connecting {
                return self.stop();
            }
            track.paused.get_or_insert_with(Instant::now);
            track.live = false;
        } else if let Some(away) = self.away.as_mut().filter(|away| away.source.is_some()) {
            away.pause();
        } else if self.episode.is_none() {
            return;
        }
        self.finish();
        self.speaker = None;
        // Wer pausiert, braucht keinen Schlaftimer mehr.
        self.sleep = None;
        self.balance();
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
        let at = track.tape.offset(track.voice.position);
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
        let start = track.tape.kind().zip(track.tape.offset(track.voice.position));
        track.recording = start.and_then(|(kind, at)| {
            Recording::start(&self.places.recordings, name, kind, at, track.voice.position).inspect_err(|e| tracing::warn!("Aufnahme: {e}")).ok()
        });
        self.state.recorded = track.recording.is_none().then_some(Recorded::Failed);
        self.state.recording = track.recording.is_some().then_some(0);
        self.publish();
    }

    /// Schliesst eine laufende Aufnahme ab.
    fn finish(&mut self) {
        let Some(track) = &mut self.track else { return };
        let Some(mut recording) = track.recording.take() else { return };
        if let Some(at) = track.tape.offset(track.voice.position)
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
            if let Some(partner) = &self.partner {
                partner.tell(Piece::Gain(left / FADE));
            }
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
        let paused = self.track.as_ref().is_some_and(|t| t.paused.is_some()) || self.episode.as_ref().is_some_and(|e| e.paused);
        if self.screen.failed() {
            self.watch(String::new());
        }
        if paused || !self.sounding() || !self.listen() {
            return;
        }
        loop {
            let Some(speaker) = &mut self.speaker else { return };
            let Some(voice) = voice(&mut self.track, &mut self.episode, &mut self.bell) else { return };
            let rate = speaker.rate();
            let done = voice.drain(speaker.as_mut(), &mut self.meter, &mut self.sent);
            if self.episode.is_some() {
                self.keep_time();
            }
            if !done {
                return;
            }
            let flow = if self.track.as_mut().is_some_and(|t| t.saving(self.prefer.buffer)) || self.screen.holds() {
                Flow::Dry
            } else {
                let Some(voice) = self::voice(&mut self.track, &mut self.episode, &mut self.bell) else { return };
                voice.next(rate, self.gains)
            };
            match flow {
                Flow::Sound => self.enter(Phase::Playing),
                Flow::Length(length) => {
                    if let Some(episode) = &mut self.episode {
                        episode.length = Some(length);
                    }
                }
                Flow::End(over) => {
                    if let Some(episode) = &mut self.episode {
                        episode.over = Some((Instant::now(), over));
                    }
                    return;
                }
                Flow::Dry => return self.starve(),
                Flow::Gone if self.episode.is_some() => return self.end(Over::Broken),
                // Der Decoder eines Senders endet erst mit dem Vorrat.
                Flow::Gone => return self.stop(),
            }
        }
    }

    /// Sagt dem Bild, welche Stelle gerade klingt. Nur der Lautsprecher weiss, wie lange sein Vorrat noch reicht.
    fn keep_time(&self) {
        let (Some(speaker), Some(episode)) = (&self.speaker, &self.episode) else { return };
        let Some((frame, at)) = speaker.heard() else { return };
        // Vor dem ersten Ton liefe die Uhr sonst schon los.
        if self.sent == 0 {
            return;
        }
        let rate = speaker.rate();
        let wait = Duration::from_secs_f64(self.sent.saturating_sub(frame) as f64 / f64::from(rate));
        // Kommt nichts nach, steht auch das Bild.
        let speed = if self.sent > frame { self.speed } else { 0.0 };
        self.screen.follow(at + wait, episode.voice.position - episode.voice.behind(rate), speed);
    }

    /// Es kommt nichts nach: Ist das hörbar, und liegt es am Netz?
    fn starve(&mut self) {
        let dry = |voice: &Voice| voice.fed.elapsed() > DRY;
        let trouble = if let Some(track) = &mut self.track {
            track.waiting |= dry(&track.voice);
            track.tape.trouble() && dry(&track.voice)
        } else if let Some(episode) = &self.episode {
            if let Some((at, over)) = episode.over {
                if at.elapsed() > ECHO {
                    self.end(over);
                }
                return;
            }
            episode.link.trouble.load(Ordering::Relaxed) && dry(&episode.voice)
        } else {
            false
        };
        let waiting = self.track.as_ref().is_some_and(|t| t.tape.trouble()) && self.state.phase == Phase::Connecting;
        if trouble || waiting {
            self.enter(Phase::Reconnecting);
        }
    }

    /// Die Folge ist aus.
    fn end(&mut self, over: Over) {
        // Geht nur das Video nicht, bleibt der Ton.
        if over == Over::Broken && !self.state.film.is_empty() {
            return self.watch(String::new());
        }
        self.leave();
        self.sleep = None;
        self.balance();
        self.state = Snapshot { clip: self.state.clip.take(), position: self.state.position, duration: self.state.duration, over: Some(over), cast: self.away.as_ref().map(Away::remote), ..Default::default() };
        self.publish();
    }

    /// Hält Titel, Zeitleiste und Aufnahme auf dem Stand dessen, was gerade klingt.
    fn measure(&mut self) {
        if let Some(episode) = &self.episode {
            let new = (episode.voice.position as u32, episode.length.unwrap_or(0.0) as u32);
            if (self.state.position, self.state.duration) != new {
                (self.state.position, self.state.duration) = new;
                self.publish();
            }
        }
        let Some(track) = &mut self.track else { return };
        if track.paused.is_some_and(|since| since.elapsed().as_secs_f64() > REWIND) {
            return self.stop();
        }
        let span = track.tape.span();
        let (mut available, mut behind) = (0.0, 0.0);
        if let Some((oldest, newest)) = span {
            if track.live {
                track.lead = newest - track.voice.position;
            }
            behind = track.behind();
            // Nach einer kurzen Pause ist man wieder live, nicht zwei Sekunden dahinter.
            track.live |= track.paused.is_none() && behind < LIVE;
            available = (newest - track.lead - oldest).clamp(behind, REWIND.max(behind));
        }
        let heard = span.and_then(|_| track.tape.offset(track.voice.position));
        let title = track.tape.title_at(heard.unwrap_or_else(|| track.tape.cursor())).unwrap_or_default();
        let mut failed = false;
        if let (Some(recording), Some(at)) = (&mut track.recording, heard) {
            recording.seconds += track.voice.position - std::mem::replace(&mut recording.last, track.voice.position);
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
        self.sent = 0;
        self.speaker = match &self.partner {
            Some(partner) => (self.open)(self.volume.clone(), LEAD).map(|local| Box::new(Pair::new(local, partner.clone())) as Box<dyn Speaker>),
            None => (self.open)(self.volume.clone(), SECONDS),
        };
        let found = self.speaker.is_some();
        if !found {
            self.enter(Phase::Mute);
        }
        found
    }
}

fn voice<'a>(track: &'a mut Option<Track>, episode: &'a mut Option<Episode>, bell: &'a mut Option<Voice>) -> Option<&'a mut Voice> {
    let playing = track.as_mut().map(|t| &mut t.voice).or(episode.as_mut().map(|e| &mut e.voice));
    playing.or(bell.as_mut())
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
            voice: Voice::new(events, 1.0),
            stop,
            lead: 0.0,
            live: true,
            paused: None,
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
        let ready = self.tape.span().map_or(self.tape.cursor() > 0, |(_, newest)| newest - self.voice.position >= least);
        // Liefert ein Server knapp im Takt, wäre ewiges Warten schlimmer als ein kleiner Vorrat.
        self.waiting = !ready && self.voice.fed.elapsed().as_secs_f64() < 2.0 * least + 3.0;
        self.begun |= !self.waiting;
        self.waiting
    }

    fn behind(&self) -> f64 {
        if self.live {
            return 0.0;
        }
        self.tape.span().map_or(0.0, |(_, newest)| (newest - self.lead - self.voice.position).max(0.0))
    }

    fn jump(&mut self, offset: u64, time: f64) {
        self.stop.store(true, Ordering::Relaxed);
        let (events, stop) = decode(&self.tape, offset);
        self.stop = stop;
        self.voice.jump(events, time);
        if let Some(recording) = &mut self.recording {
            recording.last = time;
        }
    }
}

impl Drop for Track {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.tape.close();
    }
}
