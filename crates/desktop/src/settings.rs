//! Die Einstellungen, in derselben Reihenfolge wie auf dem Handy.
use cosmic::iced::{Alignment, Length};
use cosmic::widget::settings::{item, section};
use cosmic::widget::{self, button, column, container, flex_row, list, row, text};
use cosmic::{Apply, theme};
use swissecho_core::library::{Buffer, Quality};
use swissecho_core::taste::Kind;

use crate::shows::Pod;
use crate::state::{Change, Doom, Message, REGIONS, Sheet, State, Tab};
use crate::texts::{LANGUAGES, fill};
use crate::view::{Element, glyph, icons, page, sign};

/// Breiter liest sich eine Zeile mit dem Schalter am Ende schlecht.
const WIDTH: f32 = 720.0;

type Button<'a> = list::ListButton<'a, Message>;

/// Eine Auswahl aus wenigen festen Werten.
fn pick<'a, T: Copy + PartialEq + Send + Sync + 'static>(
    symbol: &'static [u8],
    title: &'a str,
    hint: String,
    options: Vec<(T, &'static str)>,
    current: T,
    change: impl Fn(T) -> Change + Send + Sync + 'static,
) -> Element<'a> {
    let (values, labels): (Vec<T>, Vec<String>) = options.into_iter().map(|(value, label)| (value, label.to_owned())).unzip();
    let selected = values.iter().position(|value| *value == current);
    let choose = widget::dropdown(labels, selected, move |at| Message::Set(change(values[at])));
    let item = item::builder(title).icon(glyph(symbol, 20));
    if hint.is_empty() { item.control(choose).into() } else { item.description(hint).control(choose).into() }
}

fn entry<'a>(symbol: &'static [u8], title: impl Into<std::borrow::Cow<'a, str>>, detail: String, message: Message) -> Button<'a> {
    let item = item::builder(title).icon(glyph(symbol, 20));
    let end = widget::space::horizontal().width(0);
    list::button(if detail.is_empty() { item.control(end) } else { item.description(detail).control(end) }).on_press(message)
}

fn toggle<'a>(symbol: &'static [u8], title: &'a str, on: bool, change: fn(bool) -> Change) -> Button<'a> {
    item::builder(title).icon(glyph(symbol, 20)).toggler(on, move |on| Message::Set(change(on)))
}

impl State {
    pub fn settings_page(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let back = button::icon(sign(icons::ARROW_BACK)).name(t.back).on_press(Message::Go(Tab::Home));
        let head = row::with_capacity(2).push(back).push(text::title2(t.settings)).spacing(space.space_xxs).align_y(Alignment::Center);
        column::with_capacity(7)
            .push(head)
            .push(self.playback())
            .push(self.look())
            .push(self.personal())
            .push(self.lists())
            .push(
                section()
                    .title(t.backup)
                    .add(entry(icons::SAVE, t.export_, t.backup_text.into(), Message::Export))
                    .add(entry(icons::RESTORE, t.import_, String::new(), Message::Import)),
            )
            .push(section().title(t.about).add(entry(icons::SHUFFLE, t.run_setup, String::new(), Message::Set(Change::Onboarded(false)))).add(
                item::builder("SwissEcho").icon(glyph(icons::INFO, 20)).description(format!("{}\n{}", fill(t.about_text, &[env!("CARGO_PKG_VERSION")]), t.map_credit)).control(widget::space::horizontal().width(0)),
            ))
            .spacing(space.space_m)
            .max_width(WIDTH)
            .apply(container)
            .padding(space.space_s)
            .center_x(Length::Fill)
            .apply(page)
    }

