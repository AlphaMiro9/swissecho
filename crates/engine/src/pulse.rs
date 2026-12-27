//! Bild zur Musik. Gerechnet wird nur, solange jemand hinschaut.
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use swissecho_core::Analyzer;
use swissecho_core::dsp::FFT_SIZE;
pub use swissecho_core::dsp::Frame;

/// Bilder pro Sekunde.
const RATE: u32 = 50;
/// So lange ohne Nachfrage gilt: Es schaut niemand mehr hin.
const IDLE: Duration = Duration::from_secs(1);

#[derive(Default)]
struct Inner {
    frames: VecDeque<(Instant, Frame)>,
    asked: Option<Instant>,
}

#[derive(Clone, Default)]
pub struct Pulse(Arc<Mutex<Inner>>);

impl Pulse {
    /// Das Bild zu dem, was in diesem Moment aus dem Lautsprecher kommt.
    pub fn now(&self) -> Option<Frame> {
        let mut inner = self.0.lock().unwrap_or_else(|e| e.into_inner());
        let now = Instant::now();
        inner.asked = Some(now);
        while inner.frames.get(1).is_some_and(|(due, _)| *due <= now) {
            inner.frames.pop_front();
        }
        inner.frames.front().filter(|(due, _)| *due <= now && now - *due < IDLE).map(|(_, frame)| *frame)
    }
}

/// Hört bei der Wiedergabe mit.
pub struct Meter {
    pulse: Pulse,
    analyzer: Option<(u32, Analyzer)>,
    /// Die letzten Werte in Mono.
    recent: VecDeque<f32>,
    fresh: u32,
    /// Wann das zuletzt Übergebene zu hören ist.
    due: Instant,
}

impl Meter {
    pub fn new(pulse: Pulse) -> Self {
        Meter { pulse, analyzer: None, recent: VecDeque::new(), fresh: 0, due: Instant::now() }
    }

    /// `lead`: So viel später als sonst ist es zu hören.
    pub fn hear(&mut self, stereo: &[f32], rate: u32, lead: Duration) {
        let now = Instant::now();
        self.due = self.due.max(now + lead);
        let wanted = self.pulse.0.lock().is_ok_and(|inner| inner.asked.is_some_and(|at| now - at < IDLE));
        if !wanted {
            self.due += Duration::from_secs_f64(stereo.len() as f64 / 2.0 / f64::from(rate));
            return;
        }
        if self.analyzer.as_ref().is_none_or(|(old, _)| *old != rate) {
            self.analyzer = Some((rate, Analyzer::new(rate)));
        }
        let Some((_, analyzer)) = &mut self.analyzer else { return };
        let step = (rate / RATE).max(1);
        for part in stereo.chunks((step - self.fresh.min(step - 1)) as usize * 2) {
            self.recent.extend(part.as_chunks::<2>().0.iter().map(|[left, right]| (left + right) / 2.0));
            self.recent.drain(..self.recent.len().saturating_sub(FFT_SIZE));
            self.fresh += part.len() as u32 / 2;
            self.due += Duration::from_secs_f64(part.len() as f64 / 2.0 / f64::from(rate));
            if self.fresh >= step {
                self.fresh = 0;
                let frame = analyzer.analyze(self.recent.iter().copied());
                if let Ok(mut inner) = self.pulse.0.lock() {
                    inner.frames.push_back((self.due, frame));
                    let extra = inner.frames.len().saturating_sub(RATE as usize * 2);
                    inner.frames.drain(..extra);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_what_is_heard_only_while_someone_watches() {
        let pulse = Pulse::default();
        let mut meter = Meter::new(pulse.clone());
        let bass: Vec<f32> = (0..4800).flat_map(|i| [(i as f32 * 80.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.8; 2]).collect();
        meter.hear(&bass, 48_000, Duration::ZERO);
        assert!(pulse.now().is_none(), "ohne Zuschauer wird nicht gerechnet");
        for part in bass.chunks(700) {
            meter.hear(part, 48_000, Duration::ZERO);
        }
        // Noch liegt der Ton in der Ausgabe.
        assert!(pulse.now().is_none());
        std::thread::sleep(Duration::from_millis(210));
        let frame = pulse.now().unwrap();
        assert!(frame.bass > 0.1 && frame.bass > frame.high, "{frame:?}");
    }
}
