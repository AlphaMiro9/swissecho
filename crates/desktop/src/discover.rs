//! Alle Sender mit Suche und Filtern.
use cosmic::iced::{Alignment, Length};
use cosmic::widget::{self, button, column, container, row, text};
use cosmic::{Apply, theme};
use swissecho_core::Station;

use crate::state::{Choice, Kind, Message, REGIONS, Row, State};
use crate::texts::fill;
use crate::view::{Element, LOGO, icons, sign, single, strip};

/// Schmalste Kachel und schmalste Zeile; daraus ergibt sich die Zahl der Spalten.
const TILE: f32 = 120.0;
const LINE: f32 = 280.0;
/// Platz für zwei Zeilen Name unter dem Logo.
const LABEL: f32 = 56.0;
const HEIGHT: f32 = 72.0;
/// Die Zahl der Sender über der Liste.
const COUNT: f32 = 28.0;

impl State {
    pub fn discover<'a>(&'a self, field: Element<'a>) -> Element<'a> {
        let space = theme::spacing();
        let list = if self.hits.is_empty() {
            column::with_capacity(2)
                .push(text::body(self.texts.search_empty).center())
                .push(button::standard(self.texts.search_reset).on_press(Message::Reset))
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

    fn filters(&self) -> Element<'_> {
        let space = theme::spacing();
        let t = self.texts;
        let region = self.filter.region.and_then(|region| REGIONS.iter().find(|(r, _)| *r == region)).map(|(_, name)| *name);
        let (symbol, label) = if self.settings().tiles { (icons::LIST, t.list_show) } else { (icons::TILES, t.tiles_show) };
        let look = button::icon(sign(symbol)).name(label).on_press(Message::Look);
        let choices = row::with_capacity(3)
            .push(choose(Kind::Genre, t.genre, &self.genres, self.filter.genre.as_deref()))
            .push(choose(Kind::Region, t.region_short, &self.regions, region))
            .push(choose(Kind::Canton, t.canton, &self.cantons, self.filter.canton.as_deref()))
            .spacing(space.space_xxs);
        // Im schmalen Fenster lassen sich die Filter schieben, statt lange Namen umzubrechen.
        row::with_capacity(2).push(strip(choices)).push(look).spacing(space.space_xxs).align_y(Alignment::Center).into()
    }

    /// Baut nur die sichtbaren Zeilen: Bei 500 Sendern wäre sonst jedes Bild ein Kraftakt.
    fn list(&self, width: f32, height: f32) -> Element<'_> {
        let space = theme::spacing();
        let tiles = self.settings().tiles;
        let gap = f32::from(space.space_xxs);
        let side = f32::from(space.space_s);
        let inner = width - 2.0 * side;
        let least = if tiles { TILE } else { LINE };
        let columns = (((inner + gap) / (least + gap)) as usize).max(1);
        let tile = (inner - (columns - 1) as f32 * gap) / columns as f32;
        let line = gap + if tiles { tile + LABEL } else { HEIGHT };
        let rows = self.hits.len().div_ceil(columns);
        let first = (((self.scroll - COUNT) / line) as usize).saturating_sub(1).min(rows.saturating_sub(1));
        let last = (first + (height / line) as usize + 4).min(rows);
        let count = text::caption(fill(self.texts.stations, &[&self.hits.len().to_string()])).apply(container).center_y(COUNT);
        let mut lines = column::with_capacity(last - first + 3).push(count).push(widget::space::vertical().height(first as f32 * line));
        for stations in self.hits[first * columns..].chunks(columns).take(last - first) {
            let mut one = row::with_capacity(columns).spacing(gap);
            for station in stations {
                one = one.push(if tiles { self.tile(station, Row::Other, tile, LABEL) } else { self.line(station, tile) });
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

    fn line<'a>(&self, station: &'a Station, width: f32) -> Element<'a> {
        let names = column::with_capacity(2).push(single(text::heading(&station.name))).push(single(text::caption(self.about(station))));
        let content = row::with_capacity(2)
            .push(self.logo(station, LOGO))
            .push(names.width(Length::Fill))
            .spacing(theme::spacing().space_xs)
            .align_y(Alignment::Center)
            .apply(container)
            .center_y(Length::Fill);
        self.choice(station, Row::Other, content, |b| b.padding(theme::spacing().space_xxs).width(width).height(HEIGHT))
    }
}

/// Ein Filter: zeigt die Auswahl oder, solange nichts gewählt ist, wonach er filtert.
fn choose<'a>(kind: Kind, title: &'static str, options: &'a Choice, value: Option<&str>) -> Element<'a> {
    let selected = value.and_then(|value| options.values.iter().position(|v| v == value));
    widget::dropdown(&options.labels[..], selected, move |at| Message::Pick(kind, at)).placeholder(title).into()
}
