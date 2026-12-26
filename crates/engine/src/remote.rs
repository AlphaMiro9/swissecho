//! Eine Tondatei im Netz, in der man springen kann wie in einer auf der Platte. Reisst die Leitung, geht es an derselben Stelle weiter.
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use swissecho_audio::MediaSource;
use swissecho_core::playback::retry_delay;
use ureq::Agent;

use crate::stream::{Response, SILENCE, Watched, header};

/// So lange wartet ein Sprung höchstens auf eine stumme Leitung.
const GLANCE: Duration = Duration::from_millis(100);
/// Näheres holt die offene Verbindung schneller als eine neue.
const NEAR: u64 = 256 << 10;

/// Was Wiedergabe und Datei voneinander wissen müssen.
#[derive(Clone, Default)]
pub struct Link {
    /// Nummer des neusten Wunschs. Stimmt sie nicht mit `serving` überein, wartet schon der nächste.
    pub wish: Arc<AtomicU64>,
    pub serving: Arc<AtomicU64>,
    /// Die Leitung ist weg, es wird neu versucht.
    pub trouble: Arc<AtomicBool>,
    /// Die Datei gibt es nicht; da hilft kein neuer Versuch.
    pub gone: Arc<AtomicBool>,
}

impl Link {
    pub fn interrupted(&self) -> bool {
        self.wish.load(Ordering::Acquire) != self.serving.load(Ordering::Acquire)
    }
}

/// Antwort auf die Frage nach einem Teil einer Datei.
pub struct Part {
    pub response: Response,
    /// Ab hier liefert der Server wirklich; manche beginnen immer von vorn.
    pub from: u64,
    pub total: Option<u64>,
}

pub enum Refusal {
    /// Später nochmals versuchen.
    Later(String),
    Never(String),
}

/// Fragt nach allem ab `from`. `tag` stellt sicher, dass es noch dieselbe Datei ist.
pub fn ask(agent: &Agent, url: &str, from: u64, tag: &str) -> Result<Part, Refusal> {
    let mut request = agent.get(url);
    if from > 0 {
        request = request.header("Range", format!("bytes={from}-"));
        if !tag.is_empty() {
            request = request.header("If-Range", tag);
        }
    }
    let response = request.call().map_err(|e| match e {
        ureq::Error::StatusCode(code) if (400..500).contains(&code) && ![408, 425, 429].contains(&code) => Refusal::Never(e.to_string()),
        ureq::Error::BadUri(_) => Refusal::Never(e.to_string()),
        e => Refusal::Later(e.to_string()),
    })?;
    if response.status() == 206 {
        // «bytes 100-199/200»
        let range = header(&response, "content-range").trim_start_matches("bytes").trim();
        let start = range.split('-').next().and_then(|n| n.parse().ok());
        let total = range.split('/').nth(1).and_then(|n| n.parse().ok());
        let start = start.filter(|start| *start <= from).ok_or_else(|| Refusal::Later(format!("Antwort passt nicht: {range}")))?;
        return Ok(Part { response, from: start, total });
    }
    let total = header(&response, "content-length").parse().ok();
    Ok(Part { response, from: 0, total })
}

pub struct Remote {
    agent: Agent,
    url: String,
    link: Link,
    /// Gelesen wird immer nur von einem Faden; der Riegel ist da, weil Symphonia ihn verlangt.
    body: Mutex<Option<Watched>>,
    at: u64,
    total: Option<u64>,
}

impl Remote {
    /// Wartet, bis der Server zum ersten Mal antwortet: Erst dann ist die Länge bekannt.
    pub fn open(agent: &Agent, url: &str, link: Link) -> io::Result<Self> {
        let mut remote = Remote { agent: agent.clone(), url: url.into(), link, body: Mutex::new(None), at: 0, total: None };
        remote.connected(0)?;
        Ok(remote)
    }

