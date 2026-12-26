//! Hält die letzten Minuten eines Senders in einer Ringdatei. Ein Faden schreibt, ein anderer liest und darf zurück.
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use swissecho_audio::{Frames, Kind};

/// 30 Minuten auch bei 320 kbit/s.
const CAPACITY: u64 = 96 << 20;
/// Lässt sich keine Datei schreiben, reicht ein kleiner Vorrat im Speicher: Das Radio läuft trotzdem.
const FALLBACK: u64 = 4 << 20;
/// So viel Vorrat darf ein Server ungebremst liefern, in Sekunden und, bei unbekanntem Format, in Bytes.
const AHEAD: f64 = 60.0;
const AHEAD_BYTES: u64 = 1 << 20;
const WAIT: Duration = Duration::from_millis(250);

enum Store {
    File(File, PathBuf),
    Memory(Vec<u8>),
}

impl Store {
    fn write(&mut self, at: u64, data: &[u8]) -> io::Result<()> {
        match self {
            Store::File(file, _) => file.seek(SeekFrom::Start(at)).and_then(|_| file.write_all(data)),
            Store::Memory(all) => {
                all[at as usize..][..data.len()].copy_from_slice(data);
                Ok(())
            }
        }
    }

    fn read(&mut self, at: u64, out: &mut [u8]) -> io::Result<()> {
        match self {
            Store::File(file, _) => file.seek(SeekFrom::Start(at)).and_then(|_| file.read_exact(out)),
            Store::Memory(all) => {
                out.copy_from_slice(&all[at as usize..][..out.len()]);
                Ok(())
            }
        }
    }
}

struct Inner {
    store: Store,
    capacity: u64,
    /// Ältestes noch vorhandenes und nächstes zu schreibendes Byte, gezählt ab Beginn des Senders.
    head: u64,
    tail: u64,
    /// Bis hierher wurde gelesen.
    cursor: u64,
    frames: Frames,
    titles: VecDeque<(u64, String)>,
    /// Anfänge neuer Verbindungen und die Zeit dort: Hier muss der Decoder neu beginnen.
    splits: VecDeque<(u64, f64)>,
    connected: Instant,
    trouble: bool,
    spoiled: bool,
    closed: bool,
}

pub struct Tape {
    inner: Mutex<Inner>,
    news: Condvar,
}

