//! Manche Sender liefern Spitzen weit über der Grenze. Der Begrenzer nimmt sie sanft zurück, statt sie abzuschneiden.
use crate::CHANNELS;

const CEILING: f32 = 0.98;
/// Wie lange es dauert, bis nach einer Spitze die halbe Rücknahme verschwunden ist.
const RELEASE_SECONDS: f32 = 0.08;
/// So weit schaut er voraus, damit die Rücknahme vor der Spitze beginnt.
const AHEAD_SECONDS: f32 = 0.003;

pub struct Limiter {
    ring: Vec<[f32; CHANNELS]>,
    at: usize,
    gain: f32,
    /// Ziel, bis die Spitze den Puffer verlassen hat.
    hold: usize,
    target: f32,
    attack: f32,
    release: f32,
}

impl Limiter {
    pub fn new(rate: u32) -> Self {
        let ahead = ((rate as f32 * AHEAD_SECONDS) as usize).max(1);
        Limiter {
            ring: vec![[0.0; CHANNELS]; ahead],
            at: 0,
            gain: 1.0,
            hold: 0,
            target: 1.0,
            attack: 1.0 / ahead as f32,
            release: 1.0 - 0.5f32.powf(1.0 / (rate as f32 * RELEASE_SECONDS)),
        }
    }

    pub fn process(&mut self, samples: &mut [f32]) {
        for frame in samples.as_chunks_mut::<CHANNELS>().0 {
            // Kaputte Werte dürfen nicht in die Rechnung geraten, sonst bliebe es danach still.
            let new = frame.map(|s| if s.is_finite() { s } else { 0.0 });
            let peak = new.iter().fold(0f32, |m, s| m.max(s.abs()));
            let need = if peak > CEILING { CEILING / peak } else { 1.0 };
            if need <= self.target || self.hold == 0 {
                self.target = need;
                self.hold = self.ring.len();
            } else {
                self.hold -= 1;
            }
            if self.gain > self.target {
                self.gain = (self.gain - self.attack).max(self.target);
            } else {
                self.gain += (self.target - self.gain) * self.release;
            }
            let old = std::mem::replace(&mut self.ring[self.at], new);
            self.at = (self.at + 1) % self.ring.len();
            *frame = old.map(|s| (s * self.gain).clamp(-1.0, 1.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(level: f32, frames: usize) -> Vec<f32> {
        (0..frames).flat_map(|i| [level * (i as f32 * 0.0626).sin(); CHANNELS]).collect()
    }

    #[test]
    fn loud_stations_stay_below_the_limit_without_clipping() {
        let mut sound = sine(1.47, 48_000);
        Limiter::new(48_000).process(&mut sound);
        let tail = &sound[9_600..];
        let peak = tail.iter().fold(0f32, |m, s| m.max(s.abs()));
        assert!((0.9..=CEILING + 0.001).contains(&peak), "{peak}");
        // Abgeschnitten stünden viele Werte genau an der Grenze.
        let flat = tail.windows(2 * CHANNELS + 1).filter(|w| w[0].abs() > 0.9 && w[0] == w[2] && w[2] == w[4]).count();
        assert_eq!(0, flat);
    }

    #[test]
    fn quiet_sound_only_arrives_later() {
        let start = sine(0.5, 1000);
        let mut sound = start.clone();
        let mut limiter = Limiter::new(48_000);
        limiter.process(&mut sound);
        let delay = limiter.ring.len() * CHANNELS;
        assert_eq!(start[..start.len() - delay], sound[delay..]);
    }

    #[test]
    fn broken_values_do_not_silence_the_rest() {
        let mut sound = sine(0.5, 2000);
        sound[10] = f32::NAN;
        sound[11] = f32::INFINITY;
        Limiter::new(48_000).process(&mut sound);
        assert!(sound.iter().all(|s| s.is_finite()));
        assert!(sound[3000..].iter().any(|s| s.abs() > 0.4));
    }
}
