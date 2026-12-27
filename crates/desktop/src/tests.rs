//! Bedient die Seiten, wie es jemand mit der Maus täte, und malt sie zum Anschauen.
use cosmic::iced::{Event, Point, Settings, Size, touch, window};
use cosmic::widget;
use iced_test::simulator::Simulator;
use swissecho_core::feeds::Episode;
use swissecho_core::library::{Download, Own, Played, Show, Started};
use swissecho_core::podcasts::Topic;
use swissecho_core::programme::Airing;
use swissecho_core::sync::Choice;
use swissecho_core::taste::{Kind as Taste, Moment, Profile};
use swissecho_core::{Library, Region, Station};
use swissecho_engine::loader::Report;
use swissecho_engine::cast::Device;
use swissecho_engine::{Clip, Command, Over, Phase, Picture, Remote, Screen, Snapshot};
use swissecho_core::cast::Media;
use swissecho_core::duet::{Side, Wish};
use swissecho_sync::View;
use swissecho_sync::duet::{News, Said};

use crate::cinema::Film;
use crate::peers::{Ask, Job};
use crate::presence::Press;
use crate::shows::{Item, Load, Place, Pod};
use crate::state::{Action, Change, Clock, Doom, Field, Kind, Message, Popular, Row, Sheet, State, Tab, shipped};
use crate::upgrade::Upgrade;
use crate::view::Element;

const DESK: Size = Size::new(1000.0, 700.0);
const PHONE: Size = Size::new(360.0, 640.0);
const HOUR: i64 = 3_600_000;
const NOW: i64 = 1_790_000_000_000;

type Ui<'a> = Simulator<'a, Message, cosmic::Theme, cosmic::Renderer>;

/// So lang wie ein echter: mit Relay und vier Adressen.
fn link() -> String {
    let places = "~euc1-1.relay.n0.iroh.link./192.168.1.20:47391/10.0.0.4:47391/[2a02:1210:5a3c:9e00:1c2d:3e4f:5a6b:7c8d]:47391";
    format!("swissecho://verbinden/1/{}/0123456789abcdef0123456789abcdef/{places}", "5f3a".repeat(16))
}

fn phone(paired: bool) -> View {
    let devices = paired.then(|| swissecho_sync::Device { id: "a".into(), name: "Pixel 9 in der Küche".into(), synced: NOW - HOUR });
    View { devices: devices.into_iter().collect(), anywhere: true, ..Default::default() }
}

fn draw(content: Element<'_>, size: Size) -> Ui<'_> {
    Simulator::with_size(Settings { default_font: cosmic::font::default(), ..Default::default() }, size, content)
}

/// Ohne das Suchfeld: Das von libcosmic verträgt die Suche des Test-Werkzeugs nach Texten noch nicht.
fn see(state: &State, size: Size) -> Ui<'_> {
    draw(state.arrange(size, widget::space::horizontal().into()), size)
}

fn clock() -> Clock {
    Clock { now: NOW, steady: 0, hour: 9, seconds: 9 * 3600, weekday: 5, moment: Moment::new(20_000, 9, false), metered: false, calm: false }
}

fn state(language: &str) -> State {
    let mut library = Library::default();
    library.settings.language = language.into();
    library.settings.onboarded = true;
    State::new(library, Profile::default(), Popular::default(), shipped(), clock())
}

fn on(language: &str, tab: Tab) -> State {
    let mut state = state(language);
    state.update(Message::Go(tab));
    state
}

fn playing(state: &mut State, station: usize, title: &str) {
    let station = state.catalog.stations[station].clone();
    state.update(Message::Now(Box::new(Snapshot { phase: Phase::Playing, station: Some(station), title: title.into(), available: 900, ..Default::default() })));
}

fn played(actions: &[Action]) -> Option<&Station> {
    actions.iter().find_map(|a| match a {
        Action::Engine(Command::Play(station)) => Some(&**station),
        _ => None,
    })
}

/// Drückt auf einen Text und gibt weiter, was daraus wird.
fn click(state: &mut State, size: Size, text: &str) -> Vec<Action> {
    let mut ui = see(state, size);
    ui.click(text).unwrap_or_else(|why| panic!("«{text}»: {why:?}"));
    let messages: Vec<_> = ui.into_messages().collect();
    messages.into_iter().flat_map(|m| state.update(m)).collect()
}

#[test]
fn a_click_on_a_station_plays_it() {
    let mut state = on("de", Tab::Discover);
    let first = state.hits[0].clone();
    let done = click(&mut state, DESK, &first.name);
    assert_eq!(Some(&first.id), played(&done).map(|s| &s.id));
    assert_eq!(vec![first.id], state.library.recent);
    assert!(state.changed);
}

#[test]
fn search_and_filters_narrow_the_list() {
    let mut state = on("fr", Tab::Discover);
    let all = state.hits.len();
    state.update(Message::Scroll(5000.0));
    state.update(Message::Search("rumantsch".into()));
    assert_eq!(0.0, state.scroll);
    assert!(!state.hits.is_empty() && state.hits.len() < 20);
    let region = state.regions.labels.iter().position(|l| l == "Rumantsch").unwrap();
    state.update(Message::Reset);
    state.update(Message::Pick(Kind::Region, region));
    assert!(!state.hits.is_empty() && state.hits.iter().all(|s| s.region == Region::Rm));
    state.update(Message::Pick(Kind::Region, 0));
    // Gefiltert wird nach dem Namen im Katalog, gezeigt wird der übersetzte.
    state.update(Message::Search("srf".into()));
    let classical = state.genres.labels.iter().position(|l| l == "Classique").unwrap();
    state.update(Message::Pick(Kind::Genre, classical));
    assert!(!state.hits.is_empty() && state.hits.iter().all(|s| s.genres.iter().any(|g| g == "Klassik")));
    state.update(Message::Search("gibtesnicht".into()));
    let label = state.texts.search_reset;
    click(&mut state, DESK, label);
    assert_eq!(all, state.hits.len());
}

#[test]
fn every_station_is_reachable_by_scrolling() {
    for tiles in [true, false] {
        let mut state = on("de", Tab::Discover);
        state.library.settings.tiles = tiles;
        let last = state.hits.last().unwrap().name.clone();
        let last = if tiles { last.split(" (").next().unwrap().to_owned() } else { last };
        assert!(see(&state, DESK).find(last.as_str()).is_err());
        state.update(Message::Scroll(1_000_000.0));
        assert!(see(&state, DESK).find(last.as_str()).is_ok());
    }
}

/// Ein Abgleich, wie ihn die Verbindung führt, nur ohne Verbindung.
fn meet(a: &mut State, b: &mut State, first: bool) -> Vec<Action> {
    fn ask<T>(state: &mut State, question: impl FnOnce(std::sync::mpsc::SyncSender<T>) -> Ask) -> (T, Vec<Action>) {
        let (send, answer) = std::sync::mpsc::sync_channel(1);
        let actions = state.update(Message::Ask(question(send)));
        (answer.recv().unwrap(), actions)
    }
    let shelves = [ask(a, Ask::Shelves).0, ask(b, Ask::Shelves).0];
    let from_a = ask(a, |to| Ask::Differing(shelves[1].clone(), to)).0;
    let from_b = ask(b, |to| Ask::Differing(shelves[0].clone(), to)).0;
    let (done, mut actions) = ask(a, |to| Ask::Merge(from_b, first, to));
    assert_eq!(Ok(()), done);
    let (done, more) = ask(b, |to| Ask::Merge(from_a, first, to));
    assert_eq!(Ok(()), done);
    actions.extend(more);
    actions
}

#[test]
fn favorites_and_places_travel_between_two_apps() {
    let (mut pc, mut phone) = (state("de"), state("fr"));
    phone.ledger = swissecho_core::sync::Ledger::new(7);
    let ids: Vec<_> = pc.stations[..3].iter().map(|s| s.id.clone()).collect();
    pc.update(Message::Favorite(ids[0].clone()));
    phone.update(Message::Favorite(ids[1].clone()));
    pod(&mut pc, Pod::Play(item(0, 1)));
    heard(&mut pc, Phase::Paused, 100, None);
    meet(&mut pc, &mut phone, true);
    assert!([&pc, &phone].iter().all(|s| ids[..2].iter().all(|id| s.library.is_favorite(id))));
    assert!(phone.changed && phone.noted);
    // Auf dem Handy weitergehört und einen Favoriten entfernt; der Computer hält die Folge noch an der alten Stelle.
    phone.clock.now += HOUR;
    pc.clock.now += HOUR;
    let url = item(0, 1).episode.url;
    phone.library.remember_position(&url, 700_000, 0);
    phone.update(Message::Favorite(ids[0].clone()));
    let actions = meet(&mut pc, &mut phone, false);
    assert!(!pc.library.is_favorite(&ids[0]));
    assert!(actions.iter().any(|a| matches!(a, Action::Engine(Command::Seek(at)) if *at == 700.0)), "{actions:?}");
    assert_eq!(pc.library.shared(), phone.library.shared());
    // Die Sprache der Oberfläche gehört dem Gerät.
    assert_eq!("fr", phone.settings().language);
}

