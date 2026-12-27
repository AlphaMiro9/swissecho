//! Holt Ton oder Bild aus MPEG-TS, dem Behälter von HLS.

const PACKET: usize = 188;
const SYNC: u8 = 0x47;
/// AAC mit eigenen Köpfen (ADTS), so senden es alle HLS-Radios.
const AAC: u8 = 0x0F;
const H264: u8 = 0x1B;

/// Merkt sich über Stücke hinweg, wo die Spur liegt.
pub struct Demuxer {
    kind: u8,
    rest: Vec<u8>,
    /// Kanal, in dem die Liste der Spuren steht.
    table: Option<u16>,
    track: Option<u16>,
}

impl Default for Demuxer {
    /// Sucht den Ton.
    fn default() -> Self {
        Demuxer { kind: AAC, rest: Vec::new(), table: None, track: None }
    }
}

impl Demuxer {
    /// Sucht stattdessen das Bild.
    pub fn video() -> Self {
        Demuxer { kind: H264, ..Demuxer::default() }
    }

    /// Hängt den gefundenen Ton an `out` an. Kaputte Stellen werden übersprungen.
    pub fn push(&mut self, data: &[u8], out: &mut Vec<u8>) {
        self.each(data, |_, body| out.extend_from_slice(body));
    }

    /// Reicht jeden Teil der Spur weiter; wo ein neues Bild beginnt, mit der Sekunde, zu der es gehört.
    pub fn each(&mut self, data: &[u8], mut found: impl FnMut(Option<f64>, &[u8])) {
        self.rest.extend_from_slice(data);
        let rest = std::mem::take(&mut self.rest);
        let mut at = 0;
        while let Some(packet) = rest.get(at..at + PACKET) {
            if packet[0] == SYNC {
                // Fehlt etwas Erwartetes, ist das Paket kaputt und zählt nicht.
                let _ = self.packet(packet, &mut found);
                at += PACKET;
            } else {
                at += 1;
            }
        }
        self.rest = rest[at.min(rest.len())..].to_vec();
    }

    fn packet(&mut self, packet: &[u8], found: &mut impl FnMut(Option<f64>, &[u8])) -> Option<()> {
        let starts = packet[1] & 0x40 != 0;
        let channel = u16::from_be_bytes([packet[1] & 0x1F, packet[2]]);
        let mut body = &packet[4..];
        if packet[3] & 0x20 != 0 {
            body = body.get(1 + usize::from(body[0])..)?;
        }
        if packet[3] & 0x10 == 0 {
            return None;
        }
        if channel == 0 && starts {
            self.table = programme(section(body)?);
        } else if Some(channel) == self.table && starts {
            // Die Liste kommt immer wieder; nach einem Wechsel gilt die neue.
            self.track = track(section(body)?, self.kind).or(self.track);
        } else if Some(channel) == self.track {
            let mut time = None;
            if starts {
                // Vor dem Ton steht ein Kopf mit Zeitangaben.
                let start = body.get(..3)? == [0, 0, 1];
                time = body.get(7).filter(|flags| *flags & 0x80 != 0).and_then(|_| clock(body.get(9..14)?));
                body = body.get(9 + usize::from(*body.get(8)?)..).filter(|_| start)?;
            }
            found(time, body);
        }
        Some(())
    }
}

/// Inhalt einer Tabelle ohne Kopf und Prüfsumme.
fn section(body: &[u8]) -> Option<&[u8]> {
    let body = body.get(1 + usize::from(*body.first()?)..)?;
    let length = usize::from(u16::from_be_bytes([body.get(1)? & 0x0F, *body.get(2)?]));
    body.get(8..(3 + length).checked_sub(4)?)
}

fn programme(table: &[u8]) -> Option<u16> {
    // Programm 0 verweist auf Netzangaben, nicht auf Spuren.
    table.as_chunks::<4>().0.iter().find(|e| e[..2] != [0, 0]).map(|e| u16::from_be_bytes([e[2] & 0x1F, e[3]]))
}

