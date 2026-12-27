//! SwissEcho für den Computer. Das Fenster zeigt nur an, spielen tut `engine`.
// Ohne diese Zeile öffnet Windows neben dem Fenster eine schwarze Konsole.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(any(windows, test))]
mod appearance;
mod cinema;
mod discover;
mod duet;
mod favorites;
mod finger;
mod home;
mod logos;
mod map;
mod platform;
mod peers;
mod player;
mod podcasts;
mod presence;
mod ring;
mod settings;
mod setup;
mod sheets;
mod shows;
mod state;
#[cfg(test)]
mod tests;
mod texts;
mod upgrade;
mod view;
mod window;

const APP_ID: &str = "ch.swissecho.SwissEcho";
const SYMBOL: &[u8] = include_bytes!("../icons/app.svg");

fn main() -> cosmic::iced::Result {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| "warn,swissecho=info,swissecho_engine=info".into());
    tracing_subscriber::fmt().with_env_filter(filter).init();
    window::open()
}
