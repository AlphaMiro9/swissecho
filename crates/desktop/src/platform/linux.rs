use cosmic::app::Settings;
use cosmic::iced::Subscription;
use cosmic::{Application, Theme};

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
