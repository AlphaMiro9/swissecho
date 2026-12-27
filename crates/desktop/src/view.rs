//! Baut aus dem Zustand das Bild: Navigation, Leiste unten und was alle Seiten gemeinsam haben.
use std::borrow::Cow;

use cosmic::iced::core::text::{Ellipsize, EllipsizeHeightLimit};
use cosmic::iced::widget::scrollable;
use cosmic::iced::widget::scrollable::{Direction, Scrollbar};
use cosmic::iced::{Alignment, Color, ContentFit, Length, Radians, Rotation, Size, border};
use cosmic::widget::{self, button, column, container, icon, mouse_area, row, text};
use cosmic::{Apply, theme};
use swissecho_core::station::initials;
use swissecho_core::{Region, Station};
use swissecho_engine::Phase;

use crate::finger::{across, hold, swipe_up};
use crate::presence::Press;
use crate::shows::Pod;
use crate::state::{Change, Message, Row, Sheet, State, Tab};
use crate::texts::fill;

pub type Element<'a> = cosmic::Element<'a, Message>;

#[allow(dead_code)]
pub mod icons {
    include!(concat!(env!("OUT_DIR"), "/icons.rs"));
}

/// Darunter liegt die Navigation unten wie auf dem Handy, und für den Lautstärkeregler bleibt kein Platz.
pub const NARROW: f32 = 648.0;
/// Ab hier steht der Player dauernd neben der Seite.
pub const WIDE: f32 = 1100.0;
const PANEL: f32 = 360.0;
const SIDE: f32 = 168.0;
/// Eingeklappt zeigt die Navigation nur ihre Zeichen.
const SLIM: f32 = 64.0;
pub const BAR: f32 = 72.0;
pub const LOGO: f32 = 48.0;
/// Zwei Zeilen Lauftext.
const TWO: f32 = 42.0;
/// Breite eines Senders in den Reihen.
const CARD: f32 = 116.0;

pub fn sign(symbol: &'static [u8]) -> icon::Handle {
    icon::from_svg_bytes(symbol).symbolic(true)
}

pub fn glyph<'a>(symbol: &'static [u8], size: u16) -> Element<'a> {
    icon::icon(sign(symbol)).size(size).into()
}

/// Lange Namen enden mit «…», statt die Zeile zu sprengen.
pub fn single(line: widget::Text<'_, cosmic::Theme>) -> widget::Text<'_, cosmic::Theme> {
    line.ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)))
}

/// Ein Knopf, der den Platz mit seinen Nachbarn teilt, mit der Schrift in der Mitte.
pub fn wide<'a>(label: impl Into<std::borrow::Cow<'a, str>> + 'a, height: f32, strong: bool) -> button::Button<'a, Message> {
    let class = if strong { theme::Button::Suggested } else { theme::Button::Standard };
    button::custom(container(text::body(label)).center(Length::Fill)).padding(0).width(Length::Fill).height(height).class(class)
}

/// Höchstens zwei Zeilen. Mit «…» rückte libcosmic die zweite Zeile ein, darum endet der Text hier einfach.
pub fn two<'a>(line: widget::Text<'a, cosmic::Theme>) -> Element<'a> {
    container(line).max_height(TWO).clip(true).into()
}

/// Der Zusatz in Klammern hat neben anderen Sendern keinen Platz.
pub fn short(station: &Station) -> &str {
    station.name.split(" (").next().filter(|name| !name.is_empty()).unwrap_or(&station.name)
}

pub fn heading<'a>(title: impl Into<Cow<'a, str>> + 'a) -> Element<'a> {
    let space = theme::spacing();
    text::title4(title).apply(container).padding([space.space_s, space.space_s, space.space_xxs, space.space_s]).into()
}

