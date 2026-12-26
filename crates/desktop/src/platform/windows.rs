use std::time::Duration;

use cosmic::app::Settings;
use cosmic::iced::Subscription;
use cosmic::iced::futures::{Stream, stream};
use cosmic::{Application, Theme};
use windows_registry::CURRENT_USER;

use crate::appearance::Appearance;

const PERSONAL: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const COLOURS: &str = r"Software\Microsoft\Windows\DWM";

#[derive(Clone, Debug, Default)]
pub struct Start;

pub fn run<A: Application<Flags = Start>>(settings: Settings) -> cosmic::iced::Result {
    // Schon das erste Bild soll stimmen, sonst blitzt ein helles Fenster dunkel auf.
    cosmic::app::run::<A>(settings.theme(appearance().theme()), Start)
}

fn appearance() -> Appearance {
    let read = |path, name| CURRENT_USER.open(path).and_then(|key| key.get_u32(name)).ok();
    Appearance::from_registry(read(PERSONAL, "AppsUseLightTheme"), read(COLOURS, "AccentColor"))
}

/// Stellt jemand Windows um, folgt die App innert zweier Sekunden. Zwei Werte zu lesen kostet nichts.
pub fn themes() -> Subscription<Theme> {
    Subscription::run(changes)
}

fn changes() -> impl Stream<Item = Theme> {
    stream::unfold(appearance(), |old| async move {
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let new = appearance();
            if new != old {
                return Some((new.theme(), new));
            }
        }
    })
}
