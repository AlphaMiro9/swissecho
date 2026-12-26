//! Verbindet den Zustand mit Fenster, Wiedergabe, Netz und Speicher.
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use cosmic::app::{Core, Settings, Task};
use cosmic::dialog::file_chooser;
use cosmic::iced::futures::{Stream, stream};
use cosmic::iced::widget::scrollable::AbsoluteOffset;
use cosmic::iced::keyboard::{self, Key, key::Named};
use cosmic::iced::{Limits, Size, Subscription};
use cosmic::{Application, ApplicationExt, Element, Theme, executor};
use swissecho_core::library::BACKUP;
use swissecho_core::taste::{Moment, Profile};
use swissecho_core::{Catalog, Library, Station};
use swissecho_engine::loader::{Loader, Report};
use swissecho_engine::podcasts::{Podcasts, tidy};
use swissecho_engine::store::{self, Loaded, Store};
use swissecho_engine::web::Web;
use swissecho_engine::{Command, Engine, Places, Snapshot};
use tokio::sync::{mpsc, watch};

use crate::platform::{self, Start};
use crate::player::{BACK, FORWARD};
use crate::shows::{Place, Pod};
use crate::state::{self, Action, Clock, Popular, State, Tab, shipped};
use crate::{APP_ID, favorites, shows};

const LIBRARY: &str = "bibliothek.json";
/// Gelerntes liegt für sich, damit es sich einzeln löschen lässt.
const TASTE: &str = "gelerntes.json";
const POPULAR: &str = "beliebt.json";
const CHECKED: &str = "geprueft.json";
/// Die geladene Senderliste, wie sie kam.
const CATALOG: &str = "sender.json";
/// Geladene Folgen.
const DOWNLOADS: &str = "podcasts";
/// Bilder der Podcasts, verkleinert.
const PICTURES: &str = "bilder";
/// So viele davon bleiben liegen.
const KEEP: usize = 600;
/// Seite eines Bildes; grösser zeigt es das Fenster nirgends.
const SIDE: u32 = 360;
/// So lange muss das Suchfeld ruhen, bis die Suche hinausgeht.
const TYPED: Duration = Duration::from_millis(450);
/// So oft schaut das Fenster nach Zeit und Netz.
const BEAT: Duration = Duration::from_secs(2);
/// So lange muss die Senderwahl stillstehen, bis der Sender spielt.
const REST: Duration = Duration::from_millis(110);

pub fn open() -> cosmic::iced::Result {
    let limits = Limits::NONE.min_width(360.0).min_height(480.0);
    platform::run::<Window>(Settings::default().size(Size::new(1180.0, 760.0)).size_limits(limits))
}

#[derive(Clone, Debug)]
pub enum Message {
    State(state::Message),
    Theme(Theme),
    Key(Key, keyboard::Modifiers),
    Leave,
}

struct Window {
    core: Core,
    state: State,
    engine: Engine,
    /// Bibliothek und Gelerntes.
    data: Store,
    /// Was sich jederzeit neu holen lässt.
    cache: Store,
    recordings: PathBuf,
    web: Arc<Web>,
    podcasts: Arc<Podcasts>,
    loader: Loader,
}

/// Zeit in diesem Moment. Netz und Bewegung fragt erst [`beats`], sonst wartete der Start auf ein träges System.
fn clock(start: Instant) -> Clock {
    let now = jiff::ZonedDateTime::now();
    let day = now.timestamp().as_second().div_euclid(86_400) as i32;
    let hour = now.hour() as u32;
    let weekend = now.weekday().to_monday_zero_offset() >= 5;
    Clock {
        now: now.timestamp().as_millisecond(),
        steady: start.elapsed().as_millis() as u64,
        hour,
        moment: Moment::new(day, hour, weekend),
        metered: false,
        calm: false,
    }
}

