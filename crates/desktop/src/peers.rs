//! Abgleich mit dem Handy: der Abschnitt «Geräte» in den Einstellungen, der QR-Code und was der Abgleich vom Bestand wissen will.
use std::sync::mpsc::{SyncSender, sync_channel};
use std::time::Duration;

use cosmic::iced::{Alignment, Length};
use cosmic::widget::settings::{item, section};
use cosmic::widget::{self, button, column, container, icon, text, tooltip};
use cosmic::{Apply, theme};
use qrcode::{Color, EcLevel, QrCode};
use swissecho_core::sync::{Entries, Refusal, Shared};
use swissecho_engine::{Command, Phase};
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

/// Was der Abgleich tun soll.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    Invite,
    EndInvite,
    /// Dieses Gerät nicht mehr kennen.
    Part(String),
    /// Auch über das Relay.
    Reach(bool),
    Now,
}

/// Was der Abgleich vom Bestand wissen will. Beantwortet wird es dort, wo der Bestand liegt, sonst überholten sich zwei Änderungen.
#[derive(Clone, Debug)]
pub enum Ask {
    Shelves(SyncSender<Vec<u64>>),
    Differing(Vec<u64>, SyncSender<Entries>),
    Merge(Entries, bool, SyncSender<Result<(), Refusal>>),
}

/// Reicht Fragen des Abgleichs an den Zustand weiter und wartet auf die Antwort.
pub struct Bridge(pub UnboundedSender<Message>);

impl Bridge {
    fn ask<T>(&self, question: impl FnOnce(SyncSender<T>) -> Ask) -> Option<T> {
        let (send, answer) = sync_channel(1);
        self.0.send(Message::Ask(question(send))).ok()?;
        answer.recv_timeout(PATIENCE).ok()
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

    fn changed(&self, view: View) {
        let _ = self.0.send(Message::Peers(view));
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
                    let shared = self.ledger.shared();
                    if shared != self.library.shared() {
                        out = self.take_over(shared);
                        self.note();
                    }
                }
                let _ = to.try_send(done);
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
            self.sheet = None;
            self.say(fill(self.texts.connected, &[&name]));
        }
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
                Some(trouble) => trouble.into(),
                None if device.synced == 0 => t.synced_never.into(),
                None => fill(t.synced, &[&self.moment(device.synced)]),
            };
            let part = Message::Open(Sheet::Confirm(Doom::Part(device.id.clone(), device.name.clone())));
            let part = button::icon(sign(icons::CLEAR)).name(t.part).on_press(part);
            let part = tooltip(part, text::caption(t.part), tooltip::Position::Bottom);
            list = list.add(entry(icons::DEVICES, device.name.clone(), detail, part.into()).on_press(Message::Job(Job::Now)));
        }
        let none = widget::space::horizontal().width(0).into();
        // Ohne verbundenes Gerät steht sonst nirgends, weshalb die Verbindung nicht zustande kam.
        let hint = self.trouble().filter(|_| self.peers.devices.is_empty()).unwrap_or(t.devices_text);
        list = list.add(entry(icons::ADD, t.connect.into(), hint.into(), none).on_press(Message::Open(Sheet::Connect)));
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
