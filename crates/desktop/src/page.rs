//! Die Senderliste mit Suche und die Leiste unten. Kennt weder Fenster noch Ton und lässt sich darum als Bild prüfen.
use cosmic::iced::core::text::{Ellipsize, EllipsizeHeightLimit};
use cosmic::iced::widget::scrollable::{Direction, Scrollbar};
use cosmic::iced::widget::scrollable;
use cosmic::iced::{Alignment, ContentFit, Length, Size, border};
use cosmic::widget::{self, button, column, container, icon, row, text};
use cosmic::{Apply, Element, theme};
use swissecho_core::search::fold;
use swissecho_core::station::initials;
use swissecho_core::{Catalog, Filter, Region, Station, search};
use swissecho_engine::{Command, Phase, Snapshot};

use crate::logos::Logos;
use crate::texts::Texts;

/// Schmalste Kachel und schmalste Zeile; daraus ergibt sich die Zahl der Spalten.
const TILE: f32 = 120.0;
const LINE: f32 = 280.0;
/// Platz für zwei Zeilen Name unter dem Logo.
const LABEL: f32 = 56.0;
const HEIGHT: f32 = 72.0;
const LOGO: f32 = 48.0;
/// Die Zahl der Sender über der Liste.
const COUNT: f32 = 28.0;
/// Darunter bricht auch libcosmic um: Für den Regler bleibt kein Platz mehr.
const NARROW: f32 = 648.0;
/// Ab hier steht der Player dauernd neben der Liste.
const WIDE: f32 = 1100.0;
const PANEL: f32 = 340.0;
/// Grösser werden die Logos unscharf.
const ART: f32 = 240.0;

/// Eigene Zeichen, weil COSMIC unter Windows für diese beiden keine mitbringt.
const AS_LIST: &[u8] = include_bytes!("../icons/liste.svg");
const AS_TILES: &[u8] = include_bytes!("../icons/kacheln.svg");

const REGIONS: [(Region, &str); 4] =
    [(Region::De, "Deutsch"), (Region::Fr, "Français"), (Region::It, "Italiano"), (Region::Rm, "Rumantsch")];

const CATALOG: &[u8] = include_bytes!("../../../android/app/src/main/assets/catalog.json");

pub fn stations() -> Vec<Station> {
    // Der Katalog steckt im Programm; dass er lesbar ist, belegt ein Test.
    serde_json::from_slice::<Catalog>(CATALOG).expect("mitgelieferter Katalog").stations
}

#[derive(Clone, Debug)]
pub enum Message {
    Search(String),
    /// Eine Auswahl aus einem Filter; die erste Zeile heisst «Alle».
    Pick(Kind, usize),
    Reset,
    /// Zwischen Kacheln und Liste wechseln.
    Look,
    Scroll(f32),
    /// Den grossen Player zeigen oder schliessen.
    Player(bool),
    Send(Command),
}

#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Genre,
    Region,
    Canton,
}

/// Was ein Filter anbietet, mit «Alle» zuoberst.
struct Choice {
    values: Vec<String>,
    labels: Vec<String>,
}

impl Choice {
    fn new(all: &str, mut options: Vec<(String, String)>) -> Self {
        options.sort_by_key(|(_, label)| fold(label));
        options.dedup();
        options.insert(0, (String::new(), all.into()));
        let (values, labels) = options.into_iter().unzip();
        Choice { values, labels }
    }
}

pub struct Page {
    texts: &'static Texts,
    stations: Vec<Station>,
    hits: Vec<Station>,
    filter: Filter,
    genres: Choice,
    regions: Choice,
    cantons: Choice,
    tiles: bool,
    scroll: f32,
    /// Steigt mit jeder neuen Liste, damit sie wieder oben beginnt.
    turn: u64,
    /// Ob der grosse Player offen ist; im breiten Fenster steht er immer da.
    open: bool,
    volume: f32,
    logos: Logos,
    pub now: Snapshot,
}