#[test]
fn the_code_lives_as_long_as_its_sheet() {
    let mut state = on("de", Tab::Settings);
    let jobs = |actions: Vec<Action>| -> Vec<Job> { actions.into_iter().filter_map(|a| if let Action::Job(job) = a { Some(job) } else { None }).collect() };
    let tall = Size::new(1000.0, 3000.0);
    let opened = click(&mut state, tall, "Handy verbinden");
    assert_eq!(vec![Job::Invite], jobs(opened));
    state.update(Message::Peers(View { link: Some(link()), ..phone(false) }));
    assert!(state.code.is_some());
    click(&mut state, tall, "Link kopieren");
    // Das Handy hat ihn gelesen: Statt des Codes steht da, dass es verbunden ist und was abgeglichen wird.
    let done = state.update(Message::Peers(phone(true)));
    assert_eq!(vec![Job::EndInvite], jobs(done));
    assert!(state.code.is_none() && see(&state, tall).find("Verbunden mit Pixel 9 in der Küche").is_ok());
    assert!(!state.ledger.choice().files, "Dateien nur auf Wunsch");
    let chosen = state.update(Message::Share(Choice { files: true, ..state.ledger.choice() }));
    assert_eq!(vec![Job::Soon], jobs(chosen));
    assert!(state.ledger.choice().files && state.noted);
    click(&mut state, tall, "Fertig");
    assert!(state.sheet.is_none());
    click(&mut state, tall, "Was abgeglichen wird");
    assert_eq!(Some(Sheet::Shared(None)), state.sheet);
    state.update(Message::Close);
    let tapped = click(&mut state, tall, "Pixel 9 in der Küche");
    assert_eq!(vec![Job::Now], jobs(tapped));
    state.update(Message::Open(Sheet::Confirm(Doom::Part("a".into(), "Pixel".into()))));
    let parted = click(&mut state, DESK, "Trennen");
    assert_eq!(vec![Job::Part("a".into())], jobs(parted));
}

#[test]
fn pairing_is_offered_only_once() {
    let mut state = state("de");
    state.offer_pairing();
    assert_eq!(Some(Sheet::Pair), state.sheet);
    click(&mut state, DESK, "Nein danke");
    state.offer_pairing();
    assert!(state.sheet.is_none() && state.changed);
    // Wer schon verbunden ist oder gerade erst einrichtet, wird nicht gefragt.
    let mut paired = self::state("de");
    paired.update(Message::Peers(phone(true)));
    paired.offer_pairing();
    let mut fresh = self::state("de");
    fresh.library.settings.onboarded = false;
    fresh.offer_pairing();
    assert!(paired.sheet.is_none() && fresh.sheet.is_none());
    let mut yes = self::state("de");
    yes.offer_pairing();
    let jobs = click(&mut yes, DESK, "Verbinden");
    assert!(yes.sheet == Some(Sheet::Connect) && matches!(jobs[..], [Action::Job(Job::Invite)]));
}

#[test]
fn a_video_is_shown_only_on_request() {
    let mut state = state("de");
    let show = podcast(0);
    let mut list = episodes(0);
    // Wer weiterhört, hat eine Folge ohne diese Angabe; sie steht nur im Feed.
    let item = Item { show: show.clone(), episode: list[0].clone() };
    list[0].video = "https://e.org/v.m3u8".into();
    state.shows.episodes.insert(show.id, Load::Ready(list));
    assert_eq!(Some("https://e.org/v.m3u8"), state.video(&item));
    // Der Knopf ist da, das Video kommt aber erst auf Wunsch.
    pod(&mut state, Pod::Play(Box::new(item)));
    heard(&mut state, Phase::Playing, 300, None);
    assert!(state.cinema.is_none());
    let done = state.update(Message::Film(Film::Open("https://e.org/v.m3u8".into())));
    assert!(matches!(&done[..], [Action::Engine(Command::Watch(url))] if url == "https://e.org/v.m3u8"), "{done:?}");
    // Eine Meldung von vorher schliesst es nicht.
    heard(&mut state, Phase::Playing, 300, None);
    assert!(state.cinema.is_some());
    let filmed = |state: &mut State, film: &str| {
        let now = Snapshot { film: film.into(), ..state.now.clone() };
        state.update(Message::Now(Box::new(now)));
    };
    filmed(&mut state, "https://e.org/v.m3u8");
    // Zurück geht es in zwei Schritten: aus dem Vollbild, dann zum Ton.
    state.update(Message::Film(Film::Full));
    assert!(state.cinema.as_ref().unwrap().full && state.face(None).watching);
    assert!(state.update(Message::Film(Film::Back)).is_empty() && !state.cinema.as_ref().unwrap().full);
    let done = state.update(Message::Film(Film::Back));
    assert!(state.cinema.is_none() && matches!(&done[..], [Action::Engine(Command::Watch(url))] if url.is_empty()));
    // Fällt das Bild aus, läuft der Ton weiter, und die App sagt es.
    state.update(Message::Film(Film::Open("https://e.org/v.m3u8".into())));
    filmed(&mut state, "https://e.org/v.m3u8");
    filmed(&mut state, "");
    assert!(state.cinema.is_none() && state.notice.is_some());
    // Ein Sender beendet es ohne ein Wort.
    state.notice = None;
    state.update(Message::Film(Film::Open("https://e.org/v.m3u8".into())));
    let id = state.stations[0].id.clone();
    state.update(Message::Play(id));
    assert!(state.cinema.is_none() && state.notice.is_none());
}

#[test]
fn the_dial_folds_away() {
    let mut state = state("de");
    playing(&mut state, 0, "");
    state.update(Message::Player(true));
    state.update(Message::Set(Change::DialFolded(true)));
    assert!(state.changed && state.settings().dial_folded && !state.settings().episodes_folded);
    see(&state, DESK);
}

/// Fährt mit dem Finger diesen Weg ab. `rest`: So lange liegt er zuerst still.
fn glide(ui: &mut Ui<'_>, path: &[Point], rest: std::time::Duration) {
    let id = touch::Finger(1);
    let (first, last) = (path[0], path[path.len() - 1]);
    ui.point_at(first);
    ui.simulate([Event::Touch(touch::Event::FingerPressed { id, position: first })]);
    ui.simulate([Event::Window(window::Event::RedrawRequested(std::time::Instant::now() + rest))]);
    for position in &path[1..] {
        ui.point_at(*position);
        ui.simulate([Event::Touch(touch::Event::FingerMoved { id, position: *position })]);
    }
    ui.simulate([Event::Touch(touch::Event::FingerLifted { id, position: last })]);
}

fn middle(ui: &mut Ui<'_>, text: &str) -> Point {
    ui.find(text).unwrap_or_else(|why| panic!("«{text}»: {why:?}")).bounds().center()
}

const STILL: std::time::Duration = std::time::Duration::ZERO;

#[test]
fn a_finger_taps_holds_and_scrolls() {
    let state = on("de", Tab::Discover);
    let first = &state.hits[0];
    let told = |path: &dyn Fn(Point) -> Vec<Point>, rest| {
        let mut ui = see(&state, DESK);
        let at = middle(&mut ui, crate::view::short(first));
        glide(&mut ui, &path(at), rest);
        // Stehen bleiben ist kein Schieben.
        ui.into_messages().filter(|m| !matches!(m, Message::Scroll(0.0))).collect::<Vec<_>>()
    };
    let tapped = told(&|at| vec![at], STILL);
    assert!(matches!(&tapped[..], [Message::Play(id)] if *id == first.id), "{tapped:?}");
    // Lange drücken öffnet dasselbe wie ein Rechtsklick, und das Abheben spielt nicht noch dazu.
    let held = told(&|at| vec![at], std::time::Duration::from_secs(1));
    assert!(matches!(&held[..], [Message::Open(Sheet::Station(id, _))] if *id == first.id), "{held:?}");
    let slid = told(&|at| vec![at, Point::new(at.x, at.y - 30.0), Point::new(at.x, at.y - 90.0)], STILL);
    assert!(slid.iter().any(|m| matches!(m, Message::Scroll(at) if *at > 50.0)) && !slid.iter().any(|m| matches!(m, Message::Play(_) | Message::Open(_))), "{slid:?}");
}

#[test]
fn fingers_turn_the_dial_and_open_the_player() {
    let mut state = state("de");
    playing(&mut state, 0, "");
    let mut ui = see(&state, PHONE);
    // Die Leiste sitzt über den fünf Knöpfen am unteren Rand.
    let knobs = middle(&mut ui, "Podcasts");
    let bar = Point::new(150.0, knobs.y - 60.0);
    glide(&mut ui, &[bar, Point::new(bar.x, bar.y - 20.0), Point::new(bar.x, bar.y - 60.0)], STILL);
    let messages: Vec<_> = ui.into_messages().collect();
    assert!(matches!(&messages[..], [.., Message::Player(true)]) && !messages.iter().any(|m| matches!(m, Message::Pod(Pod::Open(_)))), "{messages:?}");

    state.update(Message::Player(true));
    let before = state.shown().unwrap().id.clone();
    let mut ui = see(&state, PHONE);
    // Die Senderwahl steht über dem Lautstärkeregler; gesucht wird sie von unten her.
    let mut turned = Vec::new();
    for y in (300..620).step_by(16).rev() {
        glide(&mut ui, &[Point::new(180.0, y as f32), Point::new(150.0, y as f32), Point::new(110.0, y as f32)], STILL);
    }
    turned.extend(ui.into_messages().filter(|m| matches!(m, Message::Turn(_))));
    assert!(!turned.is_empty());
    turned.into_iter().for_each(|m| drop(state.update(m)));
    assert_ne!(before, state.shown().unwrap().id);
}

