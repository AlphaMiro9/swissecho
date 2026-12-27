//! Das Programm ohne Fenster. Aufträge gehen als [`Command`] hinein, der ganze Zustand kommt als [`Snapshot`] heraus.
//! Knöpfe, Medientasten und Wecker benutzen denselben Weg.
mod alarm;
mod away;
pub mod cast;
mod episode;
mod film;
mod hls;
pub mod loader;
mod pair;
mod player;
pub mod podcasts;
mod pulse;
mod record;
mod remote;
pub mod store;
mod stream;
mod tape;
mod voice;
pub mod web;

pub use episode::{Clip, Over};
pub use film::Screen;
pub use pair::Partner;
pub use player::{Command, Engine, Phase, Places, Prefer, Recorded, Remote, Snapshot, Speaker};
pub use pulse::{Frame, Pulse};
pub use swissecho_video::Picture;
