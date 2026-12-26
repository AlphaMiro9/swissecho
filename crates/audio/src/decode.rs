//! Aus den Bytes eines Senders wird Ton. AAC und AAC+ liest rusty_aac, alles andere Symphonia.
use crate::CHANNELS;
use rusty_aac::{AacDecoder, parse_adts};
use std::fmt;
use std::io::{self, Read};
use std::sync::Mutex;
use symphonia::core::codecs::audio::{AudioDecoder, AudioDecoderOptions};
use symphonia::core::errors::Error;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, TrackType};
use symphonia::core::io::{MediaSourceStream, ReadOnlySource};

/// Was der Server als Inhalt nennt. Darauf verlassen wir uns nur für die Wahl des Lesers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Codec {
    Aac,
    Other,
}

impl Codec {
    pub fn from_mime(mime: &str) -> Self {
        if mime.to_ascii_lowercase().contains("aac") { Codec::Aac } else { Codec::Other }
    }
}

#[derive(Debug)]
pub enum Fault {
    /// Verbindung weg oder Ende der Sendung; neu verbinden hilft.
    Ended,
    Unsupported(String),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Fault::Ended => f.write_str("Der Stream ist zu Ende"),
            Fault::Unsupported(what) => write!(f, "Format nicht lesbar: {what}"),
        }
    }
}

type Source = Box<dyn Read + Send>;

/// Symphonia will Quellen, die mehrere Fäden zugleich benutzen dürften. Hier liest immer nur einer.
struct Alone(Mutex<Source>);

impl Read for Alone {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        self.0.get_mut().unwrap_or_else(|e| e.into_inner()).read(out)
    }
}

pub enum Decoder {
    // Der Decoder ist gross; so bleibt die Auswahl selbst klein.
    Aac(Box<Aac>),
    Other(Other),
}

impl Decoder {
    /// Liest schon den Anfang des Stroms, kann also auf das Netz warten.
    pub fn open(source: Source, codec: Codec) -> Result<Self, Fault> {
        Ok(match codec {
            Codec::Aac => Decoder::Aac(Box::new(Aac { source, buffer: Vec::new(), at: 0, decoder: AacDecoder::new() })),
            Codec::Other => Decoder::Other(Other::open(source)?),
        })
    }

    /// Ersetzt `out` durch den nächsten Abschnitt in Stereo und nennt seine Abtastrate.
    pub fn next(&mut self, out: &mut Vec<f32>) -> Result<u32, Fault> {
        match self {
            Decoder::Aac(d) => d.next(out),
            Decoder::Other(d) => d.next(out),
        }
    }
}

/// Mono kommt auf beide Seiten, von Surround bleiben die vorderen zwei.
fn stereo(samples: &[f32], channels: usize, out: &mut Vec<f32>) {
    out.clear();
    match channels {
        0 => {}
        1 => out.extend(samples.iter().flat_map(|s| [*s; CHANNELS])),
        CHANNELS => out.extend_from_slice(samples),
        n => out.extend(samples.chunks_exact(n).flat_map(|f| [f[0], f[1]])),
    }
}

pub struct Aac {
    source: Source,
    buffer: Vec<u8>,
    at: usize,
    decoder: AacDecoder,
}

/// Kopf eines Tonrahmens; mehr braucht `parse_adts` nicht.
const HEADER: usize = 9;
/// So viele Bytes ohne einen einzigen Tonrahmen: Das ist kein AAC.
const HOPELESS: usize = 256 << 10;

impl Aac {
    /// Sorgt dafür, dass ab `at` mindestens `count` Bytes da sind.
    fn fill(&mut self, count: usize) -> Result<(), Fault> {
        while self.buffer.len() - self.at < count {
            if self.at > 64 << 10 {
                self.buffer.drain(..self.at);
                self.at = 0;
            }
            let old = self.buffer.len();
            self.buffer.resize(old + 4096, 0);
            let read = self.source.read(&mut self.buffer[old..]);
            self.buffer.truncate(old + *read.as_ref().unwrap_or(&0));
            match read {
                Ok(0) => return Err(Fault::Ended),
                Err(e) if e.kind() != io::ErrorKind::Interrupted => return Err(Fault::Ended),
                _ => {}
            }
        }
        Ok(())
    }

    fn frame(&self, at: usize) -> Option<usize> {
        let header = parse_adts(self.buffer.get(at..)?).ok()?;
        (header.frame_length > header.header_len).then_some(header.frame_length)
    }

    fn next(&mut self, out: &mut Vec<f32>) -> Result<u32, Fault> {
        let mut searched = 0;
        while searched < HOPELESS {
            self.fill(HEADER)?;
            if let Some(length) = self.frame(self.at) {
                // Das Muster kommt auch mitten im Ton vor; erst ein zweiter Kopf dahinter beweist einen Rahmen.
                self.fill(length + HEADER)?;
                if self.frame(self.at + length).is_some() {
                    let packet = &self.buffer[self.at..self.at + length];
                    let sound = self.decoder.decode(packet, None);
                    self.at += length;
                    searched += length;
                    if let Ok(sound) = sound {
                        let rate = sound.sample_rate;
                        stereo(&sound.samples, sound.channels as usize, out);
                        if !out.is_empty() && rate > 0 {
                            return Ok(rate);
                        }
                    }
                    continue;
                }
            }
            self.at += 1;
            searched += 1;
        }
        Err(Fault::Unsupported("AAC".into()))
    }
}

