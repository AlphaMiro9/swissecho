//! Kleine Fenster über der Seite.
use cosmic::iced::{Alignment, Length, Size};
use cosmic::widget::{self, button, column, container, flex_row, row, text};
use cosmic::{Apply, theme};
use swissecho_core::library::Show;
use swissecho_core::notes;
use swissecho_core::places::CANTONS;
use swissecho_core::playback::{BANDS, MAX_GAIN};
use swissecho_core::programme;
use swissecho_engine::Command;

use crate::shows::{Item, Load, Place, Pod};
use crate::state::{Change, Doom, Field, Message, Row, Sheet, State};
use crate::texts::fill;
use crate::view::{Element, glyph, icons, sign, single};

const WIDTH: f32 = 440.0;
/// Tempo der Podcasts in Prozent, wie auf dem Handy.
const SPEEDS: [u16; 5] = [80, 100, 125, 150, 200];

/// Eine Zeile zum Anklicken.
pub fn entry<'a>(symbol: &'static [u8], label: impl Into<std::borrow::Cow<'a, str>>, message: Message) -> Element<'a> {
    let label = label.into();
    let content = row::with_capacity(2).push(glyph(symbol, 20)).push(single(text::body(label.clone())).width(Length::Fill)).spacing(theme::spacing().space_s).align_y(Alignment::Center);
    button::custom(content)
        .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s))
        .name(label)
        .padding(theme::spacing().space_xs)
        .width(Length::Fill)
        .on_press(message)
        .into()
}

pub fn chip<'a>(label: impl Into<std::borrow::Cow<'a, str>> + 'a, on: bool, message: Message) -> Element<'a> {
    if on { button::suggested(label) } else { button::standard(label) }.on_press(message).into()
}

fn chips<'a>(list: Vec<Element<'a>>) -> Element<'a> {
    flex_row(list).spacing(theme::spacing().space_xxs).width(Length::Fill).into()
}

fn entries<'a>(list: Vec<Element<'a>>) -> Element<'a> {
    column::with_children(list).width(Length::Fill).into()
}

