//! Misst, was wirklich gehört wird. Erst ab zwei Minuten zählt es, dann von Anfang an; wer einen Sender nach wenigen
//! Sekunden gegen einen anderen tauscht, hat ihn weggeschaltet.
use std::ops::RangeInclusive;

const ENOUGH: u64 = 120_000;
/// Kürzer ist nur Durchdrehen der Senderwahl, länger schon Zuhören.
const BRIEF: RangeInclusive<u64> = 8_000..=60_000;

#[derive(Clone, Debug, PartialEq)]
pub enum Heard {
    Minutes(String, f32),
    Skipped { from: String, to: String },
}

#[derive(Default)]
pub struct Ear {
    item: Option<String>,
    running: bool,
    last: u64,
    total: u64,
    open: u64,
}

impl Ear {
    /// `item` ist, was im Player steht, `now` eine gleichmässig laufende Uhr in Millisekunden.
    pub fn update(&mut self, item: Option<&str>, playing: bool, now: u64) -> Vec<Heard> {
        let mut out = Vec::new();
        if self.running {
            let passed = now.saturating_sub(self.last);
            self.total += passed;
            self.open += passed;
        }
        self.last = now;
        self.running = playing && item.is_some();
        if let Some(old) = &self.item {
            if self.total >= ENOUGH && self.open > 0 {
                out.push(Heard::Minutes(old.clone(), self.open as f32 / 60_000.0));
                self.open = 0;
            }
        }
        if item != self.item.as_deref() {
            if let (Some(from), Some(to)) = (&self.item, item) {
                if BRIEF.contains(&self.total) {
                    out.push(Heard::Skipped { from: from.clone(), to: to.to_owned() });
                }
            }
            self.item = item.map(str::to_owned);
            self.total = 0;
            self.open = 0;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_listening_and_notices_skips() {
        let mut ear = Ear::default();
        let mut all = Vec::new();
        for (item, playing, now) in [
            (Some("a"), true, 0),
            (Some("b"), true, 3_000),  // durchgedreht
            (Some("c"), true, 30_000), // b nach 27 Sekunden weggeschaltet
        ] {
            all.extend(ear.update(item, playing, now));
        }
        assert_eq!(vec![Heard::Skipped { from: "b".into(), to: "c".into() }], all);
        assert!(ear.update(Some("c"), true, 120_000).is_empty());
        assert_eq!(vec![Heard::Minutes("c".into(), 2.0)], ear.update(Some("c"), true, 150_000));
        let mut minutes = 2.0;
        for (item, playing, now) in [
            (Some("c"), false, 180_000),
            (Some("c"), false, 9_000_000), // Pause zählt nicht
            (Some("c"), true, 9_000_000),
            (None, false, 9_060_000),
        ] {
            for heard in ear.update(item, playing, now) {
                let Heard::Minutes(_, m) = heard else { panic!("{heard:?}") };
                minutes += m;
            }
        }
        assert!((minutes - 3.5f32).abs() < 0.01);
        // Anhalten ist kein Wegschalten.
        assert!(ear.update(Some("d"), true, 9_100_000).is_empty());
        assert!(ear.update(None, false, 9_130_000).is_empty());
    }
}
