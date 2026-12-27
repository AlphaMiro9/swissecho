//! Verbindet den Zustand mit Fenster, Wiedergabe, Netz und Speicher.
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use cosmic::app::{Core, Settings, Task};
use cosmic::dialog::file_chooser;
use cosmic::iced::futures::{Stream, stream};
use cosmic::iced::widget::scrollable::AbsoluteOffset;
use cosmic::iced::window;
use cosmic::iced::keyboard::{self, Key, key::Named};
use cosmic::iced::{Limits, Size, Subscription};
use cosmic::{Application, ApplicationExt, Element, Theme, executor};
use swissecho_core::library::BACKUP;
use swissecho_core::sync::Ledger;
use swissecho_core::taste::{Moment, Profile};
use swissecho_core::{Catalog, Library, Station};
use swissecho_sync::duet::Said;
use swissecho_engine::cast::Search;
use swissecho_engine::loader::Loader;
use swissecho_engine::podcasts::{Podcasts, tidy};
use swissecho_engine::store::{self, Loaded, Store};
use swissecho_engine::web::Web;
use swissecho_engine::{Command, Engine, Places, Snapshot};
use swissecho_sync::Service;
use tokio::sync::{mpsc, watch};

use crate::cinema::Film;
use crate::peers::{self, Bridge, Job};
use crate::platform::{self, Start};
use crate::player::{BACK, FORWARD};
use crate::presence::Face;
use crate::shows::{Place, Pod};
use crate::state::{self, Action, Clock, Popular, Sheet, State, Tab, shipped};
use crate::upgrade::{self, Upgrade};
use crate::{APP_ID, favorites, logos, shows};

const LIBRARY: &str = "bibliothek.json";
/// Gelerntes liegt für sich, damit es sich einzeln löschen lässt.
const TASTE: &str = "gelerntes.json";
/// Wer was wann geändert hat, für den Abgleich mit dem Handy.
const LEDGER: &str = "abgleich.json";
/// Der eigene Schlüssel und die verbundenen Geräte.
const PEERS: &str = "geraete.json";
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

const SIZE: Size = Size::new(1180.0, 760.0);
const LEAST: Size = Size::new(360.0, 480.0);

pub fn open() -> cosmic::iced::Result {
    let limits = Limits::NONE.min_width(LEAST.width).min_height(LEAST.height);
    // Ob mit dem Fenster auch die App endet, entscheidet sie selbst.
    platform::run::<Window>(Settings::default().size(SIZE).size_limits(limits).exit_on_close(false))
}