pub struct Other {
    format: Box<dyn FormatReader>,
    decoder: Box<dyn AudioDecoder>,
    track: u32,
    samples: Vec<f32>,
}

impl Other {
    fn open(source: Source) -> Result<Self, Fault> {
        let unsupported = |e: Error| match e {
            Error::IoError(_) => Fault::Ended,
            e => Fault::Unsupported(e.to_string()),
        };
        let stream = MediaSourceStream::new(Box::new(ReadOnlySource::new(Alone(Mutex::new(source)))), Default::default());
        let format = symphonia::default::get_probe()
            .probe(&Hint::new(), stream, Default::default(), Default::default())
            .map_err(unsupported)?;
        let track = format.default_track(TrackType::Audio).ok_or_else(|| Fault::Unsupported("keine Tonspur".into()))?;
        let id = track.id;
        let params = track.codec_params.as_ref().and_then(|p| p.audio()).ok_or_else(|| Fault::Unsupported("keine Angaben".into()))?;
        let decoder =
            symphonia::default::get_codecs().make_audio_decoder(params, &AudioDecoderOptions::default()).map_err(unsupported)?;
        Ok(Other { format, decoder, track: id, samples: Vec::new() })
    }

    fn next(&mut self, out: &mut Vec<f32>) -> Result<u32, Fault> {
        loop {
            // Auch ein Wechsel mitten im Ogg-Strom endet hier: Neu verbinden liest den neuen Anfang.
            let Ok(Some(packet)) = self.format.next_packet() else { return Err(Fault::Ended) };
            if packet.track_id != self.track {
                continue;
            }
            match self.decoder.decode(&packet) {
                Ok(sound) => {
                    let (rate, channels) = (sound.spec().rate(), sound.spec().channels().count());
                    sound.copy_to_vec_interleaved(&mut self.samples);
                    stereo(&self.samples, channels, out);
                    if !out.is_empty() && rate > 0 {
                        return Ok(rate);
                    }
                }
                // Ein kaputter Rahmen ist eine kurze Lücke, kein Ende.
                Err(Error::DecodeError(_)) => {}
                Err(_) => return Err(Fault::Ended),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rusty_aac::{AacEncoder, AacEncoderConfig, AdtsHeader, write_adts_header};

    /// Alles, was herauskommt: Abtastrate und linke Seite.
    fn play(data: Vec<u8>, codec: Codec) -> (u32, Vec<f32>) {
        let mut decoder = Decoder::open(Box::new(io::Cursor::new(data)), codec).unwrap();
        let (mut rate, mut out, mut part) = (0, Vec::new(), Vec::new());
        while let Ok(r) = decoder.next(&mut part) {
            rate = r;
            out.extend(part.iter().step_by(CHANNELS));
        }
        (rate, out)
    }

    fn pitch(sound: &[f32], rate: u32) -> f32 {
        let crossings = sound.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        crossings as f32 * rate as f32 / sound.len() as f32
    }

    fn aac(channels: u16) -> Vec<u8> {
        let rate = 44_100;
        let sound: Vec<f32> = (0..rate)
            .flat_map(|i| vec![0.4 * (i as f32 * 440.0 * std::f32::consts::TAU / rate as f32).sin(); channels.into()])
            .collect();
        let mut encoder = AacEncoder::new(AacEncoderConfig::default());
        encoder.push_pcm(&sound, channels, rate).unwrap();
        encoder.finish();
        let mut out = Vec::new();
        while let Ok(packet) = encoder.next_packet() {
            let frame_length = 7 + packet.data.len();
            out.extend(write_adts_header(&AdtsHeader { object_type: 2, sample_rate: rate, channels, frame_length, header_len: 7 }));
            out.extend(packet.data);
        }
        out
    }

    #[test]
    fn aac_starts_anywhere_and_survives_damage() {
        for channels in [1, 2] {
            // Ein Radiostrom beginnt mitten in einem Rahmen, und unterwegs fehlt etwas.
            let mut data = aac(channels).split_off(100);
            let middle = data.len() / 2;
            data.drain(middle..middle + 50);
            let (rate, sound) = play(data, Codec::Aac);
            assert_eq!(44_100, rate);
            assert!(sound.len() > 38_000, "{}", sound.len());
            assert!((pitch(&sound[4000..16_000], rate) - 440.0).abs() < 8.0);
        }
    }

    #[test]
    fn mp3_plays_from_a_plain_stream() {
        let (rate, sound) = play(include_bytes!("../tests/data/ton440.mp3").to_vec(), Codec::Other);
        assert!(sound.len() as f32 / rate as f32 > 0.9);
        assert!((pitch(&sound[4000..20_000], rate) - 440.0).abs() < 8.0);
    }

    #[test]
    fn noise_ends_with_a_reason_instead_of_a_crash() {
        let noise: Vec<u8> = (0..600_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        for codec in [Codec::Aac, Codec::Other] {
            if let Ok(mut decoder) = Decoder::open(Box::new(io::Cursor::new(noise.clone())), codec) {
                let mut part = Vec::new();
                while decoder.next(&mut part).is_ok() {}
            }
        }
        assert!(Decoder::open(Box::new(io::empty()), Codec::Other).is_err());
    }

    #[test]
    fn server_names_choose_the_reader() {
        assert_eq!(Codec::Aac, Codec::from_mime("audio/aacp"));
        assert_eq!(Codec::Aac, Codec::from_mime("audio/x-AAC"));
        assert_eq!(Codec::Other, Codec::from_mime("audio/mpeg"));
    }
}
