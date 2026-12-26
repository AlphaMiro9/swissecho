//! Zwei Schritte beim ersten Start: Sprachregion antippen, Favoriten bestätigen.
use cosmic::iced::{Alignment, Length};
use cosmic::widget::{self, button, column, container, row, text};
use cosmic::{Apply, theme};
use swissecho_core::{Region, library};

use crate::state::{Change, Message, REGIONS, State};
use crate::view::{Element, LOGO, glyph, icons, page, sign, single};

const WIDTH: f32 = 460.0;

impl State {
    pub fn setup_page(&self) -> Element<'_> {
        let space = theme::spacing();
        let t = self.texts;
        let Some(region) = self.setting_up else {
            let mut list = column::with_capacity(8)
                .push(widget::icon::icon(widget::icon::from_svg_bytes(crate::SYMBOL)).size(128))
                .push(text::title2(t.welcome).center())
                .push(text::title4(t.setup_region).center());
            for (region, name) in REGIONS {
                list = list.push(wide(name, false, Some(region)));
            }
            return list
                .push(button::text(t.all).on_press(Message::Setup(Some(None))))
                .spacing(space.space_s)
                .align_x(Alignment::Center)
                .max_width(WIDTH)
                .apply(container)
                .padding(space.space_m)
                .center(Length::Fill)
                .apply(|content| widget::scrollable(content).into());
        };
        let head = row::with_capacity(2)
            .push(button::icon(sign(icons::ARROW_BACK)).name(t.back).on_press(Message::Setup(None)))
            .push(text::title2(t.setup_favorites))
            .spacing(space.space_xxs)
            .align_y(Alignment::Center);
        let mut list = column::with_capacity(12).push(head).spacing(space.space_xxs).max_width(WIDTH);
        for station in library::starters(&self.catalog.stations, region) {
            let liked = self.library.is_favorite(&station.id);
            let content = row::with_capacity(3)
                .push(self.logo(station, LOGO))
                .push(single(text::heading(&station.name)).width(Length::Fill))
                .push(glyph(if liked { icons::HEART } else { icons::HEART_OUTLINE }, 24))
                .spacing(space.space_s)
                .align_y(Alignment::Center);
            list = list.push(
                button::custom(content)
                    .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_m))
                    .selected(liked)
                    .name(&station.name)
                    .padding(space.space_xxs)
                    .width(Length::Fill)
                    .on_press(Message::Favorite(station.id.clone())),
            );
        }
        // Bleibt stehen, während die Liste darüber läuft.
        let done = button::suggested(t.done).on_press(Message::Set(Change::Onboarded(true)));
        column::with_capacity(2)
            .push(page(container(list).padding(space.space_s).center_x(Length::Fill)))
            .push(container(done).padding(space.space_s).center_x(Length::Fill))
            .into()
    }
}

fn wide<'a>(name: &'a str, on: bool, region: Option<Region>) -> Element<'a> {
    button::custom(text::title4(name).apply(container).center(Length::Fill))
        .class(theme::Button::Standard)
        .selected(on)
        .name(name)
        .width(Length::Fill)
        .height(56)
        .on_press(Message::Setup(Some(region)))
        .into()
}
