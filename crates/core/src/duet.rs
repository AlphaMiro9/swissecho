//! Zwei Geräte spielen dasselbe zugleich. Der Computer führt: Er schickt den Ton voraus und sagt, wann er bei ihm klingt.
//! Das Handy richtet sich danach. Hier wird nur gerechnet; Leitung und Lautsprecher gehören den Aufrufern.
use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::cast::{Media, Phase};

/// Was auf welchem Gerät zu hören ist.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Side {
    /// Beide spielen alles.
    #[default]
    Both,
    /// Das Handy spielt links, der Computer rechts.
    Left,
    Right,
}

impl Side {
    /// Teilt einen Wert je Kanal auf: zuerst für den Computer, dann für das Handy.
    pub fn split(self, [left, right]: [f32; 2]) -> ([f32; 2], [f32; 2]) {
        match self {
            Side::Both => ([left, right], [left, right]),
            Side::Left => ([right; 2], [left; 2]),
            Side::Right => ([left; 2], [right; 2]),
        }
    }
}

/// So viele Millisekunden früher spielt das Handy. Verstärker und Lautsprecher brauchen selbst noch Zeit, von der das
/// System nichts sagt; ohne Ausgleich hallt es. Der Anfangswert ist mit einem Mikrofon gemessen.
pub const SHIFT: i32 = 25;
/// Weiter lässt es sich nicht verschieben. Funkkopfhörer brauchen am meisten.
pub const MOST: i32 = 300;

/// Was das Handy vom Computer möchte.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Wish {
    Play(Media),
    Resume,
    Pause,
    Stop,
    Seek(f64),
    Speed(f64),
    Side(Side),
    Shift(i32),
}

/// Was beim Computer gerade läuft.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Now {
    pub media: Option<Media>,
    pub phase: Phase,
    pub position: f64,
    pub duration: f64,
    pub side: Side,
    pub shift: i32,
}

/// Ein Stück auf der Tonleitung. Zeiten sind Mikrosekunden auf der Uhr des Computers.
#[derive(Clone, Debug, PartialEq)]
pub enum Piece {
    /// Ab hier beginnt alles neu, mit so vielen Werten je Sekunde.
    Start(u32),
    /// Ton ab diesem Wert, links und rechts abwechselnd.
    Sound(u64, Vec<i16>),
    /// Dieser Wert klingt beim Computer zu dieser Zeit.
    Anchor(u64, i64),
    /// Lautstärke, wenn der Schlaftimer ausklingt.
    Gain(f32),
    /// Sofort still.
    Clear,
}

impl Piece {
    pub fn write(&self) -> Vec<u8> {
        let with = |kind: u8, parts: &[&[u8]]| [&[kind], parts.concat().as_slice()].concat();
        match self {
            Piece::Start(rate) => with(0, &[&rate.to_le_bytes()]),
            Piece::Sound(at, sound) => {
                let mut out = with(1, &[&at.to_le_bytes()]);
                out.extend(sound.iter().flat_map(|s| s.to_le_bytes()));
                out
            }
            Piece::Anchor(frame, time) => with(2, &[&frame.to_le_bytes(), &time.to_le_bytes()]),
            Piece::Gain(gain) => with(3, &[&gain.to_le_bytes()]),
            Piece::Clear => vec![4],
        }
    }

    pub fn read(data: &[u8]) -> Option<Piece> {
        let (kind, rest) = data.split_first()?;
        Some(match kind {
            0 => Piece::Start(u32::from_le_bytes(rest.try_into().ok()?)).sane()?,
            1 => {
                let (at, sound) = rest.split_first_chunk()?;
                let (sound, []) = sound.as_chunks::<2>() else { return None };
                let sound: Vec<i16> = sound.iter().map(|s| i16::from_le_bytes(*s)).collect();
                sound.len().is_multiple_of(2).then_some(Piece::Sound(u64::from_le_bytes(*at), sound))?
            }
            2 => {
                let (frame, time) = rest.split_first_chunk()?;
                Piece::Anchor(u64::from_le_bytes(*frame), i64::from_le_bytes(time.try_into().ok()?))
            }
            3 => Piece::Gain(f32::from_le_bytes(rest.try_into().ok()?)).sane()?,
            4 => Piece::Clear,
            _ => return None,
        })
    }

