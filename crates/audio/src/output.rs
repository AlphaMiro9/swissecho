//! Der Weg zum Lautsprecher. Der Rückruf des Systems wartet nie: Er liest nur aus einem sperrfreien Ringpuffer.
use crate::CHANNELS;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{ErrorKind, FromSample, SampleFormat, SizedSample, StreamConfig};
use rtrb::{Consumer, Producer, RingBuffer};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicU32, AtomicU64, Ordering};
use std::time::{Duration, Instant};

/// So viel fertiger Ton liegt gewöhnlich höchstens bereit; mehr würde Klang und Tempo träge machen.
pub const SECONDS: f32 = 0.25;

#[derive(Debug)]
pub enum OutputError {
    NoDevice,
    Failed(String),
}

impl std::fmt::Display for OutputError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            OutputError::NoDevice => f.write_str("Kein Lautsprecher gefunden"),
            OutputError::Failed(why) => write!(f, "Tonausgabe: {why}"),
        }
    }
}

impl From<cpal::Error> for OutputError {
    fn from(e: cpal::Error) -> Self {
        OutputError::Failed(e.to_string())
    }
}

/// Lautstärke von 0 bis 1. Sie wirkt erst ganz am Schluss und damit sofort.
#[derive(Clone)]
pub struct Volume(Arc<AtomicU32>);

impl Default for Volume {
    fn default() -> Self {
        Volume(Arc::new(AtomicU32::new(1f32.to_bits())))
    }
}

impl Volume {
    pub fn set(&self, level: f32) {
        let level = if level.is_finite() { level.clamp(0.0, 1.0) } else { 0.0 };
        self.0.store(level.to_bits(), Ordering::Relaxed);
    }

    pub fn get(&self) -> f32 {
        f32::from_bits(self.0.load(Ordering::Relaxed))
    }
}

/// Welcher Wert wann aus dem Lautsprecher kommt.
struct Heard {
    since: Instant,
    /// Ungerade, solange gerade geschrieben wird: Der Rückruf des Systems darf auf kein Schloss warten.
    turn: AtomicU32,
    frame: AtomicU64,
    time: AtomicI64,
}

impl Heard {
    fn new() -> Self {
        Heard { since: Instant::now(), turn: AtomicU32::new(0), frame: AtomicU64::new(0), time: AtomicI64::new(-1) }
    }

    fn note(&self, frame: u64, delay: Duration) {
        self.turn.fetch_add(1, Ordering::AcqRel);
        self.frame.store(frame, Ordering::Release);
        self.time.store((self.since.elapsed() + delay).as_micros() as i64, Ordering::Release);
        self.turn.fetch_add(1, Ordering::Release);
    }

    fn read(&self) -> Option<(u64, Instant)> {
        // Trifft es ein paar Mal mitten ins Schreiben, kommt die Antwort eben beim nächsten Mal.
        (0..4).find_map(|_| {
            let turn = self.turn.load(Ordering::Acquire);
            let (frame, time) = (self.frame.load(Ordering::Acquire), self.time.load(Ordering::Acquire));
            let whole = turn.is_multiple_of(2) && self.turn.load(Ordering::Acquire) == turn;
            whole.then_some((frame, u64::try_from(time).ok()?))
        })
        .map(|(frame, time)| (frame, self.since + Duration::from_micros(time)))
    }
}

pub struct Output {
    heard: Arc<Heard>,
    producer: Producer<f32>,
    rate: u32,
    lost: Arc<AtomicBool>,
    /// Endet der Strom, verstummt das Gerät; darum lebt er so lange wie die Ausgabe.
    _stream: cpal::Stream,
}

impl Output {
    /// `seconds`: So viel fertiger Ton hat Platz, gewöhnlich [`SECONDS`].
    pub fn open(volume: Volume, seconds: f32) -> Result<Self, OutputError> {
        let device = cpal::default_host().default_output_device().ok_or(OutputError::NoDevice)?;
        let supported = device.default_output_config()?;
        let format = supported.sample_format();
        let config: StreamConfig = supported.into();
        let rate = config.sample_rate;
        let (producer, consumer) = RingBuffer::new((rate as f32 * seconds) as usize * CHANNELS);
        let lost = Arc::new(AtomicBool::new(false));
        let heard = Arc::new(Heard::new());
        let sink = Sink { consumer, heard: heard.clone(), taken: 0, volume, gain: 0.0, step: 1.0 / (rate as f32 * 0.01), channels: config.channels.into() };
        let stream = match format {
            SampleFormat::F32 => sink.start::<f32>(&device, config, lost.clone()),
            SampleFormat::I16 => sink.start::<i16>(&device, config, lost.clone()),
            SampleFormat::I32 => sink.start::<i32>(&device, config, lost.clone()),
            SampleFormat::U8 => sink.start::<u8>(&device, config, lost.clone()),
            other => return Err(OutputError::Failed(format!("{other}"))),
        }?;
        stream.play()?;
        Ok(Output { heard, producer, rate, lost, _stream: stream })
    }

