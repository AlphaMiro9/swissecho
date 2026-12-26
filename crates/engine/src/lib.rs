//! Das Programm ohne Fenster. Aufträge gehen als [`Command`] hinein, der ganze Zustand kommt als [`Snapshot`] heraus.
//! Knöpfe, Medientasten und Wecker benutzen denselben Weg.
mod hls;
mod player;
mod pulse;
mod record;
pub mod store;
mod stream;
mod tape;
pub mod web;

pub use player::{Command, Engine, Phase, Places, Prefer, Recorded, Snapshot, Speaker};
pub use pulse::{Frame, Pulse};
