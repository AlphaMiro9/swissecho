//! Abgleich mit dem Handy: der Abschnitt «Geräte» in den Einstellungen, der QR-Code und was der Abgleich vom Bestand wissen will.
use std::path::{Path, PathBuf};
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Duration;

use cosmic::iced::{Alignment, Length};
use cosmic::widget::settings::{item, section};
use cosmic::widget::{self, button, column, container, icon, text, tooltip};
use cosmic::{Apply, theme};
use qrcode::{Color, EcLevel, QrCode};
use swissecho_core::duet::Now;
use swissecho_core::library::Download;
use swissecho_core::sync::{Choice, Entries, Parcel, Refusal, Shared};
use swissecho_engine::{Command, Phase};
use swissecho_sync::duet::News;
use swissecho_sync::{Host, Trouble, View};
use tokio::sync::mpsc::UnboundedSender;

use crate::sheets::local;
use crate::state::{Action, Doom, Message, Sheet, State};
use crate::texts::fill;
use crate::view::{Element, glyph, icons, sign, single};

/// Seite des QR-Codes; gross genug für eine Kamera in Armlänge.
const CODE: u16 = 264;
/// Länger wartet der Abgleich nicht auf eine Antwort der App.
const PATIENCE: Duration = Duration::from_secs(10);
/// So lange muss eine Aufnahme ruhen, bevor sie als fertig gilt.
const REST: Duration = Duration::from_secs(20);

/// Was der Abgleich tun soll.
#[derive(Clone, Debug, PartialEq)]
pub enum Job {
    Invite,
    EndInvite,
    /// Dieses Gerät nicht mehr kennen.
    Part(String),
    /// Auch über das Relay.
    Reach(bool),
    Now,
    /// Bald, ohne dass jemand darauf wartet.
    Soon,
    /// Mit diesem Gerät zugleich spielen.
    Together(String),
    Apart,
    /// Dem mitspielenden Gerät sagen, was läuft.
    Tell(Now),
}

/// Was der Abgleich vom Bestand wissen will. Beantwortet wird es dort, wo der Bestand liegt, sonst überholten sich zwei Änderungen.
#[derive(Clone, Debug)]
pub enum Ask {
    Shelves(SyncSender<Vec<u64>>),
    Differing(Vec<u64>, SyncSender<Entries>),
    Merge(Entries, bool, SyncSender<Result<(), Refusal>>),
    Choice(SyncSender<Choice>),
    Agree(Choice, SyncSender<bool>),
    /// Die geladenen Folgen.
    Downloads(SyncSender<Vec<Download>>),
    /// Eigene Dateien und die des anderen Geräts.
    Missing(Vec<Parcel>, Vec<Parcel>, SyncSender<Vec<Parcel>>),
    /// Liegt nun hier; bei einer Folge mit dem Namen ihrer Datei.
    Got(Parcel, String),
}

/// Reicht Fragen des Abgleichs an den Zustand weiter und wartet auf die Antwort.
pub struct Bridge {
    pub to: UnboundedSender<Message>,
    pub podcasts: PathBuf,
    pub recordings: PathBuf,
}

impl Bridge {
    fn ask<T>(&self, question: impl FnOnce(SyncSender<T>) -> Ask) -> Option<T> {
        let (send, answer) = sync_channel(1);
        self.to.send(Message::Ask(question(send))).ok()?;
        answer.recv_timeout(PATIENCE).ok()
    }

    fn recorded(&self) -> Vec<Parcel> {
        // Eine laufende Aufnahme wächst noch.
        let rested = |path: &Path| path.metadata().and_then(|m| m.modified()).is_ok_and(|at| at.elapsed().is_ok_and(|ago| ago > REST));
        let found = crate::favorites::recordings(&self.recordings).into_iter().filter(|path| rested(path));
        found.filter_map(|path| Some(Parcel { name: path.file_name()?.to_str()?.into(), size: path.metadata().ok()?.len(), id: String::new(), entry: None })).collect()
    }
}

impl Host for Bridge {
    fn now(&self) -> i64 {
        jiff::Timestamp::now().as_millisecond()
    }

    // Ohne Antwort geht die App gerade zu. Leer ist dann harmlos: Das andere Gerät schickt höchstens zu viel.
    fn shelves(&self) -> Vec<u64> {
        self.ask(Ask::Shelves).unwrap_or_default()
    }

    fn differing(&self, theirs: Vec<u64>) -> Entries {
        self.ask(|send| Ask::Differing(theirs, send)).unwrap_or_default()
    }

