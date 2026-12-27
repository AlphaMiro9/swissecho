//! Die Startseite: wenige gute Reihen, das Persönliche zuerst.
use cosmic::iced::{Alignment, Length};
use cosmic::widget::{button, column, container, flex_row, row, text};
use cosmic::{Apply, theme};
use swissecho_core::Station;
use swissecho_core::programme::Airing;

use crate::state::{Message, Row, Sheet, State, Tab};
use crate::view::{Element, icons, heading, page, sign, single, strip, two};

impl State {
    pub fn home(&self) -> Element<'_> {
        let t = self.texts;
        let favorites = self.favorites();
        let recent = self.all_of(&self.library.recent);
        let aired = self.on_air();
        let mut list = column::with_capacity(17)
            .push(self.greeting())
            .push_maybe(self.upgrade_card().map(|card| card.apply(container).padding([theme::spacing().space_s, theme::spacing().space_s, 0, theme::spacing().space_s])))
            .push_maybe(self.podcasts_first().then(|| self.news()))
            .push(heading(t.for_you))
            .push(self.cards(self.all_of(&self.suggested), Row::Suggested, false))
            .push(heading(t.popular))
            .push(self.cards(self.popular(), Row::Other, true));
        if !self.podcasts_first() {
            list = list.push(self.news());
        }
        if !aired.is_empty() {
            list = list.push(heading(t.on_air)).push(self.airings(aired));
        }
        list = list.push(self.nearby());
        if !favorites.is_empty() {
            list = list.push(heading(t.favorites)).push(self.cards(favorites, Row::Favorites, false));
        }
        if !recent.is_empty() {
            list = list.push(heading(t.recent)).push(self.cards(recent, Row::Recent, false));
        }
        page(list.push(heading(t.genre)).push(self.genre_cards()))
    }

    fn greeting(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let hello = match self.clock.hour {
            5..=11 => t.good_morning,
            12..=17 => t.good_day,
            _ => t.good_evening,
        };
        // Gestellt leuchtet der Wecker; die Zeit nennt auch die Sprachausgabe.
        let on = self.settings().alarm;
        let alarm = if on { format!("{} {}", t.alarm, self.alarm_time()) } else { t.alarm.to_owned() };
        row::with_capacity(4)
            .push(single(text::title3(hello)).width(Length::Fill))
            .push(button::icon(sign(icons::ALARM)).selected(on).name(alarm.clone()).tooltip(alarm).on_press(Message::Go(Tab::Settings)))
            .push(button::icon(sign(icons::SHUFFLE)).name(t.surprise).tooltip(t.surprise).on_press(Message::Surprise))
            .push(button::icon(sign(icons::SETTINGS)).name(t.settings).tooltip(t.settings).on_press(Message::Go(Tab::Settings)))
            .spacing(space.space_xxs)
            .align_y(Alignment::Center)
            .apply(container)
            .padding([space.space_s, space.space_s, 0, space.space_s])
            .into()
    }

    fn airings<'a>(&self, aired: Vec<(&'a Station, &'a Airing)>) -> Element<'a> {
        let space = theme::spacing();
        let mut list = row::with_capacity(aired.len()).spacing(space.space_xxs).padding([0, space.space_s]);
        for (station, show) in aired {
            let names = column::with_capacity(2).push(two(text::heading(&show.title))).push(single(text::caption(&station.name)));
            let content = row::with_capacity(2)
                .push(self.logo(station, 56.0))
                .push(names.width(Length::Fill))
                .spacing(space.space_xs)
                .align_y(Alignment::Center);
            let card = self.choice(station, Row::Other, content, |b| b.padding(space.space_xxs).width(270));
            list = list.push(container(card).class(theme::Container::Card));
        }
        strip(list)
    }

    /// Angefangene und neue Folgen.
    fn news(&self) -> Element<'_> {
        let items = self.fresh();
        if items.is_empty() {
            return column::with_capacity(0).into();
        }
        column::with_capacity(2).push(heading(self.texts.your_podcasts)).push(self.episode_cards(items)).into()
    }

    /// Einen Standort kennt der Computer nicht zuverlässig; der Kanton genügt.
    fn nearby(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let canton = &self.settings().canton;
        let label = if canton.is_empty() { t.near_canton } else { canton.as_str() };
        let choose = button::text(label).leading_icon(sign(icons::PLACE)).on_press(Message::Open(Sheet::Place));
        let head = row::with_capacity(2)
            .push(container(heading(t.near)).width(Length::Fill))
            .push(container(choose).padding([space.space_xxs, space.space_s, 0, 0]))
            .align_y(Alignment::Center);
        let stations = self.near();
        column::with_capacity(2).push(head).push_maybe((!stations.is_empty()).then(|| self.cards(stations, Row::Other, false))).into()
    }

    fn genre_cards(&self) -> Element<'_> {
        let space = theme::spacing();
        let cards = self.top_genres().into_iter().map(|genre| {
            let name = two(text::heading(self.texts.genre_name(genre)).center());
            button::custom(name.apply(container).center(Length::Fill))
                .class(theme::Button::Standard)
                .name(self.texts.genre_name(genre))
                .width(150)
                .height(56)
                .on_press(Message::Genre(genre.into()))
                .into()
        });
        flex_row(cards.collect()).spacing(space.space_xxs).padding([0, space.space_s]).into()
    }
}
