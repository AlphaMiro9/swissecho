//! Die Senderliste mit Suche und die Leiste unten. Kennt weder Fenster noch Ton und lässt sich darum als Bild prüfen.
use cosmic::iced::core::text::{Ellipsize, EllipsizeHeightLimit};
use cosmic::iced::{Alignment, ContentFit, Length, border};
use cosmic::widget::{self, button, column, container, icon, row, text};
use cosmic::{Apply, Element, theme};
use swissecho_core::station::initials;
use swissecho_core::{Catalog, Filter, Station, search};
use swissecho_engine::{Command, Phase, Snapshot};

use crate::logos::Logos;
use crate::texts::Texts;

/// Schmalste Kachel; daraus ergibt sich die Zahl der Spalten.
const TILE: f32 = 280.0;
const HEIGHT: f32 = 72.0;
const LOGO: f32 = 48.0;
/// Darunter bricht auch libcosmic um: Für den Regler bleibt kein Platz mehr.
const NARROW: f32 = 648.0;

const CATALOG: &[u8] = include_bytes!("../../../android/app/src/main/assets/catalog.json");

pub fn stations() -> Vec<Station> {
    // Der Katalog steckt im Programm; dass er lesbar ist, belegt ein Test.
    serde_json::from_slice::<Catalog>(CATALOG).expect("mitgelieferter Katalog").stations
}

#[derive(Clone, Debug)]
pub enum Message {
    Search(String),
    Scroll(f32),
    Send(Command),
}

pub struct Page {
    texts: &'static Texts,
    stations: Vec<Station>,
    hits: Vec<Station>,
    query: String,
    scroll: f32,
    volume: f32,
    logos: Logos,
    pub now: Snapshot,
}

impl Page {
    pub fn new(texts: &'static Texts) -> Self {
        let mut page = Page {
            texts,
            stations: stations(),
            hits: Vec::new(),
            query: String::new(),
            scroll: 0.0,
            volume: 1.0,
            logos: Logos::default(),
            now: Snapshot::default(),
        };
        page.find(String::new());
        page
    }

    fn find(&mut self, query: String) {
        let filter = Filter { query: query.clone(), ..Default::default() };
        self.hits = search(&self.stations, &filter).into_iter().cloned().collect();
        self.query = query;
        self.scroll = 0.0;
    }

    /// Liefert den Auftrag an die Wiedergabe, falls es einen gibt.
    pub fn update(&mut self, message: Message) -> Option<Command> {
        match message {
            Message::Search(query) => self.find(query),
            Message::Scroll(at) => self.scroll = at,
            Message::Send(command) => {
                if let Command::Volume(level) = command {
                    self.volume = level;
                }
                return Some(command);
            }
        }
        None
    }

