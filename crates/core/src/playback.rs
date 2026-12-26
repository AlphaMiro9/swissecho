//! Regeln der Wiedergabe: welche Adresse, wie lange warten, welcher Klang.
use crate::Station;
use std::time::Duration;

/// Mittenfrequenzen der fünf Regler in Hertz.
pub const BANDS: [f32; 5] = [60.0, 230.0, 910.0, 3600.0, 14_000.0];
pub const MAX_GAIN: f32 = 10.0;

/// Alle Adressen eines Senders in der Reihenfolge, in der sie versucht werden:
/// zuerst die passende zur Tonqualität, dann die andere, dann Ersatzadressen.
pub fn addresses(station: &Station, thrifty: bool) -> Vec<&str> {
    let (first, second) = if thrifty { (&station.low, &station.url) } else { (&station.url, &station.low) };
    let mut out: Vec<&str> = Vec::new();
    for address in [first, second].into_iter().chain(&station.alternates) {
        if !address.is_empty() && !out.contains(&address.as_str()) {
            out.push(address);
        }
    }
    out
}

/// Wartezeit vor Versuch Nummer `attempt`: erst kurz, dann höchstens eine halbe Minute.
pub fn retry_delay(attempt: u32) -> Duration {
    Duration::from_secs((1 << attempt.min(5)).min(30))
}

/// Liest gespeicherte Reglerwerte in Dezibel; Unlesbares gilt als neutral.
pub fn parse_gains(text: &str) -> [f32; BANDS.len()] {
    let mut out = [0.0; BANDS.len()];
    for (gain, value) in out.iter_mut().zip(text.split(',')) {
        *gain = value.trim().parse().ok().filter(|v: &f32| v.is_finite()).unwrap_or(0.0).clamp(-MAX_GAIN, MAX_GAIN);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_address_gets_its_turn() {
        let mut s = Station { url: "a".into(), low: "b".into(), alternates: vec!["c".into(), "a".into()], ..Default::default() };
        assert_eq!(vec!["a", "b", "c"], addresses(&s, false));
        assert_eq!(vec!["b", "a", "c"], addresses(&s, true));
        s.low.clear();
        s.alternates.clear();
        assert_eq!(vec!["a"], addresses(&s, true));
        assert_eq!([1, 2, 4, 30], [0, 1, 2, 99].map(|n| retry_delay(n).as_secs()));
    }

    #[test]
    fn gains_survive_bad_input() {
        assert_eq!([0.0; 5], parse_gains(""));
        assert_eq!([10.0, -10.0, 0.0, 0.0, 0.0], parse_gains("99,-99,x,NaN"));
    }
}
