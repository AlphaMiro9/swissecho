//! Der grosse Player: Titel, Zeitleiste, Knöpfe und darunter die Senderwahl.
use cosmic::iced::widget::canvas::Canvas;
use cosmic::iced::widget::stack;
use cosmic::iced::{Alignment, Length, Size};
use cosmic::widget::{self, button, column, container, mouse_area, row, text};
use cosmic::{Apply, theme};
use swissecho_core::Station;
use swissecho_engine::Command;

use crate::ring::Ring;
use crate::state::{Message, Row, Sheet, State};
use crate::view::{Element, icons, sign, single, steps, two};

/// Platz für alles ausser der Blüte.
const REST: f32 = 464.0;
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

impl State {
    /// `closable`: Neben der Seite gibt es nichts zu schliessen.
    pub fn player(&self, size: Size, closable: bool) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let Some(station) = self.shown() else {
            return text::body(t.now_on).apply(container).center(Length::Fill).into();
        };
        let side = (size.height - REST).min(size.width - 48.0).min(RING);
        let content = column::with_capacity(9)
            .push_maybe((side >= 96.0).then(|| self.bloom(station, side)))
            .push(self.names(station))
            .push(self.timeline())
            .push(self.transport())
            .push(self.extras())
            .push(self.dial_row(size.width.min(560.0) - 32.0))
            .push(self.volume())
            .spacing(space.space_xs)
            .align_x(Alignment::Center)
            .max_width(560)
            .apply(container)
            .padding(space.space_s)
            .center_x(Length::Fill);
        let close = closable.then(|| {
            button::icon(sign(icons::EXPAND)).name(t.close).on_press(Message::Player(false)).apply(container).padding([space.space_xxs, space.space_xxs, 0, space.space_xxs])
        });
        // In einem sehr niedrigen Fenster lässt sich der Rest schieben.
        column::with_capacity(2).push_maybe(close).push(container(widget::scrollable(content)).center_y(Length::Fill)).into()
    }

    fn bloom<'a>(&'a self, station: &'a Station, side: f32) -> Element<'a> {
        let ring = Ring { station: &station.id, playing: self.active(), pulse: self.pulse.clone(), calm: self.calm };
        stack![Canvas::new(ring).width(side).height(side), container(self.round_logo(station, side * 0.47)).center(side)].into()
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
            .push(container(names).width(Length::Fill).height(76))
            .push_maybe(keep)
            .push(heart)
            .spacing(space.space_xxs)
            .align_y(Alignment::Center)
            .into()
    }

    /// Hält ihren Platz auch, wenn es nichts zurückzuspulen gibt, sonst spränge der Rest.
    fn timeline(&self) -> Element<'_> {
        let t = self.texts;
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

    fn transport(&self) -> Element<'_> {
        let t = self.texts;
        let can = self.now.available > 0;
        let jump = |symbol, label: &'static str, seconds: f32, on: bool| {
            button::icon(sign(symbol)).large().name(label).tooltip(label).on_press_maybe(on.then_some(Message::Send(Command::Jump(seconds))))
        };
        row::with_capacity(3)
            .push(jump(icons::REWIND, t.rewind, BACK, can))
            .push(self.main_button().large().padding(16))
            .push(jump(icons::FORWARD, t.forward, FORWARD, can && self.now.behind > 0))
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
        let can = recording.is_some() || self.now.phase == swissecho_engine::Phase::Playing;
        let sleep = match self.now.sleep {
            0 => button::standard(t.sleep).leading_icon(sign(icons::MOON_OUTLINE)),
            minutes => button::suggested(crate::texts::fill(t.minutes, &[&minutes.to_string()])).leading_icon(sign(icons::MOON)).tooltip(t.sleep_on),
        };
        row::with_capacity(3)
            .push(record.on_press_maybe(can.then_some(Message::Send(Command::Record(recording.is_none())))))
            .push(sleep.on_press(Message::Open(Sheet::Sleep)))
            .push(button::icon(sign(icons::MORE)).class(theme::Button::Standard).name(t.more).tooltip(t.more).on_press(Message::Open(Sheet::More)))
            .spacing(theme::spacing().space_xxs)
            .align_y(Alignment::Center)
            .into()
    }

    /// Der Sender in der Mitte spielt. Das Mausrad dreht, ein Klick springt.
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
        mouse_area(line).on_scroll(|delta| Message::Turn(steps(delta))).into()
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn times_are_readable() {
        assert_eq!(["0:05", "12:00", "1:02:05"], [5, 720, 3725].map(super::clock));
    }
}