/// Über einer Reihe, die sich seitwärts schiebt, bleibt die Seite trotzdem mit dem Finger erreichbar.
#[test]
fn the_page_scrolls_from_within_a_strip() {
    let mut state = on("de", Tab::Podcasts);
    pod(&mut state, Pod::Chart(Topic::News, Some((0..30).map(podcast).collect())));
    pod(&mut state, Pod::Open(Place::Topic(Topic::News)));
    let mut ui = see(&state, PHONE);
    let at = { let mid = middle(&mut ui, "Sport"); Point::new(180.0, mid.y) };
    glide(&mut ui, &[at, Point::new(at.x, at.y - 20.0), Point::new(at.x, at.y - 120.0)], STILL);
    let sideways = [at, Point::new(at.x - 20.0, at.y), Point::new(at.x - 60.0, at.y + 30.0)];
    glide(&mut ui, &sideways, STILL);
    let messages: Vec<_> = ui.into_messages().collect();
    let places: Vec<f32> = messages.iter().filter_map(|m| if let Message::Pod(Pod::Scroll(at)) = m { Some(*at) } else { None }).collect();
    // Nach oben geschoben hat nur der erste Weg; der zweite gehörte der Reihe.
    assert!((80.0..=120.0).contains(places.last().unwrap()), "{places:?}");
    assert!(!messages.iter().any(|m| matches!(m, Message::Pod(Pod::Open(_)))), "{messages:?}");
}

#[test]
fn both_side_bars_fold_away() {
    let mut state = state("de");
    playing(&mut state, 0, "Büne Huber - Bälpmoos");
    let wide = Size::new(1200.0, 700.0);
    let live = state.texts.live;
    assert!(see(&state, wide).find("Entdecken").is_ok() && see(&state, wide).find(live).is_ok());
    state.update(Message::Set(Change::RailFolded(true)));
    assert!(see(&state, wide).find("Entdecken").is_err());
    state.update(Message::Set(Change::PanelFolded(true)));
    assert!(see(&state, wide).find(live).is_err() && state.changed);
    // Die Leiste unten bringt den Player an den Rand zurück.
    click(&mut state, wide, "Büne Huber - Bälpmoos");
    assert!(!state.settings().panel_folded && see(&state, wide).find(live).is_ok());
}

#[test]
fn a_missed_picture_is_tried_again_on_the_next_page() {
    let mut state = on("de", Tab::Podcasts);
    let look = || Message::Pod(Pod::Look("https://a.ch/bild.jpg".into()));
    let asked = |state: &mut State| state.update(look()).iter().filter(|a| matches!(a, Action::Picture(_))).count();
    assert_eq!(1, asked(&mut state));
    assert_eq!(0, asked(&mut state));
    state.update(Message::Pod(Pod::Picture("https://a.ch/bild.jpg".into(), None)));
    assert_eq!(0, asked(&mut state));
    state.update(Message::Go(Tab::Home));
    assert_eq!(1, asked(&mut state));
}

#[test]
fn navigation_and_player_fit_every_width() {
    let mut state = state("de");
    playing(&mut state, 0, "Büne Huber - Bälpmoos");
    for size in [PHONE, DESK, Size::new(1200.0, 700.0)] {
        for label in ["Start", "Entdecken", "Podcasts", "Karte", "Favoriten"] {
            assert!(see(&state, size).find(label).is_ok(), "{label} {size:?}");
        }
        assert!(see(&state, size).find("Büne Huber - Bälpmoos").is_ok());
        assert_eq!(size.width >= 1100.0, see(&state, size).find(state.texts.record).is_ok());
    }
    click(&mut state, PHONE, "Büne Huber - Bälpmoos");
    assert!(state.open && see(&state, PHONE).find(state.texts.record).is_ok());
    state.now = Snapshot::default();
    assert!(see(&state, Size::new(1200.0, 700.0)).find(state.texts.now_on).is_ok());
}

#[test]
fn setup_chooses_region_and_first_favorites() {
    let mut state = state("de");
    state.library.settings.onboarded = false;
    click(&mut state, DESK, "Français");
    let french: Vec<_> = state.library.favorites().cloned().collect();
    assert_eq!(2, french.len());
    // Doch lieber deutsch: Die Vorauswahl der ersten Region verschwindet.
    state.update(Message::Setup(None));
    click(&mut state, PHONE, "Deutsch");
    let german: Vec<_> = state.library.favorites().cloned().collect();
    assert!(german.len() == 2 && !german.contains(&french[0]), "{german:?}");
    assert!(state.favorites()[0].name.contains("SRF"));
    // Nach einer Liste hält das Test-Werkzeug alles für verdeckt, darum hier ein Klick auf die Stelle.
    let mut ui = see(&state, DESK);
    ui.point_at(cosmic::iced::Point::new(500.0, 668.0));
    ui.simulate(iced_test::simulator::click());
    let messages: Vec<_> = ui.into_messages().collect();
    messages.into_iter().for_each(|m| drop(state.update(m)));
    assert!(state.settings().onboarded && see(&state, DESK).find("Guten Morgen").is_ok());
}

#[test]
fn the_dial_waits_until_it_rests() {
    let mut state = state("de");
    let ids: Vec<_> = state.catalog.stations[..3].iter().map(|s| s.id.clone()).collect();
    ids.iter().for_each(|id| state.library.toggle_favorite(id));
    playing(&mut state, 0, "");
    let first = state.update(Message::Dial(1));
    let second = state.update(Message::Turn(-1.0));
    let ([Action::Settle(first)], [Action::Settle(second)]) = (&first[..], &second[..]) else { panic!() };
    assert_eq!(Some(&ids[2]), state.shown().map(|s| &s.id));
    assert!(state.update(Message::Settle(*first)).is_empty(), "noch in Bewegung");
    assert_eq!(Some(&ids[2]), played(&state.update(Message::Settle(*second))).map(|s| &s.id));
    // Über das Ende hinaus dreht nichts.
    state.update(Message::Dial(-99));
    assert_eq!(Some(&ids[0]), state.shown().map(|s| &s.id));
    // Ein Sender von anderswo steht hinter den Favoriten und bleibt dort.
    let far = state.catalog.stations[400].id.clone();
    state.update(Message::Play(far.clone()));
    assert_eq!(far, state.dial()[3].id);
}

#[test]
fn favorites_can_be_grouped_ordered_and_dropped() {
    let mut state = on("de", Tab::Favorites);
    let ids: Vec<_> = state.catalog.stations[..3].iter().map(|s| s.id.clone()).collect();
    ids.iter().for_each(|id| drop(state.update(Message::Favorite(id.clone()))));
    let reversed: Vec<_> = ids.iter().rev().cloned().collect();
    state.update(Message::Order(String::new(), reversed.clone()));
    assert_eq!(reversed, state.library.favorites().cloned().collect::<Vec<_>>());
    state.update(Message::Shift(ids[0].clone(), -1));
    assert_eq!(1, state.library.favorites().position(|id| *id == ids[0]).unwrap());
    state.update(Message::Open(Sheet::Group(String::new(), Some(ids[1].clone()))));
    state.update(Message::Type(Field::Name, "  Morgen ".into()));
    state.update(Message::NameGroup);
    assert!(see(&state, DESK).find("Morgen").is_ok());
    assert!(state.library.groups.iter().any(|g| g.name == "Morgen" && g.ids == [ids[1].clone()]));
    state.update(Message::DropGroup("Morgen".into()));
    assert_eq!(3, state.library.favorites().count());
    // Ein Sender, der heute im Katalog fehlt, geht beim Ordnen nicht verloren.
    state.library.groups[0].ids.push("verschwunden".into());
    state.update(Message::Order(String::new(), ids.clone()));
    assert_eq!(4, state.library.favorites().count());
}

#[test]
fn metered_networks_are_respected() {
    let mut state = state("de");
    playing(&mut state, 0, "");
    state.update(Message::Set(Change::UnmeteredOnly(true)));
    let done = state.update(Message::Tick(Clock { metered: true, ..clock() }));
    assert!(done.iter().any(|a| matches!(a, Action::Engine(Command::Stop))));
    assert!(!done.iter().any(|a| matches!(a, Action::Popular | Action::Update | Action::Air(_) | Action::Song(_))));
    state.now.phase = Phase::Idle;
    let id = state.catalog.stations[1].id.clone();
    assert!(played(&state.update(Message::Play(id.clone()))).is_none());
    assert!(see(&state, DESK).find(state.texts.blocked).is_ok());
    state.update(Message::Set(Change::UnmeteredOnly(false)));
    assert!(played(&state.update(Message::Play(id))).is_some());
}

#[test]
fn the_last_station_continues_once_the_network_is_known() {
    let start = |metered: bool, unmetered_only: bool| {
        let mut library = Library::default();
        library.remember(&shipped().stations[4].id);
        library.settings.onboarded = true;
        library.settings.autoplay = true;
        library.settings.unmetered_only = unmetered_only;
        let mut state = State::new(library, Profile::default(), Popular::default(), shipped(), clock());
        assert!(played(&state.begin()).is_none());
        let first = played(&state.update(Message::Tick(Clock { metered, ..clock() }))).map(|s| s.id.clone());
        assert!(played(&state.update(Message::Tick(clock()))).is_none(), "nur beim Start");
        first
    };
    assert_eq!(Some(shipped().stations[4].id.clone()), start(true, false));
    assert_eq!(None, start(true, true));
}

