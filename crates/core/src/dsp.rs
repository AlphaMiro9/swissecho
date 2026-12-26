//! Spektrumanalyse für die Visualisierung.
use realfft::{num_complex::Complex, RealFftPlanner, RealToComplex};
use std::sync::Arc;

pub const FFT_SIZE: usize = 1024;
pub const BANDS: usize = 64;

/// Pegel der drei Tonlagen, 0..1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Frame {
    pub bass: f32,
    pub mid: f32,
    pub high: f32,
    /// Springt bei einem Bassschlag auf 1 und klingt ab.
    pub beat: f32,
}

pub struct Analyzer {
    fft: Arc<dyn RealToComplex<f32>>,
    window: Vec<f32>,
    input: Vec<f32>,
    output: Vec<Complex<f32>>,
    edges: Vec<usize>,
    smooth: [f32; BANDS],
    bass_average: f32,
    beat: f32,
}

impl Analyzer {
    pub fn new(sample_rate: u32) -> Self {
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(FFT_SIZE);
        let window = (0..FFT_SIZE)
            .map(|i| {
                let x = std::f32::consts::TAU * i as f32 / (FFT_SIZE - 1) as f32;
                0.5 - 0.5 * x.cos()
            })
            .collect();
        let rate = sample_rate.max(8000) as f32;
        let (low, top) = (40.0_f32, (rate / 2.0).min(16000.0));
        // Logarithmische Bandgrenzen, jedes Band mindestens ein Bin breit.
        let mut edges = Vec::with_capacity(BANDS + 1);
        let mut last = 0;
        for i in 0..=BANDS {
            let f = low * (top / low).powf(i as f32 / BANDS as f32);
            let bin = ((f * FFT_SIZE as f32 / rate) as usize).max(last + 1);
            last = bin.min(FFT_SIZE / 2 + 1 - (BANDS - i).min(FFT_SIZE / 2));
            edges.push(last);
        }
        Self {
            input: fft.make_input_vec(),
            output: fft.make_output_vec(),
            fft,
            window,
            edges,
            smooth: [0.0; BANDS],
            bass_average: 0.0,
            beat: 0.0,
        }
    }

    /// Nimmt die neuesten Mono-Samples (-1..1) und liefert ein Bild.
    pub fn analyze(&mut self, samples: impl ExactSizeIterator<Item = f32>) -> Frame {
        let skip = samples.len().saturating_sub(FFT_SIZE);
        self.input.fill(0.0);
        for ((dst, s), w) in self.input.iter_mut().zip(samples.skip(skip)).zip(&self.window) {
            *dst = s * w;
        }
        // Puffergrössen stimmen immer, daher kann die FFT nicht fehlschlagen.
        let _ = self.fft.process(&mut self.input, &mut self.output);
        for b in 0..BANDS {
            let (from, to) = (self.edges[b], self.edges[b + 1].max(self.edges[b] + 1));
            let peak = self.output[from..to.min(self.output.len())]
                .iter()
                .map(|c| c.norm())
                .fold(0.0, f32::max);
            let db = 20.0 * (peak * 4.0 / FFT_SIZE as f32).max(1e-6).log10();
            let level = ((db + 60.0) / 55.0).clamp(0.0, 1.0);
            // Schnell hoch, langsam runter.
            let k = if level > self.smooth[b] { 0.6 } else { 0.15 };
            self.smooth[b] += (level - self.smooth[b]) * k;
        }
        let avg = |r: std::ops::Range<usize>| {
            let n = r.len() as f32;
            self.smooth[r].iter().sum::<f32>() / n
        };
        let (bass, mid, high) = (avg(0..16), avg(16..42), avg(42..BANDS));
        if bass > 0.25 && bass > self.bass_average * 1.18 {
            self.beat = 1.0;
        } else {
            self.beat *= 0.88;
        }
        self.bass_average += (bass - self.bass_average) * 0.05;
        Frame { bass, mid, high, beat: self.beat }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sine(freq: f32) -> impl ExactSizeIterator<Item = f32> {
        (0..FFT_SIZE).map(move |i| (std::f32::consts::TAU * freq * i as f32 / 44100.0).sin())
    }

    #[test]
    fn low_tone_is_bass_and_high_tone_is_treble() {
        let mut a = Analyzer::new(44100);
        let f = a.analyze(sine(100.0));
        assert!(f.bass > f.high * 2.0, "{} {}", f.bass, f.high);
        let mut a = Analyzer::new(44100);
        let f = a.analyze(sine(9000.0));
        assert!(f.high > f.bass, "{} {}", f.bass, f.high);
    }

    #[test]
    fn silence_stays_dark_at_any_sample_rate() {
        for rate in [8000, 22050, 48000, 96000] {
            let f = Analyzer::new(rate).analyze([0.0; 10].into_iter());
            assert_eq!([f.bass, f.mid, f.high, f.beat], [0.0; 4]);
        }
    }
}