/// Die geladene Senderliste gilt nur, wenn sie nicht älter ist als die mitgelieferte.
fn catalog(path: &Path) -> Catalog {
    let shipped = shipped();
    let loaded = std::fs::read(path).ok().and_then(|text| serde_json::from_slice::<Catalog>(&text).ok());
    loaded.filter(|c| c.built >= shipped.built).unwrap_or(shipped)
}

impl Window {
    fn act(&mut self, action: Action) -> Task<Message> {
        let web = self.web.clone();
        match action {
            Action::Engine(command) => {
                self.engine.send(command);
                Task::none()
            }
            Action::Settle(turn) => later(async move {
                tokio::time::sleep(REST).await;
                Some(state::Message::Settle(turn))
            }),
            Action::Popular => {
                let stations = self.state.stations.clone();
                work(move || state::Message::Popular(web.popular(&stations)))
            }
            Action::Air(stations) => work(move || state::Message::Aired(airings(&web, stations))),
            Action::Song(station) => work(move || state::Message::Song(station.id.clone(), web.song(&station))),
            Action::Update => {
                let current = self.state.catalog.clone();
                let path = self.cache.path(CATALOG);
                work(move || {
                    let new = web.catalog(&current).and_then(|(catalog, text)| {
                        store::write(&path, &text).map_err(|e| e.to_string())?;
                        Ok(Box::new(catalog))
                    });
                    state::Message::Catalog(new.inspect_err(|why| tracing::warn!("Senderliste: {why}")).ok())
                })
            }
            Action::Open(what) => {
                if let Err(e) = open::that_detached(&what) {
                    tracing::error!("{what}: {e}");
                }
                Task::none()
            }
            Action::Recordings => {
                let folder = self.recordings.clone();
                work(move || state::Message::Recordings(favorites::recordings(&folder)))
            }
            Action::Return(at) => cosmic::iced::widget::scrollable::scroll_to(self.state.place_id(), AbsoluteOffset { x: None, y: Some(at) }),
            Action::Rest(turn) => later(async move {
                tokio::time::sleep(TYPED).await;
                Some(state::Message::Pod(Pod::Rested(turn)))
            }),
            Action::Chart(topic) => {
                let now = self.state.clock.now;
                self.ask(move |web| Pod::Chart(topic, web.topic(topic, now)))
            }
            Action::Find(query) => self.ask(move |web| {
                let found = web.search(&query);
                Pod::Found(query, found)
            }),
            Action::Episodes(show) => self.ask(move |web| Pod::Episodes(show.id.clone(), web.episodes(&show))),
            Action::Inbox(shows) => self.ask(move |web| Pod::Inbox(web.inbox(&shows))),
            Action::Shows(station) => self.ask(move |web| Pod::Shows(station.id.clone(), web.shows(&station))),
            Action::Sound(item, keep) => self.ask(move |web| {
                let url = web.sound(&item.episode.id);
                Pod::Sound(item, keep, url)
            }),
            Action::Picture(url) => {
                let folder = self.cache.path(PICTURES);
                self.ask(move |web| {
                    let data = picture(web, &folder, &url);
                    Pod::Picture(url, data)
                })
            }
            Action::Fetch(file, url) => {
                self.loader.start(&file, &url);
                Task::none()
            }
            Action::Drop(file) => {
                self.loader.remove(&file);
                Task::none()
            }
            Action::Hold(on) => {
                self.loader.hold(on);
                Task::none()
            }
            Action::Delete(path) => {
                if let Err(e) = std::fs::remove_file(&path) {
                    tracing::error!("Aufnahme löschen: {e}");
                }
                Task::none()
            }
            Action::Export(text) => {
                let title = self.state.texts.export_;
                later(async move {
                    let dialog = file_chooser::save::Dialog::new().title(title.into()).file_name("SwissEcho.json".into()).filter(platform::json());
                    let to = dialog.save_file().await.ok()?;
                    let path = to.url()?.to_file_path().ok()?;
                    let done = tokio::task::spawn_blocking(move || store::write(&path, text.as_bytes())).await.ok()?;
                    Some(state::Message::Exported(done.inspect_err(|e| tracing::error!("Sicherung: {e}")).is_ok()))
                })
            }
            Action::Import => {
                let title = self.state.texts.import_;
                later(async move {
                    let dialog = file_chooser::open::Dialog::new().title(title).filter(platform::json());
                    let from = dialog.open_file().await.ok()?;
                    let path = from.url().to_file_path().ok()?;
                    let text = tokio::task::spawn_blocking(move || {
                        let small = std::fs::metadata(&path).is_ok_and(|m| m.len() <= BACKUP);
                        small.then(|| std::fs::read_to_string(&path).ok()).flatten()
                    });
                    Some(state::Message::Imported(text.await.ok()?))
                })
            }
        }
    }

