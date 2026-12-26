//! Hört einem nachgebauten Radioserver zu, der sich so schlecht benimmt wie die echten.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use swissecho_core::Station;
use swissecho_engine::{Command, Engine, Phase, Places, Recorded, Snapshot, Speaker};

const TON: &[u8] = include_bytes!("../../audio/tests/data/ton440.mp3");
const INTERVAL: usize = 1000;

struct Radio {
    base: String,
    asked: Arc<Mutex<Vec<String>>>,
}

/// `/gut` sendet endlos mit Titeln, `/kurz` bricht nach einer Sekunde Ton ab, `/liste.m3u8` verweist auf `/gut`.
fn radio() -> Radio {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (log, own) = (asked.clone(), base.clone());
    std::thread::spawn(move || {
        for socket in server.incoming().flatten() {
            let (log, own) = (log.clone(), own.clone());
            std::thread::spawn(move || {
                let mut lines = BufReader::new(socket.try_clone().unwrap()).lines();
                let path = lines.next().unwrap().unwrap().split(' ').nth(1).unwrap().to_owned();
                while lines.next().is_some_and(|l| l.is_ok_and(|l| !l.is_empty())) {}
                log.lock().unwrap().push(path.clone());
                let mut out = socket;
                let head = "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Type: ";
                match path.as_str() {
                    "/gut" => {
                        write!(out, "{head}audio/mpeg\r\nicy-metaint: {INTERVAL}\r\n\r\n").unwrap();
                        for part in TON.iter().copied().cycle().collect_chunks() {
                            let mut block = part;
                            let title = b"StreamTitle='Testband - Lied';";
                            block.push(2);
                            block.extend(title);
                            block.resize(INTERVAL + 1 + 32, 0);
                            if out.write_all(&block).is_err() {
                                return;
                            }
                        }
                    }
                    "/kurz" => {
                        write!(out, "{head}audio/mpeg\r\n\r\n").unwrap();
                        out.write_all(TON).unwrap();
                    }
                    "/liste.m3u8" => write!(out, "{head}application/x-mpegurl\r\n\r\n#EXTM3U\n#EXTINF:-1,x\n{own}/gut\n").unwrap(),
                    _ => write!(out, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n").unwrap(),
                }
            });
        }
    });
    Radio { base, asked }
}

trait Chunks: Iterator<Item = u8> + Sized {
    fn collect_chunks(mut self) -> impl Iterator<Item = Vec<u8>> {
        std::iter::from_fn(move || Some(self.by_ref().take(INTERVAL).collect()))
    }
}
impl<I: Iterator<Item = u8>> Chunks for I {}

/// Nimmt Ton im Tempo der Uhr an, wie ein echtes Gerät.
struct Fake {
    start: Instant,
    taken: usize,
    heard: Arc<AtomicUsize>,
    lost: bool,
}

impl Speaker for Fake {
    fn rate(&self) -> u32 {
        48_000
    }
    fn lost(&self) -> bool {
        self.lost && self.taken > 24_000
    }
    fn push(&mut self, samples: &[f32]) -> usize {
        let room = (self.start.elapsed().as_secs_f32() * 96_000.0) as usize + 24_000 - self.taken;
        let n = samples.len().min(room) / 2 * 2;
        self.taken += n;
        self.heard.fetch_add(samples[..n].iter().filter(|s| s.abs() > 0.1).count(), Ordering::Relaxed);
        n
    }
}

struct Setup {
    engine: Engine,
    states: Receiver<Snapshot>,
    heard: Arc<AtomicUsize>,
    opened: Arc<AtomicUsize>,
    folder: std::path::PathBuf,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.folder);
    }
}

