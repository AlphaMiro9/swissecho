//! Holt den Ton aus MPEG-TS, dem Behälter von HLS. Bilder werden übersprungen.

const PACKET: usize = 188;
const SYNC: u8 = 0x47;
/// AAC mit eigenen Köpfen (ADTS), so senden es alle HLS-Radios.
const AAC: u8 = 0x0F;

/// Merkt sich über Stücke hinweg, wo der Ton liegt.
#[derive(Default)]
pub struct Demuxer {
    rest: Vec<u8>,
    /// Kanal, in dem die Liste der Spuren steht.
    table: Option<u16>,
    sound: Option<u16>,
}

impl Demuxer {
    /// Hängt den gefundenen Ton an `out` an. Kaputte Stellen werden übersprungen.
    pub fn push(&mut self, data: &[u8], out: &mut Vec<u8>) {
        self.rest.extend_from_slice(data);
        let rest = std::mem::take(&mut self.rest);
        let mut at = 0;
        while let Some(packet) = rest.get(at..at + PACKET) {
            if packet[0] == SYNC {
                // Fehlt etwas Erwartetes, ist das Paket kaputt und zählt nicht.
                let _ = self.packet(packet, out);
                at += PACKET;
            } else {
                at += 1;
            }
        }
        self.rest = rest[at.min(rest.len())..].to_vec();
    }

    fn packet(&mut self, packet: &[u8], out: &mut Vec<u8>) -> Option<()> {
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
            self.sound = sound(section(body)?).or(self.sound);
        } else if Some(channel) == self.sound {
            if starts {
                // Vor dem Ton steht ein Kopf mit Zeitangaben.
                let start = body.get(..3)? == [0, 0, 1];
                body = body.get(9 + usize::from(*body.get(8)?)..).filter(|_| start)?;
            }
            out.extend_from_slice(body);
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

fn sound(table: &[u8]) -> Option<u16> {
    let info = usize::from(u16::from_be_bytes([table.get(2)? & 0x0F, *table.get(3)?]));
    let mut tracks = table.get(4 + info..)?;
    while let [kind, high, low, long, short, ..] = *tracks {
        if kind == AAC {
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