#[derive(Clone, Debug)]
pub enum Message {
    State(state::Message),
    Theme(Theme),
    /// Das Schliessen dieses Fensters ist gewünscht.
    Shut(window::Id),
    Key(Key, keyboard::Modifiers),
    Leave,
    /// Die Verbindung des Fensters zu Wayland.
    #[cfg(target_os = "linux")]
    Display(usize),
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
    /// Läuft, solange die Wahl der Geräte offen ist.
    search: Option<Search>,
    found: mpsc::UnboundedSender<state::Message>,
    peers: Service,
    /// Sagt dem laufenden Holen einer neuen Version, dass es niemand mehr will.
    unwanted: Arc<AtomicBool>,
    /// Ob der Abgleich zuletzt ruhen musste, weil das Netz Daten kostet.
    held: bool,
    face: watch::Sender<Face>,
    /// Das Fenster ist zu, die App spielt weiter.
    hidden: bool,
    /// Ob das Fenster gerade den ganzen Bildschirm füllt.
    full: bool,
    size: Size,
    /// Gesten auf dem Touchpad; nur unter Wayland.
    #[cfg(target_os = "linux")]
    pinch: Option<platform::Pinch>,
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
        seconds: hour * 3600 + now.minute() as u32 * 60 + now.second() as u32,
        weekday: now.weekday().to_monday_zero_offset() as u8,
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
            Action::Renew(ending) => {
                // Jeder Versuch hat seinen eigenen Schalter, damit ein neuer den alten nicht wieder weckt.
                self.unwanted = Arc::default();
                let (unwanted, tell) = (self.unwanted.clone(), self.found.clone());
                let path = self.cache.path("neu").with_extension(ending.rsplit('.').next().unwrap_or_default());
                // Alles geht durch dieselbe Leitung: Ein verspäteter Fortschritt überholte sonst das Ergebnis.
                std::thread::spawn(move || {
                    let tell = |step| drop(tell.send(state::Message::Upgrade(step)));
                    let done = upgrade::renew(&web, ending, &path, &unwanted, &tell);
                    let _ = std::fs::remove_file(&path);
                    tell(done.unwrap_or_else(|why| {
                        tracing::error!("Neue Version: {why}");
                        Upgrade::Failed
                    }));
                });
                Task::none()
            }
            Action::KeepOld => {
                self.unwanted.store(true, Ordering::Relaxed);
                Task::none()
            }
            Action::Restart => {
                self.save();
                if let Err(e) = platform::restart() {
                    tracing::error!("Neustart: {e}");
                }
                self.leave()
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
            Action::Job(job) => {
                match job {
                    Job::Invite => self.peers.invite(),
                    Job::EndInvite => self.peers.end_invite(),
                    Job::Part(id) => self.peers.part(&id),
                    Job::Reach(on) => self.peers.reach(on),
                    Job::Now => self.peers.sync(),
                    Job::Soon => self.peers.touch(true),
                    Job::Together(id) => self.peers.together(&id, true),
                    Job::Apart => self.peers.apart(),
                    Job::Tell(now) => self.peers.say(Said::Now(now)),
                }
                Task::none()
            }
            Action::Copy(text) => cosmic::iced::clipboard::write(text),
            Action::Raise(token) => self.raise(token),
            Action::Quit => {
                self.save();
                self.leave()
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
        self.look_around();
        self.show();
        let mut tasks: Vec<_> = actions.into_iter().map(|action| self.act(action)).collect();
        tasks.extend(self.fill());
        Task::batch(tasks)
    }

    /// Vollbild an oder aus, je nachdem was das Video gerade braucht.
    fn fill(&mut self) -> Option<Task<Message>> {
        let cinema = self.state.cinema.as_ref();
        // F11 und Escape gelten sonst dem Fenster statt dem Video.
        self.core.set_keyboard_nav(cinema.is_none());
        let full = cinema.is_some_and(|cinema| cinema.full);
        let id = self.core.main_window_id().filter(|_| full != self.full)?;
        self.full = full;
        let frame = &mut self.core.window;
        // Rand und runde Ecken gehören zum Fenster, nicht zum Bildschirm.
        (frame.show_headerbar, frame.content_container) = (!full, !full);
        frame.sharp_corners = full || frame.is_maximized;
        Some(window::set_mode(id, if full { window::Mode::Fullscreen } else { window::Mode::Windowed }))
    }

    /// Sucht Geräte, solange jemand eines auswählen will.
    fn look_around(&mut self) {
        let wanted = self.state.sheet == Some(Sheet::Cast) && self.state.now.cast.is_none();
        if !wanted {
            self.search = None;
        } else if self.search.is_none() {
            self.state.devices.clear();
            let tell = self.found.clone();
            match Search::start(move |devices| drop(tell.send(state::Message::Devices(devices)))) {
                Ok(search) => self.search = Some(search),
                Err(e) => {
                    tracing::warn!("Geräte suchen: {e}");
                    let _ = self.found.send(state::Message::NoDevices);
                }
            }
        }
    }

    /// Sagt dem System, was läuft.
    fn show(&self) {
        let picture = match (&self.state.clip, &self.state.now.station) {
            (Some(clip), _) => Some(self.cache.path(PICTURES).join(shows::hashed(&clip.show.image))).filter(|path| path.exists()),
            (None, Some(station)) if !station.logo.is_empty() => {
                let path = self.cache.path(PICTURES).join(format!("{}.png", station.logo));
                let ready = path.exists() || logos::png(&station.logo).is_some_and(|data| store::write(&path, &data).is_ok());
                ready.then_some(path)
            }
            _ => None,
        };
        self.face.send_replace(self.state.face(picture));
    }

    /// Holt das Fenster nach vorn oder macht ein neues auf.
    fn raise(&mut self, token: Option<String>) -> Task<Message> {
        if !std::mem::take(&mut self.hidden) {
            return cosmic::task::message(cosmic::Action::Cosmic(cosmic::app::Action::Activate(token.unwrap_or_default())));
        }
        let mut settings = window::Settings { size: self.size, min_size: Some(LEAST), decorations: false, transparent: true, exit_on_close_request: false, ..Default::default() };
        platform::mark(&mut settings);
        let (id, open) = window::open(settings);
        self.core.set_main_window_id(Some(id));
        Task::batch([open.discard(), self.set_window_title("SwissEcho".into(), id)])
    }

    /// Beendet das Programm. Vorher lässt die Geste das Fenster los, sonst hörte sie auf einer geschlossenen Verbindung zu.
    fn leave(&mut self) -> Task<Message> {
        #[cfg(target_os = "linux")]
        drop(self.pinch.take());
        cosmic::iced::exit()
    }

    /// Spielt noch etwas oder ist ein Wecker gestellt, schliesst nur das Fenster.
    fn shut(&mut self) -> Task<Message> {
        self.save();
        match self.core.main_window_id() {
            Some(id) if self.state.stays() => {
                self.hidden = true;
                self.core.set_main_window_id(None);
                self.state.update(state::Message::Close);
                // Ohne Fenster sieht niemand das Video; der Ton spielt weiter.
                while self.state.cinema.is_some() {
                    drop(self.tell(state::Message::Film(Film::Back)));
                }
                self.look_around();
                window::close(id)
            }
            _ => self.leave(),
        }
    }

    /// Schreibt, was sich geändert hat; am Lautstärkeregler wäre das sonst bei jedem Bildpunkt.
    fn save(&mut self) {
        if std::mem::take(&mut self.state.changed) {
            self.data.save(LIBRARY, &self.state.library);
            if self.peers.paired() && self.state.note() {
                // Solange eine Folge läuft, ändert sich ihre Stelle dauernd; das eilt nicht.
                self.peers.touch(self.state.clip.is_none() || !self.state.active());
            }
        }
        if std::mem::take(&mut self.state.noted) {
            self.data.save(LEDGER, &self.state.ledger);
        }
        if std::mem::take(&mut self.state.learned) {
            if self.state.taste.is_empty() {
                self.data.remove(TASTE);
            } else {
                self.data.save(TASTE, &self.state.taste);
            }
        }
    }

    /// Beim Video gelten die Tasten, die jedes Videoprogramm kennt.
    fn film_key(&mut self, key: &Key, modifiers: keyboard::Modifiers) -> Task<Message> {
        let louder = |by: f32| state::Message::Volume((self.state.level() + by).clamp(0.0, 1.0));
        let message = match key.as_ref() {
            Key::Named(Named::Escape) if self.state.sheet.is_some() => state::Message::Close,
            Key::Named(Named::Escape) => state::Message::Film(Film::Back),
            Key::Named(Named::F11) => state::Message::Film(Film::Full),
            Key::Character("f") if modifiers.is_empty() => state::Message::Film(Film::Full),
            Key::Named(Named::ArrowUp) => louder(0.05),
            Key::Named(Named::ArrowDown) => louder(-0.05),
            Key::Named(Named::Tab) => {
                let show = self.tell(state::Message::Film(Film::Show(true)));
                use cosmic::iced::widget::operation::{focus_next, focus_previous};
                return Task::batch([show, if modifiers.shift() { focus_previous() } else { focus_next() }]);
            }
            _ => match shortcut(key, cosmic::iced::keyboard::Modifiers::empty()) {
                Some(message) => message,
                None => return Task::none(),
            },
        };
        self.tell(message)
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
        state.parcel = platform::parcel();
        state.pulse = engine.pulse.clone();
        state.screen = engine.screen.clone();
        state.shows.folder = data.path(DOWNLOADS);
        let (tell, reports) = mpsc::unbounded_channel();
        let loader = Loader::new(data.path(DOWNLOADS), move |report| drop(tell.send(report)));
        let podcasts = Arc::new(Podcasts::new(cache.path("")));
        let pictures = cache.path(PICTURES);
        std::thread::spawn(move || tidy(&pictures, KEEP));
        if damaged {
            state.notice = Some((state.texts.damaged.into(), 30_000));
        }
        let (face, faces) = watch::channel(state.face(None));
        let (press, pressed) = mpsc::unbounded_channel();
        platform::present(faces, press);
        let (devices, around) = mpsc::unbounded_channel();
        // Das Buch kennt jedes Gerät nur an einer Zahl; sie entscheidet, wenn zwei im selben Augenblick dasselbe ändern.
        let random = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), std::process::id());
        state.ledger = match data.load(LEDGER) {
            Loaded::Found(ledger) => ledger,
            Loaded::Missing | Loaded::Broken => Ledger::new(random as u32),
        };
        let peers = Service::start(data.path(PEERS), &peers::name(), Arc::new(Bridge { to: devices.clone(), podcasts: state.shows.folder.clone(), recordings: recordings.clone() }));
        state.meet(peers.view());
        state.offer_pairing();
        let mut window = Window {
            core, state, engine, data, cache, recordings, web: Arc::default(), podcasts, loader, search: None, found: devices, peers, unwanted: Arc::default(), held: false, face, hidden: false, full: false, size: SIZE,
            #[cfg(target_os = "linux")]
            pinch: None,
        };
        let mut tasks: Vec<Task<Message>> = vec![
            cosmic::task::stream(changes(states)).map(|now| Message::State(state::Message::Now(Box::new(now))).into()),
            cosmic::task::stream(beats(started)).map(|clock| Message::State(state::Message::Tick(clock)).into()),
            cosmic::task::stream(received(pressed)).map(|press| Message::State(state::Message::Press(press)).into()),
            cosmic::task::stream(received(around)).map(|message| Message::State(message).into()),
            cosmic::task::stream(received(reports)).map(|report| Message::State(state::Message::Pod(Pod::Report(report))).into()),
        ];
        tasks.extend(window.state.begin().into_iter().map(|action| window.act(action)).collect::<Vec<_>>());
        if let Some(id) = window.core.main_window_id() {
            tasks.push(window.set_window_title("SwissEcho".into(), id));
            #[cfg(target_os = "linux")]
            tasks.push(cosmic::iced::window::run(id, platform::display).and_then(|display| cosmic::Task::done(Message::Display(display).into())));
        }
        window.set_header_title("SwissEcho".into());
        (window, Task::batch(tasks))
    }

    fn subscription(&self) -> Subscription<Message> {
        let keys = keyboard::listen().filter_map(|event| match event {
            keyboard::Event::KeyPressed { key, modifiers, .. } => Some(Message::Key(key, modifiers)),
            _ => None,
        });
        let shut = cosmic::iced::event::listen_with(|event, _, id| match event {
            cosmic::iced::Event::Window(window::Event::CloseRequested) => Some(Message::Shut(id)),
            _ => None,
        });
        Subscription::batch([platform::themes().map(Message::Theme), keys, shut])
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::State(message) => {
                let beat = matches!(message, state::Message::Tick(_));
                let task = self.tell(message);
                if beat {
                    self.save();
                    let held = !self.state.free();
                    if held != self.held {
                        self.held = held;
                        self.peers.network(held);
                    }
                    // Ohne Fenster und ohne Aufgabe hat die App nichts mehr zu tun.
                    if self.hidden && !self.state.stays() {
                        return self.leave();
                    }
                }
                task
            }
            Message::Theme(theme) => cosmic::command::set_theme(theme),
            Message::Key(key, modifiers) if self.state.cinema.is_some() => self.film_key(&key, modifiers),
            Message::Key(key, modifiers) => match shortcut(&key, modifiers) {
                Some(message) if self.state.settings().onboarded && self.state.sheet.is_none() => self.tell(message),
                _ => Task::none(),
            },
            Message::Shut(id) if self.core.main_window_is(id) => self.shut(),
            Message::Shut(_) => Task::none(),
            Message::Leave => self.shut(),
            #[cfg(target_os = "linux")]
            Message::Display(display) => {
                let tell = self.found.clone();
                self.pinch = platform::Pinch::start(display, move |by| drop(tell.send(state::Message::Pinch(by))));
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

    fn on_window_resize(&mut self, _: window::Id, width: f32, height: f32) {
        self.size = Size::new(width, height);
    }

    /// Ein zweiter Start der App unter Linux.
    #[cfg(target_os = "linux")]
    fn dbus_activation(&mut self, message: cosmic::dbus_activation::Message) -> Task<Message> {
        self.raise(message.activation_token)
    }

    /// Weitere Fenster gibt es nicht; libcosmic fragt danach, während sich eines schliesst.
    fn view_window(&self, _: window::Id) -> Element<'_, Message> {
        cosmic::widget::space::horizontal().into()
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

fn received<T: Send + 'static>(source: mpsc::UnboundedReceiver<T>) -> impl Stream<Item = T> + Send + 'static {
    stream::unfold(source, |mut source| async move { Some((source.recv().await?, source)) })
}

fn beats(start: Instant) -> impl Stream<Item = Clock> + Send + 'static {
    stream::unfold(Duration::ZERO, move |wait| async move {
        tokio::time::sleep(wait).await;
        let ask = move || Clock { metered: platform::metered(), calm: platform::calm(), ..clock(start) };
        Some((tokio::task::spawn_blocking(ask).await.ok()?, BEAT))
    })
}
