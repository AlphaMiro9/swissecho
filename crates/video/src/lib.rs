//! Aus den Bytes eines Videos werden Bilder. Podcasts liefern H.264, in kurzen Stücken (MP4 oder MPEG-TS) oder als eine Datei.
use std::io::Cursor;

use openh264::OpenH264API;
use openh264::decoder::{DecodedYUV, DecoderConfig, Flush};
use openh264::formats::YUVSource;
use swissecho_audio::{Demuxer, MediaSource};
use symphonia::core::codecs::CodecParameters;
use symphonia::core::codecs::video::well_known::CODEC_ID_H264;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatReader, SeekMode, SeekTo, TrackType};
use symphonia::core::io::{MediaSourceStream, ReadOnlySource};
use symphonia::core::units::{Time, TimeBase};

/// Jeder Teil eines H.264-Stroms beginnt so.
const MARK: [u8; 4] = [0, 0, 0, 1];

/// Ein verschlüsseltes Bild und eine Zeit in Sekunden. In MP4 ist es die Zeit des Entschlüsselns; [`Decoder`] ordnet um.
#[derive(Clone, Debug, PartialEq)]
pub struct Unit {
    pub time: f64,
    pub data: Vec<u8>,
}

impl Unit {
    /// Ob man hier einsteigen kann: ein Bild, das kein anderes braucht.
    fn whole(&self) -> bool {
        self.data.windows(4).any(|w| w[..3] == MARK[1..] && w[3] & 0x1F == 5)
    }
}

/// Ein fertiges Bild: Helligkeit in voller Grösse, dahinter die zwei Farben in halber.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Picture {
    pub time: f64,
    pub width: u32,
    pub height: u32,
    pub planes: Vec<u8>,
}

/// Zerlegt ein Stück einer HLS-Liste; bei MP4 steht sein Kopf davor. Die Zeiten zählen ab dem Beginn des Stücks.
pub fn units(piece: Vec<u8>) -> Result<Vec<Unit>, String> {
    let mut list: Vec<Unit> = Vec::new();
    if piece.first() == Some(&0x47) {
        Demuxer::video().each(&piece, |time, body| match (time, list.last_mut()) {
            (Some(time), _) => list.push(Unit { time, data: body.to_vec() }),
            (None, Some(unit)) => unit.data.extend_from_slice(body),
            (None, None) => {}
        });
    } else {
        let mut file = File::open(Box::new(ReadOnlySource::new(Cursor::new(piece))))?;
        while let Some(unit) = file.next() {
            list.push(unit);
        }
    }
    let start = list.iter().map(|unit| unit.time).fold(f64::MAX, f64::min);
    list.iter_mut().for_each(|unit| unit.time -= start);
    if list.is_empty() { Err("Stück ohne Bild".into()) } else { Ok(list) }
}

/// Ein Video in einer einzigen MP4-Datei.
pub struct File {
    format: Box<dyn FormatReader>,
    track: u32,
    base: TimeBase,
    /// Angaben, ohne die sich nichts entschlüsseln lässt. In MP4 stehen sie nur einmal im Kopf.
    setup: Vec<u8>,
    fresh: bool,
}

impl File {
    pub fn open(source: Box<dyn MediaSource>) -> Result<Self, String> {
        let stream = MediaSourceStream::new(source, Default::default());
        let format = symphonia::default::get_probe().probe(&Hint::new(), stream, Default::default(), Default::default()).map_err(|e| e.to_string())?;
        let track = format.default_track(TrackType::Video).ok_or("keine Bildspur")?;
        let Some(CodecParameters::Video(video)) = &track.codec_params else { return Err("keine Angaben zum Bild".into()) };
        if video.codec != CODEC_ID_H264 {
            return Err("kein H.264".into());
        }
        let setup = video.extra_data.iter().find_map(|extra| setup(&extra.data)).ok_or("Angaben zum Bild unlesbar")?;
        let (track, base) = (track.id, track.time_base.ok_or("Bild ohne Zeit")?);
        Ok(File { format, track, base, setup, fresh: true })
    }

    /// Springt etwa zu dieser Sekunde. Danach fehlt oft noch das nächste ganze Bild; [`Decoder`] wartet darauf.
    pub fn seek(&mut self, seconds: f64) -> Result<(), String> {
        let time = Time::try_from_secs_f64(seconds.max(0.0)).ok_or("Stelle")?;
        self.format.seek(SeekMode::Coarse, SeekTo::Time { time, track_id: Some(self.track) }).map_err(|e| e.to_string())?;
        self.fresh = true;
        Ok(())
    }

