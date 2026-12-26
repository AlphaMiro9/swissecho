//! Die Wiedergabe auf einem Chromecast: gleiche Aufträge, gleicher Zustand wie am Computer, nur der Ton kommt von dort.
use std::time::Instant;

use swissecho_core::Station;
use swissecho_core::cast::{Media, Phase as There, Status};
use swissecho_core::playback::{addresses, retry_delay};

use crate::cast::{Ask, Device, Link, News};
use crate::episode::{Clip, Over};
use crate::player::{Phase, Remote};

/// Was spielt oder spielen soll.
#[derive(Clone, Debug)]
pub enum Source {
    Station(Box<Station>),
    Clip(Box<Clip>),
}

/// Was die Wiedergabe selbst regeln muss.
#[derive(Debug, PartialEq, Eq)]
pub enum Turn {
    Over(Over),
    /// Am Gerät gestoppt.
    Stopped,
    /// Getrennt, übernommen oder verschwunden.
    Left,
}

pub struct Away {
    link: Link,
    name: String,
    pub source: Option<Source>,
    /// Ob es spielen soll.
    wanted: bool,
    /// Ob das Gerät den Auftrag schon hat.
    loaded: bool,
    there: There,
    place: f64,
    since: Instant,
    reports: u64,
    pub length: f64,
    speed: f64,
    level: f32,
    fixed: bool,
    thrifty: bool,
    /// Fehlversuche mit diesem Sender, und wann der nächste folgt.
    attempt: u32,
    retry: Option<Instant>,
}

impl Away {
    pub fn new(device: Device, speed: f64) -> Self {
        Away {
            link: Link::open(device.address),
            name: device.name,
            source: None,
            wanted: false,
            loaded: false,
            there: There::Connecting,
            place: 0.0,
            since: Instant::now(),
            reports: 0,
            length: 0.0,
            speed,
            level: 1.0,
            fixed: true,
            thrifty: false,
            attempt: 0,
            retry: None,
        }
    }

    pub fn close(self) {
        self.link.close();
    }

    pub fn remote(&self) -> Remote {
        Remote { name: self.name.clone(), level: self.level, fixed: self.fixed }
    }

    pub fn phase(&self) -> Phase {
        match self.there {
            _ if self.source.is_none() => Phase::Idle,
            _ if !self.wanted => Phase::Paused,
            _ if self.attempt > 0 && self.there != There::Playing => Phase::Reconnecting,
            There::Playing if self.loaded => Phase::Playing,
            _ => Phase::Connecting,
        }
    }

    pub fn is_clip(&self) -> bool {
        matches!(self.source, Some(Source::Clip(_)))
    }

    /// Das Gerät meldet seine Stelle nur bei Änderungen; dazwischen rechnen wir weiter.
    pub fn position(&self) -> f64 {
        let moved = if self.phase() == Phase::Playing { self.since.elapsed().as_secs_f64() * self.speed } else { 0.0 };
        let at = self.place + moved;
        if self.length > 0.0 { at.min(self.length) } else { at }
    }

    fn put(&mut self, place: f64) {
        self.place = place;
        self.since = Instant::now();
    }

    pub fn play(&mut self, source: Source, wanted: bool, thrifty: bool) {
        self.put(if let Source::Clip(clip) = &source { clip.from } else { 0.0 });
        self.source = Some(source);
        self.wanted = wanted;
        self.thrifty = thrifty;
        self.attempt = 0;
        self.length = 0.0;
        if !wanted && self.loaded {
            self.link.send(Ask::Stop);
        }
        self.loaded = false;
        self.load();
    }

    /// Schickt den Auftrag ans Gerät, sobald es wirklich spielen soll.
    fn load(&mut self) {
        self.retry = None;
        if !self.wanted {
            return;
        }
        let Some(source) = &self.source else { return };
        self.link.send(Ask::Load(Box::new(media(source, self.place, self.speed, self.attempt, self.thrifty))));
        self.loaded = true;
        self.there = There::Loading;
    }

    pub fn pause(&mut self) {
        self.put(self.position());
        self.wanted = false;
        self.retry = None;
        if self.loaded {
            self.link.send(Ask::Pause);
        }
    }

    pub fn resume(&mut self) {
        if self.wanted {
            return;
        }
        self.put(self.place);
        self.wanted = true;
        if self.loaded {
            self.link.send(Ask::Play);
        } else {
            self.load();
        }
    }