    fn playback(&self) -> Element<'_> {
        let t = self.texts;
        let s = self.settings();
        let thrifty = self.catalog.stations.iter().filter(|s| !s.low.is_empty()).count().to_string();
        let quality = vec![(Quality::Auto, t.quality_auto), (Quality::High, t.quality_high), (Quality::Saver, t.quality_saver)];
        let buffer = vec![(Buffer::Fast, t.buffer_fast), (Buffer::Normal, t.buffer_normal), (Buffer::Safe, t.buffer_safe)];
        section()
            .title(t.section_playback)
            .add(toggle(icons::PLAY, t.autoplay, s.autoplay, Change::Autoplay))
            .add(toggle(icons::WIFI, t.unmetered, s.unmetered_only, Change::UnmeteredOnly))
            .add(pick(icons::EQUALIZER, t.quality, fill(t.quality_note, &[&thrifty]), quality, s.quality, Change::Quality))
            .add(pick(icons::SPEED, t.buffer, t.buffer_hint.into(), buffer, s.buffer, Change::Buffer))
            .into()
    }

    fn look(&self) -> Element<'_> {
        let t = self.texts;
        let s = self.settings();
        let mut languages = vec![("", t.system)];
        languages.extend(LANGUAGES);
        let language = LANGUAGES.iter().map(|(code, _)| *code).find(|code| *code == s.language).unwrap_or("");
        let mut regions = vec![(None, t.all)];
        regions.extend(REGIONS.map(|(region, name)| (Some(region), name)));
        let genres = self.genres.values.iter().zip(&self.genres.labels).skip(1).map(|(genre, label)| {
            let on = s.genres.contains(genre);
            let chip = if on { button::suggested(label.as_str()) } else { button::standard(label.as_str()) };
            chip.on_press(Message::Set(Change::Genre(genre.clone()))).into()
        });
        let head = row::with_capacity(2).push(glyph(icons::MUSIC, 20)).push(text::body(t.genres)).spacing(theme::spacing().space_xs).align_y(Alignment::Center);
        let wall = column::with_capacity(2).push(head).push(flex_row(genres.collect()).spacing(theme::spacing().space_xxs).width(Length::Fill)).spacing(theme::spacing().space_xs);
        section()
            .title(t.section_look)
            .add(pick(icons::LANGUAGE, t.language, String::new(), languages, language, |code| Change::Language(code.into())))
            .add(pick(icons::MAP, t.region, String::new(), regions, s.region, Change::Region))
            .add(wall)
            .into()
    }

    /// Persönliche Vorschläge: ausschalten, ansehen, löschen.
    fn personal(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let on = item::builder(t.personal_on)
            .description(t.personal_text)
            .icon(glyph(icons::HEART, 20))
            .toggler(self.settings().personal, |on| Message::Set(Change::Personal(on)));
        let parts = [t.part_morning, t.part_day, t.part_evening, t.part_night];
        let mut known = column::with_capacity(8).push(text::body(t.personal_view)).spacing(space.space_xxs).width(Length::Fill);
        let habits = self.taste.habits(&self.stations, self.clock.moment.day);
        let hidden = self.taste.less(Kind::Station);
        let shows = self.taste.less(Kind::Show);
        if habits.is_empty() && hidden.is_empty() && shows.is_empty() {
            known = known.push(text::caption(t.personal_empty));
        }
        for habit in habits {
            let name = self.station(&habit.station).map_or("", |s| s.name.as_str());
            let genre = habit.genre.as_deref().map_or(String::new(), |g| format!(" · {}", self.texts.genre_name(g)));
            known = known.push(column::with_capacity(2).push(text::caption(parts[habit.part])).push(text::body(format!("{name}{genre}"))));
        }
        if !hidden.is_empty() || !shows.is_empty() {
            let shows = shows.into_iter().map(|(id, name)| button::standard(name.clone()).trailing_icon(sign(icons::CLEAR)).on_press(Message::Pod(Pod::Less(id, name, false))).into());
            let chips = hidden.into_iter().map(|(id, name)| {
                let name = self.station(&id).map_or(name, |s| s.name.clone());
                button::standard(name).trailing_icon(sign(icons::CLEAR)).on_press(Message::Less(id, false)).into()
            });
            known = known.push(text::caption(t.less_list)).push(flex_row(chips.chain(shows).collect()).spacing(space.space_xxs).width(Length::Fill));
        }
        section().title(t.personal).add(on).add(known).add(entry(icons::DELETE, t.personal_clear, String::new(), Message::Open(Sheet::Confirm(Doom::Learned)))).into()
    }

    fn lists(&self) -> Element<'_> {
        let t = self.texts;
        let state = fill(t.catalog_state, &[&self.stations.len().to_string(), &self.catalog.built]);
        let own = self.library.own.len();
        let clear = (own > 0).then(|| entry(icons::DELETE, fill(t.remove_custom, &[&own.to_string()]), String::new(), Message::Open(Sheet::Confirm(Doom::Own))));
        section()
            .title(t.section_catalog)
            .add(toggle(icons::REFRESH, t.auto_update, self.settings().auto_update, Change::AutoUpdate))
            .add(entry(icons::SEARCH, t.check_now, state, Message::Update))
            .add(entry(icons::ADD, t.report, String::new(), Message::Open(Sheet::Missing)))
            .add_maybe(clear)
            .into()
    }
}
