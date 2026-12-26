//! Der Klangregler: fünf Glocken hintereinander, jede hebt oder senkt ihren Bereich.
use crate::CHANNELS;
use std::f32::consts::{PI, SQRT_2};

/// Koeffizienten nach dem «Audio EQ Cookbook» von Robert Bristow-Johnson, durch a0 geteilt.
#[derive(Clone, Copy)]
struct Bell {
    b: [f32; 3],
    a: [f32; 2],
    memory: [[f32; 2]; CHANNELS],
}

impl Bell {
    fn new(rate: f32, hz: f32, gain: f32) -> Self {
        let level = 10f32.powf(gain / 40.0);
        let turn = 2.0 * PI * hz / rate;
        // Breit genug, dass sich benachbarte Regler ohne Loch ergänzen.
        let width = turn.sin() * SQRT_2 / 2.0;
        let whole = 1.0 + width / level;
        let middle = -2.0 * turn.cos() / whole;
        Bell {
            b: [(1.0 + width * level) / whole, middle, (1.0 - width * level) / whole],
            a: [middle, (1.0 - width / level) / whole],
            memory: Default::default(),
        }
    }

    fn step(&mut self, x: f32, channel: usize) -> f32 {
        let m = &mut self.memory[channel];
        let y = self.b[0] * x + m[0];
        m[0] = self.b[1] * x - self.a[0] * y + m[1];
        m[1] = self.b[2] * x - self.a[1] * y;
        y
    }
}

pub struct Tone {
    bells: Vec<Bell>,
}

impl Tone {
    /// `bands` sind Mittenfrequenz in Hertz und Verstärkung in Dezibel. Neutrale Regler kosten nichts.
    pub fn new(rate: u32, bands: impl Iterator<Item = (f32, f32)>) -> Self {
        let rate = rate as f32;
        Tone { bells: bands.filter(|(hz, gain)| *gain != 0.0 && *hz < rate * 0.45).map(|(hz, gain)| Bell::new(rate, hz, gain)).collect() }
    }

    pub fn process(&mut self, samples: &mut [f32]) {
        for bell in &mut self.bells {
            for frame in samples.as_chunks_mut::<CHANNELS>().0 {
                for (channel, value) in frame.iter_mut().enumerate() {
                    *value = bell.step(if value.is_finite() { *value } else { 0.0 }, channel);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verstärkung in Dezibel, gemessen an einem Ton.
    fn measured(tone: &mut Tone, hz: f32) -> f32 {
        let mut sound: Vec<f32> = (0..48_000).flat_map(|i| [(2.0 * PI * hz * i as f32 / 48_000.0).sin(); CHANNELS]).collect();
        tone.process(&mut sound);
        let peak = sound[48_000..].iter().fold(0f32, |a, b| a.max(b.abs()));
        20.0 * peak.log10()
    }

    #[test]
    fn each_control_moves_its_own_range() {
        let bands = |gains: [f32; 5]| [60.0, 230.0, 910.0, 3600.0, 14_000.0].into_iter().zip(gains);
        let mut bass = Tone::new(48_000, bands([10.0, 0.0, 0.0, 0.0, 0.0]));
        assert!((measured(&mut bass, 60.0) - 10.0).abs() < 0.2);
        assert!(measured(&mut Tone::new(48_000, bands([10.0, 0.0, 0.0, 0.0, 0.0])), 3600.0).abs() < 0.2);
        assert!((measured(&mut Tone::new(48_000, bands([0.0, 0.0, 0.0, -10.0, 0.0])), 3600.0) + 10.0).abs() < 0.2);
        // Kaputte Werte bleiben nicht im Gedächtnis hängen.
        bass.process(&mut [f32::NAN; 8]);
        assert!(measured(&mut bass, 60.0).is_finite());
        let mut same = [0.3, -0.7, 0.1, 0.9];
        Tone::new(48_000, bands([0.0; 5])).process(&mut same);
        assert_eq!([0.3, -0.7, 0.1, 0.9], same);
    }
}
