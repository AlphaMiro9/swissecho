use std::path::PathBuf;
use std::sync::LazyLock;
use std::time::Duration;

use cosmic::app::Settings;
use cosmic::dialog::file_chooser::FileFilter;
use cosmic::iced::Subscription;
use cosmic::{Application, Theme};
use zbus::blocking::connection::Builder;
use zbus::blocking::{Connection, Proxy};
use zbus::zvariant::OwnedValue;

/// Antwortet ein Dienst nicht, geht es ohne ihn weiter.
const PATIENCE: Duration = Duration::from_secs(2);

/// Ein zweiter Start holt das laufende Fenster nach vorn.
pub fn run<A: Application<Flags = Start>>(settings: Settings) -> cosmic::iced::Result {
    cosmic::app::run_single_instance::<A>(settings, Start)
}

/// COSMIC und das Portal der anderen Oberflächen meldet libcosmic selbst.
pub fn themes() -> Subscription<Theme> {
    Subscription::none()
}

/// Der Start braucht keine Angaben; libcosmic will dafür aber einen eigenen Typ.
#[derive(Clone, Debug, Default)]
pub struct Start;

impl cosmic::app::CosmicFlags for Start {
    type SubCommand = String;
    type Args = Vec<String>;
}

/// Daten und Zwischenspeicher liegen getrennt, wie es unter Linux üblich ist.
pub fn folders() -> Option<(PathBuf, PathBuf)> {
    Some((dirs::data_dir()?.join("swissecho"), dirs::cache_dir()?.join("swissecho")))
}

pub fn json() -> FileFilter {
    FileFilter::new("SwissEcho").glob("*.json")
}

/// Ob das Netz Daten kostet; ohne NetworkManager gilt nein.
pub fn metered() -> bool {
    static BUS: LazyLock<Option<Connection>> = LazyLock::new(|| Builder::system().ok()?.method_timeout(PATIENCE).build().ok());
    let name = "org.freedesktop.NetworkManager";
    let ask = || Proxy::new(BUS.as_ref()?, name, "/org/freedesktop/NetworkManager", name).ok()?.get_property::<u32>("Metered").ok();
    // 1 heisst ja, 3 vermutlich ja.
    matches!(ask(), Some(1 | 3))
}

/// Ob das System wenig Bewegung wünscht.
pub fn calm() -> bool {
    static BUS: LazyLock<Option<Connection>> = LazyLock::new(|| Builder::session().ok()?.method_timeout(PATIENCE).build().ok());
    let read = |space: &str, key: &str| -> Option<OwnedValue> {
        let portal = Proxy::new(BUS.as_ref()?, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings").ok()?;
        portal.call("ReadOne", &(space, key)).ok()
    };
    let wish = read("org.freedesktop.appearance", "reduced-motion").and_then(|v| u32::try_from(v).ok());
    let moves = read("org.gnome.desktop.interface", "enable-animations").and_then(|v| bool::try_from(v).ok());
    wish == Some(1) || moves == Some(false)
}