    fn merge(&self, theirs: Entries, first: bool) -> Result<(), Refusal> {
        self.ask(|send| Ask::Merge(theirs, first, send)).unwrap_or(Err(Refusal::Broken))
    }

    fn choice(&self) -> Choice {
        // Ohne Antwort geht die App gerade zu; dann reisen auch keine Dateien.
        self.ask(Ask::Choice).unwrap_or_default()
    }

    fn agree(&self, theirs: Choice) -> bool {
        self.ask(|send| Ask::Agree(theirs, send)).unwrap_or_default()
    }

    fn files(&self) -> Vec<Parcel> {
        let mut all = self.recorded();
        for one in self.ask(Ask::Downloads).unwrap_or_default() {
            let Ok(about) = self.podcasts.join(&one.file).metadata() else { continue };
            all.push(Parcel { name: String::new(), size: about.len(), id: one.id, entry: Some(one.entry) });
        }
        all
    }

    fn missing(&self, theirs: Vec<Parcel>) -> Vec<Parcel> {
        let mine = self.files();
        self.ask(|send| Ask::Missing(mine, theirs, send)).unwrap_or_default()
    }

    fn open(&self, parcel: &Parcel) -> Option<std::fs::File> {
        let path = match &parcel.entry {
            None => self.recordings.join(&parcel.name),
            Some(entry) => self.podcasts.join(self.ask(Ask::Downloads)?.into_iter().find(|d| d.entry.url == entry.url)?.file),
        };
        std::fs::File::open(path).ok()
    }

    fn duet(&self, news: News) {
        let _ = self.to.send(Message::Duet(news));
    }

    fn receive(&self, parcel: Parcel, part: &Path) {
        let (folder, name) = match &parcel.entry {
            None => (&self.recordings, parcel.name.clone()),
            Some(entry) => (&self.podcasts, crate::shows::file(&entry.url)),
        };
        let to = folder.join(&name);
        // Was hier schon so heisst, bleibt, wie es ist. Der Ordner der Musik liegt vielleicht auf einem anderen Laufwerk.
        let done = to.exists() || std::fs::create_dir_all(folder).is_ok() && (std::fs::rename(part, &to).is_ok() || std::fs::copy(part, &to).is_ok());
        if done {
            let _ = self.to.send(Message::Ask(Ask::Got(parcel, name)));
        } else {
            tracing::error!("{}: nicht gespeichert", to.display());
        }
    }

    fn changed(&self, view: View) {
        let _ = self.to.send(Message::Peers(view));
    }
}

/// So heisst dieser Computer auf dem Handy.
pub fn name() -> String {
    let name = if cfg!(windows) { std::env::var("COMPUTERNAME").ok() } else { std::fs::read_to_string("/proc/sys/kernel/hostname").ok() };
    name.map(|name| name.trim().to_owned()).filter(|name| !name.is_empty()).unwrap_or_else(|| "Computer".into())
}

/// Schwarz auf Weiss mit Rand, auch im dunklen Fenster: Viele Kameras lesen nur das.
fn drawn(link: &str) -> Option<icon::Handle> {
    let code = QrCode::with_error_correction_level(link, EcLevel::L).ok()?;
    let side = code.width();
    let dark = code.to_colors().into_iter().enumerate().filter(|(_, color)| *color == Color::Dark);
    let path: String = dark.map(|(i, _)| format!("M{} {}h1v1h-1z", i % side + 4, i / side + 4)).collect();
    let all = side + 8;
    let svg = format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {all} {all}\" shape-rendering=\"crispEdges\"><path fill=\"#fff\" d=\"M0 0h{all}v{all}H0z\"/><path d=\"{path}\"/></svg>");
    Some(icon::from_svg_bytes(svg.into_bytes()))
}

impl State {
    /// Trägt in das Buch ein, was sich geändert hat, damit die Zeit stimmt. Meldet, ob es etwas für das Handy war.
    pub fn note(&mut self) -> bool {
        let new = self.ledger.note(&self.library.shared(), self.clock.now);
        self.noted |= new;
        new
    }