/// `fails` nennt, wie viele Versuche ohne Gerät bleiben; `lost` lässt das erste Gerät unterwegs verschwinden.
fn setup(fails: usize, lost: bool) -> Setup {
    let (send, states) = channel();
    let (heard, opened) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
    let (h, o) = (heard.clone(), opened.clone());
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let folder = std::env::temp_dir().join(format!("swissecho-test-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed)));
    let places = Places { cache: folder.join("cache"), recordings: folder.join("musik") };
    let engine = Engine::with(
        places,
        move |s| drop(send.send(s)),
        move |_| {
            let n = o.fetch_add(1, Ordering::Relaxed);
            (n >= fails).then(|| {
                Box::new(Fake { start: Instant::now(), taken: 0, heard: h.clone(), lost: lost && n == 0 }) as Box<dyn Speaker>
            })
        },
    );
    Setup { engine, states, heard, opened, folder }
}

impl Setup {
    fn wait(&self, what: &str, test: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let end = Instant::now() + Duration::from_secs(10);
        while let Ok(state) = self.states.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if test(&state) {
                return state;
            }
        }
        panic!("Nie eingetreten: {what}");
    }
}

fn station(id: &str, url: String) -> Box<Station> {
    Box::new(Station { id: id.into(), url, ..Default::default() })
}

#[test]
fn plays_with_title_and_stops() {
    let radio = radio();
    let s = setup(0, false);
    s.engine.send(Command::Play(station("a", format!("{}/gut", radio.base))));
    s.wait("Verbinden", |s| s.phase == Phase::Connecting);
    let state = s.wait("Titel", |s| s.phase == Phase::Playing && !s.title.is_empty());
    assert_eq!("Testband - Lied", state.title);
    std::thread::sleep(Duration::from_millis(300));
    assert!(s.heard.load(Ordering::Relaxed) > 10_000);
    s.engine.send(Command::Stop);
    s.wait("Halt", |s| s.phase == Phase::Idle && s.title.is_empty());
}

#[test]
fn a_list_leads_to_its_stream() {
    let radio = radio();
    let s = setup(0, false);
    s.engine.send(Command::Play(station("a", format!("{}/liste.m3u8", radio.base))));
    s.wait("Ton", |s| s.phase == Phase::Playing);
}

#[test]
fn a_dead_address_gives_way_to_the_next() {
    let radio = radio();
    let s = setup(0, false);
    let mut broken = station("a", format!("{}/weg", radio.base));
    broken.alternates = vec![format!("{}/gut", radio.base)];
    s.engine.send(Command::Play(broken));
    s.wait("Abbruch", |s| s.phase == Phase::Reconnecting);
    s.wait("Ton", |s| s.phase == Phase::Playing);
    assert_eq!(vec!["/weg", "/weg", "/gut"], *radio.asked.lock().unwrap());
}

#[test]
fn a_dropped_stream_comes_back() {
    let radio = radio();
    let s = setup(0, false);
    s.engine.send(Command::Play(station("a", format!("{}/kurz", radio.base))));
    s.wait("Ton", |s| s.phase == Phase::Playing);
    s.wait("Abbruch", |s| s.phase == Phase::Reconnecting);
    s.wait("wieder Ton", |s| s.phase == Phase::Playing);
}

#[test]
fn quick_switching_ends_with_the_last_station() {
    let radio = radio();
    let s = setup(0, false);
    for i in 0..20 {
        let path = if i % 2 == 0 { "weg" } else { "gut" };
        s.engine.send(Command::Play(station(&i.to_string(), format!("{}/{path}", radio.base))));
    }
    let state = s.wait("Ton", |s| s.phase == Phase::Playing && s.station.as_ref().is_some_and(|s| s.id == "19"));
    assert_eq!("19", state.station.unwrap().id);
    // Danach meldet sich keiner der vorigen mehr.
    std::thread::sleep(Duration::from_millis(500));
    assert!(s.states.try_iter().all(|s| s.phase == Phase::Playing && s.station.is_some_and(|s| s.id == "19")));
}

#[test]
fn missing_and_vanishing_speakers_are_survived() {
    let radio = radio();
    let s = setup(1, false);
    s.engine.send(Command::Play(station("a", format!("{}/gut", radio.base))));
    s.wait("ohne Gerät", |s| s.phase == Phase::Mute);
    s.wait("Ton", |s| s.phase == Phase::Playing);

    let s = setup(0, true);
    s.engine.send(Command::Play(station("a", format!("{}/gut", radio.base))));
    s.wait("Ton", |s| s.phase == Phase::Playing);
    let end = Instant::now() + Duration::from_secs(8);
    while s.opened.load(Ordering::Relaxed) < 2 && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(2, s.opened.load(Ordering::Relaxed));
}

/// Spielt den endlosen Sender einige Sekunden lang.
fn playing(seconds: u32) -> (Radio, Setup) {
    let radio = radio();
    let s = setup(0, false);
    s.engine.send(Command::Play(station("a", format!("{}/gut", radio.base))));
    s.wait("Vorrat", |s| s.phase == Phase::Playing && s.available >= seconds);
    (radio, s)
}

#[test]
fn rewinds_and_returns_to_live_without_a_new_connection() {
    let (radio, s) = playing(4);
    s.engine.send(Command::Jump(-3.0));
    let state = s.wait("zurück", |s| s.behind > 0);
    assert!((2..=3).contains(&state.behind), "{state:?}");
    // Weiter zurück als der Vorrat reicht geht nicht, der Ton läuft trotzdem.
    s.engine.send(Command::Behind(900.0));
    s.wait("ganz zurück", |s| s.behind >= 4 && s.phase == Phase::Playing);
    let before = s.heard.load(Ordering::Relaxed);
    s.wait("Zeit vergeht", |s| s.available >= 6);
    assert!(s.heard.load(Ordering::Relaxed) > before);
    s.engine.send(Command::Behind(0.0));
    s.wait("live", |s| s.behind == 0);
    assert_eq!(1, radio.asked.lock().unwrap().len());
}

#[test]
fn a_pause_continues_where_it_stopped() {
    let (_radio, s) = playing(1);
    s.engine.send(Command::Pause);
    s.wait("Pause", |s| s.phase == Phase::Paused);
    let before = s.heard.load(Ordering::Relaxed);
    s.wait("Live läuft weiter", |s| s.behind >= 3);
    assert_eq!(before, s.heard.load(Ordering::Relaxed));
    s.engine.send(Command::Resume);
    let state = s.wait("weiter", |s| s.phase == Phase::Playing);
    assert!(state.behind >= 3);
    std::thread::sleep(Duration::from_millis(300));
    assert!(s.heard.load(Ordering::Relaxed) > before);
}

#[test]
fn a_recording_holds_exactly_what_the_station_sent() {
    let (_radio, s) = playing(1);
    s.engine.send(Command::Record(true));
    s.wait("Aufnahme", |s| s.recording.is_some_and(|n| n >= 2));
    s.engine.send(Command::Stop);
    let state = s.wait("fertig", |s| s.recorded.is_some());
    let Some(Recorded::Saved(path)) = state.recorded else { panic!("{state:?}") };
    let data = std::fs::read(&path).unwrap();
    let sent = TON.repeat(data.len() / TON.len() + 2);
    assert!(data.len() > TON.len() && sent.windows(data.len()).any(|part| part == data), "{} Bytes", data.len());
    assert_eq!(Some("mp3"), path.extension().and_then(|e| e.to_str()));
    // Ohne Ton gibt es nichts aufzunehmen, und leere Dateien bleiben nicht liegen.
    s.engine.send(Command::Record(true));
    s.engine.send(Command::Sleep(5));
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(1, std::fs::read_dir(path.parent().unwrap()).unwrap().count());
    assert!(s.states.try_iter().all(|s| s.recording.is_none() && s.sleep == 0));
}

#[test]
fn the_sleep_timer_shows_its_minutes_and_ends_with_the_station() {
    let (_radio, s) = playing(0);
    s.engine.send(Command::Sleep(15));
    s.wait("gestellt", |s| s.sleep == 15);
    s.engine.send(Command::Pause);
    s.wait("aufgehoben", |s| s.sleep == 0);
}
