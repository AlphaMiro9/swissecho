//! Der Weg vom Decoder zur Ausgabe: Tempo, Umrechnen, Klang und Grenze.
use std::sync::mpsc::{Receiver, TryRecvError};
use std::time::Instant;

use swissecho_audio::{CHANNELS, Limiter, Resample, Stretch, Tone};
use swissecho_core::playback::BANDS;

use crate::episode::Over;
use crate::player::Speaker;
use crate::pulse::Meter;
use crate::stream::Event;

pub type Gains = [f32; BANDS.len()];

struct Shape {
    from: u32,
    to: u32,
    stretch: Stretch,
    resample: Resample,
    tone: Tone,
    limiter: Limiter,
}

/// Was der Decoder als Nächstes brachte.
pub enum Flow {
    Sound,
    /// Gerade ist nichts da.
    Dry,
    Length(f64),
    End(Over),
    /// Der Decoder ist weg.
    Gone,
}

pub struct Voice {
    events: Receiver<Event>,
    shape: Option<Shape>,
    /// Fertig gerechnet, aber noch ohne Platz in der Ausgabe.
    ready: Vec<f32>,
    speed: f64,
    /// Sekunde, die gerade klingt.
    pub position: f64,
    /// Wann zuletzt Ton kam.
    pub fed: Instant,
}

fn tone(rate: u32, gains: Gains) -> Tone {
    Tone::new(rate, BANDS.into_iter().zip(gains))
}

impl Voice {
    pub fn new(events: Receiver<Event>, speed: f64) -> Self {
        Voice { events, shape: None, ready: Vec::new(), speed, position: 0.0, fed: Instant::now() }
    }

    /// Weiter mit einem anderen Decoder an einer anderen Stelle.
    pub fn jump(&mut self, events: Receiver<Event>, position: f64) {
        *self = Voice { position, ..Voice::new(events, self.speed) };
    }

    pub fn set_tone(&mut self, gains: Gains) {
        if let Some(shape) = &mut self.shape {
            shape.tone = tone(shape.to, gains);
        }
    }

    pub fn set_speed(&mut self, speed: f64) {
        self.speed = speed;
        if let Some(shape) = &mut self.shape {
            shape.stretch.set(speed);
        }
    }

    /// So viele Sekunden der Folge sind gerechnet, aber noch nicht in der Ausgabe.
    pub fn behind(&self, rate: u32) -> f64 {
        (self.ready.len() / CHANNELS) as f64 / f64::from(rate) * self.speed
    }

    /// Gibt der Ausgabe, was sie nimmt, und zählt es in `sent`. Meldet, ob alles weg ist.
    pub fn drain(&mut self, speaker: &mut dyn Speaker, meter: &mut Meter, sent: &mut u64) -> bool {
        if !self.ready.is_empty() {
            let done = speaker.push(&self.ready);
            meter.hear(&self.ready[..done], speaker.rate(), speaker.lead());
            *sent += (done / CHANNELS) as u64;
            self.ready.drain(..done);
            if !self.ready.is_empty() {
                self.fed = Instant::now();
            }
        }
        self.ready.is_empty()
    }

    pub fn next(&mut self, to: u32, gains: Gains) -> Flow {
        match self.events.try_recv() {
            Ok(Event::At(time)) => {
                self.position = time;
                self.next(to, gains)
            }
            Ok(Event::Sound(sound, rate)) => {
                if let Err(e) = self.add(&sound, rate, to, gains) {
                    tracing::warn!("Umrechnen: {e}");
                    return self.next(to, gains);
                }
                self.position += (sound.len() / CHANNELS) as f64 / f64::from(rate);
                self.fed = Instant::now();
                Flow::Sound
            }
            Ok(Event::Length(length)) => Flow::Length(length),
            Ok(Event::End(over)) => Flow::End(over),
            Err(TryRecvError::Empty) => Flow::Dry,
            Err(TryRecvError::Disconnected) => Flow::Gone,
        }
    }

    fn add(&mut self, sound: &[f32], from: u32, to: u32, gains: Gains) -> Result<(), String> {
        debug_assert!(sound.len().is_multiple_of(CHANNELS));
        if self.shape.as_ref().is_none_or(|s| (s.from, s.to) != (from, to)) {
            let stretch = Stretch::new(from, self.speed);
            self.shape = Some(Shape { from, to, stretch, resample: Resample::new(from, to)?, tone: tone(to, gains), limiter: Limiter::new(to) });
        }
        let Some(shape) = &mut self.shape else { return Ok(()) };
        let start = self.ready.len();
        let mut paced = Vec::with_capacity(sound.len());
        shape.stretch.process(sound, &mut paced);
        shape.resample.process(&paced, &mut self.ready)?;
        shape.tone.process(&mut self.ready[start..]);
        shape.limiter.process(&mut self.ready[start..]);
        Ok(())
    }
}