impl Page {
    pub fn new(texts: &'static Texts) -> Self {
        let stations = stations();
        let genres = stations.iter().flat_map(|s| &s.genres).map(|g| (g.clone(), texts.genre_name(g).into())).collect();
        let cantons = stations.iter().filter(|s| !s.canton.is_empty()).map(|s| (s.canton.clone(), s.canton.clone())).collect();
        let regions = REGIONS.map(|(_, name)| (name.into(), name.into())).into();
        let mut page = Page {
            texts,
            stations,
            hits: Vec::new(),
            filter: Filter::default(),
            genres: Choice::new(texts.all, genres),
            regions: Choice::new(texts.all, regions),
            cantons: Choice::new(texts.all, cantons),
            tiles: true,
            scroll: 0.0,
            turn: 0,
            open: false,
            volume: 1.0,
            logos: Logos::default(),
            now: Snapshot::default(),
        };
        page.find();
        page
    }

    fn find(&mut self) {
        self.hits = search(&self.stations, &self.filter).into_iter().cloned().collect();
        self.top();
    }

    fn top(&mut self) {
        self.scroll = 0.0;
        self.turn += 1;
    }

    fn pick(&mut self, kind: Kind, at: usize) {
        let some = |choice: &Choice| (at > 0).then(|| choice.values[at].clone());
        match kind {
            Kind::Genre => {
                self.filter.genre = some(&self.genres);
                // Wie auf Android: Wer ein Genre wählt, will es ganz sehen.
                if at > 0 {
                    self.filter.query.clear();
                }
            }
            Kind::Region => {
                let name = some(&self.regions);
                self.filter.region = REGIONS.iter().find(|(_, n)| Some(*n) == name.as_deref()).map(|(region, _)| *region);
            }
            Kind::Canton => self.filter.canton = some(&self.cantons),
        }
        self.find();
    }

    /// Liefert den Auftrag an die Wiedergabe, falls es einen gibt.
    pub fn update(&mut self, message: Message) -> Option<Command> {
        match message {
            Message::Search(query) => {
                self.filter.query = query;
                self.find();
            }
            Message::Pick(kind, at) => self.pick(kind, at),
            Message::Reset => {
                self.filter = Filter::default();
                self.find();
            }
            Message::Look => {
                self.tiles = !self.tiles;
                self.top();
            }
            Message::Scroll(at) => self.scroll = at,
            Message::Player(open) => self.open = open,
            Message::Send(command) => {
                if let Command::Volume(level) = command {
                    self.volume = level;
                }
                return Some(command);
            }
        }
        None
    }

    pub fn search_field() -> widget::Id {
        widget::Id::new("suche")
    }

