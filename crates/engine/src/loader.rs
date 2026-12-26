//! Lädt Folgen für später, eine nach der anderen. Nach Funkloch und Neustart geht es dort weiter, wo es aufhörte.
use std::collections::VecDeque;
use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use swissecho_core::playback::retry_delay;
use ureq::Agent;

use crate::remote::{Refusal, ask};
use crate::store;
use crate::stream::{self, Watched, header};

/// Grösser ist keine Folge; eine endlose Adresse füllte sonst die Platte.
const MOST: u64 = 4 << 30;
/// Kennzeichnet eine Marke, die nur aus der Länge besteht.
const LENGTH: &str = "laenge:";
/// So oft wird der Fortschritt gemeldet.
const STEP: Duration = Duration::from_millis(400);

#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    /// Anteil von 0 bis 1; ohne Grössenangabe des Servers bleibt er 0.
    Progress(String, f32),
    Done(String),
    Failed(String),
}

#[derive(Clone, PartialEq)]
struct Job {
    file: String,
    url: String,
}

#[derive(Default)]
struct Queue {
    jobs: VecDeque<Job>,
    /// Das Netz kostet Daten: warten.
    hold: bool,
    closed: bool,
}

#[derive(Default)]
struct Shared {
    queue: Mutex<Queue>,
    changed: Condvar,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Queue> {
        self.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wanted(&self, job: &Job) -> bool {
        let queue = self.lock();
        !queue.closed && !queue.hold && queue.jobs.contains(job)
    }
}

pub struct Loader {
    folder: PathBuf,
    shared: Arc<Shared>,
    thread: Option<JoinHandle<()>>,
}

enum Stop {
    /// Abgebrochen, angehalten oder beendet; was da ist, bleibt vorerst liegen.
    Asked,
    Later(String),
    Never(String),
}

fn beside(path: &Path, end: &str) -> PathBuf {
    path.with_added_extension(end)
}

fn clear(path: &Path) {
    for path in [path.to_owned(), beside(path, "teil"), beside(path, "marke")] {
        let _ = std::fs::remove_file(path);
    }
}

impl Loader {
    pub fn new(folder: PathBuf, tell: impl Fn(Report) + Send + 'static) -> Self {
        let shared = Arc::new(Shared::default());
        let (own, to) = (shared.clone(), folder.clone());
        let thread = std::thread::spawn(move || work(&own, &to, &tell));
        Loader { folder, shared, thread: Some(thread) }
    }

    pub fn path(&self, file: &str) -> PathBuf {
        self.folder.join(file)
    }

    pub fn start(&self, file: &str, url: &str) {
        let job = Job { file: file.into(), url: url.into() };
        let mut queue = self.shared.lock();
        if !queue.jobs.contains(&job) {
            queue.jobs.push_back(job);
            self.shared.changed.notify_all();
        }
    }

    /// Bricht ab oder löscht.
    pub fn remove(&self, file: &str) {
        self.shared.lock().jobs.retain(|job| job.file != file);
        self.shared.changed.notify_all();
        // Schreibt der Faden gerade daran, räumt er selbst nochmals auf.
        clear(&self.path(file));
    }

    pub fn hold(&self, on: bool) {
        self.shared.lock().hold = on;
        self.shared.changed.notify_all();
    }
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.changed.notify_all();
        // Der Faden kann noch auf das Netz warten; das Programm soll deswegen nicht hängen.
        drop(self.thread.take());
    }
}

fn work(shared: &Shared, folder: &Path, tell: &dyn Fn(Report)) {
    let agent = stream::agent();
    let mut attempt = 0;
    loop {
        let job = {
            let mut queue = shared.lock();
            loop {
                if queue.closed {
                    return;
                }
                if let Some(job) = queue.jobs.front().filter(|_| !queue.hold) {
                    break job.clone();
                }
                queue = shared.changed.wait(queue).unwrap_or_else(|e| e.into_inner());
            }
        };
        let path = folder.join(&job.file);
        let begun = size(&beside(&path, "teil"));
        let done = load(&agent, &job, &path, &|| shared.wanted(&job), tell);
        let mut queue = shared.lock();
        let known = queue.jobs.contains(&job);
        match done {
            _ if !known => clear(&path),
            Ok(()) => {
                queue.jobs.retain(|j| *j != job);
                drop(queue);
                attempt = 0;
                tell(Report::Done(job.file));
            }
            Err(Stop::Asked) => {}
            Err(Stop::Never(why)) => {
                tracing::warn!("Laden: {why}");
                queue.jobs.retain(|j| *j != job);
                drop(queue);
                clear(&path);
                tell(Report::Failed(job.file));
            }
            Err(Stop::Later(why)) => {
                tracing::info!("Laden: {why}");
                // Eine störrische Folge hält die anderen nicht auf.
                queue.jobs.retain(|j| *j != job);
                queue.jobs.push_back(job);
                attempt = if size(&beside(&path, "teil")) > begun { 0 } else { attempt + 1 };
                // Neues in der Schlange weckt; sonst wächst die Pause.
                drop(shared.changed.wait_timeout(queue, retry_delay(attempt)));
            }
        }
    }
}

