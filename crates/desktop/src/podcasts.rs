//! Podcasts: Übersicht, Themen, Suche, ein Podcast mit seinen Folgen und der Posteingang.
use std::borrow::Cow;

use cosmic::iced::widget::{sensor, stack};
use cosmic::iced::{Alignment, ContentFit, Length};
use cosmic::widget::{self, button, column, container, flex_row, mouse_area, progress_bar, row, text};
use cosmic::{Apply, theme};
use swissecho_core::library::Show;
use swissecho_core::notes::preview;
use swissecho_core::podcasts::Topic;
use swissecho_core::station::initials;

use crate::sheets::{chip, local};
use crate::finger::hold;
use crate::shows::{Item, Load, Place, Pod};
use crate::state::{Message, Sheet, State};
use crate::texts::fill;
use crate::view::{Element, LOGO, badge, glyph, heading, icons, sign, single, strip, two};

/// Breite eines Podcasts in den Reihen und auf der Bühne.
const COVER: f32 = 132.0;
const STAGE: f32 = 176.0;
/// Zwei Zeilen Name unter dem Bild.
const LABEL: f32 = 52.0;
const EPISODE: f32 = 280.0;
/// So viel steht in einer Reihe; der Rest hinter «Alle zeigen».
const ROW: usize = 15;
/// So weit vor dem Rand werden Reihen und Bilder schon geholt.
const AHEAD: f32 = 300.0;

fn pod(message: Pod) -> Message {
    Message::Pod(message)
}

impl State {
    pub fn show_field() -> widget::Id {
        widget::Id::new("podcastsuche")
    }

    /// Jede Seite hat ihre eigene Stelle, sonst begänne eine neue mitten im Text.
    pub fn place_id(&self) -> widget::Id {
        let name = match self.shows.path.last() {
            None => "uebersicht",
            Some(Place::Topic(topic)) => &format!("{topic:?}"),
            Some(Place::Search) => "suche",
            Some(Place::Show(show)) => &show.id,
            Some(Place::Inbox) => "posteingang",
        };
        widget::Id::new(format!("podcasts-{}-{name}", self.shows.path.len()))
    }

    pub fn podcasts<'a>(&'a self, field: Element<'a>) -> Element<'a> {
        let content = match self.shows.path.last() {
            None => self.overview(),
            Some(Place::Topic(topic)) => self.topic_page(*topic),
            Some(Place::Search) => return column::with_capacity(2).push(self.top_line(self.texts.podcasts_search)).push(container(field).padding([0, theme::spacing().space_s])).push(self.rolled(self.search_page())).into(),
            Some(Place::Show(show)) => self.show_page(show),
            Some(Place::Inbox) => self.inbox_page(),
        };
        self.rolled(content)
    }

