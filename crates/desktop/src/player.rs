//! Der grosse Player: Titel, Zeitleiste, Knöpfe und darunter die Senderwahl.
use cosmic::iced::widget::canvas::Canvas;
use cosmic::iced::widget::stack;
use cosmic::iced::{Alignment, Color, Length, Radians, Rotation, Size};
use cosmic::widget::{self, button, column, container, icon, mouse_area, row, text};
use cosmic::{Apply, theme};
use swissecho_core::Station;
use swissecho_engine::Command;

use crate::cinema::Film;
use crate::finger::{Axis, drag, swipe_down};
use crate::ring::{REACH, Ring};
use crate::shows::{Item, Load, Place, Pod};
use crate::state::{Change, Message, Row, Sheet, State};
use crate::view::{Element, icons, sign, single, steps, strip, two};

/// Platz für alles ausser der Blüte.
const REST: f32 = 492.0;
const RING: f32 = 380.0;
/// Ein Sender in der Senderwahl.
const DIAL: f32 = 64.0;
/// Sprünge wie auf dem Handy.
pub const BACK: f32 = -15.0;
pub const FORWARD: f32 = 30.0;

/// Sekunden als «1:05» oder «1:02:05».
pub fn clock(seconds: u32) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Seite der Blüte. In einem niedrigen Fenster fällt sie weg.
fn side(size: Size) -> Option<f32> {
    let side = ((size.height - REST) / (REACH + 0.5)).min((size.width - 32.0) / (2.0 * REACH)).min(RING);
    (side >= 96.0).then_some(side)
}

/// Das Bild in der Mitte der Blüte. Unten dürfen die Wellen hinter die Schrift laufen, oben fassen sie alle.
fn middle<'a>(picture: Element<'a>, side: f32) -> Element<'a> {
    let above = side * (REACH - 0.235);
    container(picture).padding([above, 0.0, 0.0, 0.0]).align_x(Alignment::Center).width(Length::Fill).height(side * (REACH + 0.5)).into()
}