    pub fn answer(&mut self, ask: Ask) -> Vec<Action> {
        self.note();
        let mut out = Vec::new();
        // Hört niemand mehr zu, ist der Abgleich schon vorbei.
        match ask {
            Ask::Shelves(to) => drop(to.try_send(self.ledger.shelves())),
            Ask::Differing(theirs, to) => drop(to.try_send(self.ledger.differing(&theirs))),
            Ask::Merge(theirs, first, to) => {
                let done = self.ledger.merge(theirs, first, self.clock.now);
                if done.is_ok() {
                    self.noted = true;
                    let shared = self.ledger.shared(&self.library.shared());
                    if shared != self.library.shared() {
                        out = self.take_over(shared);
                        self.note();
                    }
                }
                let _ = to.try_send(done);
            }
            Ask::Choice(to) => drop(to.try_send(self.ledger.choice())),
            Ask::Agree(theirs, to) => {
                let _ = to.try_send(self.ledger.agree(theirs, self.clock.now));
                self.noted = true;
            }
            Ask::Downloads(to) => drop(to.try_send(self.library.downloads.iter().filter(|d| d.done).cloned().collect())),
            Ask::Missing(mine, theirs, to) => {
                let _ = to.try_send(self.ledger.missing(&mine, theirs));
                self.noted = true;
            }
            Ask::Got(parcel, file) => {
                self.ledger.got(parcel.key());
                self.noted = true;
                let Some(entry) = parcel.entry else { return vec![Action::Recordings] };
                if self.library.download(&parcel.id, &entry.url).is_none() {
                    self.library.downloads.insert(0, Download { id: parcel.id, entry, file, done: true });
                    self.changed = true;
                }
            }
        }
        out
    }

    fn take_over(&mut self, shared: Shared) -> Vec<Action> {
        let place = |state: &Self| state.clip.as_ref().map_or(0, |clip| state.library.position(&clip.episode.url));
        let before = place(self);
        self.share(shared);
        let after = place(self);
        // Die angehaltene Folge lief inzwischen auf dem Handy weiter.
        let moved = self.now.phase == Phase::Paused && after != 0 && after != before;
        if moved { vec![Action::Engine(Command::Seek(after as f32 / 1000.0))] } else { Vec::new() }
    }

    pub fn meet(&mut self, view: View) {
        if view.link != self.peers.link {
            self.code = view.link.as_deref().and_then(drawn);
        }
        let known = |id: &str| self.peers.devices.iter().any(|d| d.id == id);
        let new = view.devices.iter().find(|d| !known(&d.id)).map(|d| d.name.clone());
        self.peers = view;
        if let Some(name) = new.filter(|_| self.sheet == Some(Sheet::Connect)) {
            self.library.settings.pairing_offered = true;
            self.changed = true;
            self.sheet = Some(Sheet::Shared(Some(name)));
        }
    }

    /// Der Vorschlag kommt ein einziges Mal: beim zweiten Start, wenn noch nichts verbunden ist.
    pub fn offer_pairing(&mut self) {
        let settings = &self.library.settings;
        if settings.onboarded && !settings.pairing_offered && self.peers.devices.is_empty() && self.sheet.is_none() {
            self.sheet = Some(Sheet::Pair);
            self.library.settings.pairing_offered = true;
            self.changed = true;
        }
    }

    pub fn choose_shared(&mut self, choice: Choice) -> Vec<Action> {
        self.ledger.choose(choice, self.clock.now);
        self.noted = true;
        self.note();
        vec![Action::Job(Job::Soon)]
    }

