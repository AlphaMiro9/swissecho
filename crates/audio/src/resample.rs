//! Rechnet auf die Abtastrate des Ausgabegeräts um; Windows nimmt nur die eigene an.
use crate::CHANNELS;
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};

const CHUNK: usize = 512;

pub struct Resample {
    engine: Option<Fft<f32>>,
    waiting: Vec<f32>,
    out: Vec<f32>,
}

impl Resample {
    pub fn new(from: u32, to: u32) -> Result<Self, String> {
        let engine = if from == to {
            None
        } else {
            let engine = Fft::new(from as usize, to as usize, CHUNK, CHANNELS, FixedSync::Input);
            Some(engine.map_err(|e| e.to_string())?)
        };
        let room = engine.as_ref().map_or(0, |e| e.output_frames_max() * CHANNELS);
        Ok(Resample { engine, waiting: Vec::new(), out: vec![0.0; room] })
    }

    /// Hängt das Ergebnis an `out` an; ein Rest wartet auf den nächsten Aufruf.
    pub fn process(&mut self, samples: &[f32], out: &mut Vec<f32>) -> Result<(), String> {
        let Some(engine) = &mut self.engine else {
            out.extend_from_slice(samples);
            return Ok(());
        };
        self.waiting.extend_from_slice(samples);
        let mut done = 0;
        loop {
            let frames = engine.input_frames_next();
            let Some(part) = self.waiting.get(done..done + frames * CHANNELS) else { break };
            let room = self.out.len() / CHANNELS;
            let input = InterleavedSlice::new(part, CHANNELS, frames).map_err(|e| e.to_string())?;
            let mut output = InterleavedSlice::new_mut(&mut self.out, CHANNELS, room).map_err(|e| e.to_string())?;
            let (_, written) = engine.process_into_buffer(&input, &mut output, None).map_err(|e| e.to_string())?;
            out.extend_from_slice(&self.out[..written * CHANNELS]);
            done += frames * CHANNELS;
        }
        self.waiting.drain(..done);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_pitch_level_and_length() {
        for (from, to) in [(44_100u32, 48_000u32), (48_000, 44_100), (22_050, 48_000), (48_000, 48_000)] {
            let sound: Vec<f32> =
                (0..from).flat_map(|i| [0.5 * (i as f32 * 440.0 * std::f32::consts::TAU / from as f32).sin(); CHANNELS]).collect();
            let mut out = Vec::new();
            let mut resample = Resample::new(from, to).unwrap();
            for part in sound.chunks(2 * 333) {
                resample.process(part, &mut out).unwrap();
            }
            let frames = out.len() / CHANNELS;
            assert!(frames.abs_diff(to as usize) < 2048, "{from} {to} {frames}");
            let left: Vec<f32> = out.iter().step_by(CHANNELS).copied().skip(4000).take(to as usize / 2).collect();
            let crossings = left.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            assert!(crossings.abs_diff(220) <= 1, "{from} {to} {crossings}");
            let peak = left.iter().fold(0f32, |m, s| m.max(s.abs()));
            assert!((peak - 0.5).abs() < 0.01, "{from} {to} {peak}");
        }
    }
}