    pub fn view(&self) -> Element<'_, Message> {
        let space = theme::spacing();
        let mut field = widget::search_input(self.texts.search, &self.query).on_input(Message::Search);
        if !self.query.is_empty() {
            field = field.on_clear(Message::Search(String::new()));
        }
        column::with_capacity(2)
            .push(container(field).padding([space.space_xxs, space.space_s]))
            .push(self.content())
            .into()
    }

    /// Alles unter dem Suchfeld.
    fn content(&self) -> Element<'_, Message> {
        let list = if self.hits.is_empty() {
            text::body(self.texts.none).center().apply(container).center(Length::Fill).into()
        } else {
            widget::responsive(|size| self.list(size.width, size.height)).apply(Element::from)
        };
        column::with_capacity(2)
            .push(container(list).height(Length::Fill))
            .push_maybe(self.now.station.as_ref().map(|station| self.player(station)))
            .into()
    }

    /// Baut nur die sichtbaren Zeilen: Bei 500 Sendern wäre sonst jedes Bild ein Kraftakt.
    fn list(&self, width: f32, height: f32) -> Element<'_, Message> {
        let space = theme::spacing();
        let gap = f32::from(space.space_xxs);
        let side = f32::from(space.space_s);
        let columns = (((width - 2.0 * side + gap) / (TILE + gap)) as usize).max(1);
        let line = HEIGHT + gap;
        let rows = self.hits.len().div_ceil(columns);
        let first = ((self.scroll / line) as usize).saturating_sub(1).min(rows.saturating_sub(1));
        let last = (first + (height / line) as usize + 4).min(rows);
        let mut lines = column::with_capacity(last - first + 2).push(widget::space::vertical().height(first as f32 * line));
        for tiles in self.hits[first * columns..].chunks(columns).take(last - first) {
            let mut one = row::with_capacity(columns).spacing(gap);
            for station in tiles {
                one = one.push(self.tile(station));
            }
            // Die letzte Zeile bleibt im Raster, statt sich in die Breite zu ziehen.
            for _ in tiles.len()..columns {
                one = one.push(widget::space::horizontal());
            }
            lines = lines.push(container(one).height(line));
        }
        lines = lines.push(widget::space::vertical().height((rows - last) as f32 * line));
        // Eine neue Suche beginnt oben, dafür sorgt der eigene Name je Suche.
        widget::scrollable(container(lines).padding([0.0, side]))
            .id(widget::Id::new(self.query.clone()))
            .on_scroll(|view| Message::Scroll(view.absolute_offset().y))
            .height(Length::Fill)
            .into()
    }

    fn tile<'a>(&'a self, station: &'a Station) -> Element<'a, Message> {
        let playing = self.now.phase != Phase::Idle && self.now.station.as_ref().is_some_and(|s| s.id == station.id);
        let about = station.genres.first().map_or("", |genre| self.texts.genre(genre));
        let names = column::with_capacity(2).push(single(text::heading(&station.name))).push(single(text::caption(about)));
        let content = row::with_capacity(2)
            .push(self.logo(station))
            .push(names.width(Length::Fill))
            .spacing(theme::spacing().space_xs)
            .align_y(Alignment::Center);
        button::custom(container(content).center_y(Length::Fill))
            .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s))
            .selected(playing)
            .name(&station.name)
            .padding(theme::spacing().space_xxs)
            .width(Length::Fill)
            .height(HEIGHT)
            .on_press(Message::Send(Command::Play(Box::new(station.clone()))))
            .into()
    }

    /// Jeder Sender hat ein Logo: das eigene oder sein Kürzel.
    fn logo(&self, station: &Station) -> Element<'_, Message> {
        let radius = theme::active().cosmic().corner_radii.radius_s;
        match self.logos.get(station) {
            Some(logo) => {
                // Mit Grund braucht das Zeichen etwas Luft ringsum.
                let size = if logo.ground.is_some() { LOGO - 8.0 } else { LOGO };
                let picture = widget::image(logo.picture).content_fit(ContentFit::Contain).border_radius(radius).width(size).height(size);
                let plate = container::Style { background: logo.ground.map(Into::into), border: border::rounded(radius), ..Default::default() };
                container(picture).center(LOGO).class(theme::Container::custom(move |_| plate)).into()
            }
            None => text::heading(initials(&station.name)).apply(container).center(LOGO).class(theme::Container::Card).into(),
        }
    }

    fn player<'a>(&'a self, station: &'a Station) -> Element<'a, Message> {
        let space = theme::spacing();
        let t = self.texts;
        let state = match self.now.phase {
            Phase::Idle => " ",
            Phase::Connecting => t.connecting,
            Phase::Reconnecting => t.retrying,
            Phase::Mute => t.mute,
            Phase::Playing if self.now.title.is_empty() => t.live,
            Phase::Playing => &self.now.title,
        };
        let (symbol, label, command) = if self.now.phase == Phase::Idle {
            ("media-playback-start-symbolic", t.play, Command::Play(Box::new(station.clone())))
        } else {
            ("media-playback-stop-symbolic", t.stop, Command::Stop)
        };
        let main = move || {
            button::icon(icon::from_name(symbol))
                .medium()
                .class(theme::Button::Suggested)
                .name(label)
                .on_press(Message::Send(command.clone()))
        };
        let bar = widget::responsive(move |size| {
            let names = column::with_capacity(2).push(single(text::heading(&station.name))).push(single(text::body(state)));
            let volume = (size.width >= NARROW).then(|| {
                let level = |level| Message::Send(Command::Volume(level));
                row::with_capacity(2)
                    .push(icon::from_name("audio-volume-high-symbolic").size(16))
                    .push(widget::slider(0.0..=1.0, self.volume, level).step(0.01_f32).name(t.volume).width(160))
                    .spacing(space.space_xxs)
                    .align_y(Alignment::Center)
            });
            row::with_capacity(4)
                .push(self.logo(station))
                .push(names.width(Length::Fill))
                .push_maybe(volume)
                .push(main())
                .spacing(space.space_s)
                .align_y(Alignment::Center)
                .apply(container)
                .center_y(Length::Fill)
                .into()
        });
        container(bar).padding([0, space.space_s]).height(HEIGHT).class(theme::Container::Primary).into()
    }
}