    fn sane(self) -> Option<Piece> {
        let good = match self {
            Piece::Start(rate) => (8_000..=192_000).contains(&rate),
            Piece::Gain(gain) => (0.0..=1.0).contains(&gain),
            _ => true,
        };
        good.then_some(self)
    }
}

/// Wie weit die Uhr des andern Geräts vorgeht, aus Fragen und Antworten geschätzt.
#[derive(Default)]
pub struct Clock {
    /// Laufzeit, Abstand und Ankunft der letzten Antworten.
    recent: VecDeque<(i64, i64, i64)>,
}

impl Clock {
    /// Rund zwei Minuten: So lange darf das WLAN stocken, ohne dass die gute Schätzung vergessen geht.
    const KEPT: usize = 240;
    /// So viel laufen zwei Uhren höchstens auseinander. Darum verliert auch eine gute Antwort mit der Zeit an Wert.
    const DRIFT: f64 = 40e-6;

    /// Gefragt und beantwortet nach der eigenen Uhr, `theirs` nach der andern.
    pub fn hear(&mut self, asked: i64, theirs: i64, answered: i64) {
        let way = answered.saturating_sub(asked);
        if way < 0 {
            return;
        }
        self.recent.push_back((way, theirs.saturating_sub(asked + way / 2), answered));
        if self.recent.len() > Self::KEPT {
            self.recent.pop_front();
        }
    }

    /// Die schnellste Antwort irrt am wenigsten: Was im WLAN warten muss, wartet meist nur in eine Richtung.
    pub fn ahead(&self) -> Option<i64> {
        let now = self.recent.back()?.2;
        let doubt = |(way, _, at): &(i64, i64, i64)| *way as f64 / 2.0 + now.saturating_sub(*at) as f64 * Self::DRIFT;
        self.recent.iter().min_by(|a, b| doubt(a).total_cmp(&doubt(b))).map(|(_, ahead, _)| *ahead)
    }
}

/// So viel Ton liegt höchstens bereit, in Sekunden.
const HELD: usize = 5;
/// Weiter daneben wird gesprungen, in Sekunden. Näher dran gleicht ein unhörbar anderes Tempo aus.
const JUMP: f64 = 0.015;
/// So viel schneller oder langsamer darf es höchstens laufen.
const BEND: f64 = 0.004;

/// Spielt mit: hält den Ton bereit und trifft den Zeitpunkt des Computers.
#[derive(Default)]
pub struct Follower {
    rate: u32,
    sound: VecDeque<[i16; 2]>,
    /// Nummer des vordersten Werts in `sound`.
    first: u64,
    anchor: Option<(u64, i64)>,
    /// Wo es weitergeht; dazwischen wird gerechnet.
    at: Option<f64>,
    /// Geglättete Abweichung in Werten.
    off: f64,
    gain: f32,
    wanted: f32,
}

impl Follower {
    pub fn rate(&self) -> u32 {
        self.rate
    }

    pub fn take(&mut self, piece: Piece) {
        match piece {
            Piece::Start(rate) => *self = Follower { rate, wanted: 1.0, ..Default::default() },
            Piece::Clear => *self = Follower { rate: self.rate, wanted: 1.0, ..Default::default() },
            Piece::Anchor(frame, time) => self.anchor = Some((frame, time)),
            Piece::Gain(gain) => self.wanted = gain,
            Piece::Sound(at, sound) => self.keep(at, &sound),
        }
    }