    /// Verbindet, bis es klappt, die Datei nicht existiert oder niemand mehr wartet.
    fn connected(&mut self, mut attempt: u32) -> io::Result<()> {
        loop {
            if attempt > 0 {
                self.link.trouble.store(true, Ordering::Relaxed);
                self.rest(retry_delay(attempt - 1))?;
            }
            if self.link.interrupted() {
                return Err(io::Error::other("unterbrochen"));
            }
            match ask(&self.agent, &self.url, self.at, "") {
                Ok(part) => {
                    self.total = part.total.or(self.total);
                    let mut body = Watched::new(part.response.into_body().into_reader());
                    if skip(&mut body, self.at - part.from, &self.link).is_ok() {
                        *self.body.get_mut().unwrap_or_else(|e| e.into_inner()) = Some(body);
                        return Ok(());
                    }
                }
                Err(Refusal::Later(why)) => tracing::info!("Folge: {why}"),
                Err(Refusal::Never(why)) => {
                    tracing::warn!("Folge: {why}");
                    self.link.gone.store(true, Ordering::Relaxed);
                    return Err(io::ErrorKind::NotFound.into());
                }
            }
            attempt += 1;
        }
    }

    fn rest(&self, time: Duration) -> io::Result<()> {
        let mut left = time;
        while !left.is_zero() {
            if self.link.interrupted() {
                return Err(io::Error::other("unterbrochen"));
            }
            let part = left.min(GLANCE);
            std::thread::sleep(part);
            left -= part;
        }
        Ok(())
    }
}

/// Liest über `count` Bytes hinweg.
fn skip(body: &mut Watched, mut count: u64, link: &Link) -> io::Result<()> {
    let mut waste = [0; 8192];
    while count > 0 {
        let most = waste.len().min(usize::try_from(count).unwrap_or(usize::MAX));
        match patient(body, &mut waste[..most], link)? {
            0 => return Err(io::ErrorKind::UnexpectedEof.into()),
            n => count -= n as u64,
        }
    }
    Ok(())
}

/// Wartet auf die Leitung, aber nicht länger, als jemand zuhört.
fn patient(body: &mut Watched, out: &mut [u8], link: &Link) -> io::Result<usize> {
    let mut quiet = Duration::ZERO;
    loop {
        if link.interrupted() {
            return Err(io::Error::other("unterbrochen"));
        }
        match body.wait(out, GLANCE) {
            Err(e) if e.kind() == io::ErrorKind::TimedOut && quiet < SILENCE => quiet += GLANCE,
            done => return done,
        }
    }
}

impl Read for Remote {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let mut attempt = 0;
        loop {
            if out.is_empty() || self.total.is_some_and(|total| self.at >= total) {
                return Ok(0);
            }
            let body = self.body.get_mut().unwrap_or_else(|e| e.into_inner());
            if let Some(open) = body {
                match patient(open, out, &self.link) {
                    // Ohne Längenangabe ist das Ende der Leitung das Ende der Datei.
                    Ok(0) if self.total.is_none() => return Ok(0),
                    Ok(n) if n > 0 => {
                        self.at += n as u64;
                        self.link.trouble.store(false, Ordering::Relaxed);
                        return Ok(n);
                    }
                    Err(_) if self.link.interrupted() => return Err(io::Error::other("unterbrochen")),
                    _ => {}
                }
                *body = None;
                attempt += 1;
            }
            self.connected(attempt)?;
        }
    }
}

impl Seek for Remote {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let target = match to {
            SeekFrom::Start(at) => Some(at),
            SeekFrom::Current(by) => self.at.checked_add_signed(by),
            SeekFrom::End(by) => self.total.and_then(|total| total.checked_add_signed(by)),
        };
        let target = target.ok_or(io::ErrorKind::InvalidInput)?;
        let body = self.body.get_mut().unwrap_or_else(|e| e.into_inner());
        let near = target.checked_sub(self.at).filter(|gap| *gap < NEAR);
        if near.is_none_or(|gap| body.as_mut().is_none_or(|body| skip(body, gap, &self.link).is_err())) {
            *body = None;
        }
        self.at = target;
        Ok(target)
    }
}

impl MediaSource for Remote {
    fn is_seekable(&self) -> bool {
        self.total.is_some()
    }

    fn byte_len(&self) -> Option<u64> {
        self.total
    }
}