#[test]
fn lists_are_renewed_on_time_and_not_more_often() {
    let mut state = state("de");
    let count = |list: Vec<Action>| (list.iter().filter(|a| matches!(a, Action::Popular)).count(), list.iter().filter(|a| matches!(a, Action::Update)).count());
    assert_eq!((1, 1), count(state.update(Message::Tick(clock()))));
    assert_eq!((0, 0), count(state.update(Message::Tick(clock()))));
    // Nach einem Fehlschlag erst später wieder.
    state.update(Message::Popular(None));
    let later = |hours: i64| Message::Tick(Clock { now: NOW + hours * HOUR, ..clock() });
    assert_eq!((1, 1), count(state.update(later(2))));
    state.update(Message::Popular(Some(vec!["x".into()])));
    state.update(Message::Catalog(Some(Box::new(shipped()))));
    assert_eq!((0, 0), count(state.update(later(2))));
    assert_eq!((1, 0), count(state.update(later(4))));
    assert_eq!((1, 1), count(state.update(later(30))));
}

#[test]
fn learning_can_be_seen_switched_off_and_deleted() {
    let mut state = on("de", Tab::Settings);
    let listen = |state: &mut State, from: u64| (0..120).for_each(|i| drop(state.update(Message::Tick(Clock { steady: (from + i) * 5000, ..clock() }))));
    playing(&mut state, 0, "");
    listen(&mut state, 0);
    assert!(state.learned && !state.taste.is_empty());
    state.update(Message::Doomed(Doom::Learned));
    assert!(state.taste.is_empty());
    state.update(Message::Set(Change::Personal(false)));
    listen(&mut state, 1000);
    assert!(state.taste.is_empty());
    assert!(!state.library.backup().contains("minutes"));
}

#[test]
fn own_stations_are_added_tried_and_removed() {
    let mut state = on("de", Tab::Settings);
    let all = state.stations.len();
    state.update(Message::Open(Sheet::Missing));
    state.update(Message::Type(Field::Name, "Radio \"Zuhause\"".into()));
    for wrong in ["", "kein radio", "ftp://a.ch/x", "localhost"] {
        state.update(Message::Type(Field::Address, wrong.into()));
        assert_eq!(None, state.stream(), "{wrong}");
    }
    state.update(Message::Type(Field::Address, "stream.example.ch/live.mp3".into()));
    let tried = state.update(Message::TryOwn);
    assert_eq!("https://stream.example.ch/live.mp3", played(&tried).unwrap().url);
    assert!(state.library.recent.is_empty(), "Ausprobiertes gehört noch nicht dazu");
    let [Action::Open(link)] = &state.update(Message::Suggest)[..] else { panic!() };
    assert!(link.starts_with("https://github.com/AlphaMiro9/swissecho/issues/new?title=Fehlender+Sender"), "{link}");
    state.update(Message::Type(Field::Address, "stream.example.ch/live.mp3".into()));
    state.update(Message::AddOwn);
    assert_eq!(all + 1, state.stations.len());
    state.update(Message::Doomed(Doom::Own));
    assert_eq!(all, state.stations.len());
}

#[test]
fn a_backup_from_the_phone_arrives_completely() {
    let mut phone = Library::default();
    let ids: Vec<_> = shipped().stations[..2].iter().map(|s| s.id.clone()).collect();
    ids.iter().for_each(|id| phone.toggle_favorite(id));
    phone.own.push(Own { name: "Eigenes".into(), url: "https://a.ch/x.mp3".into() });
    phone.toggle_saved(Played { time: NOW, station: "Radio Swiss Pop".into(), title: "Lied".into() });
    phone.settings.region = Some(Region::It);
    phone.settings.genres = vec!["Rock".into()];
    let mut state = on("fr", Tab::Settings);
    state.update(Message::Imported(Some(phone.backup())));
    assert_eq!(ids, state.library.favorites().cloned().collect::<Vec<_>>());
    assert!(state.stations.iter().any(|s| s.name == "Eigenes") && state.library.is_saved("Lied"));
    assert_eq!((phone.settings.region, &phone.settings.genres), (state.settings().region, &state.settings().genres));
    assert_eq!(state.texts.backup_done, state.notice.as_ref().unwrap().0);
    state.update(Message::Imported(Some("{}{".into())));
    assert_eq!(state.texts.backup_failed, state.notice.as_ref().unwrap().0);
    assert_eq!(2, state.library.favorites().count());
}

#[test]
fn titles_are_collected_and_kept() {
    let mut state = state("de");
    playing(&mut state, 0, "Patent Ochsner - Bälpmoos");
    playing(&mut state, 0, "Patent Ochsner - Bälpmoos");
    assert_eq!(1, state.library.history.len());
    state.update(Message::Open(Sheet::Titles(false)));
    let title = state.library.history[0].title.clone();
    click(&mut state, DESK, &title);
    let label = state.texts.open_spotify;
    let done = click(&mut state, DESK, label);
    assert!(matches!(&done[..], [Action::Open(url)] if url.starts_with("https://open.spotify.com/search/Patent%20Ochsner")), "{done:?}");
    assert!(state.sheet.is_none());
}

const DAY: i64 = 24 * HOUR;

fn podcast(i: usize) -> Show {
    let names = ["Echo der Zeit", "Hotel Matze", "Ein Podcast mit einem ausgesprochen langen Namen über Gott und die Welt", "Verbrechen", "Zivadiliring", "Lanz + Precht"];
    Show { id: format!("itunes:{i}"), title: names[i % 6].into(), lead: "Die Hintergrundsendung: Vertieftes und Eingeordnetes zu den wichtigsten Themen des Tages, von Montag bis Sonntag.".into(), image: format!("https://bild.example/{i}") }
}

fn episodes(i: usize) -> Vec<Episode> {
    let titles = ["Tessiner SVP muss um Ständeratssitz kämpfen", "Kurz", "Eine Folge mit einem Titel, der so lang ist, dass er auf keinem Bildschirm in zwei Zeilen Platz findet und abgeschnitten wird"];
    let one = |n: usize| Episode {
        id: format!("folge-{i}-{n}"),
        title: format!("{} {n}", titles[n % 3]),
        show: podcast(i).title,
        time: NOW - n as i64 * DAY - HOUR,
        duration: (12 + 17 * n as i64) * 60_000,
        url: format!("https://ton.example/{i}/{n}.mp3"),
        notes: "<p>Themen dieser Sendung:</p><ul><li>Erstens</li><li>Zweitens</li></ul><p>Mehr auf <a href=\"https://www.example.ch/sendung\">unserer Seite</a> oder https://example.ch.</p>".into(),
        ..Default::default()
    };
    (0..9).map(one).collect()
}

fn item(i: usize, n: usize) -> Box<Item> {
    Box::new(Item { show: podcast(i), episode: episodes(i)[n].clone() })
}

fn clip(actions: &[Action]) -> Option<&Clip> {
    actions.iter().find_map(|a| if let Action::Engine(Command::Episode(clip)) = a { Some(&**clip) } else { None })
}

fn pod(state: &mut State, message: Pod) -> Vec<Action> {
    state.update(Message::Pod(message))
}

/// Meldung der Wiedergabe zur laufenden Folge.
fn heard(state: &mut State, phase: Phase, position: u32, over: Option<Over>) {
    let url = state.clip.as_ref().map(|clip| clip.episode.url.clone());
    state.update(Message::Now(Box::new(Snapshot { phase, clip: url, position, duration: 720, over, ..Default::default() })));
}

#[test]
fn an_episode_continues_where_it_stopped() {
    let mut state = state("de");
    playing(&mut state, 0, "Interpret - Lied");
    let done = pod(&mut state, Pod::Play(item(0, 0)));
    assert_eq!(0.0, clip(&done).unwrap().from);
    assert!(done.iter().any(|a| matches!(a, Action::Episodes(_))), "für «Weitere Folgen»");
    assert!(state.now.station.is_none() && state.song().is_none());
    // Eine späte Meldung des Senders bringt ihn nicht zurück.
    playing(&mut state, 0, "Interpret - Lied");
    assert!(state.now.station.is_none() && see(&state, PHONE).find("Echo der Zeit").is_ok());
    heard(&mut state, Phase::Playing, 300, None);
    state.update(Message::Seek(400.0));
    assert!(matches!(state.update(Message::Sought)[..], [Action::Engine(Command::Seek(400.0))]));
    heard(&mut state, Phase::Paused, 405, None);
    let first = state.catalog.stations[0].id.clone();
    assert!(played(&state.update(Message::Play(first))).is_some() && state.clip.is_none());
    assert_eq!(1, state.begun().count());
    assert_eq!(405.0, clip(&pod(&mut state, Pod::Play(item(0, 0)))).unwrap().from);
    heard(&mut state, Phase::Playing, 410, None);
    // Nochmals darauf gedrückt hält an.
    assert!(matches!(pod(&mut state, Pod::Play(item(0, 0)))[..], [Action::Engine(Command::Pause)]));
    heard(&mut state, Phase::Idle, 720, Some(Over::Finished));
    assert_eq!(0, state.begun().count());
    assert_eq!(0.0, clip(&state.update(Message::Toggle)).unwrap().from, "zu Ende gehört beginnt von vorn");
    // Nach einem Fehler bleibt die Stelle.
    heard(&mut state, Phase::Playing, 200, None);
    heard(&mut state, Phase::Idle, 200, Some(Over::Broken));
    assert_eq!(200_000, state.library.position(&episodes(0)[0].url));
    assert_eq!(state.texts.load_failed, state.notice.as_ref().unwrap().0);
}