    /// Fragt nach Podcasts.
    fn ask(&self, job: impl FnOnce(&Podcasts) -> Pod + Send + 'static) -> Task<Message> {
        let web = self.podcasts.clone();
        work(move || state::Message::Pod(job(&web)))
    }

    fn tell(&mut self, message: state::Message) -> Task<Message> {
        let checked = self.state.checked;
        let popular = self.state.popular.time;
        let actions = self.state.update(message);
        if self.state.checked != checked {
            self.cache.save(CHECKED, &self.state.checked);
        }
        if self.state.popular.time != popular {
            self.cache.save(POPULAR, &self.state.popular);
        }
        Task::batch(actions.into_iter().map(|action| self.act(action)).collect::<Vec<_>>())
    }

    /// Schreibt, was sich geändert hat; am Lautstärkeregler wäre das sonst bei jedem Bildpunkt.
    fn save(&mut self) {
        if std::mem::take(&mut self.state.changed) {
            self.data.save(LIBRARY, &self.state.library);
        }
        if std::mem::take(&mut self.state.learned) {
            if self.state.taste.is_empty() {
                self.data.remove(TASTE);
            } else {
                self.data.save(TASTE, &self.state.taste);
            }
        }
    }

    fn focus(&mut self) -> Task<Message> {
        if self.state.tab == Tab::Podcasts {
            let open = self.tell(state::Message::Pod(Pod::Open(Place::Search)));
            return Task::batch([open, cosmic::widget::text_input::focus(State::show_field())]);
        }
        let map = self.state.tab == Tab::Map;
        if !map && self.state.tab != Tab::Discover {
            self.state.update(state::Message::Go(Tab::Discover));
        }
        self.state.update(state::Message::Player(false));
        cosmic::widget::text_input::focus(if map { State::map_field() } else { State::search_field() })
    }
}

/// Ein Bild in brauchbarer Grösse, aus dem Cache oder dem Netz.
fn picture(web: &Podcasts, folder: &Path, url: &str) -> Option<Vec<u8>> {
    let path = folder.join(shows::hashed(url));
    if let Ok(data) = std::fs::read(&path) {
        return Some(data);
    }
    let small = shrunk(&web.picture(url)?).inspect_err(|e| tracing::info!("Bild: {e}")).ok()?;
    if let Err(e) = store::write(&path, &small) {
        tracing::warn!("{}: {e}", path.display());
    }
    Some(small)
}

/// Fremde Bilder sind oft riesig; mehr als nötig soll weder im Speicher noch auf der Platte liegen.
fn shrunk(data: &[u8]) -> image::ImageResult<Vec<u8>> {
    let mut reader = image::ImageReader::new(Cursor::new(data)).with_guessed_format()?;
    let mut limits = image::Limits::default();
    (limits.max_image_width, limits.max_image_height, limits.max_alloc) = (Some(6000), Some(6000), Some(160 << 20));
    reader.limits(limits);
    let picture = reader.decode()?;
    let picture = if picture.width().max(picture.height()) > SIDE { picture.thumbnail(SIDE, SIDE) } else { picture }.into_rgba8();
    // JPEG kennt kein Durchsichtig; schwarz wäre dort eine hässliche Überraschung.
    let solid = image::RgbImage::from_fn(picture.width(), picture.height(), |x, y| {
        let [r, g, b, a] = picture.get_pixel(x, y).0;
        image::Rgb([r, g, b].map(|ink| ((u32::from(ink) * u32::from(a) + 255 * (255 - u32::from(a))) / 255) as u8))
    });
    let mut out = Vec::new();
    solid.write_with_encoder(image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 85))?;
    Ok(out)
}

