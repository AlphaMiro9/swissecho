//! Das Programm ohne Fenster. Aufträge gehen als [`Command`] hinein, der ganze Zustand kommt als [`Snapshot`] heraus.
//! Knöpfe, Medientasten und Wecker benutzen denselben Weg.
mod hls;
mod player;
mod stream;

pub use player::{Command, Engine, Phase, Snapshot, Speaker};