    pub fn view(&self) -> Element<'_, Message> {
        widget::responsive(|size| {
            let mut field = widget::search_input(self.texts.search, &self.filter.query).id(Self::search_field()).on_input(Message::Search);
            if !self.filter.query.is_empty() {
                field = field.on_clear(Message::Search(String::new()));
            }
            self.arrange(size, field.into())
        })
        .into()
    }

    /// Nur die Breite des Fensters entscheidet, was nebeneinander Platz hat.
    fn arrange<'a>(&'a self, size: Size, field: Element<'a, Message>) -> Element<'a, Message> {
        if size.width >= WIDE {
            let panel = container(self.player(size.height)).width(PANEL).height(Length::Fill).class(theme::Container::Primary);
            return row::with_capacity(2).push(container(self.discover(field)).width(Length::Fill)).push(panel).into();
        }
        if self.open && self.now.station.is_some() {
            return self.player(size.height);
        }
        column::with_capacity(2)
            .push(container(self.discover(field)).height(Length::Fill))
            .push_maybe(self.now.station.as_ref().map(|station| self.bar(station)))
            .into()
    }

    fn discover<'a>(&'a self, field: Element<'a, Message>) -> Element<'a, Message> {
        let space = theme::spacing();
        let list = if self.hits.is_empty() {
            column::with_capacity(2)
                .push(text::body(self.texts.none).center())
                .push(button::standard(self.texts.reset).on_press(Message::Reset))
                .spacing(space.space_s)
                .align_x(Alignment::Center)
                .apply(container)
                .padding(space.space_s)
                .center(Length::Fill)
                .into()
        } else {
            widget::responsive(|size| self.list(size.width, size.height)).apply(Element::from)
        };
        column::with_capacity(3)
            .push(container(field).padding([space.space_xxs, space.space_s]))
            .push(container(self.filters()).padding([0, space.space_s]))
            .push(container(list).height(Length::Fill))
            .into()
    }

    fn filters(&self) -> Element<'_, Message> {
        let space = theme::spacing();
        let t = self.texts;
        let region = self.filter.region.and_then(|region| REGIONS.iter().find(|(r, _)| *r == region)).map(|(_, name)| *name);
        let (symbol, label) = if self.tiles { (AS_LIST, t.list) } else { (AS_TILES, t.tiles) };
        let look = button::icon(icon::from_svg_bytes(symbol).symbolic(true)).name(label).on_press(Message::Look);
        let choices = row::with_capacity(3)
            .push(choose(Kind::Genre, t.genre, &self.genres, self.filter.genre.as_deref()))
            .push(choose(Kind::Region, t.region, &self.regions, region))
            .push(choose(Kind::Canton, t.canton, &self.cantons, self.filter.canton.as_deref()))
            .spacing(space.space_xxs);
        // Im schmalen Fenster lassen sich die Filter schieben, statt lange Namen umzubrechen.
        row::with_capacity(2)
            .push(scrollable(choices).direction(Direction::Horizontal(Scrollbar::hidden())).width(Length::Fill))
            .push(look)
            .spacing(space.space_xxs)
            .align_y(Alignment::Center)
            .into()
    }

    /// Baut nur die sichtbaren Zeilen: Bei 500 Sendern wäre sonst jedes Bild ein Kraftakt.
    fn list(&self, width: f32, height: f32) -> Element<'_, Message> {
        let space = theme::spacing();
        let gap = f32::from(space.space_xxs);
        let side = f32::from(space.space_s);
        let inner = width - 2.0 * side;
        let least = if self.tiles { TILE } else { LINE };
        let columns = (((inner + gap) / (least + gap)) as usize).max(1);
        let tile = (inner - (columns - 1) as f32 * gap) / columns as f32;
        let line = gap + if self.tiles { tile + LABEL } else { HEIGHT };
        let rows = self.hits.len().div_ceil(columns);
        let first = (((self.scroll - COUNT) / line) as usize).saturating_sub(1).min(rows.saturating_sub(1));
        let last = (first + (height / line) as usize + 4).min(rows);
        let count = text::caption(format!("{} {}", self.hits.len(), self.texts.stations)).apply(container).center_y(COUNT);
        let mut lines = column::with_capacity(last - first + 3).push(count).push(widget::space::vertical().height(first as f32 * line));
        for stations in self.hits[first * columns..].chunks(columns).take(last - first) {
            let mut one = row::with_capacity(columns).spacing(gap);
            for station in stations {
                one = one.push(if self.tiles { self.tile(station, tile) } else { self.line(station) });
            }
            // Die letzte Zeile bleibt im Raster, statt sich in die Breite zu ziehen.
            for _ in stations.len()..columns {
                one = one.push(widget::space::horizontal());
            }
            lines = lines.push(container(one).height(line));
        }
        lines = lines.push(widget::space::vertical().height((rows - last) as f32 * line));
        widget::scrollable(container(lines).padding([0.0, side]))
            .id(widget::Id::new(format!("liste-{}", self.turn)))
            .on_scroll(|view| Message::Scroll(view.absolute_offset().y))
            .height(Length::Fill)
            .into()
    }

    /// Das Logo trägt, der Name steht darunter.
    fn tile<'a>(&'a self, station: &'a Station, width: f32) -> Element<'a, Message> {
        let inset = f32::from(theme::spacing().space_xxs);
        // Der Zusatz in Klammern hat hier keinen Platz.
        let short = station.name.split(" (").next().filter(|name| !name.is_empty()).unwrap_or(&station.name);
        let name = text::body(short).center().width(Length::Fill).ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(2)));
        let content = column::with_capacity(2).push(self.logo(station, width - 2.0 * inset)).push(name).spacing(inset);
        self.choice(station, content.into()).padding(inset).height(width + LABEL).into()
    }

    fn line<'a>(&'a self, station: &'a Station) -> Element<'a, Message> {
        let names = column::with_capacity(2).push(single(text::heading(&station.name))).push(single(text::caption(self.about(station))));
        let content = row::with_capacity(2)
            .push(self.logo(station, LOGO))
            .push(names.width(Length::Fill))
            .spacing(theme::spacing().space_xs)
            .align_y(Alignment::Center)
            .apply(container)
            .center_y(Length::Fill);
        self.choice(station, content.into()).padding(theme::spacing().space_xxs).height(HEIGHT).into()
    }

    fn choice<'a>(&'a self, station: &'a Station, content: Element<'a, Message>) -> button::Button<'a, Message> {
        let playing = self.now.phase != Phase::Idle && self.now.station.as_ref().is_some_and(|s| s.id == station.id);
        button::custom(content)
            .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s))
            .selected(playing)
            .name(&station.name)
            .width(Length::Fill)
            .on_press(Message::Send(Command::Play(Box::new(station.clone()))))
    }

    /// Region, Kanton und Genre in einer Zeile.
    fn about(&self, station: &Station) -> String {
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

    /// Jeder Sender hat ein Logo: das eigene oder sein Kürzel.
    fn logo(&self, station: &Station, side: f32) -> Element<'_, Message> {
        let radius = theme::active().cosmic().corner_radii.radius_s;
        match self.logos.get(station) {
            Some(logo) => {
                // Mit Grund braucht das Zeichen etwas Luft ringsum.
                let size = if logo.ground.is_some() { side * 0.84 } else { side };
                let picture = widget::image(logo.picture).content_fit(ContentFit::Contain).border_radius(radius).width(size).height(size);
                let plate = container::Style { background: logo.ground.map(Into::into), border: border::rounded(radius), ..Default::default() };
                container(picture).center(side).class(theme::Container::custom(move |_| plate)).into()
            }
            None => {
                let sign = initials(&station.name);
                let sign = if side > LOGO { text::title2(sign) } else { text::heading(sign) };
                sign.apply(container).center(side).class(theme::Container::Card).into()
            }
        }
    }

    /// Was gerade läuft oder warum nichts läuft.
    fn state(&self) -> &str {
        let t = self.texts;
        match self.now.phase {
            Phase::Idle => " ",
            Phase::Connecting => t.connecting,
            Phase::Reconnecting => t.retrying,
            Phase::Mute => t.mute,
            Phase::Playing if self.now.title.is_empty() => t.live,
            Phase::Playing => &self.now.title,
        }
    }

    fn main_button(&self, station: &Station) -> button::IconButton<'_, Message> {
        let (symbol, label, command) = if self.now.phase == Phase::Idle {
            ("media-playback-start-symbolic", self.texts.play, Command::Play(Box::new(station.clone())))
        } else {
            ("media-playback-stop-symbolic", self.texts.stop, Command::Stop)
        };
        button::icon(icon::from_name(symbol)).class(theme::Button::Suggested).name(label).on_press(Message::Send(command))
    }

    fn volume(&self) -> Element<'_, Message> {
        let level = |level| Message::Send(Command::Volume(level));
        row::with_capacity(2)
            .push(icon::from_name("audio-volume-high-symbolic").size(16))
            .push(widget::slider(0.0..=1.0, self.volume, level).step(0.01_f32).name(self.texts.volume).width(160))
            .spacing(theme::spacing().space_xxs)
            .align_y(Alignment::Center)
            .into()
    }

    /// Leiste unten; ein Klick darauf öffnet den grossen Player.
    fn bar<'a>(&'a self, station: &'a Station) -> Element<'a, Message> {
        let space = theme::spacing();
        let bar = widget::responsive(move |size| {
            let names = column::with_capacity(2).push(single(text::heading(&station.name))).push(single(text::body(self.state())));
            let open = row::with_capacity(2)
                .push(self.logo(station, LOGO))
                .push(names.width(Length::Fill))
                .spacing(space.space_s)
                .align_y(Alignment::Center);
            let open = button::custom(open)
                .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s))
                .name(&station.name)
                .padding(0)
                .width(Length::Fill)
                .on_press(Message::Player(true));
            row::with_capacity(3)
                .push(open)
                .push_maybe((size.width >= NARROW).then(|| self.volume()))
                .push(self.main_button(station).medium())
                .spacing(space.space_s)
                .align_y(Alignment::Center)
                .apply(container)
                .center_y(Length::Fill)
                .into()
        });
        container(bar).padding([0, space.space_s]).height(HEIGHT).class(theme::Container::Primary).into()
    }

    /// Der grosse Player. Wird es niedrig, weicht zuerst das Bild, nie die Knöpfe.
    fn player(&self, height: f32) -> Element<'_, Message> {
        let space = theme::spacing();
        let Some(station) = &self.now.station else {
            return text::body(self.texts.pick).center().apply(container).center(Length::Fill).into();
        };
        let art = (height - 280.0).min(ART);
        let content = column::with_capacity(5)
            .push_maybe((art >= LOGO).then(|| self.logo(station, art)))
            .push(text::title3(&station.name).center().ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(2))))
            .push(text::body(self.state()).center().ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(2))))
            .push(self.main_button(station).large())
            .push(self.volume())
            .spacing(space.space_s)
            .align_x(Alignment::Center)
            .max_width(ART * 1.6)
            .apply(container)
            .padding(space.space_s)
            .center(Length::Fill);
        // Im breiten Fenster gibt es nichts zu schliessen.
        let close = self.open.then(|| {
            button::icon(icon::from_name("go-down-symbolic")).name(self.texts.close).on_press(Message::Player(false)).apply(container).padding(space.space_xxs)
        });
        column::with_capacity(2).push_maybe(close).push(content).into()
    }
}