impl State {
    pub fn sheet<'a>(&'a self, sheet: &'a Sheet, size: Size) -> Element<'a> {
        let t = self.texts;
        let (title, content): (&str, Element) = match sheet {
            Sheet::Station(id, row) => (self.station(id).map_or("", |s| s.name.as_str()), self.station_menu(id, *row)),
            Sheet::More => (t.more, self.more()),
            Sheet::Sleep => {
                let choice = |minutes: u16| {
                    let label = if minutes == 0 { t.off.to_owned() } else { fill(t.minutes, &[&minutes.to_string()]) };
                    chip(label, minutes == 0 && self.now.sleep == 0, Message::Send(Command::Sleep(minutes)))
                };
                (t.sleep, chips([0, 15, 30, 60, 90].map(choice).into()))
            }
            Sheet::Tone => (t.equalizer, self.tone()),
            Sheet::Titles(saved) => (t.history, self.titles(*saved)),
            Sheet::Title(title) => (title, search_for(t, title)),
            Sheet::Programme => (self.shown().map_or("", |s| s.name.as_str()), self.programme()),
            Sheet::Place => {
                let canton = &self.settings().canton;
                let all = chip(t.all, canton.is_empty(), Message::Set(Change::Canton(String::new())));
                let one = |(name, _, _): (&'static str, f64, f64)| chip(name, canton == name, Message::Set(Change::Canton(name.into())));
                (t.near_canton, chips(std::iter::once(all).chain(CANTONS.map(one)).collect()))
            }
            Sheet::Here(ids) => {
                let line = |station| {
                    let content = row::with_capacity(2).push(self.logo(station, 40.0)).push(single(text::body(&station.name)).width(Length::Fill)).spacing(theme::spacing().space_xs).align_y(Alignment::Center);
                    self.choice(station, Row::Other, content, |b| b.padding(theme::spacing().space_xxs).width(Length::Fill))
                };
                (t.stations_here, entries(self.all_of(ids).into_iter().map(line).collect()))
            }
            Sheet::Group(old, _) => {
                let name = widget::text_input(t.group_name, &self.name).on_input(|s| Message::Type(Field::Name, s)).on_submit(|_| Message::NameGroup);
                let drop = (!old.is_empty()).then(|| entry(icons::DELETE, t.group_delete, Message::DropGroup(old.clone())));
                let content = column::with_capacity(2).push(name).push_maybe(drop).spacing(theme::spacing().space_s);
                (if old.is_empty() { t.group_add } else { t.group_rename }, content.into())
            }
            Sheet::Missing => (t.report, self.missing()),
            Sheet::Speed => {
                let choice = |percent| chip(format!("{percent} %"), self.settings().speed == percent, Message::Pod(Pod::Speed(percent)));
                (t.speed, chips(SPEEDS.map(choice).into()))
            }
            Sheet::Cast => self.devices(),
            Sheet::Connect => (t.connect, self.connect()),
            Sheet::Shared(new) => (t.sync_what, self.shared_sheet(new.is_some())),
            Sheet::Pair => (t.pair_phone, self.pair_sheet()),
            Sheet::Show(show) => (&show.title, self.show_menu(show)),
            Sheet::Episode(item) => (&item.episode.title, self.episode_menu(item)),
            Sheet::Notes(item) => (&item.episode.title, self.notes(item)),
            Sheet::Confirm(doom) => {
                let title = match doom {
                    Doom::Own => t.remove_custom.split(" (").next().unwrap_or_default(),
                    Doom::Learned => t.personal_clear,
                    Doom::Recording(_) => t.delete_recording,
                    Doom::Part(..) => t.part,
                };
                (title, text::body(if matches!(doom, Doom::Part(..)) { t.part_text } else { t.cannot_undo }).into())
            }
        };
        let title = match sheet {
            Sheet::Shared(Some(name)) => fill(t.connected, &[name]).into(),
            Sheet::Confirm(Doom::Part(_, name)) => fill(t.part_title, &[name]).into(),
            _ => std::borrow::Cow::Borrowed(title),
        };
        let room = size.height - 220.0;
        let content = widget::scrollable(container(content).padding([0, theme::spacing().space_xs, 0, 0]).width(Length::Fill)).apply(container).max_height(room.max(160.0));
        let dialog = widget::dialog().title(title).control(content).width(WIDTH.min(size.width - 24.0));
        let named = !self.name.trim().is_empty();
        match sheet {
            Sheet::Confirm(doom) => dialog.primary_action(button::destructive(if matches!(doom, Doom::Part(..)) { t.part } else { t.delete }).on_press(Message::Doomed(doom.clone()))),
            Sheet::Connect => dialog.primary_action(self.connect_button()),
            Sheet::Shared(_) => return dialog.primary_action(button::suggested(t.finished).on_press(Message::Close)).into(),
            Sheet::Pair => dialog.primary_action(button::suggested(t.connect_go).on_press(Message::Open(Sheet::Connect))),
            Sheet::Group(..) => dialog.primary_action(button::suggested(t.save).on_press_maybe(named.then_some(Message::NameGroup))),
            _ => return dialog.secondary_action(button::standard(t.close).on_press(Message::Close)).into(),
        }
        .secondary_action(button::standard(match sheet {
            Sheet::Connect => t.close,
            Sheet::Pair => t.pair_no,
            _ => t.cancel,
        }).on_press(Message::Close))
        .into()
    }

    fn devices(&self) -> (&str, Element<'_>) {
        let t = self.texts;
        if let Some(cast) = &self.now.cast {
            return (&cast.name, entry(icons::CAST, t.cast_home, Message::Cast(None)));
        }
        if let Some(duet) = &self.duet {
            return (&duet.line.name, self.duet_sheet());
        }
        let found = if self.devices.is_empty() {
            column::with_capacity(2).push(text::body(t.cast_searching)).push(text::caption(t.cast_hint)).spacing(theme::spacing().space_xxs).into()
        } else {
            entries(self.devices.iter().map(|device| entry(icons::CAST, device.name.as_str(), Message::Cast(Some(device.clone())))).collect())
        };
        // Verbundene Geräte zuerst: Sie müssen nicht erst gefunden werden.
        let peers = self.peers.devices.iter().map(|d| entry(icons::DEVICES, fill(t.duet_with, &[&d.name]), Message::Together(Some(d.id.clone()))));
        let title = if self.peers.devices.is_empty() { t.cast } else { t.cast_where };
        (title, column::with_children(peers.collect::<Vec<_>>()).push(found).spacing(theme::spacing().space_xs).into())
    }

    fn station_menu<'a>(&'a self, id: &'a str, row: Row) -> Element<'a> {
        let t = self.texts;
        let liked = self.library.is_favorite(id);
        let mut list = vec![entry(icons::PLAY, t.play, Message::Play(id.into()))];
        let (symbol, label) = if liked { (icons::HEART, t.favorite_remove) } else { (icons::HEART_OUTLINE, t.favorite_add) };
        list.push(entry(symbol, label, Message::Favorite(id.into())));
        match row {
            Row::Suggested if self.settings().personal => list.push(entry(icons::CLEAR, t.less, Message::Less(id.into(), true))),
            Row::Recent => list.push(entry(icons::DELETE, t.remove, Message::Forget(id.into()))),
            Row::Favorites if liked => {
                // Ziehen geht nur mit der Maus; diese beiden gehen auch mit der Tastatur.
                list.push(entry(icons::ARROW_BACK, t.move_up, Message::Shift(id.into(), -1)));
                list.push(entry(icons::NEXT, t.move_down, Message::Shift(id.into(), 1)));
                list.push(text::caption(t.group_move).apply(container).padding(theme::spacing().space_xs).into());
                for group in self.library.groups.iter().filter(|g| g.ids.iter().all(|known| known != id)) {
                    let name = if group.name.is_empty() { t.group_none } else { group.name.as_str() };
                    list.push(entry(icons::LIST, name, Message::Move(id.into(), group.name.clone())));
                }
                list.push(entry(icons::ADD, t.group_new, Message::Open(Sheet::Group(String::new(), Some(id.into())))));
            }
            _ => {}
        }
        entries(list)
    }

    fn more(&self) -> Element<'_> {
        let t = self.texts;
        let mut list = Vec::new();
        if self.clip.is_some() {
            list.push(entry(icons::SPEED, format!("{} · {} %", t.speed, self.settings().speed), Message::Open(Sheet::Speed)));
            list.push(entry(icons::EQUALIZER, t.equalizer, Message::Open(Sheet::Tone)));
            return entries(list);
        }
        if self.shown().is_some_and(|s| programme::address(s).is_some() || programme::has_shows(s)) {
            list.push(entry(icons::MIC, t.now_and_next, Message::Open(Sheet::Programme)));
        }
        list.push(entry(icons::HISTORY, t.history, Message::Open(Sheet::Titles(false))));
        list.push(entry(icons::EQUALIZER, t.equalizer, Message::Open(Sheet::Tone)));
        entries(list)
    }