/// Kürzel auf einer Kachel, wo ein Bild fehlt.
pub fn badge<'a>(sign: String, side: f32, radius: [f32; 4]) -> Element<'a> {
    let sign = if side > LOGO { text::title2(sign) } else { text::heading(sign) };
    let class = theme::Container::custom(move |theme| {
        let card = &theme.cosmic().primary(false).component;
        container::Style { text_color: Some(card.on.into()), background: Some(Color::from(card.base).into()), border: border::rounded(radius), ..Default::default() }
    });
    sign.apply(container).center(side).class(class).into()
}

/// Platz in einer Rangliste.
pub fn rank<'a>(place: usize) -> Element<'a> {
    let class = theme::Container::custom(|theme| {
        let accent = &theme.cosmic().accent;
        container::Style { background: Some(Color::from(accent.base).into()), text_color: Some(accent.on.into()), border: border::rounded(14), ..Default::default() }
    });
    text::heading(place.to_string()).apply(container).center(28).class(class).into()
}

/// Eine Seite, die sich als Ganzes schieben lässt.
pub fn page<'a>(content: impl Into<Element<'a>>) -> Element<'a> {
    // Rechts bleibt Platz für den Balken, sonst läge er auf dem Inhalt.
    widget::scrollable(container(content).padding([0, theme::spacing().space_xs, theme::spacing().space_m, 0]).width(Length::Fill)).height(Length::Fill).into()
}

/// Eine Reihe, die sich waagrecht schieben lässt.
pub fn strip<'a>(content: impl Into<Element<'a>>) -> Element<'a> {
    across(scrollable(content.into()).direction(Direction::Horizontal(Scrollbar::hidden())).width(Length::Fill))
}

impl State {
    pub fn search_field() -> widget::Id {
        widget::Id::new("suche")
    }

    pub fn map_field() -> widget::Id {
        widget::Id::new("kartensuche")
    }