/// Ein Filter: zeigt die Auswahl oder, solange nichts gewählt ist, wonach er filtert.
fn choose<'a>(kind: Kind, title: &'static str, options: &'a Choice, value: Option<&str>) -> Element<'a, Message> {
    let selected = value.and_then(|value| options.values.iter().position(|v| v == value));
    widget::dropdown(&options.labels[..], selected, move |at| Message::Pick(kind, at)).placeholder(title).into()
}

/// Lange Namen enden mit «…», statt die Zeile zu sprengen.
fn single(line: widget::Text<'_, cosmic::Theme>) -> widget::Text<'_, cosmic::Theme> {
    line.ellipsize(Ellipsize::End(EllipsizeHeightLimit::Lines(1)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::texts;
    use cosmic::iced::Settings;
    use iced_test::simulator::Simulator;

    const DESK: Size = Size::new(1000.0, 700.0);

    type Ui<'a> = Simulator<'a, Message, cosmic::Theme, cosmic::Renderer>;

    fn draw(content: Element<'_, Message>, size: Size) -> Ui<'_> {
        Simulator::with_size(Settings { default_font: cosmic::font::default(), ..Default::default() }, size, content)
    }

    /// Ohne das Suchfeld: Das von libcosmic verträgt die Suche des Test-Werkzeugs nach Texten noch nicht.
    fn see(page: &Page, size: Size) -> Ui<'_> {
        draw(page.arrange(size, widget::space::horizontal().into()), size)
    }

    fn playing(page: &mut Page, title: &str) {
        page.now = Snapshot { phase: Phase::Playing, station: page.hits.first().cloned(), title: title.into() };
    }

    #[test]
    fn a_click_on_a_station_plays_it() {
        let page = Page::new(texts::choose("de"));
        let first = page.hits[0].clone();
        let mut ui = see(&page, DESK);
        assert!(ui.find(page.texts.pick).is_err());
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
    fn filters_narrow_the_list_and_can_be_dropped() {
        let mut page = Page::new(texts::choose("fr"));
        let all = page.hits.len();
        let rumantsch = page.regions.labels.iter().position(|l| l == "Rumantsch").unwrap();
        page.update(Message::Pick(Kind::Region, rumantsch));
        assert!(!page.hits.is_empty() && page.hits.iter().all(|s| s.region == Region::Rm));
        page.update(Message::Pick(Kind::Region, 0));
        assert_eq!(all, page.hits.len());
        // Gefiltert wird nach dem Namen im Katalog, gezeigt wird der übersetzte.
        page.update(Message::Search("srf".into()));
        let classical = page.genres.labels.iter().position(|l| l == "Classique").unwrap();
        page.update(Message::Pick(Kind::Genre, classical));
        assert!(!page.hits.is_empty() && page.hits.iter().all(|s| s.genres.iter().any(|g| g == "Klassik")));
        assert!(page.filter.query.is_empty());
        page.update(Message::Search("gibtesnicht".into()));
        let mut ui = see(&page, DESK);
        ui.click(page.texts.reset).unwrap();
        assert!(matches!(&ui.into_messages().collect::<Vec<_>>()[..], [Message::Reset]));
        page.update(Message::Reset);
        assert_eq!(all, page.hits.len());
    }

    #[test]
    fn every_station_is_reachable_by_scrolling() {
        for tiles in [true, false] {
            let mut page = Page::new(texts::choose("de"));
            page.tiles = tiles;
            let last = page.hits.last().unwrap().name.clone();
            assert!(see(&page, DESK).find(last.as_str()).is_err());
            page.update(Message::Scroll(1_000_000.0));
            assert!(see(&page, DESK).find(last.as_str()).is_ok());
        }
    }

    #[test]
    fn the_player_opens_from_the_bar_and_stands_beside_the_list_when_wide() {
        let mut page = Page::new(texts::choose("de"));
        playing(&mut page, "Bälpmoos");
        let mut ui = see(&page, DESK);
        ui.click("Bälpmoos").unwrap();
        assert!(matches!(&ui.into_messages().collect::<Vec<_>>()[..], [Message::Player(true)]));
        page.update(Message::Player(true));
        let other = page.hits[1].name.clone();
        assert!(see(&page, DESK).find(other.as_str()).is_err());
        assert!(see(&page, Size::new(1200.0, 700.0)).find(other.as_str()).is_ok());
        page.now = Snapshot::default();
        assert!(see(&page, Size::new(1200.0, 700.0)).find(page.texts.pick).is_ok());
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
        let to = &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/bilder");
        let draw_one = &|look: &str, mode: &str, width: f32, height: f32| {
            let mut page = Page::new(texts::choose("de"));
            page.tiles = look != "liste";
            page.open = look == "player";
            if mode == "hell" {
                page.filter.genre = Some("Volksmusik & Schlager".into());
                page.hits.sort_by_key(|s| std::cmp::Reverse(s.name.len()));
            }
            playing(&mut page, "Ein ausgesprochen langer Titel, der auf keinem Bildschirm ganz Platz findet - Interpret");
            let theme = if mode == "hell" { cosmic::Theme::light() } else { cosmic::Theme::dark() };
            let picture = draw(page.view(), Size::new(width, height)).snapshot(&theme).unwrap();
            assert!(picture.matches_image(to.join(format!("{look}-{mode}-{width}"))).unwrap());
        };
        std::thread::scope(|scope| {
            for look in ["kacheln", "liste", "player"] {
                for mode in ["hell", "dunkel"] {
                    scope.spawn(move || {
                        for (width, height) in [(360.0, 640.0), (700.0, 600.0), (1200.0, 760.0)] {
                            draw_one(look, mode, width, height);
                        }
                    });
                }
            }
        });
    }
}
