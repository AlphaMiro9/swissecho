use std::path::PathBuf;
use std::time::Duration;

use cosmic::app::Settings;
use cosmic::dialog::file_chooser::FileFilter;
use cosmic::iced::Subscription;
use cosmic::iced::futures::{Stream, stream};
use cosmic::{Application, Theme};
use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
use windows::UI::ViewManagement::UISettings;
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

/// Daten und darin der Zwischenspeicher.
pub fn folders() -> Option<(PathBuf, PathBuf)> {
    let data = dirs::data_local_dir()?.join("SwissEcho");
    Some((data.clone(), data.join("cache")))
}

pub fn json() -> FileFilter {
    FileFilter::new("SwissEcho").extension("json")
}

/// Ob das Netz Daten kostet; weiss Windows es nicht, gilt nein.
pub fn metered() -> bool {
    let ask = || NetworkInformation::GetInternetConnectionProfile()?.GetConnectionCost()?.NetworkCostType();
    ask().is_ok_and(|cost| cost == NetworkCostType::Fixed || cost == NetworkCostType::Variable)
}

/// Ob das System wenig Bewegung wünscht.
pub fn calm() -> bool {
    UISettings::new().and_then(|settings| settings.AnimationsEnabled()).is_ok_and(|on| !on)
}