/// Lange Namen enden mit «…», statt die Zeile zu sprengen.
fn single(line: widget::Text<'_, cosmic::Theme>) -> widget::Text<'_, cosmic::Theme> {
    line.ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texts;
    use cosmic::iced::{Settings, Size};
    use iced_test::simulator::Simulator;

    const DESK: Size = Size::new(1000.0, 700.0);

    type Ui<'a> = Simulator<'a, Message, cosmic::Theme, cosmic::Renderer>;

    fn draw(content: Element<'_, Message>, size: Size) -> Ui<'_> {
        Simulator::with_size(Settings { default_font: cosmic::font::default(), ..Default::default() }, size, content)
    }

    /// Ohne das Suchfeld: Das von libcosmic verträgt die Suche des Test-Werkzeugs nach Texten noch nicht.
    fn see(page: &Page, size: Size) -> Ui<'_> {
        draw(page.content(), size)
    }

    fn playing(page: &mut Page, title: &str) {
        page.now = Snapshot { phase: Phase::Playing, station: page.hits.first().cloned(), title: title.into() };
    }

    #[test]
    fn a_click_on_a_station_plays_it() {
        let page = Page::new(texts::choose("de"));
        let first = page.hits[0].clone();
        let mut ui = see(&page, DESK);
        ui.click(first.name.as_str()).unwrap();
        let sent: Vec<_> = ui.into_messages().collect();
        assert!(matches!(&sent[..], [Message::Send(Command::Play(s))] if s.id == first.id), "{sent:?}");
    }

    #[test]
    fn search_narrows_the_list_and_starts_at_the_top() {
        let mut page = Page::new(texts::choose("de"));
        page.update(Message::Scroll(5000.0));
        page.update(Message::Search("rumantsch".into()));
        assert_eq!(0.0, page.scroll);
        assert!(!page.hits.is_empty() && page.hits.len() < 20);
        page.update(Message::Search("gibtesnicht".into()));
        see(&page, DESK).find(page.texts.none).unwrap();
        page.update(Message::Search(String::new()));
        assert_eq!(page.stations.len(), page.hits.len());
    }

    #[test]
    fn every_station_is_reachable_by_scrolling() {
        let mut page = Page::new(texts::choose("de"));
        let last = page.hits.last().unwrap().name.clone();
        assert!(see(&page, DESK).find(last.as_str()).is_err());
        page.update(Message::Scroll(1_000_000.0));
        assert!(see(&page, DESK).find(last.as_str()).is_ok());
    }

    #[test]
    fn the_bar_shows_title_state_and_only_fitting_controls() {
        let mut page = Page::new(texts::choose("de"));
        playing(&mut page, "Patent Ochsner - Bälpmoos");
        assert!(see(&page, DESK).find("Patent Ochsner - Bälpmoos").is_ok());
        page.now.phase = Phase::Mute;
        assert!(see(&page, Size::new(360.0, 480.0)).find(page.texts.mute).is_ok());
    }

    /// Bilder zum Anschauen: cargo test -p swissecho -- --ignored bilder
    #[test]
    #[ignore = "nur zum Anschauen"]
    fn bilder() {
        let to = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/bilder");
        for (width, height) in [(360.0, 480.0), (700.0, 600.0), (1200.0, 760.0)] {
            for (mode, theme) in [("hell", cosmic::Theme::light()), ("dunkel", cosmic::Theme::dark())] {
                let mut page = Page::new(texts::choose("de"));
                if mode == "hell" {
                    page.hits.sort_by_key(|s| std::cmp::Reverse(s.name.len()));
                }
                playing(&mut page, "Ein ausgesprochen langer Titel, der auf keinem Bildschirm ganz Platz findet - Interpret");
                let picture = draw(page.view(), Size::new(width, height)).snapshot(&theme).unwrap();
                assert!(picture.matches_image(to.join(format!("{mode}-{width}"))).unwrap());
            }
        }
    }
}