#[test]
fn an_address_is_looked_up_only_when_needed() {
    let mut state = state("de");
    let mut bare = item(0, 0);
    bare.episode.url.clear();
    let done = pod(&mut state, Pod::Play(bare.clone()));
    assert!(clip(&done).is_none() && done.iter().any(|a| matches!(a, Action::Sound(_, false))));
    state.update(Message::Now(Box::default()));
    assert_eq!(Phase::Connecting, state.now.phase);
    // Inzwischen läuft etwas anderes: Die Antwort kommt zu spät.
    let mut late = on("de", Tab::Home);
    pod(&mut late, Pod::Play(bare.clone()));
    pod(&mut late, Pod::Play(item(1, 0)));
    assert!(pod(&mut late, Pod::Sound(bare.clone(), false, Some("https://a.ch/x.mp3".into()))).is_empty());
    let done = pod(&mut state, Pod::Sound(bare.clone(), false, Some("https://a.ch/x.mp3".into())));
    assert_eq!("https://a.ch/x.mp3", clip(&done).unwrap().url);
    assert!(!state.is_new(&bare.episode));
    state.now.phase = Phase::Idle;
    pod(&mut state, Pod::Play(bare.clone()));
    pod(&mut state, Pod::Sound(bare, false, None));
    assert_eq!((Phase::Idle, state.texts.load_failed), (state.now.phase, &*state.notice.as_ref().unwrap().0));
}

#[test]
fn downloads_survive_a_restart_and_play_without_network() {
    let mut state = state("de");
    state.shows.folder = "/daten".into();
    let done = pod(&mut state, Pod::Fetch(item(0, 0)));
    let [Action::Fetch(file, url)] = &done[..] else { panic!("{done:?}") };
    assert_eq!(&episodes(0)[0].url, url);
    assert!(pod(&mut state, Pod::Fetch(item(0, 0))).is_empty(), "schon unterwegs");
    // Neustart mitten im Laden: Es geht mit derselben Datei weiter, aber erst, wenn das Netz bekannt ist.
    let saved = serde_json::to_string(&state.library).unwrap();
    let mut state = State::new(serde_json::from_str(&saved).unwrap(), Profile::default(), Popular::default(), shipped(), clock());
    state.shows.folder = "/daten".into();
    let begun = state.begin();
    assert!(begun.iter().any(|a| matches!(a, Action::Fetch(f, _) if f == file)) && begun.iter().any(|a| matches!(a, Action::Hold(true))));
    state.library.settings.unmetered_only = true;
    let first = state.update(Message::Tick(Clock { metered: true, ..clock() }));
    assert!(first.iter().any(|a| matches!(a, Action::Hold(true))) && !first.iter().any(|a| matches!(a, Action::Hold(false))));
    assert!(state.update(Message::Tick(clock())).iter().any(|a| matches!(a, Action::Hold(false))));
    pod(&mut state, Pod::Report(Report::Progress(file.clone(), 0.4)));
    state.update(Message::Go(Tab::Podcasts));
    assert!(see(&state, DESK).find("Lädt · 40 %").is_ok() || see(&state, DESK).find(format!("{} · 40 %", state.texts.download_running).as_str()).is_ok());
    pod(&mut state, Pod::Report(Report::Done(file.clone())));
    // Geladenes spielt auch, wenn das Netz Daten kostet; anderes nicht.
    state.update(Message::Tick(Clock { metered: true, ..clock() }));
    let done = pod(&mut state, Pod::Play(item(0, 0)));
    assert_eq!(Some(std::path::Path::new("/daten").join(file)), clip(&done).unwrap().file);
    assert!(clip(&pod(&mut state, Pod::Play(item(0, 1)))).is_none() && state.blocked);
    let dropped = pod(&mut state, Pod::Drop(file.clone()));
    assert!(matches!(&dropped[..], [Action::Drop(f)] if f == file) && state.library.downloads.is_empty());
    // Eine späte Meldung bringt nichts zurück.
    pod(&mut state, Pod::Report(Report::Progress(file.clone(), 0.9)));
    assert!(state.shows.progress.is_empty());
    pod(&mut state, Pod::Fetch(item(0, 2)));
    let file = state.library.downloads[0].file.clone();
    pod(&mut state, Pod::Report(Report::Failed(file)));
    assert!(state.library.downloads.is_empty() && state.notice.is_some());
}

#[test]
fn the_inbox_shows_what_is_new() {
    let mut state = on("de", Tab::Podcasts);
    let asked = pod(&mut state, Pod::Follow(podcast(0)));
    assert!(matches!(&asked[..], [Action::Inbox(shows)] if shows.len() == 1));
    pod(&mut state, Pod::Inbox(Some(vec![(podcast(0), episodes(0))])));
    assert_eq!(9, state.unheard());
    // Auf der Startseite höchstens zwei vom selben Podcast.
    assert_eq!(2, state.fresh().len());
    state.update(Message::Go(Tab::Home));
    let first = episodes(0)[0].title.clone();
    assert!(see(&state, DESK).find(state.texts.your_podcasts).is_ok());
    state.update(Message::Go(Tab::Podcasts));
    click(&mut state, DESK, "9 neu");
    assert_eq!(Some(&Place::Inbox), state.shows.path.last());
    assert!(clip(&click(&mut state, DESK, &first)).is_some());
    assert_eq!(8, state.unheard());
    pod(&mut state, Pod::Clear(episodes(0)[1].url.clone()));
    assert_eq!((7, 8), (state.unheard(), state.inbox().len()));
    let label = state.texts.inbox_all_heard;
    click(&mut state, DESK, label);
    assert_eq!((0, 8), (state.unheard(), state.inbox().len()));
    // Ein Ausfall nimmt nicht weg, was schon da ist.
    pod(&mut state, Pod::Inbox(None));
    assert_eq!(8, state.inbox().len());
    pod(&mut state, Pod::Follow(podcast(0)));
    assert!(state.inbox().is_empty() && state.library.podcasts.is_empty());
}

#[test]
fn podcasts_are_found_opened_and_left_again() {
    let mut state = on("de", Tab::Podcasts);
    let need = |state: &mut State| pod(state, Pod::Need(Topic::News));
    assert!(matches!(need(&mut state)[..], [Action::Chart(Topic::News)]));
    assert!(need(&mut state).is_empty(), "schon unterwegs");
    pod(&mut state, Pod::Chart(Topic::News, None));
    assert!(matches!(need(&mut state)[..], [Action::Chart(Topic::News)]), "nach einem Fehler nochmals");
    pod(&mut state, Pod::Chart(Topic::Top, Some((0..30).map(podcast).collect())));
    pod(&mut state, Pod::Scroll(120.0));
    let done = click(&mut state, DESK, "Echo der Zeit");
    assert!(matches!(&done[..], [Action::Episodes(show)] if show.id == "itunes:0"));
    pod(&mut state, Pod::Episodes("itunes:0".into(), None));
    let label = state.texts.retry;
    assert!(matches!(&click(&mut state, DESK, label)[..], [Action::Episodes(_)]));
    pod(&mut state, Pod::Episodes("itunes:0".into(), Some((podcast(0), Vec::new()))));
    assert!(see(&state, DESK).find(state.texts.episodes_empty).is_ok());
    assert!(matches!(pod(&mut state, Pod::Back)[..], [Action::Return(120.0)]), "zurück an dieselbe Stelle");
    // Von Thema zu Thema wächst der Weg zurück nicht.
    pod(&mut state, Pod::Open(Place::Topic(Topic::News)));
    pod(&mut state, Pod::Open(Place::Topic(Topic::Sport)));
    assert_eq!(1, state.shows.path.len());
    pod(&mut state, Pod::Open(Place::Search));
    assert!(pod(&mut state, Pod::Search("e".into())).is_empty());
    let [Action::Rest(early)] = pod(&mut state, Pod::Search("ec".into()))[..] else { panic!() };
    let [Action::Rest(late)] = pod(&mut state, Pod::Search("echo ".into()))[..] else { panic!() };
    assert!(pod(&mut state, Pod::Rested(early)).is_empty());
    assert!(matches!(&pod(&mut state, Pod::Rested(late))[..], [Action::Find(text)] if text == "echo"));
    pod(&mut state, Pod::Found("ec".into(), Some(vec![podcast(1)])));
    assert_eq!(Some(&Load::Wait), state.shows.hits.as_ref(), "Antwort auf eine alte Frage");
    pod(&mut state, Pod::Found("echo".into(), Some(Vec::new())));
    assert!(see(&state, DESK).find(state.texts.podcasts_none).is_ok());
}

#[test]
fn metered_networks_fetch_no_podcasts() {
    let mut state = on("de", Tab::Podcasts);
    state.library.toggle_follow(podcast(0));
    state.library.settings.unmetered_only = true;
    let done = state.update(Message::Tick(Clock { metered: true, ..clock() }));
    assert!(!done.iter().any(|a| matches!(a, Action::Inbox(_) | Action::Hold(false))));
    for message in [Pod::Need(Topic::Top), Pod::Look("https://a/b".into()), Pod::Open(Place::Show(podcast(1))), Pod::Open(Place::Inbox)] {
        assert!(pod(&mut state, message.clone()).is_empty(), "{message:?}");
    }
    pod(&mut state, Pod::Open(Place::Show(podcast(1))));
    assert!(see(&state, DESK).find(state.texts.blocked).is_ok());
}

