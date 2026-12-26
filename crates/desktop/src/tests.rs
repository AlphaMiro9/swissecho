//! Bedient die Seiten, wie es jemand mit der Maus täte, und malt sie zum Anschauen.
use cosmic::iced::{Settings, Size};
use cosmic::widget;
use iced_test::simulator::Simulator;
use swissecho_core::library::{Own, Played};
use swissecho_core::programme::Airing;
use swissecho_core::taste::{Kind as Taste, Moment, Profile};
use swissecho_core::{Library, Region, Station};
use swissecho_engine::{Command, Phase, Snapshot};

use crate::state::{Action, Change, Clock, Doom, Field, Kind, Message, Popular, Row, Sheet, State, Tab, shipped};
use crate::view::Element;

const DESK: Size = Size::new(1000.0, 700.0);
const PHONE: Size = Size::new(360.0, 640.0);
const HOUR: i64 = 3_600_000;
const NOW: i64 = 1_790_000_000_000;

type Ui<'a> = Simulator<'a, Message, cosmic::Theme, cosmic::Renderer>;

fn draw(content: Element<'_>, size: Size) -> Ui<'_> {
    Simulator::with_size(Settings { default_font: cosmic::font::default(), ..Default::default() }, size, content)
}

/// Ohne das Suchfeld: Das von libcosmic verträgt die Suche des Test-Werkzeugs nach Texten noch nicht.
fn see(state: &State, size: Size) -> Ui<'_> {
    draw(state.arrange(size, widget::space::horizontal().into()), size)
}

fn clock() -> Clock {
    Clock { now: NOW, steady: 0, hour: 9, moment: Moment::new(20_000, 9, false), metered: false, calm: false }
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

#[test]
fn navigation_and_player_fit_every_width() {
    let mut state = state("de");
    playing(&mut state, 0, "Büne Huber - Bälpmoos");
    for size in [PHONE, DESK, Size::new(1200.0, 700.0)] {
        for label in ["Start", "Entdecken", "Karte", "Favoriten"] {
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

fn show(state: &mut State, title: &str, station: usize) {
    let id = state.catalog.stations[station].id.clone();
    let show = |title: &str, start, end| Some(Airing { title: title.into(), start: NOW + start * HOUR, end: NOW + end * HOUR });
    state.aired.insert(id, [show(title, -1, 1), show("Nachrichten und Wetter", 1, 2)]);
}

/// Bilder zum Anschauen: cargo test -p swissecho -- --ignored bilder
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
        show(&mut state, "Persönlich mit ausgesprochen langem Titel der Sendung", 0);
        show(&mut state, "Rendez-vous", 5);
        playing(&mut state, 3, "Ein ausgesprochen langer Titel, der auf keinem Bildschirm ganz Platz findet - Interpret");
        state.now.behind = 75;
        for (i, id) in ids[..4].iter().enumerate() {
            state.taste.listen(Taste::Station, id, "", 40.0, Moment::new(20_000, 9 + 4 * i as u32, false));
        }
        state.recordings = vec!["/Musik/SwissEcho/Radio Swiss Pop 2026-12-26 09.15.00.aac".into(), "/Musik/SwissEcho/SRF 3 2026-12-24 20.00.12.mp3".into()];
        let sheet = |state: &mut State, sheet| drop(state.update(Message::Open(sheet)));
        match look {
            "start" => {}
            "kacheln" => drop(state.update(Message::Go(Tab::Discover))),
            "liste" => {
                state.update(Message::Go(Tab::Discover));
                state.library.settings.tiles = false;
            }
            "favoriten" => drop(state.update(Message::Go(Tab::Favorites))),
            "karte" => drop(state.update(Message::Go(Tab::Map))),
            "kartensuche" => {
                state.update(Message::Go(Tab::Map));
                state.calm = true;
                state.update(Message::MapSearch("zürich".into()));
            }
            "einstellungen" => drop(state.update(Message::Go(Tab::Settings))),
            "einrichtung" => state.library.settings.onboarded = false,
            "einrichtung2" => {
                state.library.settings.onboarded = false;
                state.update(Message::Setup(Some(None)));
            }
            "player" => state.open = true,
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
            "fehlt" => sheet(&mut state, Sheet::Missing),
            "kanton" => sheet(&mut state, Sheet::Place),
            other => panic!("{other}"),
        }
        state
    };
    let looks = ["start", "kacheln", "liste", "favoriten", "karte", "kartensuche", "einstellungen", "einrichtung", "einrichtung2", "player", "aufnahme", "menu", "klang", "titel", "fehlt", "kanton"];
    let build = &build;
    std::thread::scope(|scope| {
        for mode in ["hell", "dunkel"] {
            for part in looks.chunks(4) {
                scope.spawn(move || {
                    for look in part {
                        for (width, height) in [(360.0, 640.0), (800.0, 600.0), (1240.0, 800.0)] {
                            let state = build(look);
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