    fn tone(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let gains = self.settings().gains;
        let presets = [(t.eq_flat, [0.0; 5]), (t.eq_bass, [6.0, 4.0, 0.0, 0.0, 1.0]), (t.eq_voice, [-4.0, 0.0, 4.0, 3.0, 0.0]), (t.eq_treble, [0.0, 0.0, 1.0, 4.0, 6.0])];
        let mut list = column::with_capacity(6).push(chips(presets.map(|(name, preset)| chip(name, gains == preset, Message::Set(Change::Gains(preset)))).into())).spacing(space.space_s);
        for (i, band) in BANDS.iter().enumerate() {
            let label = if *band < 1000.0 { format!("{band} Hz") } else { format!("{} kHz", band / 1000.0) };
            let change = move |gain| {
                let mut gains = gains;
                gains[i] = gain;
                Message::Set(Change::Gains(gains))
            };
            let line = row::with_capacity(3)
                .push(text::body(label.clone()).width(64))
                .push(widget::slider(-MAX_GAIN..=MAX_GAIN, gains[i], change).step(0.5_f32).name(label).width(Length::Fill))
                .push(text::body(format!("{:+} dB", gains[i])).width(64).align_x(Alignment::End));
            list = list.push(line.spacing(space.space_xs).align_y(Alignment::Center));
        }
        list.into()
    }

