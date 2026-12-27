//! Ton für den Computer: Titel abtrennen, decodieren, umrechnen, begrenzen, ausgeben. Alles läuft als Stereo in f32.
mod decode;
mod frames;
mod icy;
mod limit;
mod output;
mod resample;
mod stretch;
mod tone;
mod ts;

pub use decode::{Decoder, Fault, MediaSource};
pub use frames::{Frames, Kind};
pub use icy::Icy;
pub use limit::Limiter;
pub use output::{Output, OutputError, SECONDS, Volume};
pub use resample::Resample;
pub use stretch::Stretch;
pub use tone::Tone;
pub use ts::Demuxer;

/// Links und rechts, mehr geben wir nicht aus.
pub const CHANNELS: usize = 2;