#[test]
fn podcasts_are_learned_apart_from_stations() {
    let mut state = state("de");
    pod(&mut state, Pod::Play(item(0, 0)));
    heard(&mut state, Phase::Playing, 1, None);
    (0..900).for_each(|i| drop(state.update(Message::Tick(Clock { steady: i * 5000, ..clock() }))));
    let shows = state.taste.shows(state.clock.moment);
    assert_eq!(vec![("itunes:0".to_owned(), "Echo der Zeit".to_owned())], shows);
    assert!(state.podcasts_first());
    state.update(Message::Set(Change::Personal(false)));
    assert!(!state.podcasts_first());
}

fn show(state: &mut State, title: &str, station: usize) {
    let id = state.catalog.stations[station].id.clone();
    let show = |title: &str, start, end| Some(Airing { title: title.into(), start: NOW + start * HOUR, end: NOW + end * HOUR });
    state.aired.insert(id, [show(title, -1, 1), show("Nachrichten und Wetter", 1, 2)]);
}

/// Bilder zum Anschauen: cargo test -p swissecho -- --ignored bilder
/// Samstag, 9 Uhr und so viele Sekunden.
fn at(seconds: i64) -> Clock {
    Clock { now: NOW + seconds * 1000, steady: seconds as u64 * 1000, seconds: (9 * 3600 + seconds) as u32, ..clock() }
}

fn woken(actions: &[Action]) -> Option<Option<&str>> {
    actions.iter().find_map(|a| match a {
        Action::Engine(Command::Wake(station)) => Some(station.as_deref().map(|s| s.id.as_str())),
        _ => None,
    })
}

#[test]
fn the_alarm_rings_on_time_and_snoozes() {
    let mut state = state("de");
    let id = state.catalog.stations[4].id.clone();
    state.update(Message::Set(Change::AlarmStation(id.clone())));
    state.update(Message::Set(Change::AlarmTime(9 * 60 + 1)));
    assert!(!state.stays());
    state.update(Message::Set(Change::Alarm(true)));
    assert_eq!(Some(NOW + 60_000), state.alarm_due);
    // Mit gestelltem Wecker darf das Fenster zu, und der Computer schläft nicht ein.
    assert!(state.stays() && state.face(None).awake);
    assert_eq!(None, woken(&state.update(Message::Tick(at(58)))));
    let rung = state.update(Message::Tick(at(60)));
    assert_eq!(Some(Some(id.as_str())), woken(&rung));
    assert!(rung.iter().any(|a| matches!(a, Action::Raise(_))));
    // Er läutet einmal und erst am nächsten Tag wieder.
    assert_eq!(None, woken(&state.update(Message::Tick(at(62)))));
    assert_eq!(Some(NOW + 60_000 + 24 * HOUR), state.alarm_due);

    state.update(Message::Now(Box::new(Snapshot { phase: Phase::Playing, alarm: true, ..Default::default() })));
    let done = { let label = state.texts.snooze; click(&mut state, PHONE, label) };
    assert!(matches!(done[..], [Action::Engine(Command::Stop)]));
    state.update(Message::Now(Box::default()));
    assert_eq!(None, woken(&state.update(Message::Tick(at(660)))));
    assert!(woken(&state.update(Message::Tick(at(662)))).is_some());
    assert_eq!(0, state.settings().alarm_snooze);
}

#[test]
fn an_alarm_without_days_rings_once() {
    let mut state = state("de");
    for change in [Change::Alarm(true), Change::AlarmTime(9 * 60 + 1)].into_iter().chain((0..7).map(Change::AlarmDay)) {
        state.update(Message::Set(change));
    }
    assert!(woken(&state.update(Message::Tick(at(61)))).is_some());
    assert_eq!((false, None), (state.settings().alarm, state.alarm_due));
}

#[test]
fn a_missed_alarm_rings_late_but_not_hours_later() {
    for (slept, rings) in [(600, true), (3600, false)] {
        let mut state = state("de");
        state.update(Message::Set(Change::AlarmTime(9 * 60 + 1)));
        state.update(Message::Set(Change::Alarm(true)));
        assert_eq!(rings, woken(&state.update(Message::Tick(at(60 + slept)))).is_some(), "{slept}");
        assert_eq!(Some(NOW + 60_000 + 24 * HOUR), state.alarm_due);
    }
}

#[test]
fn the_alarm_costs_no_data() {
    let mut state = state("de");
    for change in [Change::UnmeteredOnly(true), Change::AlarmTime(9 * 60 + 1), Change::Alarm(true)] {
        state.update(Message::Set(change));
    }
    // Der eingebaute Ton kommt trotzdem.
    assert_eq!(Some(None), woken(&state.update(Message::Tick(Clock { metered: true, ..at(61) }))));
}

#[test]
fn a_newer_version_is_fetched_on_request_and_only_then() {
    let mut state = state("de");
    let t = state.texts;
    let label = crate::texts::fill(t.new_version, &["99.0.0"]);
    assert!(see(&state, DESK).find(label.as_str()).is_err());
    state.catalog.app = "99.0.0".into();
    for tab in [Tab::Home, Tab::Settings] {
        state.update(Message::Go(tab));
        assert!(see(&state, DESK).find(label.as_str()).is_ok());
    }
    // Im Flatpak kann die App das nicht selbst.
    assert!(matches!(&click(&mut state, DESK, t.app_update_go)[..], [Action::Open(link)] if link.ends_with("/releases/latest")));

    state.parcel = Some("_amd64.deb");
    // Auch eine neue Version kostet Daten.
    state.library.settings.unmetered_only = true;
    state.clock.metered = true;
    assert!(state.update(Message::Renew).is_empty());
    assert_eq!(state.upgrade, Upgrade::Idle);
    state.clock.metered = false;
    assert!(matches!(&click(&mut state, DESK, t.app_update_go)[..], [Action::Renew("_amd64.deb")]));
    assert!(state.update(Message::Renew).is_empty(), "läuft schon");
    assert!(matches!(&click(&mut state, DESK, t.cancel)[..], [Action::KeepOld]));
    state.update(Message::Upgrade(Upgrade::Failed));
    assert!(matches!(&click(&mut state, DESK, t.retry)[..], [Action::Renew(_)]));
    state.update(Message::Upgrade(Upgrade::Ready));
    assert!(matches!(&click(&mut state, DESK, t.restart)[..], [Action::Restart]));
}

#[test]
fn donations_open_the_page_or_copy_the_address() {
    let mut state = state("de");
    state.update(Message::Go(Tab::Settings));
    let tall = Size::new(360.0, 4000.0);
    assert!(draw(state.view(), tall).find(state.texts.donate).is_ok());
    let done = click(&mut state, tall, "Buy Me a Coffee");
    assert!(matches!(&done[..], [Action::Open(link)] if link == "https://buymeacoffee.com/alphamiro"));
    let done = state.update(Message::Copy(swissecho_core::support::LIGHTNING.into()));
    assert!(matches!(&done[..], [Action::Copy(address)] if address == "m.g@cake.cash"));
}

fn away(level: f32, fixed: bool) -> Option<Remote> {
    Some(Remote { name: "Stube".into(), level, fixed })
}

#[test]
fn a_chromecast_is_found_chosen_and_left() {
    let mut state = state("de");
    playing(&mut state, 0, "");
    let own = state.settings().volume;
    state.open = true;
    state.update(Message::Open(Sheet::Cast));
    assert!(see(&state, DESK).find(state.texts.cast_searching).is_ok());
    let device = Device { name: "Stube".into(), address: ([192, 168, 1, 5], 8009).into() };
    state.update(Message::Devices(vec![device.clone()]));
    let done = click(&mut state, DESK, "Stube");
    assert!(matches!(&done[..], [Action::Engine(Command::Cast(Some(chosen)))] if *chosen == device));

    state.now.cast = away(0.4, false);
    assert_eq!(0.4, state.face(None).volume);
    // Der Regler stellt das Gerät, nicht den Computer.
    assert!(matches!(state.update(Message::Volume(0.6))[..], [Action::Engine(Command::Level(_))]));
    assert_eq!((0.6, own), (state.level(), state.settings().volume));
    click(&mut state, PHONE, "Stube");
    let done = { let label = state.texts.cast_home; click(&mut state, PHONE, label) };
    assert!(matches!(done[..], [Action::Engine(Command::Cast(None))]));
    state.update(Message::Now(Box::new(Snapshot { left: Some("Stube".into()), ..Default::default() })));
    assert_eq!("Stube ist getrennt", state.notice.as_ref().unwrap().0);
}

#[test]
fn media_keys_do_what_they_say() {
    let mut state = state("de");
    playing(&mut state, 0, "Büne Huber - Bälpmoos");
    let now = state.face(None).now.unwrap();
    assert_eq!(("Büne Huber - Bälpmoos", state.catalog.stations[0].name.as_str(), true), (now.title.as_str(), now.detail.as_str(), now.dial));
    // «Abspielen» hält nichts an, was schon läuft.
    assert!(state.update(Message::Press(Press::Play)).is_empty());
    assert!(matches!(state.update(Message::Press(Press::Pause))[..], [Action::Engine(Command::Pause)]));
    state.now.phase = Phase::Paused;
    assert!(state.stays() && !state.face(None).awake);
    assert!(matches!(state.update(Message::Press(Press::Play))[..], [Action::Engine(Command::Resume)]));
    assert!(matches!(state.update(Message::Press(Press::Dial(1)))[..], [Action::Settle(_)]));
    state.update(Message::Now(Box::default()));
    assert!(state.face(None).now.is_none() && !state.stays());
}

