//! Computer und Handy spielen zugleich. Der Ton kommt vom Computer; das Handy sagt, was es möchte, und bekommt gezeigt, was läuft.
use std::sync::Arc;

use cosmic::iced::Alignment;
use cosmic::widget::{button, column, row, text};
use cosmic::theme;
use swissecho_core::Station;
use swissecho_core::cast::{Media, Phase as There};
use swissecho_core::duet::{MOST, Now, Side, Wish};
use swissecho_core::library::Started;
use swissecho_core::playback::addresses;
use swissecho_engine::{Command, Partner, Phase};
use swissecho_sync::duet::{Duet, News, Said};

use crate::peers::Job;
use crate::sheets::{chip, entry};
use crate::shows::Item;
use crate::state::{Action, Message, State};
use crate::texts::fill;
use crate::view::{Element, icons};

/// Eine Stelle, die von selbst weiterläuft, ist keine Neuigkeit; erst ab so vielen Sekunden Abweichung.
const LEAP: f64 = 2.0;
/// So viele Millisekunden verschiebt ein Druck.
const STEP: i32 = 5;

pub struct Together {
    pub line: Arc<Duet>,
    /// Was das Handy zuletzt erfahren hat, und wann.
    told: Option<(Now, i64)>,
}

impl State {
    fn partner(&self, line: &Arc<Duet>) -> Command {
        let send = line.clone();
        line.shift(self.settings().shift);
        Command::Together(Some(Partner { side: self.settings().side, since: line.since(), send: Arc::new(move |piece| send.send(piece)) }))
    }

    pub fn duet(&mut self, news: News) -> Vec<Action> {
        let t = self.texts;
        match news {
            // Geführt wird immer am Computer; zwei Computer verbinden sich nicht.
            News::Begun(line) if !line.leads => {
                line.end();
                Vec::new()
            }
            News::Begun(line) => {
                let mut out = Vec::new();
                if self.now.cast.is_some() {
                    out.push(Action::Engine(Command::Cast(None)));
                }
                out.push(Action::Engine(self.partner(&line)));
                self.say(fill(t.duet_with, &[&line.name]));
                self.duet = Some(Together { line, told: None });
                out
            }
            News::Said(Said::Wish(wish)) if self.duet.is_some() => self.grant(wish),
            News::Said(_) => Vec::new(),
            News::Failed(name) => {
                self.say(fill(t.duet_failed, &[&name]));
                Vec::new()
            }
            // Wer hier selbst aufgehört hat, weiss es schon.
            News::Ended(name) if self.duet.take().is_some() => {
                self.say(fill(t.duet_ended, &[&name]));
                vec![Action::Engine(Command::Together(None))]
            }
            News::Ended(_) => Vec::new(),
        }
    }

    /// Spielt wieder allein. Der Computer spielt dabei weiter.
    pub fn apart(&mut self) -> Vec<Action> {
        match self.duet.take() {
            Some(_) => vec![Action::Job(Job::Apart), Action::Engine(Command::Together(None))],
            None => Vec::new(),
        }
    }

    pub fn choose_side(&mut self, side: Side) -> Vec<Action> {
        self.library.settings.side = side;
        self.changed = true;
        self.duet.as_ref().map(|duet| Action::Engine(self.partner(&duet.line))).into_iter().collect()
    }

    /// Verschiebt das Handy gegen den Computer. Das wirkt in der laufenden Wiedergabe, damit man es hört.
    pub fn choose_shift(&mut self, millis: i32) {
        let millis = millis.clamp(-MOST, MOST);
        self.library.settings.shift = millis;
        self.changed = true;
        if let Some(duet) = &self.duet {
            duet.line.shift(millis);
        }
    }

