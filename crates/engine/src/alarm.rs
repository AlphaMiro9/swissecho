//! Das Läuten des Radioweckers: beginnt leise, und bleibt der Sender stumm, kommt der eingebaute Ton.
use std::sync::mpsc::{Receiver, sync_channel};
use std::time::{Duration, Instant};

use swissecho_core::alarm::volume;

use crate::stream::Event;

/// Derselbe Ton wie auf dem Handy.
const BELL: &[u8] = include_bytes!("../../../android/app/src/main/res/raw/alarm.wav");
/// Kopf einer schlichten WAV-Datei.
const HEAD: usize = 44;
/// So lange darf der Sender stumm sein.
const PATIENCE: Duration = Duration::from_secs(20);
/// Spätestens dann verstummt der eingebaute Ton.
const LIMIT: Duration = Duration::from_secs(600);
/// Wer die App leise gestellt hat, will trotzdem geweckt werden.
const LEAST: f32 = 0.5;

pub enum Turn {
    Go,
    Ring,
    Stop,
}

pub struct Alarm {
    start: Instant,
    /// Wann zuletzt etwas zu hören war.
    heard: Instant,
    ringing: Option<Instant>,
}

impl Alarm {
    pub fn new() -> Self {
        Alarm { start: Instant::now(), heard: Instant::now(), ringing: None }
    }

    pub fn volume(&self, level: f32) -> f32 {
        level.max(LEAST) * volume(self.start.elapsed().as_secs() as u32)
    }

    pub fn follow(&mut self, playing: bool, bell: bool) -> Turn {
        if playing {
            self.heard = Instant::now();
        }
        if bell {
            let since = *self.ringing.get_or_insert_with(Instant::now);
            return if since.elapsed() > LIMIT { Turn::Stop } else { Turn::Go };
        }
        if self.heard.elapsed() > PATIENCE { Turn::Ring } else { Turn::Go }
    }
}

/// Der Weckton, immer wieder von vorn, bis niemand mehr zuhört.
pub fn bell() -> Receiver<Event> {
    let (send, events) = sync_channel(4);
    std::thread::spawn(move || {
        let sound: Vec<f32> = BELL[HEAD..].as_chunks::<2>().0.iter().map(|b| f32::from(i16::from_le_bytes(*b)) / 32_768.0).collect();
        let rate = u32::from_le_bytes([BELL[24], BELL[25], BELL[26], BELL[27]]);
        for part in sound.chunks(1600).cycle() {
            if send.send(Event::Sound(part.iter().flat_map(|s| [*s, *s]).collect(), rate)).is_err() {
                return;
            }
        }
    });
    events
}