    pub fn rate(&self) -> u32 {
        self.rate
    }

    /// Das Gerät ist weg, etwa ein ausgesteckter Kopfhörer: neu öffnen.
    pub fn lost(&self) -> bool {
        self.lost.load(Ordering::Relaxed)
    }

    /// Ein Wert, gezählt ab dem Öffnen, und wann er klingt oder klang.
    pub fn heard(&self) -> Option<(u64, Instant)> {
        self.heard.read()
    }

    /// Nimmt, was Platz hat, und liefert die Anzahl der übernommenen Werte.
    pub fn push(&mut self, samples: &[f32]) -> usize {
        let count = samples.len().min(self.producer.slots()) / CHANNELS * CHANNELS;
        self.producer.push_partial_slice(&samples[..count]).0.len()
    }
}

struct Sink {
    consumer: Consumer<f32>,
    heard: Arc<Heard>,
    /// So viele Werte sind schon geholt.
    taken: u64,
    volume: Volume,
    gain: f32,
    /// Lautstärke ändert sich über einige Millisekunden, sonst knackt es.
    step: f32,
    channels: usize,
}

impl Sink {
    fn start<T: SizedSample + FromSample<f32>>(
        mut self,
        device: &cpal::Device,
        config: StreamConfig,
        lost: Arc<AtomicBool>,
    ) -> Result<cpal::Stream, OutputError> {
        let failed = move |e: cpal::Error| {
            // Ein kurzer Aussetzer heilt von selbst, alles andere verlangt ein neues Öffnen.
            if !matches!(e.kind(), ErrorKind::Xrun | ErrorKind::RealtimeDenied) {
                lost.store(true, Ordering::Relaxed);
            }
        };
        Ok(device.build_output_stream(config, move |out: &mut [T], info: &cpal::OutputCallbackInfo| {
            let time = info.timestamp();
            self.heard.note(self.taken, time.playback.duration_since(time.callback));
            self.write(out);
        }, failed, None)?)
    }

    fn write<T: SizedSample + FromSample<f32>>(&mut self, out: &mut [T]) {
        let level = self.volume.get();
        for frame in out.chunks_mut(self.channels) {
            let ready = self.consumer.slots() >= CHANNELS;
            let mut sound = [0.0; CHANNELS];
            if ready {
                self.taken += 1;
                sound = sound.map(|_: f32| self.consumer.pop().unwrap_or(0.0));
            }
            self.gain += (level - self.gain).clamp(-self.step, self.step);
            let [left, right] = sound.map(|s| s * self.gain);
            if let [only] = frame {
                *only = T::from_sample((left + right) / 2.0);
                continue;
            }
            for (i, sample) in frame.iter_mut().enumerate() {
                *sample = T::from_sample([left, right].get(i).copied().unwrap_or(0.0));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sink(sound: &[f32], channels: usize) -> Sink {
        let (mut producer, consumer) = RingBuffer::new(sound.len().max(1));
        producer.push_entire_slice(sound).unwrap();
        Sink { consumer, heard: Arc::new(Heard::new()), taken: 0, volume: Volume::default(), gain: 1.0, step: 0.1, channels }
    }

    #[test]
    fn fits_every_number_of_speakers_and_runs_dry_silently() {
        let mut out = [9.0f32; 8];
        sink(&[0.5, -0.5], 4).write(&mut out);
        assert_eq!([0.5, -0.5, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0], out);
        let mut mono = [9.0f32; 2];
        sink(&[0.5, 0.3], 1).write(&mut mono);
        assert_eq!([0.4, 0.0], mono);
    }

    #[test]
    fn it_tells_when_a_sound_is_heard() {
        let heard = Heard::new();
        assert!(heard.read().is_none());
        heard.note(480, Duration::from_millis(100));
        let (frame, at) = heard.read().unwrap();
        assert!(frame == 480 && at > Instant::now() + Duration::from_millis(50));
        // Was fehlte, zählt nicht mit.
        let mut s = sink(&[0.5; 4], 2);
        s.write(&mut [0.0f32; 20]);
        assert_eq!(2, s.taken);
    }

    #[test]
    fn volume_glides_instead_of_jumping() {
        let mut s = sink(&[1.0; 40], 2);
        s.volume.set(0.0);
        let mut out = [0.0f32; 40];
        s.write(&mut out);
        assert!((out[0] - 0.9).abs() < 0.001);
        assert!(out[38].abs() < 0.001);
        s.volume.set(f32::NAN);
        assert_eq!(0.0, s.volume.get());
    }
}
