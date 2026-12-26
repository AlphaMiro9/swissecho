//! Liest nur die Köpfe der Tonrahmen von MP3 und AAC. Daraus entsteht ein Verzeichnis, wo welche Sekunde liegt.
use rusty_aac::parse_adts;
use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mp3,
    Aac,
}

impl Kind {
    pub fn extension(self) -> &'static str {
        match self {
            Kind::Mp3 => "mp3",
            Kind::Aac => "aac",
        }
    }
}

const HEADER: usize = 9;
/// Feiner muss das Verzeichnis nicht sein.
const STEP: f64 = 0.1;

/// Art, Länge in Bytes und Dauer in Sekunden des Rahmens am Anfang von `data`.
fn header(data: &[u8]) -> Option<(Kind, usize, f64)> {
    if let Ok(h) = parse_adts(data) {
        let blocks = f64::from(data.get(6)? & 3) + 1.0;
        return (h.frame_length > h.header_len && h.sample_rate > 0).then(|| (Kind::Aac, h.frame_length, 1024.0 * blocks / f64::from(h.sample_rate)));
    }
    let [0xFF, b, c, ..] = *data else { return None };
    let first = match (b >> 3) & 3 {
        3 => 0,
        2 => 1,
        0 => 2,
        _ => return None,
    };
    let third = match (b >> 1) & 3 {
        1 => true,
        2 => false,
        _ => return None,
    };
    if b < 0xE0 {
        return None;
    }
    let bitrates: [usize; 14] = match (first, third) {
        (0, true) => [32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
        (0, false) => [32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
        _ => [8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
    };
    let bitrate = bitrates.get(usize::from(c >> 4).checked_sub(1)?)? * 1000;
    let rate = [44_100, 48_000, 32_000].get(usize::from((c >> 2) & 3))? >> first;
    let samples = if third && first > 0 { 576 } else { 1152 };
    Some((Kind::Mp3, samples / 8 * bitrate / rate + usize::from((c >> 1) & 1), samples as f64 / rate as f64))
}

/// Läuft beim Laden mit. Stellen zählen ab dem Beginn des Senders, auch über neue Verbindungen hinweg.
#[derive(Default)]
pub struct Frames {
    rest: Vec<u8>,
    /// Stelle, an der `rest` beginnt.
    at: u64,
    /// Zählt nicht mehr zu `rest`: Der laufende Rahmen reicht noch so weit.
    skip: usize,
    kind: Option<Kind>,
    /// Ob der letzte Rahmen lückenlos anschloss.
    locked: bool,
    seconds: f64,
    marks: VecDeque<(u64, f64)>,
}

impl Frames {
    pub fn push(&mut self, data: &[u8]) {
        let jump = self.skip.min(data.len());
        self.skip -= jump;
        self.at += jump as u64;
        self.rest.extend_from_slice(&data[jump..]);
        let mut at = 0;
        while at + HEADER <= self.rest.len() {
            let Some((kind, length, seconds)) = header(&self.rest[at..]) else {
                self.locked = false;
                at += 1;
                continue;
            };
            if !self.locked {
                // Das Muster kommt auch mitten im Ton vor; erst ein zweiter Kopf dahinter beweist einen Rahmen.
                let Some(next) = self.rest.get(at + length..).filter(|next| next.len() >= HEADER) else { break };
                if header(next).is_none_or(|(k, ..)| k != kind) {
                    at += 1;
                    continue;
                }
                self.locked = true;
            }
            self.kind = Some(kind);
            if self.marks.back().is_none_or(|(_, time)| self.seconds - time >= STEP) {
                self.marks.push_back((self.at + at as u64, self.seconds));
            }
            self.seconds += seconds;
            at += length;
        }
        self.skip += at.saturating_sub(self.rest.len());
        let done = at.min(self.rest.len());
        self.rest.drain(..done);
        self.at += done as u64;
    }

    /// Eine neue Verbindung beginnt an der Stelle `at`, die Zeit läuft weiter.
    pub fn restart(&mut self, at: u64) {
        self.rest.clear();
        (self.at, self.skip, self.locked, self.kind) = (at, 0, false, None);
    }

    pub fn kind(&self) -> Option<Kind> {
        self.kind
    }

    /// So viel Ton ist insgesamt angekommen.
    pub fn seconds(&self) -> f64 {
        self.seconds
    }

    /// Vergisst, was vor `offset` liegt.
    pub fn trim(&mut self, offset: u64) {
        while self.marks.front().is_some_and(|(at, _)| *at < offset) {
            self.marks.pop_front();
        }
    }

    pub fn oldest(&self) -> Option<f64> {
        self.marks.front().map(|(_, time)| *time)
    }

    /// Beginn des Rahmens, der zur Zeit `seconds` klingt; am Rand der nächstgelegene.
    pub fn offset(&self, seconds: f64) -> Option<u64> {
        let next = self.marks.partition_point(|(_, time)| *time <= seconds);
        self.marks.get(next.saturating_sub(1)).map(|(at, _)| *at)
    }

    pub fn time(&self, offset: u64) -> Option<f64> {
        let next = self.marks.partition_point(|(at, _)| *at <= offset);
        self.marks.get(next.saturating_sub(1)).map(|(_, time)| *time)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TON: &[u8] = include_bytes!("../tests/data/ton440.mp3");

    #[test]
    fn every_second_has_its_place() {
        let mut whole = Frames::default();
        whole.push(TON);
        assert_eq!(Some(Kind::Mp3), whole.kind());
        assert!((0.9..1.2).contains(&whole.seconds()), "{}", whole.seconds());
        // Beliebig zerteilt kommt dasselbe heraus.
        for size in [1, 7, 500, 5000] {
            let mut parts = Frames::default();
            TON.chunks(size).for_each(|part| parts.push(part));
            assert_eq!(whole.marks, parts.marks, "{size}");
            assert!((whole.seconds() - parts.seconds()).abs() < 0.03);
        }
        // Jede genannte Stelle ist der Anfang eines Rahmens.
        for (at, time) in &whole.marks {
            assert!(header(&TON[*at as usize..]).is_some());
            assert_eq!(Some(*at), whole.offset(time + 0.01));
            assert_eq!(Some(*time), whole.time(at + 1));
        }
    }

    #[test]
    fn a_new_connection_continues_the_clock() {
        let mut f = Frames::default();
        f.push(TON);
        let before = f.seconds();
        let gap = TON.len() as u64;
        f.restart(gap);
        f.push(&TON[100..]);
        assert!(f.seconds() > before * 1.8);
        assert!(f.offset(before + 0.3).unwrap() > gap);
        f.trim(gap);
        assert!(f.oldest().unwrap() >= before - STEP);
    }

    #[test]
    fn noise_is_no_sound() {
        let mut f = Frames::default();
        f.push(&(0..100_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 13) as u8).collect::<Vec<_>>());
        assert!(f.seconds() < 0.2, "{}", f.seconds());
        assert!(f.rest.len() < 8192);
    }
}