#[test]
fn an_episode_tells_the_system_its_length() {
    let mut state = on("de", Tab::Podcasts);
    pod(&mut state, Pod::Play(item(0, 0)));
    heard(&mut state, Phase::Playing, 300, None);
    let now = state.face(None).now.unwrap();
    assert_eq!((300, false), (now.position, now.dial));
    assert!(now.length > 0 && now.detail == podcast(0).title);
    assert!(matches!(state.update(Message::Press(Press::Seek(60.0)))[..], [Action::Engine(Command::Seek(_))]));
}

#[test]
#[ignore = "nur zum Anschauen"]
fn bilder() {
    let to = &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/bilder");
    let build = |look: &str| {
        let mut state = state(if look == "titel" { "fr" } else { "de" });
        let ids: Vec<_> = [0, 5, 17, 60, 90, 130, 200].map(|i| state.catalog.stations[i].id.clone()).into();
        ids.iter().for_each(|id| state.library.toggle_favorite(id));
        ids.iter().rev().for_each(|id| state.library.remember(id));
        state.update(Message::Move(ids[5].clone(), "Am Morgen".into()));
        state.update(Message::Move(ids[6].clone(), "Am Morgen".into()));
        state.library.settings.canton = "BE".into();
        // Für die Produktseite; sonst zeigen die Bilder absichtlich zu lange Titel.
        let shop = look.starts_with("laden");
        show(&mut state, if shop { "Jazz am Morgen" } else { "Persönlich mit ausgesprochen langem Titel der Sendung" }, 0);
        show(&mut state, "Rendez-vous", 5);
        playing(&mut state, 3, if shop { "Die Moldau - Bedřich Smetana" } else { "Ein ausgesprochen langer Titel, der auf keinem Bildschirm ganz Platz findet - Interpret" });
        state.now.behind = 75;
        for (i, id) in ids[..4].iter().enumerate() {
            state.taste.listen(Taste::Station, id, "", 40.0, Moment::new(20_000, 9 + 4 * i as u32, false));
        }
        state.recordings = vec!["/Musik/SwissEcho/Radio Swiss Pop 2026-12-26 09.15.00.aac".into(), "/Musik/SwissEcho/SRF 3 2026-12-24 20.00.12.mp3".into()];
        let sheet = |state: &mut State, sheet| drop(state.update(Message::Open(sheet)));
        match look {
            "start" | "laden" => {}
            "kacheln" => drop(state.update(Message::Go(Tab::Discover))),
            "liste" => {
                state.update(Message::Go(Tab::Discover));
                state.library.settings.tiles = false;
            }
            "favoriten" => drop(state.update(Message::Go(Tab::Favorites))),
            "karte" | "ladenkarte" => drop(state.update(Message::Go(Tab::Map))),
            "kartensuche" => {
                state.update(Message::Go(Tab::Map));
                state.calm = true;
                state.update(Message::MapSearch("zürich".into()));
            }
            "einstellungen" => drop(state.update(Message::Go(Tab::Settings))),
            "neu" | "neulaedt" | "spenden" => {
                state.catalog.app = "1.3.0".into();
                state.parcel = Some("_amd64.deb");
                if look != "neu" {
                    state.update(Message::Go(Tab::Settings));
                    state.upgrade = Upgrade::Loading(0.4);
                }
            }
            "einrichtung" => state.library.settings.onboarded = false,
            "einrichtung2" => {
                state.library.settings.onboarded = false;
                state.update(Message::Setup(Some(None)));
            }
            "player" => state.open = true,
            "schmal" => state.library.settings.rail_folded = true,
            "breit" => {
                state.library.settings.rail_folded = true;
                state.library.settings.panel_folded = true;
            }
            "geraete" => {
                sheet(&mut state, Sheet::Cast);
                state.update(Message::Peers(phone(true)));
                state.devices = ["Stube", "Küche mit einem ausgesprochen langen Namen am Kühlschrank", "Büro"].map(|name| Device { name: name.into(), address: ([192, 168, 1, 5], 8009).into() }).into();
            }
            "verbinden" => {
                sheet(&mut state, Sheet::Connect);
                state.update(Message::Peers(View { link: Some(link()), ..phone(false) }));
            }
            "gekoppelt" => sheet(&mut state, Sheet::Shared(Some("Pixel 9 in der Küche".into()))),
            "vorschlag" => sheet(&mut state, Sheet::Pair),
            "verbunden" => {
                state.update(Message::Go(Tab::Settings));
                state.update(Message::Peers(phone(true)));
            }
            "trennen" => sheet(&mut state, Sheet::Confirm(Doom::Part("a".into(), "Pixel 9 in der Küche".into()))),
            "eingeklappt" => {
                state.open = true;
                state.library.settings.dial_folded = true;
            }
            "suche" => sheet(&mut state, Sheet::Cast),
            "fern" => {
                state.open = true;
                state.now.cast = away(0.4, false);
                state.now.available = 0;
            }
            "wecker" => {
                state.update(Message::Set(Change::AlarmDay(6)));
                state.update(Message::Set(Change::AlarmStation(ids[4].clone())));
                state.update(Message::Set(Change::Alarm(true)));
                state.library.settings.alarm_snooze = NOW + 600_000;
                state.update(Message::Go(Tab::Settings));
            }
            "laeutet" => state.now.alarm = true,
            "aufnahme" => {
                state.open = true;
                state.now.recording = Some(83);
                state.now.sleep = 28;
            }
            "menu" => sheet(&mut state, Sheet::Station(ids[0].clone(), Row::Favorites)),
            "klang" => sheet(&mut state, Sheet::Tone),
            "titel" => {
                (1..9).for_each(|i| state.library.toggle_saved(Played { time: NOW - i * 9 * HOUR, station: "Radio Swiss Pop".into(), title: format!("Interpret {i} - Lied") }));
                sheet(&mut state, Sheet::Titles(true));
            }
            "podcasts" | "thema" | "podcast" | "posteingang" | "folge" | "video" | "shownotes" | "tempo" | "sendung" => {
                for i in 0..30 {
                    let color = [(i * 37 % 256) as u8, (i * 91 % 200) as u8, 140];
                    let mut data = std::io::Cursor::new(Vec::new());
                    image::RgbImage::from_fn(360, 360, |x, y| image::Rgb(color.map(|c| c.saturating_add((x / 8 + y / 8) as u8)))).write_to(&mut data, image::ImageFormat::Jpeg).unwrap();
                    // Eines fehlt, damit auch das Kürzel zu sehen ist.
                    let picture = (i != 3).then(|| widget::image::Handle::from_bytes(data.into_inner()));
                    state.shows.pictures.insert(podcast(i).image, picture);
                }
                state.library.toggle_follow(podcast(2));
                state.library.toggle_follow(podcast(0));
                state.update(Message::Go(Tab::Podcasts));
                pod(&mut state, Pod::Inbox(Some(vec![(podcast(0), episodes(0)), (podcast(2), episodes(2))])));
                for topic in Topic::ALL {
                    pod(&mut state, Pod::Chart(topic, Some((0..30).map(podcast).collect())));
                }
                pod(&mut state, Pod::Episodes(podcast(0).id, Some((podcast(0), episodes(0)))));
                pod(&mut state, Pod::Fetch(item(0, 2)));
                let file = state.library.downloads[0].file.clone();
                pod(&mut state, Pod::Report(Report::Progress(file, 0.42)));
                pod(&mut state, Pod::Play(item(0, 2)));
                heard(&mut state, Phase::Playing, 300, None);
                match look {
                    "thema" => drop(pod(&mut state, Pod::Open(Place::Topic(Topic::News)))),
                    "podcast" => drop(pod(&mut state, Pod::Open(Place::Show(podcast(0))))),
                    "posteingang" => {
                        pod(&mut state, Pod::Heard(episodes(0)[1].url.clone()));
                        pod(&mut state, Pod::Open(Place::Inbox));
                    }
                    "folge" => {
                        state.open = true;
                        state.clip.as_mut().unwrap().episode.video = "https://e.org/v.m3u8".into();
                    }
                    "video" => {
                        let (width, height) = (640, 360);
                        let light = (0..width * height).map(|i| 40 + ((i % width) / 4 + (i / width) / 8) as u8);
                        let tone = |by: usize| (0..width * height / 4).map(move |i| 90 + ((i / by) % 70) as u8);
                        let planes = light.chain(tone(1)).chain(tone(width / 2)).collect();
                        state.screen = Screen::still(Picture { time: 0.0, width: width as u32, height: height as u32, planes });
                        state.update(Message::Film(Film::Open("https://e.org/v.m3u8".into())));
                    }
                    "shownotes" => drop(pod(&mut state, Pod::Notes(item(0, 0)))),
                    "tempo" => sheet(&mut state, Sheet::Speed),
                    "sendung" => {
                        playing(&mut state, 0, "");
                        state.clip = None;
                        playing(&mut state, 0, "");
                        let id = state.shown().unwrap().id.clone();
                        state.shows.of.insert(id, Load::Ready((0..12).map(podcast).collect()));
                        sheet(&mut state, Sheet::Programme);
                    }
                    _ => {}
                }
            }
            "fehlt" => sheet(&mut state, Sheet::Missing),
            "kanton" => sheet(&mut state, Sheet::Place),
            other => panic!("{other}"),
        }
        state
    };
    let looks = ["start", "kacheln", "liste", "favoriten", "karte", "kartensuche", "einstellungen", "neu", "neulaedt", "spenden", "einrichtung", "einrichtung2", "player", "aufnahme", "menu", "klang", "titel", "fehlt", "kanton", "podcasts", "thema", "podcast", "posteingang", "folge", "video", "shownotes", "tempo", "sendung", "geraete", "suche", "fern", "wecker", "laeutet", "verbinden", "gekoppelt", "vorschlag", "verbunden", "trennen", "eingeklappt", "schmal", "breit", "laden", "ladenkarte"];
    // Mit BILDER="start,player" nur diese.
    let wish = std::env::var("BILDER").unwrap_or_default();
    let looks: Vec<_> = looks.into_iter().filter(|look| wish.is_empty() || wish.split(',').any(|w| w == *look)).collect();
    let build = &build;
    std::thread::scope(|scope| {
        for mode in ["hell", "dunkel"] {
            for part in looks.chunks(4) {
                scope.spawn(move || {
                    for look in part {
                        for (width, height) in [(360.0, 640.0), (800.0, 600.0), (1240.0, 800.0)] {
                            let state = build(look);
                            // Diese Abschnitte stehen weit unten.
                            let height = if ["verbunden", "spenden"].contains(look) { 2900.0 } else { height };
                            let theme = if mode == "hell" { cosmic::Theme::light() } else { cosmic::Theme::dark() };
                            let picture = draw(state.view(), Size::new(width, height)).snapshot(&theme).unwrap();
                            assert!(picture.matches_image(to.join(format!("{look}-{mode}-{width}"))).unwrap());
                        }
                    }
                });
            }
        }
    });
}