    fn titles(&self, saved: bool) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let tabs = row::with_capacity(2)
            .push(chip(t.titles_played, !saved, Message::Open(Sheet::Titles(false))))
            .push(chip(t.titles_saved, saved, Message::Open(Sheet::Titles(true))))
            .spacing(space.space_xxs);
        let titles = if saved { &self.library.saved } else { &self.library.history };
        let mut list = column::with_capacity(titles.len() + 2).push(tabs).spacing(space.space_xxs);
        if titles.is_empty() {
            list = list.push(text::body(if saved { t.saved_empty } else { t.history_empty }).apply(container).padding(space.space_xs));
        }
        for played in titles {
            let kept = self.library.is_saved(&played.title);
            let names = column::with_capacity(2).push(single(text::body(&played.title))).push(single(text::caption(format!("{} · {}", when(played.time, self.clock.now), played.station))));
            let open = button::custom(names)
                .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s))
                .name(&played.title)
                .padding(space.space_xxs)
                .width(Length::Fill)
                .on_press(Message::Open(Sheet::Title(played.title.clone())));
            let keep = button::icon(sign(if kept { icons::BOOKMARK } else { icons::BOOKMARK_OUTLINE })).selected(kept).name(t.save_title);
            let keep = keep.on_press(Message::SaveTitle(played.station.clone(), played.title.clone()));
            list = list.push(row::with_capacity(2).push(open).push(keep).align_y(Alignment::Center));
        }
        if !saved && !titles.is_empty() {
            list = list.push(button::text(t.history_clear).on_press(Message::ClearHistory));
        }
        list.into()
    }

    fn programme(&self) -> Element<'_> {
        let t = self.texts;
        let shows = self.shown().and_then(|s| self.aired.get(&s.id));
        let mut list = column::with_capacity(2).spacing(theme::spacing().space_s);
        let again = self.shown().and_then(|s| self.shows.of.get(&s.id));
        let shows = shows.filter(|shows| shows.iter().any(Option::is_some));
        if shows.is_none() && !matches!(again, Some(Load::Ready(_) | Load::Wait)) {
            return text::body(t.load_failed).into();
        }
        for (label, show) in [t.airing_now, t.airing_next].into_iter().zip(shows.into_iter().flatten()) {
            let Some(show) = show else { continue };
            let hours = if show.end > 0 { format!(" · {}–{}", time(show.start), time(show.end)) } else { String::new() };
            list = list.push(column::with_capacity(2).push(text::caption(format!("{label}{hours}"))).push(text::heading(&show.title)).spacing(2));
        }
        match again {
            Some(Load::Wait) => list = list.push(text::caption(t.connecting)),
            Some(Load::Ready(shows)) if !shows.is_empty() => {
                let line = |show: &Show| {
                    let content = row::with_capacity(2).push(self.picture(&show.image, &show.title, 40.0)).push(single(text::body(show.title.clone())).width(Length::Fill)).spacing(theme::spacing().space_xs).align_y(Alignment::Center);
                    button::custom(content)
                        .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s))
                        .name(show.title.clone())
                        .padding(theme::spacing().space_xxs)
                        .width(Length::Fill)
                        .on_press(Message::Pod(Pod::Open(Place::Show(show.clone()))))
                        .into()
                };
                list = list.push(text::heading(t.podcasts)).push(entries(shows.iter().map(line).collect()));
            }
            _ => {}
        }
        list.into()
    }

    fn show_menu<'a>(&'a self, show: &'a Show) -> Element<'a> {
        let t = self.texts;
        let follow = Message::Pod(Pod::Follow(show.clone()));
        let mut list = vec![if self.library.follows(&show.id) { entry(icons::DELETE, t.remove, follow) } else { entry(icons::ADD, t.subscribe, follow) }];
        if self.settings().personal && self.shows.suits.iter().any(|known| known.id == show.id) {
            list.push(entry(icons::CLEAR, t.less, Message::Pod(Pod::Less(show.id.clone(), show.title.clone(), true))));
        }
        entries(list)
    }

    fn episode_menu<'a>(&'a self, item: &'a Item) -> Element<'a> {
        let t = self.texts;
        let e = &item.episode;
        let whole = || Box::new(item.clone());
        let mut list = vec![entry(icons::PLAY, t.play, Message::Pod(Pod::Play(whole())))];
        match self.library.download(&e.id, &e.url) {
            Some(d) => list.push(entry(icons::DELETE, if d.done { t.download_delete } else { t.download_cancel }, Message::Pod(Pod::Drop(d.file.clone())))),
            None if item.loadable() => list.push(entry(icons::SAVE, t.download, Message::Pod(Pod::Fetch(whole())))),
            None => {}
        }
        list.push(entry(icons::INFO, t.shownotes, Message::Pod(Pod::Notes(whole()))));
        if !item.show.id.is_empty() && self.shows.path.last() != Some(&Place::Show(item.show.clone())) {
            list.push(entry(icons::MIC, item.show.title.as_str(), Message::Pod(Pod::Open(Place::Show(item.show.clone())))));
        }
        if self.library.position(&e.url) > 0 {
            list.push(entry(icons::CLEAR, t.remove, Message::Pod(Pod::Forget(e.url.clone()))));
        } else if self.is_new(e) {
            list.push(entry(icons::CHECK, t.inbox_heard, Message::Pod(Pod::Heard(e.key().into()))));
        }
        entries(list)
    }

    /// Der Text zur Folge; Adressen darin lassen sich anklicken.
    fn notes<'a>(&'a self, item: &'a Item) -> Element<'a> {
        let t = self.texts;
        let load = self.shows.episodes.get(&item.show.id);
        let full = load.and_then(Load::ready).and_then(|list| list.iter().find(|e| e.key() == item.episode.key()));
        let raw = if item.episode.notes.is_empty() { full.map_or("", |e| e.notes.as_str()) } else { &item.episode.notes };
        let spans = notes::spans(raw);
        if spans.is_empty() {
            return text::body(if load == Some(&Load::Wait) { t.connecting } else { t.load_failed }).into();
        }
        let accent = cosmic::iced::Color::from(theme::active().cosmic().accent_text_color());
        let spans: Vec<_> = spans
            .into_iter()
            .map(|span| {
                let colored = span.link.is_some().then_some(accent);
                cosmic::iced::widget::span(span.text).underline(colored.is_some()).color_maybe(colored).link_maybe(span.link)
            })
            .collect();
        cosmic::iced::widget::rich_text(spans).on_link_click(Message::Show).size(14).width(Length::Fill).into()
    }

    fn missing(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let named = !self.name.trim().is_empty();
        let stream = self.stream().is_some();
        let help = |label, hint, button: button::TextButton<'static, Message>| {
            let words = column::with_capacity(2).push(text::body(label)).push(text::caption(hint)).width(Length::Fill);
            row::with_capacity(2).push(words).push(button).spacing(space.space_s).align_y(Alignment::Center)
        };
        column::with_capacity(6)
            .push(widget::text_input(t.station_name, &self.name).on_input(|s| Message::Type(Field::Name, s)))
            .push(widget::text_input(t.station_url, &self.address).on_input(|s| Message::Type(Field::Address, s)))
            .push(text::caption(t.station_url_hint))
            .push(button::standard(t.try_station).leading_icon(sign(icons::PLAY)).on_press_maybe(stream.then_some(Message::TryOwn)))
            .push(help(t.missing_mine, t.missing_mine_text, button::suggested(t.save).on_press_maybe((named && stream).then_some(Message::AddOwn))))
            .push(help(t.missing_all, t.missing_all_text, button::standard("GitHub").on_press_maybe(named.then_some(Message::Suggest))))
            .spacing(space.space_s)
            .into()
    }
}

