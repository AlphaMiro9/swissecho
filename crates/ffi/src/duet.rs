//! Zusammen mit dem Computer spielen; der Ton kommt von dort.
use std::sync::Arc;

use swissecho_core::duet::{Now, Side, Wish};
use swissecho_sync::duet::{Duet, Said};

use crate::{CastMedia, CastPhase};

/// Was auf welchem Gerät zu hören ist.
#[derive(Clone, Copy, uniffi::Enum)]
pub enum DuetSide {
    Both,
    /// Das Handy spielt links, der Computer rechts.
    Left,
    Right,
}

/// Was am Computer läuft.
#[derive(uniffi::Record)]
pub struct DuetNow {
    pub media: Option<CastMedia>,
    pub phase: CastPhase,
    pub position: f64,
    pub duration: f64,
    pub side: DuetSide,
    /// So viele Millisekunden früher spielt das Handy.
    pub shift: i32,
}

impl From<Now> for DuetNow {
    fn from(now: Now) -> Self {
        let side = match now.side {
            Side::Both => DuetSide::Both,
            Side::Left => DuetSide::Left,
            Side::Right => DuetSide::Right,
        };
        DuetNow { media: now.media.map(Into::into), phase: now.phase.into(), position: now.position, duration: now.duration, side, shift: now.shift }
    }
}

#[derive(uniffi::Object)]
pub struct SyncDuet(pub(crate) Arc<Duet>);

impl SyncDuet {
    fn wish(&self, wish: Wish) {
        self.0.say(Said::Wish(wish));
    }
}

#[uniffi::export]
impl SyncDuet {
    /// So heisst der Computer.
    pub fn name(&self) -> String {
        self.0.name.clone()
    }

    /// Ob der Computer angefangen hat.
    pub fn invited(&self) -> bool {
        self.0.invited
    }

    pub fn load(&self, media: CastMedia) {
        self.wish(Wish::Play(media.into()));
    }

    pub fn play(&self) {
        self.wish(Wish::Resume);
    }

    pub fn pause(&self) {
        self.wish(Wish::Pause);
    }

    pub fn stop(&self) {
        self.wish(Wish::Stop);
    }

    pub fn seek(&self, seconds: f64) {
        self.wish(Wish::Seek(seconds));
    }

    pub fn speed(&self, rate: f64) {
        self.wish(Wish::Speed(rate));
    }

    pub fn side(&self, side: DuetSide) {
        self.wish(Wish::Side(match side {
            DuetSide::Both => Side::Both,
            DuetSide::Left => Side::Left,
            DuetSide::Right => Side::Right,
        }));
    }

    pub fn shift(&self, millis: i32) {
        self.wish(Wish::Shift(millis));
    }

    /// Werte je Sekunde; 0, solange der Computer noch keinen Ton schickte.
    pub fn rate(&self) -> u32 {
        self.0.rate()
    }

    /// So viele Werte Ton (16 Bit, links und rechts), deren erster in `ahead` Mikrosekunden zu hören sein wird.
    pub fn sound(&self, frames: u32, ahead: i64) -> Vec<u8> {
        let mut out = vec![0; frames.min(48_000) as usize * 2];
        self.0.fill(&mut out, ahead);
        out.iter().flat_map(|s| s.to_le_bytes()).collect()
    }

    /// Hört auf. Der Computer spielt für sich weiter.
    pub fn end(&self) {
        self.0.end();
    }
}