    /// Bestätigt die neue Verbindung und zeigt, was abgeglichen wird; `new` nennt das neue Gerät.
    pub fn shared_sheet(&self, new: bool) -> Element<'_> {
        let t = self.texts;
        let now = self.ledger.choice();
        let line = |label, on, change: fn(Choice, bool) -> Choice| item::builder(label).toggler(on, move |on| Message::Share(change(now, on)));
        let list = section()
            .add(line(t.sync_stations, now.stations, |c, on| Choice { stations: on, ..c }))
            .add(line(t.sync_titles, now.titles, |c, on| Choice { titles: on, ..c }))
            .add(line(t.sync_podcasts, now.podcasts, |c, on| Choice { podcasts: on, ..c }))
            .add(item::builder(t.sync_files).description(t.sync_files_text).toggler(now.files, move |on| Message::Share(Choice { files: on, ..now })));
        let intro = text::body(if new { t.connected_text } else { t.sync_what_text }).width(Length::Fill);
        column::with_capacity(2).push(intro).push(list).spacing(theme::spacing().space_s).into()
    }

    pub fn pair_sheet(&self) -> Element<'_> {
        let t = self.texts;
        column::with_capacity(2).push(text::body(t.pair_phone_text)).push(text::caption(t.pair_hint)).spacing(theme::spacing().space_s).width(Length::Fill).into()
    }

    /// «Heute, 14:05».
    fn moment(&self, ms: i64) -> String {
        let time = local(ms).map(|at| at.strftime("%H:%M").to_string()).unwrap_or_default();
        format!("{}, {time}", self.day(ms))
    }

    fn trouble(&self) -> Option<&'static str> {
        let t = self.texts;
        Some(match self.peers.trouble? {
            Trouble::Offline => t.sync_offline,
            Trouble::Away => t.sync_away,
            Trouble::Clock => t.sync_clock,
            Trouble::Code => t.sync_code,
            Trouble::Parted => t.sync_parted,
            Trouble::Foreign => t.sync_foreign,
        })
    }

    pub fn peers_section(&self) -> Element<'_> {
        let t = self.texts;
        let entry = |symbol, title: String, detail: String, end: Element<'static>| {
            widget::list::button(item::builder(title).icon(glyph(symbol, 20)).description(detail).control(end))
        };
        let mut list = section().title(t.devices);
        for device in &self.peers.devices {
            let detail = match self.trouble() {
                _ if self.peers.busy => t.syncing.into(),
                _ if self.peers.trading => t.sync_trading.into(),
                Some(trouble) => trouble.into(),
                None if device.synced == 0 => t.synced_never.into(),
                None => fill(t.synced, &[&self.moment(device.synced)]),
            };
            let part = Message::Open(Sheet::Confirm(Doom::Part(device.id.clone(), device.name.clone())));
            let part = button::icon(sign(icons::CLEAR)).name(t.part).on_press(part);
            let part = tooltip(part, text::caption(t.part), tooltip::Position::Bottom);
            list = list.add(entry(icons::DEVICES, device.name.clone(), detail, part.into()).on_press(Message::Job(Job::Now)));
        }
        let none = || widget::space::horizontal().width(0).into();
        if !self.peers.devices.is_empty() {
            list = list.add(entry(icons::CHECK, t.sync_what.into(), t.sync_what_text.into(), none()).on_press(Message::Open(Sheet::Shared(None))));
        }
        // Ohne verbundenes Gerät steht sonst nirgends, weshalb die Verbindung nicht zustande kam.
        let hint = self.trouble().filter(|_| self.peers.devices.is_empty()).unwrap_or(t.devices_text);
        list = list.add(entry(icons::ADD, t.connect.into(), hint.into(), none()).on_press(Message::Open(Sheet::Connect)));
        if !self.peers.devices.is_empty() {
            let anywhere = item::builder(t.sync_anywhere).icon(glyph(icons::WIFI, 20)).description(t.sync_anywhere_text);
            list = list.add(anywhere.toggler(self.peers.anywhere, |on| Message::Job(Job::Reach(on))));
        }
        list.into()
    }

    /// Der QR-Code, bis das Handy ihn gelesen hat oder er abgelaufen ist.
    pub fn connect(&self) -> Element<'_> {
        let t = self.texts;
        let space = theme::spacing();
        let picture: Element = match (&self.code, self.trouble()) {
            (Some(code), _) => container(icon::icon(code.clone()).size(CODE)).into(),
            (None, Some(trouble)) if !self.peers.busy => text::body(trouble).align_x(Alignment::Center).into(),
            (None, _) if self.peers.busy => single(text::body(t.connecting)).into(),
            (None, _) => widget::space::vertical().height(0).into(),
        };
        column::with_capacity(3)
            .push(text::body(t.connect_text).width(Length::Fill))
            .push(picture.apply(container).center_x(Length::Fill).center_y(f32::from(CODE)))
            .push(text::caption(t.connect_note))
            .spacing(space.space_s)
            .align_x(Alignment::Center)
            .into()
    }

    /// Ohne Kamera geht der Link auch von Hand aufs Handy.
    pub fn connect_button(&self) -> Element<'_> {
        let t = self.texts;
        match &self.peers.link {
            Some(link) => button::suggested(t.copy_link).on_press(Message::Copy(link.clone())),
            None => button::suggested(t.connect_new).on_press_maybe((!self.peers.busy).then_some(Message::Job(Job::Invite))),
        }
        .into()
    }

    /// Was beim Öffnen und Schliessen des QR-Codes zu tun ist.
    pub fn inviting(&self, before: Option<&Sheet>) -> Option<Action> {
        let [was, is] = [before, self.sheet.as_ref()].map(|sheet| sheet == Some(&Sheet::Connect));
        (was != is).then_some(Action::Job(if is { Job::Invite } else { Job::EndInvite }))
    }
}