fn size(path: &Path) -> u64 {
    std::fs::metadata(path).map_or(0, |m| m.len())
}

fn load(agent: &Agent, job: &Job, path: &Path, wanted: &dyn Fn() -> bool, tell: &dyn Fn(Report)) -> Result<(), Stop> {
    if path.exists() {
        return Ok(());
    }
    // Ein HLS-Stream besteht aus vielen Stücken; geladen würde nur ihr Verzeichnis.
    if job.url.split('?').next().is_some_and(|url| url.ends_with(".m3u8")) {
        return Err(Stop::Never("HLS lässt sich nicht laden".into()));
    }
    let disk = |e: std::io::Error| Stop::Never(e.to_string());
    let (part, mark) = (beside(path, "teil"), beside(path, "marke"));
    std::fs::create_dir_all(path.parent().unwrap_or(path)).map_err(disk)?;
    let tag = std::fs::read_to_string(&mark).unwrap_or_default();
    // Ohne Merkmal der Datei wäre ungewiss, ob der Rest noch zum Anfang passt.
    let have = if tag.is_empty() { 0 } else { size(&part) };
    let length = tag.strip_prefix(LENGTH);
    let answer = match ask(agent, &job.url, have, if length.is_some() { "" } else { &tag }) {
        // Nur die Länge ist bekannt, und die stimmt nicht mehr: Es ist eine andere Datei.
        Ok(part) if have > 0 && length.is_some_and(|known| part.total.map(|t| t.to_string()).as_deref() != Some(known)) => {
            clear(path);
            ask(agent, &job.url, 0, "")
        }
        // Mehr als alles kann es nicht geben: Der Rest passt nicht zum Anfang.
        Err(Refusal::Never(_)) if have > 0 => {
            clear(path);
            ask(agent, &job.url, 0, "")
        }
        answer => answer,
    };
    let answer = answer.map_err(|refusal| match refusal {
        Refusal::Later(why) => Stop::Later(why),
        Refusal::Never(why) => Stop::Never(why),
    })?;
    if header(&answer.response, "content-type").starts_with("text/html") {
        return Err(Stop::Never("eine Webseite statt Ton".into()));
    }
    let resumed = have > 0 && answer.from == have;
    let mut at = if resumed { have } else { 0 };
    if !resumed {
        if answer.from != 0 {
            return Err(Stop::Later("falscher Anfang".into()));
        }
        // Schwache Merkmale versprechen nicht dieselben Bytes.
        let tag = Some(header(&answer.response, "etag")).filter(|t| !t.is_empty() && !t.starts_with("W/"));
        let tag = tag.unwrap_or(header(&answer.response, "last-modified")).to_owned();
        // Manche Server nennen nur die Länge. Besser als bei jedem Funkloch von vorn zu beginnen.
        let tag = if tag.is_empty() { answer.total.map_or(tag, |total| format!("{LENGTH}{total}")) } else { tag };
        let _ = std::fs::remove_file(&part);
        store::write(&mark, tag.as_bytes()).map_err(disk)?;
    }
    let mut file = OpenOptions::new().create(true).append(true).open(&part).map_err(disk)?;
    let total = answer.total;
    if total.is_some_and(|total| total > MOST) {
        return Err(Stop::Never("zu gross".into()));
    }
    let mut body = Watched::new(answer.response.into_body().into_reader());
    let mut told: Option<Instant> = None;
    let mut piece = [0; 32 << 10];
    loop {
        if !wanted() {
            return Err(Stop::Asked);
        }
        if told.is_none_or(|told| told.elapsed() > STEP) {
            told = Some(Instant::now());
            tell(Report::Progress(job.file.clone(), total.map_or(0.0, |total| at as f32 / total.max(1) as f32)));
        }
        match body.read(&mut piece).map_err(|e| Stop::Later(e.to_string()))? {
            0 => break,
            n => file.write_all(&piece[..n]).map_err(disk)?,
        }
        at = size_of(&file).map_err(disk)?;
        if at > MOST {
            return Err(Stop::Never("zu gross".into()));
        }
    }
    if at == 0 || total.is_some_and(|total| at < total) {
        return Err(Stop::Later(format!("nach {at} Bytes abgerissen")));
    }
    file.sync_all().map_err(disk)?;
    drop(file);
    // Wer abbricht und gleich wieder lädt, nimmt dem ersten Versuch die Datei weg; der nächste beginnt dann neu.
    std::fs::rename(&part, path).map_err(|e| if e.kind() == std::io::ErrorKind::NotFound { Stop::Later(e.to_string()) } else { disk(e) })?;
    let _ = std::fs::remove_file(&mark);
    Ok(())
}

fn size_of(file: &File) -> std::io::Result<u64> {
    Ok(file.metadata()?.len())
}