    pub fn view(&self) -> Element<'_> {
        widget::responsive(|size| {
            let t = self.texts;
            let (id, hint, query, message): (_, _, _, fn(String) -> Message) = match self.tab {
                Tab::Map => (Self::map_field(), t.search, &self.map_query, Message::MapSearch),
                Tab::Podcasts => (Self::show_field(), t.podcasts_search, &self.shows.query, |text| Message::Pod(Pod::Search(text))),
                _ => (Self::search_field(), t.search, &self.filter.query, Message::Search),
            };
            let field = widget::search_input(hint, query).id(id).on_input(message);
            let field = if query.is_empty() { field } else { field.on_clear(message(String::new())) };
            self.arrange(size, field.into())
        })
        .into()
    }

    /// Nur die Breite des Fensters entscheidet, was nebeneinander Platz hat.
    pub fn arrange<'a>(&'a self, size: Size, field: Element<'a>) -> Element<'a> {
        if !self.settings().onboarded {
            return self.setup_page();
        }
        let content = self.layout(size, field);
        let content = if self.now.alarm { cosmic::iced::widget::stack![content, self.alarm_banner()].into() } else { content };
        let content = match &self.notice {
            Some((notice, _)) => {
                let note = text::body(notice).apply(container).padding(theme::spacing().space_xs).max_width(420).class(theme::Container::Tooltip);
                cosmic::iced::widget::stack![content, container(note).align_x(Alignment::Center).align_y(Alignment::Start).padding(theme::spacing().space_s).width(Length::Fill)].into()
            }
            None => content,
        };
        match &self.sheet {
            Some(sheet) => widget::popover(content).modal(true).on_close(Message::Close).popup(self.sheet(sheet, size)).into(),
            None => content,
        }
    }

    fn layout<'a>(&'a self, size: Size, field: Element<'a>) -> Element<'a> {
        if let (Some(cinema), Some(clip)) = (&self.cinema, &self.clip) {
            return self.cinema(cinema, clip, size);
        }
        if size.width >= WIDE && !self.settings().panel_folded {
            let fold = self.fold(false, -std::f32::consts::FRAC_PI_2, [self.texts.panel_hide; 2], Change::PanelFolded).apply(container).padding(theme::spacing().space_xxs);
            let panel = cosmic::iced::widget::stack![self.player(Size::new(PANEL, size.height), false), fold];
            let panel = container(panel).width(PANEL).height(Length::Fill).class(theme::Container::Primary);
            return row::with_capacity(3).push(self.rail()).push(container(self.current(field)).width(Length::Fill)).push(panel).into();
        }
        if self.open && (self.clip.is_some() || self.now.station.is_some()) {
            return self.player(size, true);
        }
        let page = container(self.current(field)).height(Length::Fill).width(Length::Fill);
        let bar = (self.clip.is_some() || self.shown().is_some()).then(|| self.bar(size.width >= WIDE));
        if size.width < NARROW {
            return column::with_capacity(3).push(page).push_maybe(bar).push(self.tabs()).into();
        }
        row::with_capacity(2).push(self.rail()).push(column::with_capacity(2).push(page).push_maybe(bar)).into()
    }

    fn current<'a>(&'a self, field: Element<'a>) -> Element<'a> {
        match self.tab {
            Tab::Home => self.home(),
            Tab::Discover => self.discover(field),
            Tab::Podcasts => self.podcasts(field),
            Tab::Map => self.map(field),
            Tab::Favorites => self.favorites_page(),
            Tab::Settings => self.settings_page(),
        }
    }

    /// Reihenfolge wie auf dem Handy.
    fn places(&self) -> [(Tab, &'static [u8], &'static str); 5] {
        let t = self.texts;
        [
            (Tab::Home, icons::HOME, t.home),
            (Tab::Discover, icons::SEARCH, t.discover),
            (Tab::Podcasts, icons::MIC, t.podcasts_tab),
            (Tab::Map, icons::MAP, t.map),
            (Tab::Favorites, icons::HEART, t.favorites),
        ]
    }

    fn rail(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let slim = self.settings().rail_folded;
        let entry = |(tab, symbol, label): (Tab, &'static [u8], &'static str)| {
            let name = (!slim).then(|| single(text::body(label)));
            let content = row::with_capacity(2).push(glyph(symbol, 20)).push_maybe(name).spacing(space.space_xs).align_y(Alignment::Center);
            let content = container(content).center_y(Length::Fill).width(Length::Fill).align_x(if slim { Alignment::Center } else { Alignment::Start });
            let entry = button::custom(content)
                .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s))
                .selected(self.tab == tab)
                .name(label)
                .padding(if slim { [0, 0] } else { [0, space.space_s] })
                .height(48)
                .width(Length::Fill)
                .on_press(Message::Go(tab));
            // Ohne Schrift sagt ein Hinweis, wohin es geht.
            if slim { Element::from(widget::tooltip(entry, text::caption(label), widget::tooltip::Position::Right)) } else { entry.into() }
        };
        let mut list = column::with_capacity(8).spacing(space.space_xxxs);
        list = list.push(self.fold(slim, std::f32::consts::FRAC_PI_2, [t.rail_show, t.rail_hide], Change::RailFolded));
        for place in self.places() {
            list = list.push(entry(place));
        }
        list.push(widget::space::vertical())
            .push(entry((Tab::Settings, icons::SETTINGS, self.texts.settings)))
            .apply(container)
            .padding(space.space_xxs)
            .width(if slim { SLIM } else { SIDE })
            .height(Length::Fill)
            .into()
    }

    /// Pfeil zum Ein- und Ausklappen einer Leiste. `turn`: wohin er ausgeklappt zeigt.
    fn fold(&self, folded: bool, turn: f32, [show, hide]: [&'static str; 2], change: fn(bool) -> Change) -> Element<'_> {
        let label = if folded { show } else { hide };
        let turn = if folded { turn + std::f32::consts::PI } else { turn };
        let arrow = icon::icon(sign(icons::EXPAND)).size(20).rotation(Rotation::from(Radians(turn)));
        let press = button::custom(container(arrow).center(Length::Fill)).class(theme::Button::Icon).name(label).padding(0).width(48).height(40).on_press(Message::Set(change(!folded)));
        widget::tooltip(press, text::caption(label), widget::tooltip::Position::Bottom).into()
    }

    fn tabs(&self) -> Element<'_> {
        let mut list = row::with_capacity(5).spacing(theme::spacing().space_xxxs);
        for (tab, symbol, label) in self.places() {
            let content = column::with_capacity(2).push(glyph(symbol, 20)).push(single(text::caption(label))).align_x(Alignment::Center).spacing(2);
            list = list.push(
                button::custom(content.apply(container).center(Length::Fill))
                    .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_m))
                    .selected(self.tab == tab)
                    .name(label)
                    .padding(0)
                    .height(48)
                    .width(Length::Fill)
                    .on_press(Message::Go(tab)),
            );
        }
        container(list).padding(theme::spacing().space_xxxs).class(theme::Container::Primary).into()
    }

    /// Jeder Sender hat ein Logo: das eigene oder sein Kürzel.
    pub fn logo<'a>(&self, station: &Station, side: f32) -> Element<'a> {
        let radii = theme::active().cosmic().corner_radii;
        self.art(station, side, if side > LOGO { radii.radius_m } else { radii.radius_s }, 0.84, 1.0)
    }

    /// Im Kreis rückt das Bild zusammen, damit Schrift in den Ecken lesbar bleibt.
    pub fn round_logo<'a>(&self, station: &Station, side: f32) -> Element<'a> {
        self.art(station, side, [side / 2.0; 4], 0.66, 0.84)
    }

    fn art<'a>(&self, station: &Station, side: f32, radius: [f32; 4], floating: f32, seamless: f32) -> Element<'a> {
        let plate = move |ground: Option<Color>| container::Style { background: ground.map(Into::into), border: border::rounded(radius), ..Default::default() };
        match self.logos.get(station) {
            Some(logo) => {
                let size = side * if logo.floating { floating } else if logo.ground.is_some() { seamless } else { 1.0 };
                // Im Kreis rundet sich ein Bild, das seine Ecken hinausstreckte, gerade so weit ab, dass es hineinpasst.
                let round = radius[0] >= side / 2.0;
                let reach = (size / side * std::f32::consts::SQRT_2 - 1.0) / 2.0 / (std::f32::consts::SQRT_2 - 1.0);
                let radius = if size == side { radius } else if round { [reach.max(0.0) * side; 4] } else { [0.0; 4] };
                let picture = widget::image(logo.picture).content_fit(ContentFit::Contain).border_radius(radius).width(size).height(size);
                let plate = plate(logo.ground);
                container(picture).center(side).class(theme::Container::custom(move |_| plate)).into()
            }
            None => {
                badge(initials(&station.name), side, radius)
            }
        }
    }

    /// Ein Klick spielt, ein Rechtsklick oder langes Drücken zeigt, was sonst noch geht.
    pub fn choice<'a>(&self, station: &'a Station, row: Row, content: impl Into<Element<'a>>, shape: impl Fn(button::Button<'a, Message>) -> button::Button<'a, Message>) -> Element<'a> {
        let press = button::custom(content)
            .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s))
            .selected(self.is_playing(station))
            .name(&station.name)
            .on_press(Message::Play(station.id.clone()));
        let more = Message::Open(Sheet::Station(station.id.clone(), row));
        hold(mouse_area(shape(press)).on_right_press(more.clone()), more)
    }

    /// Das Logo trägt, der Name steht darunter.
    pub fn tile<'a>(&self, station: &'a Station, row: Row, width: f32, label: f32) -> Element<'a> {
        let inset = f32::from(theme::spacing().space_xxs);
        let name = text::body(short(station)).center().width(Length::Fill);
        let name = if label > TWO { two(name) } else { single(name).into() };
        let content = column::with_capacity(2).push(self.logo(station, width - 2.0 * inset)).push(name).spacing(inset);
        self.choice(station, row, content, |b| b.padding(inset).width(width).height(width + label))
    }

    /// Sender nebeneinander, mit Rang oder ohne.
    pub fn cards<'a>(&self, stations: Vec<&'a Station>, place: Row, ranked: bool) -> Element<'a> {
        let space = theme::spacing();
        let mut list = row::with_capacity(stations.len()).spacing(space.space_xxxs).padding([0, space.space_xxs]);
        for (i, station) in stations.into_iter().enumerate() {
            let tile = self.tile(station, place, CARD, 32.0);
            list = list.push(if ranked {
                let place = container(rank(i + 1)).padding([CARD - 38.0, 0.0, 0.0, 4.0]);
                Element::from(cosmic::iced::widget::stack![tile, place])
            } else {
                tile
            });
        }
        strip(list)
    }

    /// Region, Kanton und Genre in einer Zeile.
    pub fn about(&self, station: &Station) -> String {
        let region = match station.region {
            Region::De => "Deutschschweiz",
            Region::Fr => "Romandie",
            Region::It => "Svizzera italiana",
            Region::Rm => "Rumantsch",
            Region::Other => "",
        };
        let genre = station.genres.first().map_or("", |genre| self.texts.genre_name(genre));
        let parts: Vec<_> = [region, &station.canton, genre].into_iter().filter(|part| !part.is_empty()).collect();
        parts.join(" · ")
    }

    /// Was gerade läuft oder warum nichts läuft.
    pub fn state(&self) -> Cow<'_, str> {
        let t = self.texts;
        let quiet = || match self.airing() {
            _ if self.clip.is_some() => self.clip.as_ref().map_or("", |clip| clip.show.title.as_str()).into(),
            Some(show) => Cow::Borrowed(show.title.as_str()),
            None => self.shown().map(|s| self.about(s)).unwrap_or_default().into(),
        };
        if self.blocked {
            return t.blocked.into();
        }
        if self.browsing.is_some() {
            return quiet();
        }
        match self.now.phase {
            Phase::Connecting => t.connecting.into(),
            Phase::Reconnecting => t.retrying.into(),
            Phase::Mute => t.mute.into(),
            Phase::Idle | Phase::Playing | Phase::Paused => self.song().map_or_else(quiet, Cow::Borrowed),
        }
    }

    /// Lautstärke des Geräts, das spielt.
    pub fn level(&self) -> f32 {
        self.now.cast.as_ref().map_or(self.settings().volume, |cast| cast.level)
    }

    /// Wo es spielt und wie laut. `named`: Es hat Platz für den Namen des Chromecasts.
    pub fn volume(&self, named: bool) -> Element<'_> {
        let t = self.texts;
        // Der Name des Geräts und die ganze Ansage dazu.
        let there = match (&self.now.cast, &self.duet) {
            (Some(cast), _) => Some((cast.name.as_str(), fill(t.cast_on, &[&cast.name]))),
            (None, Some(duet)) => Some((duet.line.name.as_str(), fill(t.duet_with, &[&duet.line.name]))),
            (None, None) => None,
        };
        let cast = match there {
            Some((name, label)) if named => button::suggested(name).leading_icon(sign(icons::CAST_ON)).tooltip(label).on_press(Message::Open(Sheet::Cast)).into(),
            Some((_, label)) => {
                button::icon(sign(icons::CAST_ON)).selected(true).name(label.clone()).tooltip(label).on_press(Message::Open(Sheet::Cast)).into()
            }
            None => Element::from(button::icon(sign(icons::CAST)).name(t.cast).tooltip(t.cast).on_press(Message::Open(Sheet::Cast))),
        };
        // Manche Verstärker regeln die Lautstärke selbst.
        let slider = (!self.now.cast.as_ref().is_some_and(|cast| cast.fixed)).then(|| self.loudness());
        row::with_capacity(2).push(cast).push_maybe(slider).spacing(theme::spacing().space_xs).align_y(Alignment::Center).into()
    }

    pub fn loudness(&self) -> Element<'_> {
        let level = self.level();
        row::with_capacity(2)
            .push(icon::from_name("audio-volume-high-symbolic").size(16))
            .push(widget::slider(0.0..=1.0, level, Message::Volume).step(0.01_f32).name(self.texts.volume).width(140))
            .spacing(theme::spacing().space_xxs)
            .align_y(Alignment::Center)
            .apply(mouse_area)
            .on_scroll(move |delta| Message::Volume(level + 0.05 * steps(delta)))
            .into()
    }

    /// Während der Wecker läutet: Schlummern oder aus, beides gross genug für verschlafene Augen.
    fn alarm_banner(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let buttons = row::with_capacity(2)
            .push(wide(t.snooze, 48.0, true).on_press(Message::Snooze))
            .push(wide(t.alarm_stop, 48.0, false).on_press(Message::Press(Press::Pause)))
            .spacing(space.space_xs);
        let content = column::with_capacity(2).push(text::title3(t.alarm_rings)).push(buttons).spacing(space.space_s);
        container(content).padding(space.space_s).width(Length::Fill).max_width(440).class(theme::Container::Dialog(true)).apply(container).center_x(Length::Fill).padding(space.space_s).into()
    }

    /// Leiste unten; ein Klick darauf öffnet den grossen Player. `wide`: Er war am Rand eingeklappt und kommt dorthin zurück.
    fn bar(&self, wide: bool) -> Element<'_> {
        let open = if wide { Message::Set(Change::PanelFolded(false)) } else { Message::Player(true) };
        let press = open.clone();
        let space = theme::spacing();
        let bar = widget::responsive(move |size| {
            let name = self.title();
            let picture = match (&self.clip, self.shown()) {
                (Some(clip), _) => Some(self.picture(&clip.show.image, &clip.show.title, LOGO)),
                (None, station) => station.map(|station| self.logo(station, LOGO)),
            };
            let names = column::with_capacity(2).push(single(text::heading(name))).push(single(text::body(self.state())));
            let open = row::with_capacity(2).push_maybe(picture).push(names.width(Length::Fill)).spacing(space.space_s).align_y(Alignment::Center);
            let open = button::custom(open)
                .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s))
                .name(name)
                .padding(0)
                .width(Length::Fill)
                .on_press(press.clone());
            row::with_capacity(3)
                .push(open)
                .push_maybe((size.width >= NARROW - SIDE).then(|| self.volume(false)))
                .push(self.main_button().medium())
                .spacing(space.space_s)
                .align_y(Alignment::Center)
                .apply(container)
                .center_y(Length::Fill)
                .into()
        });
        swipe_up(container(bar).padding([0, space.space_s]).height(BAR).class(theme::Container::Primary), open)
    }

    /// Name des Senders oder Titel der Folge im Player.
    pub fn title(&self) -> &str {
        match &self.clip {
            Some(clip) => &clip.episode.title,
            None => self.shown().map_or("", |station| station.name.as_str()),
        }
    }

    pub fn main_button(&self) -> button::IconButton<'_, Message> {
        let (symbol, label) = if self.active() { (icons::PAUSE, self.texts.pause) } else { (icons::PLAY, self.texts.play) };
        button::icon(sign(symbol)).class(theme::Button::Suggested).name(label).on_press(Message::Toggle)
    }
}

/// Wie weit am Mausrad gedreht wurde, nach oben ist plus.
pub fn steps(delta: cosmic::iced::mouse::ScrollDelta) -> f32 {
    use cosmic::iced::mouse::ScrollDelta::{Lines, Pixels};
    match delta {
        Lines { x, y } => if y == 0.0 { -x } else { y },
        // Ein Touchpad meldet viele kleine Schritte.
        Pixels { x, y } => (if y == 0.0 { -x } else { y }) / 40.0,
    }
}