/// Die Zeit im Kopf: 33 Bit in fünf Bytes, gezählt in Neunzigtausendsteln.
fn clock(bytes: &[u8]) -> Option<f64> {
    let [a, b, c, d, e] = *bytes else { return None };
    let ticks = u64::from(a >> 1 & 7) << 30 | u64::from(b) << 22 | u64::from(c >> 1) << 15 | u64::from(d) << 7 | u64::from(e >> 1);
    Some(ticks as f64 / 90_000.0)
}

fn track(table: &[u8], wanted: u8) -> Option<u16> {
    let info = usize::from(u16::from_be_bytes([table.get(2)? & 0x0F, *table.get(3)?]));
    let mut tracks = table.get(4 + info..)?;
    while let [kind, high, low, long, short, ..] = *tracks {
        if kind == wanted {
            return Some(u16::from_be_bytes([high & 0x1F, low]));
        }
        tracks = tracks.get(5 + usize::from(u16::from_be_bytes([long & 0x0F, short]))..)?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(channel: u16, starts: bool, body: &[u8]) -> Vec<u8> {
        let [high, low] = channel.to_be_bytes();
        let mut out = vec![SYNC, high | if starts { 0x40 } else { 0 }, low, 0x30];
        // Der Rest wird mit einem Füllfeld aufgefüllt, wie bei echten Sendern.
        let fill = PACKET - 5 - body.len();
        out.push(fill as u8);
        out.extend(vec![0xFF; fill]);
        out.extend(body);
        out
    }

    fn table(content: &[u8]) -> Vec<u8> {
        let mut out = vec![0, 0, 0xB0, (5 + content.len() + 4) as u8, 0, 1, 0xC1, 0, 0];
        out.extend(content);
        out.extend([0; 4]);
        out
    }

    fn stream() -> Vec<u8> {
        let tracks = [0xE1, 0x00, 0xF0, 0, 0x1B, 0xE1, 0x00, 0xF0, 0, AAC, 0xE1, 0x01, 0xF0, 0];
        [
            packet(0, true, &table(&[0, 0, 0xE0, 0x10, 0, 1, 0xF0, 0x00])),
            packet(0x1000, true, &table(&tracks)),
            packet(0x100, true, &[0, 0, 1, 0xE0, 0, 0, 0x80, 0, 0, 9, 9, 9]),
            packet(0x101, true, &[0, 0, 1, 0xC0, 0, 0, 0x80, 0x80, 2, 7, 7, 1, 2, 3]),
            packet(0x101, false, &[4, 5, 6]),
        ]
        .concat()
    }

    #[test]
    fn finds_the_sound_between_the_pictures() {
        // Beliebig zerteilt und mit Müll davor kommt dasselbe heraus.
        for size in [1, 100, 188, 1000] {
            let (mut demuxer, mut out) = (Demuxer::default(), Vec::new());
            for part in [&[1, 2, 3], &stream()[..]].concat().chunks(size) {
                demuxer.push(part, &mut out);
            }
            assert_eq!(vec![1, 2, 3, 4, 5, 6], out, "{size}");
        }
    }

    #[test]
    fn finds_the_pictures_and_their_times() {
        let mut found = Vec::new();
        Demuxer::video().each(&stream(), |time, body| found.push((time, body.to_vec())));
        assert_eq!(vec![(None, vec![9, 9, 9])], found);
        // 126000 Neunzigtausendstel, wie ffmpeg beginnt.
        assert_eq!(Some(1.4), clock(&[0x21, 0x00, 0x07, 0xD8, 0x61]));
    }

    #[test]
    fn damage_never_crashes() {
        let good = stream();
        for at in 0..good.len() {
            for value in [0, 0x47, 0xFF] {
                let mut bad = good.clone();
                bad[at] = value;
                Demuxer::default().push(&bad, &mut Vec::new());
            }
        }
    }
}
