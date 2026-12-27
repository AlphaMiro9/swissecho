//! Zwei Geräte spielen zugleich: Was hier in den Lautsprecher geht, bekommt auch das andere, mit genügend Vorsprung.
use std::sync::Arc;
use std::time::{Duration, Instant};

use swissecho_audio::CHANNELS;
use swissecho_core::duet::{Piece, Side};

use crate::player::Speaker;

/// So viele Sekunden liegt der Ton hier bereit, bevor er klingt. In dieser Zeit muss er drüben sein, auch bei schlechtem WLAN.
pub const LEAD: f32 = 0.8;
/// So oft erfährt das andere Gerät, wo wir sind.
const TELL: Duration = Duration::from_millis(200);
/// So viel Ton geht auf einmal hinüber.
const BLOCK: usize = 960 * CHANNELS;

/// Der Draht zum andern Gerät.
#[derive(Clone)]
pub struct Partner {
    pub side: Side,
    /// Ab hier zählen die Zeiten in [`Piece::Anchor`].
    pub since: Instant,
    /// Darf nicht warten: Der Faden der Wiedergabe ruft es.
    pub send: Arc<dyn Fn(Piece) + Send + Sync>,
}

impl std::fmt::Debug for Partner {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Partner").field("side", &self.side).finish_non_exhaustive()
    }
}

impl Partner {
    pub fn tell(&self, piece: Piece) {
        (self.send)(piece);
    }
}

/// Der eigene Lautsprecher und der des andern Geräts.
pub struct Pair {
    local: Box<dyn Speaker>,
    partner: Partner,
    /// So viele Werte je Kanal gingen schon hinaus.
    sent: u64,
    told: Option<Instant>,
    mine: Vec<f32>,
}

impl Pair {
    pub fn new(local: Box<dyn Speaker>, partner: Partner) -> Self {
        partner.tell(Piece::Start(local.rate()));
        Pair { local, partner, sent: 0, told: None, mine: Vec::new() }
    }

    /// Zu Beginn und nach einem Aussetzer: erst Stille, sonst hätte das andere Gerät keinen Vorsprung.
    fn pad(&mut self) {
        let heard = self.local.heard().map_or(0, |(frame, _)| frame);
        if self.sent > heard {
            return;
        }
        let silence = vec![0.0; (self.local.rate() as f32 * LEAD) as usize * CHANNELS];
        self.sent += (self.local.push(&silence) / CHANNELS) as u64;
    }

    fn tell(&mut self) {
        if self.told.is_some_and(|at| at.elapsed() < TELL) {
            return;
        }
        let Some((frame, at)) = self.local.heard() else { return };
        self.told = Some(Instant::now());
        self.partner.tell(Piece::Anchor(frame, at.saturating_duration_since(self.partner.since).as_micros() as i64));
    }
}

impl Speaker for Pair {
    fn rate(&self) -> u32 {
        self.local.rate()
    }

    fn lost(&self) -> bool {
        self.local.lost()
    }

    fn push(&mut self, samples: &[f32]) -> usize {
        self.pad();
        self.tell();
        let side = self.partner.side;
        self.mine.clear();
        self.mine.extend(samples.as_chunks::<CHANNELS>().0.iter().flat_map(|frame| side.split(*frame).0));
        let done = self.local.push(&self.mine);
        for block in samples[..done].chunks(BLOCK) {
            let theirs = block.as_chunks::<CHANNELS>().0.iter().flat_map(|frame| side.split(*frame).1);
            let sound: Vec<i16> = theirs.map(|s| (s.clamp(-1.0, 1.0) * 32_767.0) as i16).collect();
            self.partner.tell(Piece::Sound(self.sent, sound));
            self.sent += (block.len() / CHANNELS) as u64;
        }
        done
    }

    fn heard(&self) -> Option<(u64, Instant)> {
        self.local.heard()
    }

    fn lead(&self) -> Duration {
        Duration::from_secs_f32(LEAD)
    }
}

impl Drop for Pair {
    /// Pause, Sprung oder anderer Sender: Drüben soll es im selben Moment still sein.
    fn drop(&mut self) {
        self.partner.tell(Piece::Clear);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    /// Nimmt höchstens so viel, wie Platz hat, und hat so viel schon gespielt.
    struct Local(usize, Arc<Mutex<(u64, Vec<f32>)>>);

    impl Speaker for Local {
        fn rate(&self) -> u32 {
            1_000
        }
        fn lost(&self) -> bool {
            false
        }
        fn push(&mut self, samples: &[f32]) -> usize {
            let mut state = self.1.lock().unwrap();
            let room = self.0 + state.0 as usize * CHANNELS - state.1.len();
            let done = samples.len().min(room);
            state.1.extend(&samples[..done]);
            done
        }
        fn heard(&self) -> Option<(u64, Instant)> {
            Some((self.1.lock().unwrap().0, Instant::now()))
        }
    }

    #[test]
    fn the_other_device_gets_the_same_sound_ahead_of_time() {
        let (state, told) = (Arc::new(Mutex::new((0, Vec::new()))), Arc::new(Mutex::new(Vec::new())));
        let news = told.clone();
        let partner = Partner { side: Side::Left, since: Instant::now(), send: Arc::new(move |piece| news.lock().unwrap().push(piece)) };
        let mut pair = Pair::new(Box::new(Local(1_600, state.clone())), partner);
        // Zuerst füllt Stille den Vorsprung; erst danach hat Ton Platz.
        assert_eq!(0, pair.push(&[0.5, -0.5]));
        assert_eq!((800, 1_600), (pair.sent, state.lock().unwrap().1.len()));
        state.lock().unwrap().0 = 100;
        assert_eq!(4, pair.push(&[0.5, -0.5, 0.25, -0.25]));
        assert_eq!([-0.5, -0.5, -0.25, -0.25], state.lock().unwrap().1[1_600..]);
        // Alles gespielt, nichts kam nach: wieder mit Vorsprung.
        state.lock().unwrap().0 = 802;
        pair.push(&[]);
        assert_eq!(1_602, pair.sent);
        drop(pair);
        let told = told.lock().unwrap();
        assert!(matches!(told[..], [Piece::Start(1_000), Piece::Anchor(0, _), Piece::Sound(800, ref sound), Piece::Clear] if *sound == [16_383, 16_383, 8_191, 8_191]), "{told:?}");
    }
}