    fn keep(&mut self, at: u64, sound: &[i16]) {
        let end = self.first + self.sound.len() as u64;
        let most = self.rate as usize * HELD;
        match at.checked_sub(end) {
            // Beim Computer kam nichts nach: Dieselbe Lücke gehört auch hierher.
            Some(gap) if !self.sound.is_empty() && gap < most as u64 => self.sound.extend(std::iter::repeat_n([0; 2], gap as usize)),
            _ => {
                self.sound.clear();
                self.first = at;
            }
        }
        self.sound.extend(sound.as_chunks::<2>().0);
        self.forget(self.sound.len().saturating_sub(most));
    }

    fn forget(&mut self, count: usize) {
        let count = count.min(self.sound.len());
        self.sound.drain(..count);
        self.first += count as u64;
    }

    /// Füllt `out`, das ab `due` (Uhr des Computers) zu hören sein wird. Ohne passenden Ton bleibt es still.
    pub fn fill(&mut self, out: &mut [i16], due: Option<i64>) {
        out.fill(0);
        let Some(((frame, time), due)) = self.anchor.zip(due) else { return };
        let rate = f64::from(self.rate);
        let goal = frame as f64 + due.saturating_sub(time) as f64 * rate / 1e6;
        let mut at = match self.at {
            Some(at) if (goal - at).abs() < JUMP * rate => {
                self.off += (goal - at - self.off) * 0.1;
                at
            }
            _ => {
                self.off = 0.0;
                self.gain = 0.0;
                goal
            }
        };
        // Der Rest verschwindet innert Sekunden.
        let step = 1.0 + (self.off / rate).clamp(-BEND, BEND);
        // Sprünge und das Ausklingen gehen über einige Millisekunden, sonst knackt es.
        let slope = 1.0 / (rate as f32 * 0.005);
        for frame in out.as_chunks_mut::<2>().0 {
            self.gain += (self.wanted - self.gain).clamp(-slope, slope);
            let whole = at.floor();
            let index = (whole as u64).checked_sub(self.first).filter(|_| whole >= 0.0);
            let pair = index.and_then(|i| Some((self.sound.get(i as usize)?, self.sound.get(i as usize + 1)?)));
            if let Some((a, b)) = pair {
                let part = (at - whole) as f32;
                *frame = [0, 1].map(|c| ((f32::from(a[c]) * (1.0 - part) + f32::from(b[c]) * part) * self.gain) as i16);
            } else {
                // Kommt er wieder, wird eingeblendet.
                self.gain = 0.0;
            }
            at += step;
        }
        self.at = Some(at);
        // Ein wenig bleibt liegen, falls es gleich zurückgeht.
        let past = (at - JUMP * rate).max(0.0) as u64;
        self.forget(past.saturating_sub(self.first) as usize);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pieces_survive_the_line_and_nonsense_does_not() {
        for piece in [Piece::Start(48_000), Piece::Sound(7, vec![1, -2, 3, -4]), Piece::Anchor(9, -5), Piece::Gain(0.5), Piece::Clear] {
            assert_eq!(Some(&piece), Piece::read(&piece.write()).as_ref());
        }
        for bad in [&[][..], &[9], &[0, 1, 0, 0, 0], &[1, 2], &[1, 0, 0, 0, 0, 0, 0, 0, 0, 5, 5], &[3, 0, 0, 192, 127]] {
            assert_eq!(None, Piece::read(bad));
        }
    }

    #[test]
    fn the_quickest_answer_sets_the_clock() {
        let mut clock = Clock::default();
        assert_eq!(None, clock.ahead());
        // Die andere Uhr geht 1000 vor; zwei Antworten blieben auf dem Rückweg hängen.
        clock.hear(0, 1_040, 200);
        clock.hear(1_000, 2_005, 1_010);
        clock.hear(2_000, 3_003, 2_300);
        assert_eq!(Some(1_000), clock.ahead());
        // Eine halbe Minute stockt das WLAN, und zwar nur in eine Richtung.
        for i in 1..=60 {
            let asked = i * 500_000;
            clock.hear(asked, asked + 1_020, asked + 60_000);
        }
        assert_eq!(Some(1_000), clock.ahead());
        // Über Minuten zählt wieder, was neu ist.
        for i in 61..=400 {
            let asked = i * 500_000;
            clock.hear(asked, asked + 3_010, asked + 20);
        }
        assert_eq!(Some(3_000), clock.ahead());
    }

    #[test]
    fn each_side_goes_to_one_device() {
        assert_eq!(([0.2, 0.2], [0.1, 0.1]), Side::Left.split([0.1, 0.2]));
        assert_eq!(([0.1, 0.1], [0.2, 0.2]), Side::Right.split([0.1, 0.2]));
        assert_eq!(([0.1, 0.2], [0.1, 0.2]), Side::Both.split([0.1, 0.2]));
    }

    /// Ein Ton, dessen Wert seine Nummer verrät.
    fn ramp(from: u64, count: u64) -> Piece {
        Piece::Sound(from, (from..from + count).flat_map(|n| [(n % 30_000) as i16; 2]).collect())
    }

    /// Wie weit der letzte Wert der Ausgabe daneben liegt.
    fn miss(out: &[i16], end: f64) -> f64 {
        f64::from(out[out.len() - 1]) - (end - 1.0) % 30_000.0
    }

    #[test]
    fn it_hits_the_moment_and_catches_up_with_a_slow_clock() {
        let mut ear = Follower::default();
        ear.take(Piece::Start(48_000));
        // Wert 0 klingt beim Computer bei einer Sekunde.
        ear.take(Piece::Anchor(0, 1_000_000));
        ear.take(ramp(0, 48_000 * 3));
        let mut out = vec![0; 960];
        ear.fill(&mut out, Some(990_000));
        assert!(out.iter().all(|s| *s == 0), "zu früh");
        ear.fill(&mut out, Some(1_000_000));
        ear.fill(&mut out, Some(1_010_000));
        assert!(miss(&out, 960.0).abs() < 2.0);
        // Die Uhr des Handys zeigt plötzlich 10 ms Abstand: ohne Sprung aufholen.
        let mut last = f64::from(out[959]);
        for i in 2..200 {
            ear.fill(&mut out, Some(1_010_000 + i * 10_000));
            let end = f64::from(out[959]);
            let step = (end - last).rem_euclid(30_000.0);
            assert!((477.0..=483.0).contains(&step), "{step}");
            last = end;
        }
        assert!(miss(&out, 480.0 * 201.0).abs() < 200.0);
    }

    #[test]
    fn far_off_it_jumps_and_without_sound_it_stays_silent() {
        let mut ear = Follower::default();
        let mut out = vec![5; 960];
        ear.fill(&mut out, Some(0));
        assert!(out.iter().all(|s| *s == 0));
        ear.take(Piece::Start(48_000));
        ear.take(Piece::Anchor(0, 0));
        ear.take(ramp(0, 48_000));
        ear.fill(&mut out, Some(0));
        ear.fill(&mut out, Some(500_000));
        assert!(miss(&out, 24_480.0).abs() < 2.0);
        // Es kommt nichts mehr nach.
        ear.fill(&mut out, Some(1_500_000));
        assert!(out.iter().all(|s| *s == 0));
        // Mit einer Lücke geht es an der richtigen Stelle weiter.
        ear.take(ramp(96_000, 4_800));
        ear.fill(&mut out, Some(2_000_000));
        assert!(miss(&out, 96_480.0).abs() < 2.0);
        ear.take(Piece::Clear);
        ear.fill(&mut out, Some(2_010_000));
        assert!(out.iter().all(|s| *s == 0));
    }

    #[test]
    fn never_more_than_a_few_seconds_are_kept() {
        let mut ear = Follower::default();
        ear.take(Piece::Start(8_000));
        for i in 0..20 {
            ear.take(ramp(i * 8_000, 8_000));
        }
        assert_eq!(8_000 * HELD, ear.sound.len());
        assert_eq!(15 * 8_000, ear.first);
    }
}