    fn rolled<'a>(&self, content: Element<'a>) -> Element<'a> {
        widget::scrollable(container(content).padding([0, theme::spacing().space_xs, theme::spacing().space_m, 0]).width(Length::Fill))
            .id(self.place_id())
            .on_scroll(|view| pod(Pod::Scroll(view.absolute_offset().y)))
            .height(Length::Fill)
            .into()
    }

    fn top_line<'a>(&self, title: impl Into<Cow<'a, str>> + 'a) -> Element<'a> {
        let space = theme::spacing();
        row::with_capacity(2)
            .push(button::icon(sign(icons::ARROW_BACK)).name(self.texts.back).on_press(pod(Pod::Back)))
            .push(single(text::title3(title)).width(Length::Fill))
            .spacing(space.space_xxs)
            .align_y(Alignment::Center)
            .apply(container)
            .padding(space.space_xxs)
            .into()
    }

    pub fn topic_name(&self, topic: Topic) -> &'static str {
        let t = self.texts;
        match topic {
            Topic::Top => t.topic_top,
            Topic::News => t.topic_news,
            Topic::Sport => t.topic_sport,
            Topic::Comedy => t.topic_comedy,
            Topic::Crime => t.topic_crime,
            Topic::Society => t.topic_society,
            Topic::Science => t.topic_science,
            Topic::History => t.topic_history,
            Topic::Business => t.topic_business,
            Topic::Bitcoin => "Bitcoin",
            Topic::Independent => t.topic_independent,
            Topic::Health => t.topic_health,
            Topic::Music => t.topic_music,
            Topic::Kids => t.topic_kids,
            Topic::Tech => t.topic_tech,
        }
    }

    /// Das Bild oder, bis es da ist, das Kürzel. Geholt wird es erst, wenn es gleich zu sehen ist.
    pub fn picture<'a>(&self, url: &str, title: &str, side: f32) -> Element<'a> {
        let radii = theme::active().cosmic().corner_radii;
        self.cut(url, title, side, if side > LOGO { radii.radius_m } else { radii.radius_s })
    }

    pub fn round_picture<'a>(&self, url: &str, title: &str, side: f32) -> Element<'a> {
        self.cut(url, title, side, [side / 2.0; 4])
    }

    fn cut<'a>(&self, url: &str, title: &str, side: f32, radius: [f32; 4]) -> Element<'a> {
        let known = self.shows.pictures.get(url);
        if let Some(Some(picture)) = known {
            return widget::image(picture.clone()).content_fit(ContentFit::Cover).border_radius(radius).width(side).height(side).into();
        }
        let plate = badge(initials(title), side, radius);
        if known.is_some() || url.is_empty() {
            return plate;
        }
        let url = url.to_owned();
        let wish = url.clone();
        sensor(plate).key(url).anticipate(AHEAD).on_show(move |_| pod(Pod::Look(wish.clone()))).into()
    }

    /// «Lädt» oder was nicht ging, mit dem Weg heraus.
    fn waiting<'a, T>(&self, load: Option<&Load<T>>) -> Element<'a> {
        let t = self.texts;
        let space = theme::spacing();
        let content: Element = if matches!(load, Some(Load::Failed)) {
            let why = if self.free() { t.load_failed } else { t.blocked };
            column::with_capacity(2).push(text::body(why)).push(button::standard(t.retry).leading_icon(sign(icons::REFRESH)).on_press(pod(Pod::Retry))).spacing(space.space_xs).into()
        } else {
            text::body(t.connecting).into()
        };
        container(content).padding(space.space_s).into()
    }

    fn overview(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let head = row::with_capacity(2)
            .push(single(text::title2(t.podcasts_tab)).width(Length::Fill))
            .push(button::icon(sign(icons::SEARCH)).name(t.podcasts_search).tooltip(t.podcasts_search).on_press(pod(Pod::Open(Place::Search))))
            .align_y(Alignment::Center)
            .apply(container)
            .padding([space.space_s, space.space_s, 0, space.space_s]);
        let mut list = column::with_capacity(24).push(head);
        if !self.library.podcasts.is_empty() {
            list = list.push(self.inbox_card());
        }
        let top = self.shows.charts.get(&Topic::Top);
        list = list.push(self.titled(Topic::Top));
        list = match top.and_then(Load::ready) {
            Some(shows) => list.push(self.covers(shows.iter().take(10), STAGE, true)),
            None => list.push(self.needed(Topic::Top, STAGE)),
        };
        let begun: Vec<Item> = self.begun().take(10).collect();
        if !begun.is_empty() {
            list = list.push(heading(t.podcasts_continue)).push(self.episode_cards(begun));
        }
        if !self.library.downloads.is_empty() {
            list = list.push(heading(t.downloads)).push(self.episode_cards(self.library.downloads.iter().map(|d| Item::from(&d.entry)).collect()));
        }
        if !self.library.podcasts.is_empty() {
            list = list.push(heading(t.podcasts_mine)).push(self.covers(self.library.podcasts.iter(), COVER, false));
        }
        if !self.shows.suits.is_empty() {
            list = list.push(heading(t.suits_you)).push(self.covers(self.shows.suits.iter(), COVER, false));
        }
        // Ohne Netz sagt es die erste Reihe; vierzehn weitere Meldungen nützen niemandem.
        if top == Some(&Load::Failed) {
            return list.into();
        }
        for topic in Topic::ALL.into_iter().skip(1) {
            let row = match self.shows.charts.get(&topic).and_then(Load::ready) {
                Some(shows) => self.covers(shows.iter().take(ROW), COVER, false),
                None => self.needed(topic, COVER),
            };
            list = list.push(self.titled(topic)).push(row);
        }
        list.into()
    }

    /// Hält den Platz einer Reihe frei und holt sie, sobald sie in die Nähe kommt.
    fn needed(&self, topic: Topic, width: f32) -> Element<'_> {
        let load = self.shows.charts.get(&topic);
        let room = container(self.waiting(load)).height(width + LABEL).width(Length::Fill);
        if load.is_some() {
            return room.into();
        }
        sensor(room).anticipate(AHEAD).on_show(move |_| pod(Pod::Need(topic))).into()
    }

    fn titled(&self, topic: Topic) -> Element<'_> {
        let all = button::text(self.texts.show_all).on_press(pod(Pod::Open(Place::Topic(topic))));
        row::with_capacity(2)
            .push(container(heading(self.topic_name(topic))).width(Length::Fill))
            .push(container(all).padding([theme::spacing().space_xxs, theme::spacing().space_xs, 0, 0]))
            .align_y(Alignment::Center)
            .into()
    }

    fn inbox_card(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let count = self.unheard();
        let new = (count > 0).then(|| button::suggested(fill(t.inbox_new, &[&count.to_string()])).on_press(pod(Pod::Open(Place::Inbox))));
        let content = row::with_capacity(3)
            .push(glyph(icons::INBOX, 24))
            .push(single(text::heading(t.inbox)).width(Length::Fill))
            .push_maybe(new)
            .spacing(space.space_s)
            .align_y(Alignment::Center);
        let card = button::custom(content).class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s)).name(t.inbox).padding(space.space_s).width(Length::Fill).on_press(pod(Pod::Open(Place::Inbox)));
        container(container(card).class(theme::Container::Card)).padding([space.space_s, space.space_s, 0, space.space_s]).into()
    }

    /// Ein Klick öffnet den Podcast, ein Rechtsklick zeigt, was sonst noch geht.
    fn cover<'a>(&self, show: &Show, width: f32, rank: Option<usize>) -> Element<'a> {
        let inset = f32::from(theme::spacing().space_xxs);
        let picture = self.picture(&show.image, &show.title, width - 2.0 * inset);
        let picture = match rank {
            Some(rank) => stack![picture, container(crate::view::rank(rank)).padding(theme::spacing().space_xxxs)].into(),
            None => picture,
        };
        let content = column::with_capacity(2).push(picture).push(two(text::body(show.title.clone()).width(Length::Fill))).spacing(inset);
        let press = button::custom(content)
            .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_m))
            .name(show.title.clone())
            .padding(inset)
            .width(width)
            .height(width + LABEL)
            .on_press(pod(Pod::Open(Place::Show(show.clone()))));
        let more = Message::Open(Sheet::Show(show.clone()));
        hold(mouse_area(press).on_right_press(more.clone()), more)
    }

    fn covers<'a>(&self, shows: impl Iterator<Item = &'a Show>, width: f32, ranked: bool) -> Element<'a> {
        let space = theme::spacing();
        let cards = shows.enumerate().map(|(i, show)| self.cover(show, width, ranked.then_some(i + 1)));
        strip(row::with_children(cards.collect::<Vec<_>>()).spacing(space.space_xxxs).padding([0, space.space_xxs]))
    }

    fn wall<'a>(&self, shows: &[Show], ranked: bool) -> Element<'a> {
        let space = theme::spacing();
        let cards = shows.iter().enumerate().map(|(i, show)| self.cover(show, COVER, ranked.then_some(i + 1)));
        flex_row(cards.collect()).spacing(space.space_xxs).padding([0, space.space_xxs]).width(Length::Fill).into()
    }

    /// Angefangenes, Geladenes oder Neues nebeneinander.
    pub fn episode_cards<'a>(&self, items: Vec<Item>) -> Element<'a> {
        let space = theme::spacing();
        let cards = items.into_iter().map(|item| {
            let below = self.below(&item);
            let names = column::with_capacity(3)
                .push(two(text::heading(item.episode.title.clone())))
                .push(single(text::caption(item.show.title.clone())))
                .push(below)
                .spacing(2)
                .width(Length::Fill);
            let content = row::with_capacity(2).push(self.picture(&item.show.image, &item.show.title, 64.0)).push(names).spacing(space.space_xs).align_y(Alignment::Center);
            let card = self.press(item, content.apply(container).center_y(Length::Fill), |b| b.padding(space.space_xxs).width(EPISODE).height(100));
            container(card).class(theme::Container::Card).into()
        });
        strip(row::with_children(cards.collect::<Vec<_>>()).spacing(space.space_xxs).padding([0, space.space_s]))
    }

    fn press<'a>(&self, item: Item, content: impl Into<Element<'a>>, shape: impl Fn(button::Button<'a, Message>) -> button::Button<'a, Message>) -> Element<'a> {
        let press = button::custom(content)
            .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s))
            .selected(self.is_clip(&item.episode))
            .name(item.episode.title.clone())
            .on_press(pod(Pod::Play(Box::new(item.clone()))));
        let more = Message::Open(Sheet::Episode(Box::new(item)));
        hold(mouse_area(shape(press)).on_right_press(more.clone()), more)
    }

    /// Wie weit gehört oder geladen, sonst Tag und Länge.
    fn below<'a>(&self, item: &Item) -> Element<'a> {
        let t = self.texts;
        let e = &item.episode;
        if let Some(file) = self.library.download(&e.id, &e.url).filter(|d| !d.done).map(|d| &d.file) {
            let part = self.shows.progress.get(file).copied().unwrap_or(0.0);
            return single(text::caption(format!("{} · {} %", t.download_running, (part * 100.0) as u32))).into();
        }
        let position = self.library.position(&e.url);
        if position > 0 && e.duration > 0 {
            return progress_bar::determinate_linear(position as f32 / e.duration as f32).width(Length::Fill).girth(4.0).into();
        }
        single(text::caption(self.about_episode(item, true))).into()
    }

    /// «Neu · Heute · 45 Min.»
    fn about_episode(&self, item: &Item, mark: bool) -> String {
        let t = self.texts;
        let e = &item.episode;
        let new = if mark && e.time > 0 && self.library.follows(&item.show.id) && self.is_new(e) && e.time > self.clock.now - 14 * 86_400_000 { t.new_episode } else { "" };
        let length = if e.duration > 0 { fill(t.minutes, &[&(e.duration / 60_000).max(1).to_string()]) } else { String::new() };
        let parts = [new.to_owned(), self.day(e.time), length];
        parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" · ")
    }

    pub fn day(&self, ms: i64) -> String {
        let (Some(then), Some(now)) = (local(ms).filter(|_| ms > 0), local(self.clock.now)) else { return String::new() };
        if then.date() == now.date() {
            self.texts.today.into()
        } else if now.date().yesterday().is_ok_and(|day| day == then.date()) {
            self.texts.yesterday.into()
        } else {
            then.strftime("%d.%m.%Y").to_string()
        }
    }

    /// Laden, abbrechen oder zeigen, dass die Folge da ist.
    pub fn download_button(&self, item: &Item) -> Option<button::IconButton<'static, Message>> {
        let t = self.texts;
        let known = self.library.download(&item.episode.id, &item.episode.url);
        let (symbol, label, message) = match known {
            Some(d) if d.done => (icons::CHECK, t.downloaded, Message::Open(Sheet::Episode(Box::new(item.clone())))),
            Some(d) => (icons::STOP, t.download_cancel, pod(Pod::Drop(d.file.clone()))),
            None if !item.loadable() => return None,
            None => (icons::SAVE, t.download, pod(Pod::Fetch(Box::new(item.clone())))),
        };
        Some(button::icon(sign(symbol)).selected(known.is_some()).name(label).tooltip(label).on_press(message))
    }

    fn episode_row<'a>(&self, item: Item, inbox: bool) -> Element<'a> {
        let t = self.texts;
        let space = theme::spacing();
        let about = if inbox { format!("{} · {}", self.about_episode(&item, false), item.show.title) } else { self.about_episode(&item, true) };
        let words = preview(&item.episode.notes);
        let busy = self.library.position(&item.episode.url) > 0 || self.library.download(&item.episode.id, &item.episode.url).is_some_and(|d| !d.done);
        let names = column::with_capacity(4)
            .push(single(text::caption(about)))
            .push(two(text::heading(item.episode.title.clone())))
            .push_maybe((!inbox && !words.is_empty()).then(|| single(text::caption(words))))
            .push_maybe(busy.then(|| self.below(&item)))
            .spacing(2)
            .width(Length::Fill);
        let content = row::with_capacity(2).push_maybe(inbox.then(|| self.picture(&item.show.image, &item.show.title, LOGO))).push(names).spacing(space.space_xs).align_y(Alignment::Center);
        let end = if inbox {
            Some(button::icon(sign(icons::CLEAR)).name(t.clear_away).tooltip(t.clear_away).on_press(pod(Pod::Clear(item.episode.key().into()))))
        } else {
            (!item.episode.notes.is_empty()).then(|| button::icon(sign(icons::INFO)).name(t.shownotes).tooltip(t.shownotes).on_press(pod(Pod::Notes(Box::new(item.clone())))))
        };
        let load = self.download_button(&item);
        row::with_capacity(3)
            .push(container(self.press(item, content, |b| b.padding(space.space_xs).width(Length::Fill))).width(Length::Fill))
            .push_maybe(load)
            .push_maybe(end)
            .align_y(Alignment::Center)
            .apply(container)
            .padding([0, space.space_xxs])
            .into()
    }

    fn topic_page(&self, topic: Topic) -> Element<'_> {
        let space = theme::spacing();
        let chips = Topic::ALL.map(|one| chip(self.topic_name(one), one == topic, pod(Pod::Open(Place::Topic(one)))));
        let load = self.shows.charts.get(&topic);
        let shows = load.and_then(Load::ready).map_or_else(|| self.waiting(load), |shows| self.wall(shows, topic.ranked()));
        column::with_capacity(3)
            .push(self.top_line(self.topic_name(topic)))
            .push(strip(row::with_children(chips).spacing(space.space_xxs).padding([0, space.space_s])))
            .push(shows)
            .spacing(space.space_xs)
            .into()
    }

    fn search_page(&self) -> Element<'_> {
        let space = theme::spacing();
        let content = match &self.shows.hits {
            // Noch nichts gesucht: Die Themen zeigen, was es gibt.
            None => {
                let topics = Topic::ALL.map(|topic| chip(self.topic_name(topic), false, pod(Pod::Open(Place::Topic(topic)))));
                container(flex_row(topics.into()).spacing(space.space_xxs).width(Length::Fill)).padding([0, space.space_s]).into()
            }
            Some(Load::Ready(shows)) if shows.is_empty() => container(text::body(self.texts.podcasts_none)).padding(space.space_s).into(),
            Some(Load::Ready(shows)) => self.wall(shows, false),
            load => self.waiting(load.as_ref()),
        };
        container(content).padding([space.space_s, 0]).into()
    }

    fn show_page<'a>(&'a self, show: &'a Show) -> Element<'a> {
        let t = self.texts;
        let space = theme::spacing();
        let load = self.shows.episodes.get(&show.id);
        let episodes = load.and_then(Load::ready);
        let item = |episode: &swissecho_core::feeds::Episode| Item { show: show.clone(), episode: episode.clone() };
        let follows = self.library.follows(&show.id);
        let follow = if follows { button::standard(t.subscribed).leading_icon(sign(icons::CHECK)) } else { button::suggested(t.subscribe).leading_icon(sign(icons::ADD)) };
        let newest = episodes.and_then(|list| list.first()).map(|e| button::standard(t.podcasts_latest).leading_icon(sign(icons::PLAY)).on_press(pod(Pod::Play(Box::new(item(e))))).into());
        let mut buttons: Vec<Element> = vec![follow.on_press(pod(Pod::Follow(show.clone()))).into()];
        buttons.extend(newest);
        let lead = preview(&show.lead);
        let names = column::with_capacity(3)
            .push(two(text::title4(&show.title)))
            .push_maybe((!lead.is_empty()).then(|| container(text::body(lead)).max_height(64).clip(true)))
            .spacing(space.space_xxs)
            .width(Length::Fill);
        let head = row::with_capacity(2).push(self.picture(&show.image, &show.title, 120.0)).push(names).spacing(space.space_s);
        let list: Element = match episodes {
            Some(list) if list.is_empty() => container(text::body(t.episodes_empty)).padding(space.space_s).into(),
            Some(list) => column::with_children(list.iter().map(|e| self.episode_row(item(e), false)).collect::<Vec<_>>()).into(),
            None => self.waiting(load),
        };
        column::with_capacity(4)
            .push(self.top_line(""))
            .push(container(head).padding([0, space.space_s]))
            .push(container(flex_row(buttons).spacing(space.space_xxs).width(Length::Fill)).padding([0, space.space_s]))
            .push(list)
            .spacing(space.space_s)
            .into()
    }

    fn inbox_page(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let mut list = column::with_capacity(8).push(self.top_line(t.inbox));
        let load = self.shows.inbox.as_ref();
        if !self.library.podcasts.is_empty() && load.and_then(Load::ready).is_none() {
            return list.push(self.waiting(load)).into();
        }
        let (new, heard): (Vec<_>, Vec<_>) = self.inbox().into_iter().cloned().partition(|item| self.is_new(&item.episode));
        if new.is_empty() {
            list = list.push(container(text::body(t.inbox_empty)).padding(space.space_s));
        } else {
            list = list.push(container(button::text(t.inbox_all_heard).leading_icon(sign(icons::CHECK)).on_press(pod(Pod::AllHeard))).padding([0, space.space_xs]));
        }
        list = list.extend(new.into_iter().map(|item| self.episode_row(item, true)));
        if !heard.is_empty() {
            list = list.push(heading(t.inbox_heard)).extend(heard.into_iter().map(|item| self.episode_row(item, true)));
        }
        list.into()
    }
}
