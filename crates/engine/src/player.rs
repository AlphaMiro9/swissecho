//! Der Faden, der alles zusammenhält. Er wartet nie auf das Netz, das tut der Faden des Senders.
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel, sync_channel};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use swissecho_audio::{CHANNELS, Limiter, Output, Resample, Volume};
use swissecho_core::Station;
use ureq::Agent;

use crate::stream::{self, Event};

/// So oft wird nachgefüllt; der Puffer der Ausgabe reicht für ein Vielfaches davon.
const TICK: Duration = Duration::from_millis(10);
/// Ohne Lautsprecher nicht ständig neu suchen.
const SEARCH: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
pub enum Command {
    Play(Box<Station>),
    Stop,
    Volume(f32),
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
}

#[derive(Clone, Debug, Default)]
pub struct Snapshot {
    pub phase: Phase,
    pub station: Option<Station>,
    /// Laufender Titel laut Sender, sonst leer.
    pub title: String,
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
    thread: Option<JoinHandle<()>>,
}

impl Engine {
    /// `changed` läuft im Faden der Wiedergabe und soll nur weitergeben.
    pub fn start(changed: impl FnMut(Snapshot) + Send + 'static) -> Self {
        Self::with(changed, |volume| match Output::open(volume) {
            Ok(output) => Some(Box::new(output) as Box<dyn Speaker>),
            Err(e) => {
                tracing::warn!("{e}");
                None
            }
        })
    }

    pub fn with(
        changed: impl FnMut(Snapshot) + Send + 'static,
        speaker: impl FnMut(Volume) -> Option<Box<dyn Speaker>> + Send + 'static,
    ) -> Self {
        let (send, commands) = channel();
        let thread = std::thread::spawn(move || {
            // Die Ausgabe darf den Faden nicht wechseln, darum entsteht sie erst hier.
            let mut player = Player {
                changed,
                open: speaker,
                agent: stream::agent(),
                volume: Volume::default(),
                state: Snapshot::default(),
                speaker: None,
                searched: None,
                track: None,
            };
            player.run(&commands);
        });
        Engine { commands: Some(send), thread: Some(thread) }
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

/// Was gerade läuft. Jeder Sender hat seinen eigenen Kanal: Meldungen des vorigen kommen gar nicht mehr an.
struct Track {
    events: Receiver<Event>,
    shape: Option<Shape>,
    /// Fertig gerechnet, aber noch ohne Platz in der Ausgabe.
    ready: Vec<f32>,
}

struct Shape {
    from: u32,
    to: u32,
    resample: Resample,
    limiter: Limiter,
}

struct Player<C, O> {
    changed: C,
    open: O,
    agent: Agent,
    volume: Volume,
    state: Snapshot,
    speaker: Option<Box<dyn Speaker>>,
    searched: Option<Instant>,
    track: Option<Track>,
}

impl<C: FnMut(Snapshot), O: FnMut(Volume) -> Option<Box<dyn Speaker>>> Player<C, O> {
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
                Err(RecvTimeoutError::Disconnected) => return,
            }
            self.pump();
        }
    }

    fn obey(&mut self, command: Command) {
        match command {
            Command::Play(station) => {
                // Erst alles leeren: Sonst klingt der alte Sender noch in den neuen hinein.
                self.speaker = None;
                self.searched = None;
                let (send, events) = sync_channel(32);
                self.track = Some(Track { events, shape: None, ready: Vec::new() });
                self.state = Snapshot { phase: Phase::Connecting, station: Some((*station).clone()), title: String::new() };
                let agent = self.agent.clone();
                std::thread::spawn(move || stream::run(&agent, &station, &send));
                self.publish();
            }
            Command::Stop => {
                self.track = None;
                self.speaker = None;
                self.state.phase = Phase::Idle;
                self.state.title.clear();
                self.publish();
            }
            Command::Volume(level) => self.volume.set(level),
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
        if self.track.is_none() || !self.listen() {
            return;
        }
        loop {
            let (Some(track), Some(speaker)) = (&mut self.track, &mut self.speaker) else { return };
            if !track.ready.is_empty() {
                let done = speaker.push(&track.ready);
                track.ready.drain(..done);
                if !track.ready.is_empty() {
                    return;
                }
            }
            match track.events.try_recv() {
                Ok(Event::Sound(sound, rate)) => {
                    let to = speaker.rate();
                    if let Err(e) = track.add(&sound, rate, to) {
                        tracing::warn!("Umrechnen: {e}");
                        continue;
                    }
                    self.enter(Phase::Playing);
                }
                Ok(Event::Title(title)) => {
                    if title != self.state.title {
                        self.state.title = title;
                        self.publish();
                    }
                }
                Ok(Event::Trouble) => self.enter(Phase::Reconnecting),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.track = None;
                    self.speaker = None;
                    self.enter(Phase::Idle);
                }
            }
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

impl Track {
    fn add(&mut self, sound: &[f32], from: u32, to: u32) -> Result<(), String> {
        debug_assert!(sound.len().is_multiple_of(CHANNELS));
        if self.shape.as_ref().is_none_or(|s| (s.from, s.to) != (from, to)) {
            self.shape = Some(Shape { from, to, resample: Resample::new(from, to)?, limiter: Limiter::new(to) });
        }
        let Some(shape) = &mut self.shape else { return Ok(()) };
        let start = self.ready.len();
        shape.resample.process(sound, &mut self.ready)?;
        shape.limiter.process(&mut self.ready[start..]);
        Ok(())
    }
}