/// Fragt alle Sender zugleich; einer allein bräuchte sonst alle auf.
fn airings(web: &Web, stations: Vec<Station>) -> Vec<(String, [Option<swissecho_core::programme::Airing>; 2])> {
    std::thread::scope(|scope| {
        let asked: Vec<_> = stations.iter().map(|station| (station, scope.spawn(|| web.airings(station)))).collect();
        asked.into_iter().filter_map(|(station, answer)| Some((station.id.clone(), answer.join().ok()??))).collect()
    })
}

fn later(answer: impl Future<Output = Option<state::Message>> + Send + 'static) -> Task<Message> {
    cosmic::Task::future(answer).and_then(|message| cosmic::Task::done(Message::State(message).into()))
}

/// Für alles, was auf Netz oder Platte wartet.
fn work(job: impl FnOnce() -> state::Message + Send + 'static) -> Task<Message> {
    later(async { tokio::task::spawn_blocking(job).await.ok() })
}

impl Application for Window {
    type Executor = executor::Default;
    type Flags = Start;
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _: Start) -> (Self, Task<Message>) {
        let started = Instant::now();
        let spare = || std::env::temp_dir().join("swissecho");
        let (data, cache) = platform::folders().unwrap_or_else(|| (spare(), spare()));
        let recordings = dirs::audio_dir().or_else(|| Some(dirs::home_dir()?.join("Music"))).unwrap_or_else(spare).join("SwissEcho");
        let (data, cache) = (Store::new(data), Store::new(cache));
        let library = data.load::<Library>(LIBRARY);
        let damaged = library == Loaded::Broken;
        let taste = found(data.load::<Profile>(TASTE));
        let popular = found(cache.load::<Popular>(POPULAR));
        let catalog = catalog(&cache.path(CATALOG));

        let (send, states) = watch::channel(Snapshot::default());
        let engine = Engine::start(Places { cache: cache.path(""), recordings: recordings.clone() }, move |state| drop(send.send_replace(state)));
        let mut state = State::new(found(library), taste, popular, catalog, clock(started));
        state.checked = found(cache.load(CHECKED));
        state.pulse = engine.pulse.clone();
        state.shows.folder = data.path(DOWNLOADS);
        let (tell, reports) = mpsc::unbounded_channel();
        let loader = Loader::new(data.path(DOWNLOADS), move |report| drop(tell.send(report)));
        let podcasts = Arc::new(Podcasts::new(cache.path("")));
        let pictures = cache.path(PICTURES);
        std::thread::spawn(move || tidy(&pictures, KEEP));
        if damaged {
            state.notice = Some((state.texts.damaged.into(), 30_000));
        }
        let mut window = Window { core, state, engine, data, cache, recordings, web: Arc::default(), podcasts, loader };
        let mut tasks: Vec<Task<Message>> = vec![
            cosmic::task::stream(changes(states)).map(|now| Message::State(state::Message::Now(Box::new(now))).into()),
            cosmic::task::stream(beats(started)).map(|clock| Message::State(state::Message::Tick(clock)).into()),
            cosmic::task::stream(loaded(reports)).map(|report| Message::State(state::Message::Pod(Pod::Report(report))).into()),
        ];
        tasks.extend(window.state.begin().into_iter().map(|action| window.act(action)).collect::<Vec<_>>());
        if let Some(id) = window.core.main_window_id() {
            tasks.push(window.set_window_title("SwissEcho".into(), id));
        }
        window.set_header_title("SwissEcho".into());
        (window, Task::batch(tasks))
    }

    fn subscription(&self) -> Subscription<Message> {
        let keys = keyboard::listen().filter_map(|event| match event {
            keyboard::Event::KeyPressed { key, modifiers, .. } => Some(Message::Key(key, modifiers)),
            _ => None,
        });
        Subscription::batch([platform::themes().map(Message::Theme), keys])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::State(message) => {
                let beat = matches!(message, state::Message::Tick(_));
                let task = self.tell(message);
                if beat {
                    self.save();
                }
                task
            }
            Message::Theme(theme) => cosmic::command::set_theme(theme),
            Message::Key(key, modifiers) => match shortcut(&key, modifiers) {
                Some(message) if self.state.settings().onboarded && self.state.sheet.is_none() => self.tell(message),
                _ => Task::none(),
            },
            Message::Leave => {
                self.save();
                Task::none()
            }
        }
    }

    /// Escape schliesst, was zuoberst liegt.
    fn on_escape(&mut self) -> Task<Message> {
        let message = if self.state.sheet.is_some() {
            state::Message::Close
        } else if !self.state.open && self.state.tab == Tab::Podcasts && !self.state.shows.path.is_empty() {
            state::Message::Pod(Pod::Back)
        } else {
            state::Message::Player(false)
        };
        self.tell(message)
    }

    /// Strg+F führt von überall ins Suchfeld.
    fn on_search(&mut self) -> Task<Message> {
        self.focus()
    }

    fn on_app_exit(&mut self) -> Option<Message> {
        Some(Message::Leave)
    }

    fn view(&self) -> Element<'_, Message> {
        self.state.view().map(Message::State)
    }
}