fn search_for(t: &'static crate::texts::Texts, title: &str) -> Element<'static> {
    let link = |site: &str, name: Option<&str>| {
        let mut url = url::Url::parse(site).expect("feste Adresse");
        match name {
            Some(name) => drop(url.query_pairs_mut().append_pair(name, title)),
            None => url.path_segments_mut().into_iter().for_each(|mut path| _ = path.pop_if_empty().push(title)),
        }
        Message::Show(url.into())
    };
    entries(vec![
        entry(icons::MUSIC, t.open_spotify, link("https://open.spotify.com/search/", None)),
        entry(icons::MUSIC, t.open_ytmusic, link("https://music.youtube.com/search", Some("q"))),
        entry(icons::SEARCH, t.open_web, link("https://duckduckgo.com/", Some("q"))),
    ])
}

pub fn local(ms: i64) -> Option<jiff::ZonedDateTime> {
    Some(jiff::Timestamp::from_millisecond(ms).ok()?.to_zoned_datetime(jiff::tz::TimeZone::system()))
}

fn time(ms: i64) -> String {
    local(ms).map_or(String::new(), |t| t.strftime("%H:%M").to_string())
}

/// Heute nur die Uhrzeit, sonst auch der Tag.
fn when(ms: i64, now: i64) -> String {
    let (Some(then), Some(now)) = (local(ms), local(now)) else { return String::new() };
    then.strftime(if then.date() == now.date() { "%H:%M" } else { "%d.%m. %H:%M" }).to_string()
}