/// Zwei ganze Programme, von der Einladung bis zum gleichen Stand; nur Fenster und Platte fehlen.
#[test]
fn two_apps_meet_and_stay_the_same() {
    use crate::peers::Bridge;
    use swissecho_sync::Service;
    struct App {
        name: &'static str,
        state: State,
        service: Service,
        news: tokio::sync::mpsc::UnboundedReceiver<Message>,
        folder: std::path::PathBuf,
        /// Was die Wiedergabe tun sollte, und was vom gemeinsamen Spielen kam.
        commands: Vec<Command>,
        duet: Vec<News>,
    }
    let app = |name: &'static str| {
        let folder = std::env::temp_dir().join(format!("swissecho-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        for one in ["Podcasts", "Musik"] {
            std::fs::create_dir_all(folder.join(one)).unwrap();
        }
        let (send, news) = tokio::sync::mpsc::unbounded_channel();
        let service = Service::start(folder.join("geraete.json"), name, std::sync::Arc::new(Bridge { to: send, podcasts: folder.join("Podcasts"), recordings: folder.join("Musik") }));
        // Der Test bleibt auf diesem Rechner.
        service.reach(false);
        App { name, state: state("de"), service, news, folder, commands: Vec::new(), duet: Vec::new() }
    };
    fn until(apps: &mut [App; 2], what: &str, test: impl Fn(&[App; 2]) -> bool) {
        let start = std::time::Instant::now();
        while !test(apps) {
            assert!(start.elapsed().as_secs() < 25, "{what}: {:?}", apps.each_ref().map(|a| a.service.view()));
            for app in apps.iter_mut() {
                while let Ok(message) = app.news.try_recv() {
                    // Das Handy ist hier nur nachgestellt: Es hat keinen Zustand, der mitspielt.
                    if let (Message::Duet(news), "Handy") = (&message, app.name) {
                        app.duet.push(news.clone());
                        continue;
                    }
                    for action in app.state.update(message) {
                        match action {
                            Action::Engine(command) => app.commands.push(command),
                            Action::Job(Job::Tell(now)) => app.service.say(Said::Now(now)),
                            Action::Job(Job::Apart) => app.service.apart(),
                            _ => {}
                        }
                    }
                }
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }
    let mut apps = [app("Pult"), app("Handy")];
    let ids: Vec<_> = [40, 50, 60].map(|i| apps[0].state.catalog.stations[i].id.clone()).into();
    apps[0].state.library.toggle_favorite(&ids[0]);
    apps[1].state.library.toggle_favorite(&ids[1]);

    apps[0].state.update(Message::Open(Sheet::Connect));
    apps[0].service.invite();
    until(&mut apps, "Einladung", |a| a[0].state.peers.link.is_some());
    assert!(apps[0].state.code.is_some());
    let link = apps[0].state.peers.link.clone().unwrap();
    apps[1].service.join(&link);
    let same = |a: &[App; 2]| a[0].state.library.shared() == a[1].state.library.shared();
    until(&mut apps, "Verbinden", |a| same(a) && a.iter().all(|a| ids[..2].iter().all(|id| a.state.library.is_favorite(id))));
    // Das Blatt mit dem Code geht von selbst zu.
    until(&mut apps, "Blatt", |a| a[0].state.sheet == Some(Sheet::Shared(Some("Handy".into()))));

    // Danach reicht eine Änderung auf einem Gerät, auch das Entfernen.
    for app in &mut apps {
        app.state.clock.now += 60_000;
    }
    apps[1].state.library.toggle_favorite(&ids[0]);
    apps[1].state.library.toggle_favorite(&ids[2]);
    assert!(apps[1].state.note());
    apps[1].service.touch(true);
    until(&mut apps, "Änderung", |a| same(a) && !a[0].state.library.is_favorite(&ids[0]) && a[0].state.library.is_favorite(&ids[2]));

    // Auf Wunsch kommen auch geladene Folgen und Aufnahmen herüber.
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let song = apps[0].folder.join("Musik/SRF 3 2026-12-24.mp3");
    std::fs::write(&song, "Lied").unwrap();
    std::fs::File::options().write(true).open(&song).unwrap().set_modified(old).unwrap();
    std::fs::write(apps[1].folder.join("Podcasts/eins.audio"), "Folge").unwrap();
    let entry = Started { url: "https://a.ch/1.mp3".into(), title: "Eins".into(), ..Default::default() };
    apps[1].state.library.downloads.push(Download { id: "1".into(), entry, file: "eins.audio".into(), done: true });
    let choice = Choice { files: true, ..apps[0].state.ledger.choice() };
    apps[0].state.update(Message::Share(choice));
    apps[0].service.touch(true);
    let there = apps[1].folder.join("Musik/SRF 3 2026-12-24.mp3");
    until(&mut apps, "Dateien", |a| there.exists() && a[0].state.library.downloads.len() == 1 && a.iter().all(|a| !a.service.view().trading));
    assert!(apps[1].state.ledger.choice().files);
    assert_eq!("Lied", std::fs::read_to_string(there).unwrap());
    let got = &apps[0].state.library.downloads[0];
    assert!(got.done && got.entry.title == "Eins");
    assert_eq!("Folge", std::fs::read_to_string(apps[0].folder.join("Podcasts").join(&got.file)).unwrap());

    // Zusammen spielen: angefangen am Handy, der Ton kommt vom Computer.
    let pc = apps[1].service.view().devices[0].id.clone();
    apps[1].service.together(&pc, false);
    until(&mut apps, "Zusammen", |a| a[0].state.duet.is_some() && a[1].duet.iter().any(|n| matches!(n, News::Begun(_))));
    assert!(matches!(&apps[0].commands[..], [.., Command::Together(Some(p))] if p.side == Side::Both));
    let station = apps[0].state.catalog.stations[40].clone();
    apps[1].service.say(Said::Wish(Wish::Play(Media { url: station.url.clone(), title: "egal".into(), live: true, ..Default::default() })));
    apps[1].service.say(Said::Wish(Wish::Side(Side::Left)));
    until(&mut apps, "Wunsch", |a| {
        let last = a[1].duet.iter().rev().find_map(|n| if let News::Said(Said::Now(now)) = n { Some(now) } else { None });
        last.is_some_and(|now| now.side == Side::Left && now.media.as_ref().is_some_and(|m| m.url == station.url && m.title == station.name))
    });
    assert!(apps[0].commands.iter().any(|c| matches!(c, Command::Play(s) if s.id == station.id)));
    assert!(matches!(&apps[0].commands[..], [.., Command::Together(Some(p))] if p.side == Side::Left));
    apps[0].state.sheet = Some(Sheet::Cast);
    let mut page = see(&apps[0].state, DESK);
    assert!(page.find("Handy links, Computer rechts").is_ok() && page.find("Wieder einzeln spielen").is_ok());
    drop(page);
    apps[1].service.apart();
    until(&mut apps, "Ende", |a| a[0].state.duet.is_none() && matches!(a[1].duet.last(), Some(News::Ended(_))));
    assert!(matches!(apps[0].commands.last(), Some(Command::Together(None))));
    assert_eq!("Handy spielt nicht mehr mit", apps[0].state.notice.as_ref().unwrap().0);
    for app in apps {
        drop(app.service);
        let _ = std::fs::remove_dir_all(&app.folder);
    }
}