    pub fn stop(&mut self) {
        if self.loaded {
            self.link.send(Ask::Stop);
        }
        self.forget();
    }

    fn forget(&mut self) {
        self.source = None;
        self.wanted = false;
        self.loaded = false;
        self.retry = None;
    }

    pub fn seek(&mut self, seconds: f64) {
        if !self.is_clip() {
            return;
        }
        // Knapp vor dem Schluss bleibt etwas zu hören.
        let end = if self.length > 0.0 { (self.length - 1.0).max(0.0) } else { f64::MAX };
        self.put(seconds.clamp(0.0, end));
        if self.loaded {
            self.link.send(Ask::Seek(self.place));
        }
    }

    pub fn set_speed(&mut self, speed: f64) {
        self.put(self.position());
        self.speed = speed;
        if self.loaded && self.is_clip() {
            self.link.send(Ask::Speed(speed));
        }
    }

    pub fn set_level(&mut self, level: f32) {
        if !self.fixed {
            self.level = level.clamp(0.0, 1.0);
            self.link.send(Ask::Volume(f64::from(self.level)));
        }
    }

    /// Verarbeitet, was das Gerät inzwischen meldete.
    pub fn follow(&mut self) -> Option<Turn> {
        if self.retry.is_some_and(|at| at <= Instant::now()) {
            self.load();
        }
        while let Some((news, fresh)) = self.link.next() {
            let News::Status(status, _) = news else { return Some(Turn::Left) };
            if let Some(turn) = self.receive(&status, fresh) {
                return Some(turn);
            }
        }
        None
    }

    fn receive(&mut self, status: &Status, fresh: bool) -> Option<Turn> {
        self.level = status.volume as f32;
        self.fixed = status.fixed_volume;
        if status.phase == There::Closed {
            return Some(Turn::Left);
        }
        if !fresh || !self.loaded {
            return None;
        }
        let before = std::mem::replace(&mut self.there, status.phase);
        // Ein Herzschlag bringt keine neue Stelle, und nach einem Aussetzer fehlt sie zuerst noch.
        if status.reports != self.reports && status.reports > 0 {
            self.put(status.position);
            self.length = status.duration;
        } else if status.phase != before {
            self.put(self.place);
        }
        self.reports = status.reports;
        if status.phase == before {
            return None;
        }
        // Nur ein Wechsel zählt: Kurz nach «Weiter» meldet das Gerät noch die alte Pause.
        match status.phase {
            There::Playing => {
                self.wanted = true;
                self.attempt = 0;
            }
            There::Paused => self.wanted = false,
            There::Ended if self.is_clip() => return Some(self.over(Over::Finished)),
            There::Failed if self.is_clip() => return Some(self.over(Over::Broken)),
            // Ein Sender endet nie von selbst: mit der nächsten Adresse nochmals.
            There::Ended | There::Failed => {
                self.loaded = false;
                self.retry = Some(Instant::now() + retry_delay(self.attempt));
                self.attempt += 1;
            }
            There::Idle if matches!(before, There::Playing | There::Paused) => {
                self.forget();
                return Some(Turn::Stopped);
            }
            _ => {}
        }
        None
    }

    fn over(&mut self, over: Over) -> Turn {
        self.forget();
        Turn::Over(over)
    }
}

/// Was das Gerät wissen muss. Es holt den Ton selbst aus dem Netz.
fn media(source: &Source, at: f64, speed: f64, attempt: u32, thrifty: bool) -> Media {
    match source {
        Source::Station(station) => {
            let list = addresses(station, thrifty);
            let url = list.get(attempt as usize % list.len().max(1)).copied().unwrap_or_default();
            let path = url.split('?').next().unwrap_or_default();
            // Andere Adressen können ein anderes Format haben; das Gerät erkennt es selbst.
            let own = url == station.url;
            let kind = if path.ends_with(".m3u8") || own && station.hls {
                "application/x-mpegurl"
            } else if own && station.codec.to_uppercase().starts_with("AAC") {
                "audio/aac"
            } else {
                "audio/mpeg"
            };
            Media { url: url.into(), content_type: kind.into(), title: station.name.clone(), live: true, speed: 1.0, ..Default::default() }
        }
        Source::Clip(clip) => Media {
            url: clip.url.clone(),
            content_type: "audio/mpeg".into(),
            title: clip.title.clone(),
            subtitle: clip.show.clone(),
            image: clip.image.clone(),
            live: false,
            position: at,
            speed,
        },
    }
}