impl Drop for Window {
    /// Der Speicher wartet danach, bis alles auf der Platte ist.
    fn drop(&mut self) {
        self.save();
    }
}

fn found<T: Default>(loaded: Loaded<T>) -> T {
    match loaded {
        Loaded::Found(value) => value,
        Loaded::Missing | Loaded::Broken => T::default(),
    }
}

/// Tasten, die nicht schon ein Feld oder Knopf braucht.
fn shortcut(key: &Key, modifiers: keyboard::Modifiers) -> Option<state::Message> {
    use state::Message::{Go, Send, Toggle};
    match key.as_ref() {
        Key::Character(" ") => Some(Toggle),
        Key::Named(Named::ArrowLeft) => Some(Send(Command::Jump(BACK))),
        Key::Named(Named::ArrowRight) => Some(Send(Command::Jump(FORWARD))),
        Key::Character("1") if modifiers.command() => Some(Go(Tab::Home)),
        Key::Character("2") if modifiers.command() => Some(Go(Tab::Discover)),
        Key::Character("3") if modifiers.command() => Some(Go(Tab::Podcasts)),
        Key::Character("4") if modifiers.command() => Some(Go(Tab::Map)),
        Key::Character("5") if modifiers.command() => Some(Go(Tab::Favorites)),
        Key::Character(",") if modifiers.command() => Some(Go(Tab::Settings)),
        _ => None,
    }
}

/// Jeder neue Zustand der Wiedergabe. Kommt das Fenster nicht nach, zählt nur der letzte.
fn changes(source: watch::Receiver<Snapshot>) -> impl Stream<Item = Snapshot> + Send + 'static {
    stream::unfold(source, |mut source| async move {
        source.changed().await.ok()?;
        let state = source.borrow_and_update().clone();
        Some((state, source))
    })
}

/// Meldungen vom Laden.
fn loaded(source: mpsc::UnboundedReceiver<Report>) -> impl Stream<Item = Report> + Send + 'static {
    stream::unfold(source, |mut source| async move { Some((source.recv().await?, source)) })
}

fn beats(start: Instant) -> impl Stream<Item = Clock> + Send + 'static {
    stream::unfold(Duration::ZERO, move |wait| async move {
        tokio::time::sleep(wait).await;
        let ask = move || Clock { metered: platform::metered(), calm: platform::calm(), ..clock(start) };
        Some((tokio::task::spawn_blocking(ask).await.ok()?, BEAT))
    })
}
