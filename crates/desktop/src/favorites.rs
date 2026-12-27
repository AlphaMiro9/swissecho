//! Favoriten in Gruppen und darunter die Aufnahmen. Ziehen ordnet innerhalb einer Gruppe, der Rechtsklick verschiebt.
use std::path::Path;

use cosmic::iced::{Alignment, Length};
use cosmic::widget::reorderable_flex_row::reorderable_flex_row;
use cosmic::widget::{button, column, container, row, text};
use cosmic::{Apply, theme};

use crate::state::{Doom, Message, Row, Sheet, State};
use crate::view::{Element, icons, glyph, page, sign, single};

const TILE: f32 = 124.0;

impl State {
    pub fn favorites_page(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let count = self.favorites().len();
        let hint = match count {
            0 => Some(t.empty_fav),
            1 => None,
            _ => Some(t.order_hint),
        };
        let head = column::with_capacity(2).push(text::title2(t.favorites)).push_maybe(hint.map(text::body)).spacing(space.space_xxxs);
        let mut list = column::with_capacity(2 * self.library.groups.len() + 4).push(container(head).padding(space.space_s));
        for group in &self.library.groups {
            if !group.name.is_empty() {
                let edit = button::icon(sign(icons::EDIT)).name(t.group_rename).tooltip(t.group_rename);
                list = list.push(
                    row::with_capacity(2)
                        .push(single(text::title4(&group.name)).width(Length::Fill))
                        .push(edit.on_press(Message::Open(Sheet::Group(group.name.clone(), None))))
                        .align_y(Alignment::Center)
                        .apply(container)
                        .padding([space.space_s, space.space_s, 0, space.space_s]),
                );
            }
            let stations = self.all_of(&group.ids);
            if stations.is_empty() {
                let empty = (!group.name.is_empty()).then(|| text::body(t.group_empty).apply(container).padding([space.space_xxs, space.space_s]));
                list = list.push_maybe(empty);
                continue;
            }
            let name = group.name.clone();
            let tiles = stations.into_iter().map(|s| (s.id.clone(), self.tile(s, Row::Favorites, TILE, 32.0)));
            list = list.push(reorderable_flex_row(move |ids| Message::Order(name.clone(), ids)).extend(tiles).padding([0, space.space_xxs]).width(Length::Fill));
        }
        if count > 0 {
            let add = button::text(t.group_add).leading_icon(sign(icons::ADD)).on_press(Message::Open(Sheet::Group(String::new(), None)));
            list = list.push(container(add).padding([space.space_xxs, space.space_s]));
        }
        page(list.push(self.recorded()))
    }

    fn recorded(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let folder = self.recordings.first().and_then(|path| path.parent()).map(|folder| {
            button::text(t.folder).on_press(Message::Show(folder.to_string_lossy().into()))
        });
        let head = row::with_capacity(2).push(text::title3(t.recordings).width(Length::Fill)).push_maybe(folder).align_y(Alignment::Center);
        let mut list = column::with_capacity(self.recordings.len() + 1).push(head).spacing(space.space_xxs);
        if self.recordings.is_empty() {
            list = list.push(text::body(t.recordings_empty));
        }
        for path in &self.recordings {
            let name = path.file_stem().map(|name| name.to_string_lossy()).unwrap_or_default();
            let open = row::with_capacity(2).push(glyph(icons::PLAY, 20)).push(single(text::body(name.clone())).width(Length::Fill)).spacing(space.space_xs).align_y(Alignment::Center);
            let open = button::custom(open)
                .class(theme::Button::ListItem(theme::active().cosmic().corner_radii.radius_s))
                .name(name)
                .padding(space.space_xs)
                .width(Length::Fill)
                .on_press(Message::Show(path.to_string_lossy().into()));
            let delete = button::icon(sign(icons::DELETE)).name(t.delete).tooltip(t.delete).on_press(Message::Open(Sheet::Confirm(Doom::Recording(path.clone()))));
            list = list.push(row::with_capacity(2).push(open).push(delete).align_y(Alignment::Center));
        }
        container(list).padding([space.space_m, space.space_s, 0, space.space_s]).into()
    }
}

/// Aufnahmen im Ordner, die neuste zuerst.
pub fn recordings(folder: &Path) -> Vec<std::path::PathBuf> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    let mut found: Vec<_> = entries
        .filter(|e| e.path().extension().is_some_and(|end| ["mp3", "aac", "m4a"].iter().any(|known| end == *known)))
        .filter_map(|e| Some((e.metadata().ok()?.modified().ok()?, e.path())))
        .collect();
    found.sort();
    found.into_iter().rev().map(|(_, path)| path).collect()
}