impl State {
    /// `closable`: Neben der Seite gibt es nichts zu schliessen.
    pub fn player(&self, size: Size, closable: bool) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        if let Some(clip) = &self.clip {
            return self.framed(self.episode(clip, size), closable);
        }
        let Some(station) = self.shown() else {
            return text::body(t.now_on).apply(container).center(Length::Fill).into();
        };
        let side = side(size);
        let content = column::with_capacity(9)
            .push_maybe(side.map(|side| middle(self.round_logo(station, side * 0.47), side)))
            .push(self.names(station))
            .push(self.timeline())
            .push(self.transport())
            .push(self.extras())
            .push(self.foldable(self.settings().dial_folded, [t.dial_show, t.dial_hide], Change::DialFolded, || self.dial_row(size.width.min(560.0) - 32.0)))
            .push(self.volume(true))
            .spacing(space.space_xs)
            .align_x(Alignment::Center);
        let accent = self.logos.get(station).and_then(|logo| logo.accent);
        self.framed(self.flowered(content.into(), side, accent), closable)
    }

    fn framed<'a>(&self, content: Element<'a>, closable: bool) -> Element<'a> {
        let t = self.texts;
        let space = theme::spacing();
        let content = container(content).max_width(560).apply(container).padding(space.space_s).center_x(Length::Fill);
        let close = closable.then(|| {
            // Wie am Handy lässt er sich auch nach unten wegwischen; die ganze Breite ist Griff.
            let close = button::icon(sign(icons::EXPAND)).large().name(t.close).on_press(Message::Player(false));
            swipe_down(container(close).padding([space.space_xxs, space.space_xxs, 0, space.space_xxs]).width(Length::Fill), Message::Player(false))
        });
        // In einem sehr niedrigen Fenster lässt sich der Rest schieben.
        column::with_capacity(2).push_maybe(close).push(container(widget::scrollable(content)).center_y(Length::Fill)).into()
    }

    fn episode<'a>(&'a self, clip: &'a Item, size: Size) -> Element<'a> {
        let t = self.texts;
        let space = theme::spacing();
        let side = side(size);
        let show = button::custom(single(text::body(self.state())))
            .class(theme::Button::Link)
            .name(&clip.show.title)
            .padding(0)
            .on_press_maybe((!clip.show.id.is_empty()).then(|| Message::Pod(Pod::Open(Place::Show(clip.show.clone())))));
        let names = column::with_capacity(2).push(container(text::title4(&clip.episode.title)).max_height(60).clip(true)).push(show).spacing(2);
        let sleep = self.sleep_button();
        let notes = button::icon(sign(icons::INFO)).class(theme::Button::Standard).name(t.shownotes).tooltip(t.shownotes).on_press(Message::Pod(Pod::Notes(Box::new(clip.clone()))));
        let film = self.video(clip).map(|url| button::icon(sign(icons::VIDEO)).class(theme::Button::Standard).name(t.video).tooltip(t.video).on_press(Message::Film(Film::Open(url.into()))));
        let buttons = row::with_capacity(5)
            .push_maybe(self.download_button(clip).map(|b| b.class(theme::Button::Standard)))
            .push_maybe(film)
            .push(sleep)
            .push(notes)
            .push(self.more_button())
            .spacing(space.space_xxs)
            .align_y(Alignment::Center);
        let content = column::with_capacity(9)
            .push_maybe(side.map(|side| middle(self.round_picture(&clip.show.image, &clip.show.title, side * 0.47), side)))
            .push(container(names).width(Length::Fill).height(84))
            .push(self.timeline())
            .push(self.transport())
            .push(buttons)
            .push(self.foldable(self.settings().episodes_folded, [t.episodes_show, t.episodes_hide], Change::EpisodesFolded, || self.others(clip)))
            .push(self.volume(true))
            .spacing(space.space_xs)
            .align_x(Alignment::Center);
        self.flowered(content.into(), side, self.shows.accents.get(&clip.show.image).copied())
    }

    /// Statt der Senderwahl: weitere Folgen, die nächstältere zuerst.
    fn others<'a>(&'a self, clip: &'a Item) -> Element<'a> {
        let space = theme::spacing();
        let list = self.shows.episodes.get(&clip.show.id).and_then(Load::ready).map_or(&[][..], Vec::as_slice);
        let at = list.iter().position(|e| self.is_clip(e));
        let (newer, older) = at.map_or((&[][..], list), |at| (&list[..at], &list[at + 1..]));
        let card = |episode: &'a swissecho_core::feeds::Episode| {
            let names = column::with_capacity(2).push(single(text::body(&episode.title))).push(single(text::caption(self.day(episode.time)))).spacing(2);
            let press = button::custom(names.apply(container).center_y(Length::Fill))
                .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s))
                .name(&episode.title)
                .padding([0, space.space_xs])
                .width(200)
                .height(DIAL)
                .on_press(Message::Pod(Pod::Play(Box::new(Item { show: clip.show.clone(), episode: episode.clone() }))));
            container(press).class(theme::Container::Card).into()
        };
        let cards: Vec<Element> = older.iter().chain(newer.iter().rev()).take(12).map(card).collect();
        container(strip(row::with_children(cards).spacing(space.space_xxs))).height(DIAL).into()
    }

    /// Eine Reihe, die sich wegklappen lässt. Am Handy wischt man sie weg, hier genügt ein Klick auf die Zeile darüber.
    fn foldable<'a>(&self, folded: bool, [show, hide]: [&'static str; 2], change: fn(bool) -> Change, content: impl FnOnce() -> Element<'a>) -> Element<'a> {
        let symbol = icon::icon(sign(icons::EXPAND)).size(16).rotation(Rotation::from(Radians(if folded { std::f32::consts::PI } else { 0.0 })));
        let handle = button::custom(container(symbol).center(Length::Fill))
            .class(theme::Button::Icon)
            .name(if folded { show } else { hide })
            .padding(0)
            .width(64)
            .height(20)
            .on_press(Message::Set(change(!folded)));
        let content = (!folded).then(content);
        column::with_capacity(2).push(handle).push_maybe(content).align_x(Alignment::Center).into()
    }

    /// Die Blüte liegt hinter dem ganzen Player: So haben ihre Wellen Platz, ohne dass sonst etwas rückt.
    fn flowered<'a>(&'a self, content: Element<'a>, side: Option<f32>, accent: Option<Color>) -> Element<'a> {
        let Some(side) = side else { return content };
        let station = self.shown().map_or("", |station| station.id.as_str());
        let ring = Ring { station, playing: self.active(), pulse: self.pulse.clone(), calm: self.calm, side, accent };
        stack![content].push_under(Canvas::new(ring).width(Length::Fill).height(Length::Fill)).into()
    }

    fn names<'a>(&'a self, station: &'a Station) -> Element<'a> {
        let t = self.texts;
        let space = theme::spacing();
        let liked = self.library.is_favorite(&station.id);
        let (symbol, label) = if liked { (icons::HEART, t.favorite_remove) } else { (icons::HEART_OUTLINE, t.favorite_add) };
        let heart = button::icon(sign(symbol)).icon_size(20).selected(liked).name(label).tooltip(label).on_press(Message::Favorite(station.id.clone()));
        let keep = self.song().map(|song| {
            let kept = self.library.is_saved(song);
            button::icon(sign(if kept { icons::BOOKMARK } else { icons::BOOKMARK_OUTLINE }))
                .icon_size(20)
                .selected(kept)
                .name(t.save_title)
                .tooltip(t.save_title)
                .on_press(Message::SaveTitle(station.name.clone(), song.into()))
        });
        let names = column::with_capacity(2).push(single(text::title3(&station.name))).push(two(text::body(self.state()))).spacing(2);
        row::with_capacity(3)
            .push(container(names).width(Length::Fill).height(80))
            .push_maybe(keep)
            .push(heart)
            .spacing(space.space_xxs)
            .align_y(Alignment::Center)
            .into()
    }

    /// Hält ihren Platz auch, wenn es nichts zurückzuspulen gibt, sonst spränge der Rest.
    fn timeline(&self) -> Element<'_> {
        let t = self.texts;
        if self.clip.is_some() {
            return self.progress();
        }
        let all = self.now.available as f32;
        if self.now.available == 0 || self.browsing.is_some() {
            return widget::space::vertical().height(32).into();
        }
        let behind = self.seek.unwrap_or(self.now.behind as f32).min(all);
        let live = behind < 1.0;
        let bar = widget::slider(0.0..=all, all - behind, move |at| Message::Seek(all - at)).on_release(Message::Sought).name(t.timeline).width(Length::Fill);
        let shift = if live { String::new() } else { format!("−{}", clock(behind as u32)) };
        let label = if live { button::suggested(t.live) } else { button::standard(t.live) };
        row::with_capacity(3)
            .push(text::caption(shift).width(52).align_x(Alignment::End))
            .push(bar)
            .push(label.on_press(Message::Send(Command::Behind(0.0))))
            .spacing(theme::spacing().space_xs)
            .align_y(Alignment::Center)
            .height(32)
            .into()
    }

    /// Stelle in der Folge.
    pub fn progress(&self) -> Element<'_> {
        let all = self.now.duration as f32;
        if all < 1.0 {
            return widget::space::vertical().height(32).into();
        }
        let at = self.seek.unwrap_or(self.now.position as f32).min(all);
        let bar = widget::slider(0.0..=all, at, Message::Seek).on_release(Message::Sought).name(self.texts.position).width(Length::Fill);
        row::with_capacity(3)
            .push(text::caption(clock(at as u32)).width(52).align_x(Alignment::End))
            .push(bar)
            .push(text::caption(clock(all as u32)).width(52))
            .spacing(theme::spacing().space_xs)
            .align_y(Alignment::Center)
            .height(32)
            .into()
    }

    fn transport(&self) -> Element<'_> {
        let t = self.texts;
        let clip = self.clip.is_some() && self.active() || self.now.clip.is_some() && self.now.phase == swissecho_engine::Phase::Paused;
        let can = clip || self.now.available > 0;
        let jump = |symbol, label: &'static str, seconds: f32, on: bool| {
            button::icon(sign(symbol)).large().name(label).tooltip(label).on_press_maybe(on.then_some(Message::Send(Command::Jump(seconds))))
        };
        row::with_capacity(3)
            .push(jump(icons::REWIND, t.rewind, BACK, can))
            .push(self.main_button().large().padding(16))
            .push(jump(icons::FORWARD, t.forward, FORWARD, clip || can && self.now.behind > 0))
            .spacing(theme::spacing().space_s)
            .align_y(Alignment::Center)
            .into()
    }

    fn extras(&self) -> Element<'_> {
        let t = self.texts;
        let recording = self.now.recording;
        let record = match recording {
            Some(seconds) => button::destructive(clock(seconds)).leading_icon(sign(icons::STOP)).tooltip(t.record_stop),
            None => button::standard(t.record).leading_icon(sign(icons::RECORD)),
        };
        // Aufnehmen lässt sich nur, was dieser Computer selbst abspielt.
        let can = recording.is_some() || (self.now.phase == swissecho_engine::Phase::Playing && self.now.cast.is_none());
        row::with_capacity(3)
            .push(record.on_press_maybe(can.then_some(Message::Send(Command::Record(recording.is_none())))))
            .push(self.sleep_button())
            .push(self.more_button())
            .spacing(theme::spacing().space_xxs)
            .align_y(Alignment::Center)
            .into()
    }

    fn sleep_button(&self) -> Element<'_> {
        let t = self.texts;
        let sleep = match self.now.sleep {
            0 => button::standard(t.sleep).leading_icon(sign(icons::MOON_OUTLINE)),
            minutes => button::suggested(crate::texts::fill(t.minutes, &[&minutes.to_string()])).leading_icon(sign(icons::MOON)).tooltip(t.sleep_on),
        };
        sleep.on_press(Message::Open(Sheet::Sleep)).into()
    }

    fn more_button(&self) -> Element<'_> {
        let t = self.texts;
        button::icon(sign(icons::MORE)).class(theme::Button::Standard).name(t.more).tooltip(t.more).on_press(Message::Open(Sheet::More)).into()
    }

    /// Der Sender in der Mitte spielt. Mausrad oder Finger drehen, ein Klick springt.
    fn dial_row(&self, width: f32) -> Element<'_> {
        let list = self.dial();
        let current = self.shown().and_then(|shown| list.iter().position(|s| s.id == shown.id)).unwrap_or(0);
        let around = ((width / DIAL) as usize).saturating_sub(1) / 2;
        let around = around.clamp(1, 4);
        let mut line = row::with_capacity(2 * around + 1).align_y(Alignment::Center);
        for step in -(around as i32)..=around as i32 {
            let station = current.checked_add_signed(step as isize).and_then(|at| list.get(at));
            line = line.push(match station {
                Some(station) => {
                    let side = if step == 0 { 52.0 } else { 40.0 };
                    let logo = container(self.logo(station, side)).center(Length::Fill);
                    self.choice(station, Row::Other, logo, |b| b.selected(step == 0).padding(0).width(DIAL).height(DIAL))
                }
                None => widget::space::horizontal().width(DIAL).into(),
            });
        }
        drag(mouse_area(line).on_scroll(|delta| Message::Turn(steps(delta))), Axis::Across, |by| Message::Turn(by / DIAL))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn times_are_readable() {
        assert_eq!(["0:05", "12:00", "1:02:05"], [5, 720, 3725].map(super::clock));
    }
}
