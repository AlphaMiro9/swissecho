//! Eine neue Version der App: auf Knopfdruck laden, prüfen und einrichten, wo das geht; sonst führt die Karte zu GitHub.
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};

use cosmic::Apply;
use cosmic::iced::{Alignment, Length};
use cosmic::theme;
use cosmic::widget::{button, column, container, progress_bar, row, text};
use swissecho_engine::web::Web;

use crate::platform;
use crate::state::{Action, Message, State};
use crate::texts::fill;
use crate::view::{Element, glyph, icons};

const VERSION: &str = env!("CARGO_PKG_VERSION");
const PAGE: &str = "https://github.com/AlphaMiro9/swissecho/releases/latest";

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Upgrade {
    #[default]
    Idle,
    /// Anteil von 0 bis 1.
    Loading(f32),
    Installing,
    /// Eingerichtet; es läuft noch die alte Version.
    Ready,
    Failed,
}

/// Holt die neue Version und richtet sie ein. `tell` meldet den Stand, das Ergebnis ist der letzte.
pub fn renew(web: &Web, ending: &str, path: &Path, unwanted: &AtomicBool, tell: &dyn Fn(Upgrade)) -> Result<Upgrade, String> {
    let package = web.package(VERSION, ending)?;
    let go = |part| {
        let wanted = !unwanted.load(Ordering::Relaxed);
        if wanted {
            tell(Upgrade::Loading(part));
        }
        wanted
    };
    if !web.fetch(&package, path, go)? {
        return Ok(Upgrade::Idle);
    }
    tell(Upgrade::Installing);
    Ok(if platform::install(path)? { Upgrade::Ready } else { Upgrade::Idle })
}

impl State {
    pub fn renew(&mut self) -> Vec<Action> {
        let Some(ending) = self.parcel else { return vec![Action::Open(PAGE.into())] };
        if matches!(self.upgrade, Upgrade::Loading(_) | Upgrade::Installing) {
            return Vec::new();
        }
        if !self.free() {
            self.say(self.texts.blocked);
            return Vec::new();
        }
        self.upgrade = Upgrade::Loading(0.0);
        vec![Action::Renew(ending)]
    }

    /// Steht auf der Startseite und in den Einstellungen, sobald es eine neue Version gibt.
    pub fn upgrade_card(&self) -> Option<Element<'_>> {
        let new = self.catalog.newer(VERSION)?;
        let t = self.texts;
        let space = theme::spacing();
        let go = |label| button::suggested(label).on_press(Message::Renew);
        let (detail, control) = match self.upgrade {
            Upgrade::Idle if self.parcel.is_none() => (t.new_version_text, Some(go(t.app_update_go))),
            Upgrade::Idle => ("", Some(go(t.app_update_go))),
            Upgrade::Loading(_) => (t.app_update_loading, Some(button::standard(t.cancel).on_press(Message::KeepOld))),
            Upgrade::Installing => (t.app_update_installing, None),
            Upgrade::Ready => (t.renewed, Some(button::suggested(t.restart).on_press(Message::Restart))),
            Upgrade::Failed => (t.app_update_failed, Some(go(t.retry))),
        };
        let bar = match self.upgrade {
            Upgrade::Loading(part) => Some(progress_bar::determinate_linear(part).width(Length::Fill).girth(4.0)),
            _ => None,
        };
        let words = column::with_capacity(3)
            .push(text::heading(fill(t.new_version, &[new])))
            .push_maybe((!detail.is_empty()).then(|| text::body(detail)))
            .push_maybe(bar)
            .spacing(space.space_xxs)
            .width(Length::Fill);
        let card = row::with_capacity(3).push(glyph(icons::SAVE, 24)).push(words).push_maybe(control).spacing(space.space_s).align_y(Alignment::Center);
        Some(card.apply(container).padding(space.space_s).width(Length::Fill).class(theme::Container::Card).into())
    }
}