    /// Tut, was am Handy gedrückt wurde.
    fn grant(&mut self, wish: Wish) -> Vec<Action> {
        match wish {
            Wish::Play(media) if media.live => {
                let known = self.catalog.stations.iter().chain(&self.library.own_stations()).find(|s| addresses(s, true).contains(&media.url.as_str())).cloned();
                // Ein eigener Sender, der noch nicht abgeglichen ist, spielt trotzdem.
                let station = known.unwrap_or_else(|| Station { id: format!("handy:{}", media.url), name: media.title, url: media.url, ..Default::default() });
                self.play(station)
            }
            Wish::Play(media) => {
                let position = (media.position * 1000.0) as i64;
                self.library.remember_position(&media.url, position, 0);
                let known = self.library.started.iter().find(|s| s.url == media.url).cloned();
                let entry = known.unwrap_or_else(|| Started { url: media.url, title: media.title, show: media.subtitle, image: media.image, ..Default::default() });
                self.play_item(Item::from(&entry))
            }
            Wish::Resume if self.now.phase == Phase::Paused => vec![Action::Engine(Command::Resume)],
            Wish::Pause => vec![Action::Engine(Command::Pause)],
            Wish::Stop => vec![Action::Engine(Command::Stop)],
            Wish::Seek(at) if self.clip.is_some() => vec![Action::Engine(Command::Seek(at as f32))],
            Wish::Speed(speed) => vec![Action::Engine(Command::Speed(speed as f32))],
            Wish::Side(side) => self.choose_side(side),
            Wish::Shift(millis) => {
                self.choose_shift(millis);
                Vec::new()
            }
            Wish::Resume | Wish::Seek(_) => Vec::new(),
        }
    }

    fn running(&self) -> Now {
        let now = &self.now;
        let media = if let Some(clip) = &self.clip {
            let e = &clip.episode;
            let image = if clip.show.image.is_empty() { &e.image } else { &clip.show.image };
            Some(Media { url: e.url.clone(), content_type: "audio/mpeg".into(), title: e.title.clone(), subtitle: clip.show.title.clone(), image: image.clone(), live: false, speed: 1.0, ..Default::default() })
        } else {
            now.station.as_ref().map(|s| Media { url: s.url.clone(), title: s.name.clone(), live: true, speed: 1.0, ..Default::default() })
        };
        let phase = match now.phase {
            Phase::Idle | Phase::Mute => There::Idle,
            Phase::Connecting | Phase::Reconnecting => There::Loading,
            Phase::Playing => There::Playing,
            Phase::Paused => There::Paused,
        };
        Now { media, phase, position: f64::from(now.position), duration: f64::from(now.duration), side: self.settings().side, shift: self.settings().shift }
    }

    /// Hält das Handy auf dem Stand des Computers.
    pub fn retell(&mut self) -> Option<Action> {
        let now = self.duet.is_some().then(|| self.running())?;
        let at = self.clock.now;
        let duet = self.duet.as_mut()?;
        if let Some((old, since)) = &duet.told {
            let moved = if old.phase == There::Playing { (at - since) as f64 / 1000.0 } else { 0.0 };
            let calm = (old.position + moved - now.position).abs() < LEAP;
            if calm && *old == (Now { position: old.position, ..now.clone() }) {
                return None;
            }
        }
        duet.told = Some((now.clone(), at));
        Some(Action::Job(Job::Tell(now)))
    }

    /// Die Auswahl, solange zwei Geräte spielen.
    pub fn duet_sheet(&self) -> Element<'_> {
        let t = self.texts;
        let side = self.settings().side;
        let sides = [(Side::Both, t.duet_both), (Side::Left, t.duet_left), (Side::Right, t.duet_right)];
        let mut list = column::with_capacity(7).spacing(theme::spacing().space_xs).push(text::body(t.duet_text));
        for (one, label) in sides {
            list = list.push(chip(label, one == side, Message::Side(one)));
        }
        let shift = self.settings().shift;
        let row = row::with_capacity(3)
            .spacing(theme::spacing().space_s)
            .align_y(Alignment::Center)
            .push(button::standard(t.duet_sooner).on_press(Message::Sooner(shift + STEP)))
            .push(text::body(format!("{shift} ms")))
            .push(button::standard(t.duet_later).on_press(Message::Sooner(shift - STEP)));
        list = list.push(text::body(t.duet_echo)).push(row.wrap());
        list.push(entry(icons::CAST, t.duet_end, Message::Together(None))).into()
    }
}