    /// Das nächste Bild; am Ende oder bei einem Fehler keines.
    #[allow(clippy::should_implement_trait)]
    pub fn next(&mut self) -> Option<Unit> {
        loop {
            let packet = self.format.next_packet().ok()??;
            if packet.track_id != self.track {
                continue;
            }
            let time = self.base.calc_time(packet.pts)?.as_secs_f64();
            let mut data = if std::mem::take(&mut self.fresh) { self.setup.clone() } else { Vec::new() };
            // In MP4 steht vor jedem Teil seine Länge statt der Marke.
            let mut rest = &packet.data[..];
            while let Some((length, tail)) = rest.split_first_chunk::<4>() {
                let Some((part, tail)) = tail.split_at_checked(u32::from_be_bytes(*length) as usize) else { break };
                data.extend(MARK);
                data.extend_from_slice(part);
                rest = tail;
            }
            return Some(Unit { time, data });
        }
    }
}

/// Liest die Angaben aus dem Kopf einer MP4-Datei (AVCDecoderConfigurationRecord).
fn setup(record: &[u8]) -> Option<Vec<u8>> {
    // Andere Längen als vier Bytes gibt es in der Praxis nicht.
    if record.get(4)? & 3 != 3 {
        return None;
    }
    let mut out = Vec::new();
    let mut rest = record.get(5..)?;
    for mask in [0x1F, 0xFF] {
        let (count, mut tail) = rest.split_first()?;
        for _ in 0..count & mask {
            let (length, after) = tail.split_first_chunk::<2>()?;
            let (part, after) = after.split_at_checked(u16::from_be_bytes(*length).into())?;
            out.extend(MARK);
            out.extend_from_slice(part);
            tail = after;
        }
        rest = tail;
    }
    Some(out)
}

/// Macht aus [`Unit`]s Bilder in der Reihenfolge, in der man sie sieht.
pub struct Decoder {
    inner: openh264::decoder::Decoder,
    /// Zeiten der Bilder, die noch kommen. Bilder kommen geordnet heraus, also gehört dem nächsten immer die früheste.
    times: Vec<f64>,
    begun: bool,
}

impl Decoder {
    pub fn new() -> Result<Self, String> {
        // Sofort leeren hiesse: Bilder, die sich auf spätere beziehen, kämen in falscher Reihenfolge.
        let config = DecoderConfig::new().flush_after_decode(Flush::NoFlush);
        let inner = openh264::decoder::Decoder::with_api_config(OpenH264API::from_source(), config).map_err(|e| e.to_string())?;
        Ok(Decoder { inner, times: Vec::new(), begun: false })
    }

    /// Das nächste fertige Bild, sofern eines da ist. Frühere als `from` werden gerechnet, aber nicht kopiert.
    pub fn decode(&mut self, unit: &Unit, from: f64) -> Option<Picture> {
        self.begun |= unit.whole();
        if !self.begun {
            return None;
        }
        let at = self.times.partition_point(|time| *time < unit.time);
        self.times.insert(at, unit.time);
        match self.inner.decode(&unit.data) {
            Ok(image) => copy(&image?, self.times.remove(0), from),
            // Ein kaputtes Bild fehlt; die Zeiten der andern stimmen weiterhin.
            Err(_) => {
                self.times.remove(at);
                None
            }
        }
    }

    /// Was am Schluss noch zurückgehalten ist.
    pub fn rest(&mut self) -> Vec<Picture> {
        let images = self.inner.flush_remaining().unwrap_or_default();
        images.iter().zip(self.times.drain(..)).filter_map(|(image, time)| copy(image, time, f64::MIN)).collect()
    }
}

fn copy(image: &DecodedYUV, time: f64, from: f64) -> Option<Picture> {
    if time < from {
        return None;
    }
    let (width, height) = image.dimensions();
    let (width, height) = (width / 2 * 2, height / 2 * 2);
    let (y, u, v) = image.strides();
    let mut planes = Vec::with_capacity(width * height * 3 / 2);
    // Der Decoder hängt an jede Zeile einen Rand.
    for (plane, stride, width, height) in [(image.y(), y, width, height), (image.u(), u, width / 2, height / 2), (image.v(), v, width / 2, height / 2)] {
        plane.chunks(stride).take(height).for_each(|line| planes.extend_from_slice(&line[..width]));
    }
    Some(Picture { time, width: width as u32, height: height as u32, planes })
}
