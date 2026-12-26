//! Ton für den Computer: Titel abtrennen, decodieren, umrechnen, begrenzen, ausgeben. Alles läuft als Stereo in f32.
mod decode;
mod icy;
mod limit;
mod output;
mod resample;

pub use decode::{Codec, Decoder, Fault};
pub use icy::Icy;
pub use limit::Limiter;
pub use output::{Output, OutputError, Volume};
pub use resample::Resample;

/// Links und rechts, mehr geben wir nicht aus.
pub const CHANNELS: usize = 2;
