//! Spielt schneller oder langsamer, ohne dass Stimmen höher oder tiefer klingen: Kurze Stücke rücken zusammen oder
//! auseinander und werden dort überblendet, wo ihre Wellen am besten aufeinander passen.
use crate::CHANNELS;

/// Länge eines Stücks und wie weit nach der passenden Stelle gesucht wird, in Sekunden.
const PIECE: f32 = 0.024;
const SEARCH: f32 = 0.012;
/// Zum Vergleichen genügt jeder vierte Wert; das spart das Sechzehnfache.
const COARSE: usize = 4;

pub struct Stretch {
    speed: f64,
    piece: usize,
    search: usize,
    input: Vec<f32>,
    /// Wo das nächste Stück ohne Umweg weiterginge.
    next: usize,
    /// Wo es nach dem Tempo beginnen soll.
    ideal: f64,
}

impl Stretch {
    pub fn new(rate: u32, speed: f64) -> Self {
        let frames = |seconds: f32| (rate as f32 * seconds) as usize;
        Stretch { speed, piece: frames(PIECE).max(1), search: frames(SEARCH), input: Vec::new(), next: 0, ideal: 0.0 }
    }

    pub fn set(&mut self, speed: f64) {
        self.speed = speed;
        self.ideal = self.next as f64;
    }

    /// Hängt das Ergebnis an `out` an; ein Rest wartet auf den nächsten Aufruf.
    pub fn process(&mut self, sound: &[f32], out: &mut Vec<f32>) {
        if self.speed == 1.0 {
            out.extend(self.input.drain(..).skip(self.next * CHANNELS));
            (self.next, self.ideal) = (0, 0.0);
            out.extend_from_slice(sound);
            return;
        }
        self.input.extend_from_slice(sound);
        let frames = self.input.len() / CHANNELS;
        while self.ideal as usize + self.search + 2 * self.piece < frames && self.next + self.piece < frames {
            let from = self.fitting();
            for i in 0..self.piece {
                let part = (i as f32 + 0.5) / self.piece as f32;
                for channel in 0..CHANNELS {
                    let old = self.input[(self.next + i) * CHANNELS + channel];
                    let new = self.input[(from + i) * CHANNELS + channel];
                    out.push(old + (new - old) * part);
                }
            }
            self.next = from + self.piece;
            self.ideal += self.piece as f64 * self.speed;
        }
        let done = self.next.min((self.ideal as usize).saturating_sub(self.search));
        self.input.drain(..done * CHANNELS);
        self.next -= done;
        self.ideal -= done as f64;
    }

    fn mono(&self, frame: usize) -> f32 {
        self.input[frame * CHANNELS] + self.input[frame * CHANNELS + 1]
    }

    /// Die Stelle um `ideal`, die der natürlichen Fortsetzung am ähnlichsten ist.
    fn fitting(&self) -> usize {
        let middle = self.ideal as usize;
        let score = |from: usize, step: usize| {
            let (mut both, mut power) = (0.0, 1e-9);
            for i in (0..self.piece).step_by(step) {
                let (a, b) = (self.mono(self.next + i), self.mono(from + i));
                both += a * b;
                power += b * b;
            }
            both / power.sqrt()
        };
        let best = |range: std::ops::RangeInclusive<usize>, step: usize, part: usize| {
            range.step_by(step).map(|from| (score(from, part), from)).max_by(|a, b| a.0.total_cmp(&b.0)).map_or(middle, |(_, from)| from)
        };
        let rough = best(middle.saturating_sub(self.search)..=middle + self.search, COARSE, COARSE);
        best(rough.saturating_sub(COARSE)..=(rough + COARSE).min(middle + self.search), 1, 1)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_changes_but_pitch_and_level_stay() {
        let rate = 44_100;
        let sound: Vec<f32> = (0..3 * rate).flat_map(|i| [0.5 * (i as f32 * 220.0 * std::f32::consts::TAU / rate as f32).sin(); CHANNELS]).collect();
        for speed in [0.8, 1.0, 1.25, 1.5, 2.0] {
            let mut stretch = Stretch::new(rate, speed);
            let mut out = Vec::new();
            sound.chunks(2 * 1152).for_each(|part| stretch.process(part, &mut out));
            let frames = out.len() / CHANNELS;
            let expected = 3.0 * f64::from(rate) / speed;
            assert!((frames as f64 - expected).abs() < 0.12 * f64::from(rate), "{speed}: {frames} statt {expected}");
            let left: Vec<f32> = out.iter().step_by(CHANNELS).copied().skip(4000).take(rate as usize).collect();
            let crossings = left.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            assert!(crossings.abs_diff(220) <= 3, "{speed}: {crossings}");
            let peak = left.iter().fold(0f32, |m, s| m.max(s.abs()));
            assert!((0.45..0.55).contains(&peak), "{speed}: {peak}");
            // Kein Knacken an den Nähten.
            let jump = left.windows(2).map(|w| (w[1] - w[0]).abs()).fold(0f32, f32::max);
            assert!(jump < 0.03, "{speed}: {jump}");
        }
    }

    #[test]
    fn changing_the_speed_loses_nothing() {
        let mut stretch = Stretch::new(8000, 2.0);
        let mut out = Vec::new();
        for round in 0..40 {
            stretch.set(if round % 2 == 0 { 2.0 } else { 1.0 });
            stretch.process(&[0.1; 1600], &mut out);
        }
        let frames = out.len() / CHANNELS;
        assert!((22_000..=32_000).contains(&frames), "{frames}");
        assert!(out.iter().all(|s| (s - 0.1).abs() < 1e-4));
        stretch.set(2.0);
        stretch.process(&[], &mut out);
    }
}