impl Tape {
    pub fn new(cache: &std::path::Path) -> Self {
        static COUNT: AtomicU64 = AtomicU64::new(0);
        let path = cache.join(format!("vorrat-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
        let file = File::options().read(true).write(true).create(true).truncate(true).open(&path);
        let (store, capacity) = match file {
            Ok(file) => (Store::File(file, path), CAPACITY),
            Err(e) => {
                tracing::warn!("Vorrat nur im Speicher: {e}");
                (Store::Memory(vec![0; FALLBACK as usize]), FALLBACK)
            }
        };
        Self::with(store, capacity)
    }

    fn with(store: Store, capacity: u64) -> Self {
        let inner = Inner {
            store,
            capacity,
            head: 0,
            tail: 0,
            cursor: 0,
            frames: Frames::default(),
            titles: VecDeque::new(),
            splits: VecDeque::new(),
            connected: Instant::now(),
            trouble: false,
            spoiled: false,
            closed: false,
        };
        Tape { inner: Mutex::new(inner), news: Condvar::new() }
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Eine neue Verbindung steht.
    pub fn split(&self) {
        let mut i = self.lock();
        let at = (i.tail, i.frames.seconds());
        i.frames.restart(at.0);
        i.splits.push_back(at);
        (i.connected, i.spoiled) = (Instant::now(), false);
        self.news.notify_all();
    }

    /// Liefert `false`, wenn diese Verbindung niemand mehr braucht. Bremst einen Server, der weit vorausliefert.
    pub fn write(&self, data: &[u8]) -> bool {
        let mut i = self.lock();
        if i.closed || i.spoiled {
            return false;
        }
        if let Err(e) = i.append(data) {
            tracing::warn!("Vorrat ab jetzt im Speicher: {e}");
            i.store = Store::Memory(vec![0; FALLBACK as usize]);
            (i.capacity, i.head) = (FALLBACK, i.tail);
            // In den Speicher schreiben kann nicht scheitern.
            let _ = i.append(data);
        }
        i.trouble = false;
        self.news.notify_all();
        while !i.closed && !i.spoiled && i.ahead() {
            i = self.news.wait_timeout(i, WAIT).unwrap_or_else(|e| e.into_inner()).0;
        }
        !i.closed && !i.spoiled
    }

    pub fn title(&self, title: String) {
        let mut i = self.lock();
        let at = i.tail;
        i.titles.push_back((at, title));
    }

    /// Titel, der an der Stelle `offset` galt.
    pub fn title_at(&self, offset: u64) -> Option<String> {
        self.lock().titles.iter().rev().find(|(at, _)| *at <= offset).map(|(_, title)| title.clone())
    }

    pub fn set_trouble(&self) {
        self.lock().trouble = true;
    }

    /// Die Verbindung ist weg und noch keine neue da.
    pub fn trouble(&self) -> bool {
        self.lock().trouble
    }

    /// Daraus wird kein Ton: Das Laden soll eine andere Verbindung suchen.
    pub fn spoil(&self) {
        self.lock().spoiled = true;
        self.news.notify_all();
    }

    pub fn close(&self) {
        self.lock().closed = true;
        self.news.notify_all();
    }

    pub fn closed(&self) -> bool {
        self.lock().closed
    }

    pub fn kind(&self) -> Option<Kind> {
        self.lock().frames.kind()
    }

    /// Älteste und neuste Sekunde des Vorrats; `None`, wenn das Format keine genauen Stellen hergibt.
    pub fn span(&self) -> Option<(f64, f64)> {
        let i = self.lock();
        i.frames.kind()?;
        Some((i.frames.oldest()?, i.frames.seconds()))
    }

    pub fn offset(&self, seconds: f64) -> Option<u64> {
        self.lock().frames.offset(seconds)
    }

    /// Bis wohin gelesen ist.
    pub fn cursor(&self) -> u64 {
        self.lock().cursor
    }

    /// Kopie von `from` bis `to`, soweit noch vorhanden.
    pub fn copy(&self, from: u64, to: u64) -> io::Result<Vec<u8>> {
        let mut i = self.lock();
        let from = from.max(i.head);
        let mut out = vec![0; to.min(i.tail).saturating_sub(from) as usize];
        i.take(from, &mut out)?;
        Ok(out)
    }

    /// Zeit an einer Stelle, an der gleich gelesen wird.
    pub fn time(&self, offset: u64) -> f64 {
        let i = self.lock();
        let split = i.splits.iter().find(|(at, _)| *at == offset).map(|(_, time)| *time);
        split.or_else(|| i.frames.time(offset)).unwrap_or(0.0)
    }

    /// Ob es seit `offset` schon eine neue Verbindung gibt.
    pub fn replaced(&self, offset: u64) -> bool {
        self.lock().after(offset).is_some()
    }

    /// Wartet auf die Verbindung nach `offset`; `None`, wenn keine mehr kommt.
    pub fn next_split(&self, offset: u64, stop: &AtomicBool) -> Option<u64> {
        let mut i = self.lock();
        loop {
            if i.closed || stop.load(Ordering::Relaxed) {
                return None;
            }
            if let Some(at) = i.after(offset) {
                return Some(at);
            }
            i = self.news.wait_timeout(i, WAIT).unwrap_or_else(|e| e.into_inner()).0;
        }
    }

    /// Liest ab `from` bis zum Ende dieser Verbindung und wartet, solange noch etwas kommen kann.
    pub fn reader(self: &Arc<Self>, from: u64, stop: Arc<AtomicBool>) -> Reader {
        Reader { tape: self.clone(), from, at: from, stop }
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        if let Store::File(_, path) = &self.store {
            let path = path.clone();
            // Windows löscht nur geschlossene Dateien.
            self.store = Store::Memory(Vec::new());
            let _ = std::fs::remove_file(path);
        }
    }
}

impl Inner {
    fn append(&mut self, data: &[u8]) -> io::Result<()> {
        for part in data.chunks(self.capacity as usize / 2) {
            let at = self.tail % self.capacity;
            let fits = part.len().min((self.capacity - at) as usize);
            // Vor dem Schreiben: Was überschrieben wird, gibt es ab jetzt nicht mehr.
            self.head = self.head.max((self.tail + part.len() as u64).saturating_sub(self.capacity));
            self.store.write(at, &part[..fits])?;
            self.store.write(0, &part[fits..])?;
            self.tail += part.len() as u64;
            self.frames.push(part);
        }
        let head = self.head;
        self.frames.trim(head);
        while self.titles.get(1).is_some_and(|(at, _)| *at <= head) {
            self.titles.pop_front();
        }
        while self.splits.get(1).is_some_and(|(at, _)| *at <= head) {
            self.splits.pop_front();
        }
        Ok(())
    }

    fn take(&mut self, from: u64, out: &mut [u8]) -> io::Result<()> {
        let at = from % self.capacity;
        let fits = out.len().min((self.capacity - at) as usize);
        let (first, second) = out.split_at_mut(fits);
        self.store.read(at, first)?;
        self.store.read(0, second)
    }

    fn after(&self, offset: u64) -> Option<u64> {
        self.splits.iter().map(|(at, _)| *at).find(|at| *at > offset)
    }

    /// Ob der Server dem Hören zu weit voraus ist.
    fn ahead(&self) -> bool {
        if self.frames.kind().is_none() {
            return self.tail > self.cursor + AHEAD_BYTES;
        }
        let start = self.splits.back().map_or(0.0, |(_, time)| *time);
        self.frames.seconds() - start > self.connected.elapsed().as_secs_f64() + AHEAD
    }
}

pub struct Reader {
    tape: Arc<Tape>,
    from: u64,
    at: u64,
    stop: Arc<AtomicBool>,
}

impl Read for Reader {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let mut i = self.tape.lock();
        loop {
            if i.closed || self.stop.load(Ordering::Relaxed) || out.is_empty() {
                return Ok(0);
            }
            // Wurde die Stelle inzwischen überschrieben, geht es beim Ältesten weiter.
            self.at = self.at.max(i.head);
            let end = i.after(self.from).unwrap_or(u64::MAX);
            let count = (i.tail.min(end).saturating_sub(self.at) as usize).min(out.len());
            if count > 0 {
                i.take(self.at, &mut out[..count])?;
                self.at += count as u64;
                i.cursor = self.at;
                self.tape.news.notify_all();
                return Ok(count);
            }
            if self.at >= end || i.spoiled {
                return Ok(0);
            }
            i = self.tape.news.wait_timeout(i, WAIT).unwrap_or_else(|e| e.into_inner()).0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TON: &[u8] = include_bytes!("../../audio/tests/data/ton440.mp3");

    fn small(capacity: u64) -> Arc<Tape> {
        Arc::new(Tape::with(Store::Memory(vec![0; capacity as usize]), capacity))
    }

    fn read(reader: &mut Reader, count: usize) -> Vec<u8> {
        let mut out = vec![0; count];
        reader.read_exact(&mut out).unwrap();
        out
    }

    #[test]
    fn keeps_the_newest_and_reads_around_the_edge() {
        let tape = small(100);
        tape.split();
        let stop = Arc::new(AtomicBool::new(false));
        let mut slow = tape.reader(0, stop.clone());
        for start in (0..200u8).step_by(40) {
            assert!(tape.write(&(start..start + 40).collect::<Vec<_>>()));
        }
        // Zweihundert geschrieben, hundert passen: Wer zu langsam war, macht beim Ältesten weiter.
        assert_eq!((100..150).collect::<Vec<u8>>(), read(&mut slow, 50));
        assert_eq!((180..200).collect::<Vec<u8>>(), tape.copy(180, 999).unwrap());
        assert_eq!((100..110).collect::<Vec<u8>>(), tape.copy(0, 110).unwrap());
        stop.store(true, Ordering::Relaxed);
        assert_eq!(0, slow.read(&mut [0; 4]).unwrap());
    }

    #[test]
    fn a_reader_ends_with_its_connection() {
        let tape = small(1000);
        let stop = Arc::new(AtomicBool::new(false));
        tape.split();
        tape.write(&[1; 10]);
        tape.title("Eins".into());
        tape.split();
        tape.write(&[2; 10]);
        tape.title("Zwei".into());
        let mut all = Vec::new();
        tape.reader(0, stop.clone()).read_to_end(&mut all).unwrap();
        assert_eq!(vec![1; 10], all);
        assert_eq!(Some(10), tape.next_split(0, &stop));
        assert_eq!(vec![2; 10], read(&mut tape.reader(10, stop.clone()), 10));
        assert_eq!((None, Some("Eins".into()), Some("Zwei".into())), (tape.title_at(9), tape.title_at(15), tape.title_at(20)));
        tape.spoil();
        assert!(!tape.write(&[3]));
        tape.close();
        assert_eq!(None, tape.next_split(10, &stop));
    }

    #[test]
    fn a_full_disk_costs_the_past_but_not_the_radio() {
        let path = std::env::temp_dir().join(format!("swissecho-voll-{}", std::process::id()));
        std::fs::write(&path, b"").unwrap();
        // Nur zum Lesen geöffnet: Jedes Schreiben scheitert wie auf einer vollen Platte.
        let tape = Arc::new(Tape::with(Store::File(File::open(&path).unwrap(), path.clone()), CAPACITY));
        tape.split();
        assert!(tape.write(TON));
        assert_eq!(TON[..100], read(&mut tape.reader(0, Default::default()), 100));
        let (oldest, newest) = tape.span().unwrap();
        assert!(oldest == 0.0 && newest > 0.9);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn the_file_goes_with_the_station() {
        let cache = std::env::temp_dir().join(format!("swissecho-vorrat-{}", std::process::id()));
        std::fs::create_dir_all(&cache).unwrap();
        let tape = Tape::new(&cache);
        tape.write(b"ton");
        assert_eq!(1, std::fs::read_dir(&cache).unwrap().count());
        drop(tape);
        assert_eq!(0, std::fs::read_dir(&cache).unwrap().count());
        std::fs::remove_dir(cache).unwrap();
    }
}
