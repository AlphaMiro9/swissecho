//! Spielt das Testvideo von einem nachgebauten Server. Es wird mit jedem Bild um eine Stufe heller, 25 Bilder je Sekunde:
//! So ist an jedem Bild abzulesen, zu welcher Stelle es gehört.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use swissecho_engine::{Clip, Command, Engine, Phase, Places, Snapshot, Speaker};

const PICTURES: &[u8] = include_bytes!("../../video/tests/data/bild.mp4");
const SOUND: &[u8] = include_bytes!("../../video/tests/data/ton.mp4");
const FILE: &[u8] = include_bytes!("../../video/tests/data/film.mp4");
const STREAM: &[u8] = include_bytes!("../../video/tests/data/film.ts");
const EPISODE: &[u8] = include_bytes!("../../audio/tests/data/folge.mp3");

const MASTER: &str = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",URI=\"ton.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=9,RESOLUTION=160x96,AUDIO=\"a\"\nbild.m3u8\n";

/// Eine Liste, deren Stücke Teile einer einzigen Datei sind.
fn parts(name: &str, head: usize, parts: &[(usize, usize)]) -> String {
    let lines: String = parts.iter().map(|(from, to)| format!("#EXTINF:2.0,\n#EXT-X-BYTERANGE:{}@{from}\n{name}\n", to - from)).collect();
    format!("#EXTM3U\n#EXT-X-MAP:URI=\"{name}\",BYTERANGE=\"{head}@0\"\n{lines}#EXT-X-ENDLIST\n")
}

fn server() -> String {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", server.local_addr().unwrap());
    std::thread::spawn(move || {
        for mut socket in server.incoming().flatten() {
            std::thread::spawn(move || {
                let mut lines = BufReader::new(socket.try_clone().unwrap()).lines().map_while(Result::ok);
                let path = lines.next().unwrap().split(' ').nth(1).unwrap().to_owned();
                let range = lines.take_while(|l| !l.is_empty()).find_map(|l| l.to_lowercase().strip_prefix("range: bytes=").map(str::to_owned));
                let data = match path.as_str() {
                    "/film.m3u8" => MASTER.into(),
                    "/bild.m3u8" => parts("bild.mp4", 893, &[(893, 3794), (3794, 5931), (5931, 8057)]).into_bytes(),
                    "/ton.m3u8" => parts("ton.mp4", 780, &[(780, 9924), (9924, 19068), (19068, 28212)]).into_bytes(),
                    "/strom.m3u8" => b"#EXTM3U\n#EXTINF:6.0,\nfilm.ts\n#EXT-X-ENDLIST".to_vec(),
                    "/halb.m3u8" => MASTER.replace("bild.m3u8", "fehlt.m3u8").into_bytes(),
                    "/bild.mp4" => PICTURES.into(),
                    "/ton.mp4" => SOUND.into(),
                    "/film.mp4" => FILE.into(),
                    "/film.ts" => STREAM.into(),
                    "/folge.mp3" => EPISODE.into(),
                    _ => return drop(write!(socket, "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n")),
                };
                let (status, data) = match range.as_ref().and_then(|r| r.split_once('-')) {
                    Some((from, to)) => {
                        let (from, to) = (from.parse::<usize>().unwrap(), to.parse().map_or(data.len(), |to: usize| (to + 1).min(data.len())));
                        (format!("206 Partial Content\r\nContent-Range: bytes {from}-{}/{}", to - 1, data.len()), &data[from..to])
                    }
                    None => ("200 OK".into(), &data[..]),
                };
                let _ = write!(socket, "HTTP/1.1 {status}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n", data.len());
                let _ = socket.write_all(data);
            });
        }
    });
    base
}

/// Spielt im Tempo der Uhr und sagt, was gerade klingt.
struct Clocked {
    start: Instant,
    taken: u64,
}

impl Clocked {
    fn played(&self) -> u64 {
        ((self.start.elapsed().as_secs_f64() * 48_000.0) as u64).min(self.taken)
    }
}

impl Speaker for Clocked {
    fn rate(&self) -> u32 {
        48_000
    }
    fn lost(&self) -> bool {
        false
    }
    fn push(&mut self, samples: &[f32]) -> usize {
        // Wer leer lief, beginnt mit dem nächsten Ton neu zu zählen.
        if self.played() == self.taken {
            self.start = Instant::now() - Duration::from_secs_f64(self.taken as f64 / 48_000.0);
        }
        let room = (self.played() + 12_000 - self.taken) as usize * 2;
        let done = samples.len().min(room);
        self.taken += done as u64 / 2;
        done
    }
    fn heard(&self) -> Option<(u64, Instant)> {
        Some((self.played(), Instant::now()))
    }
}

struct Setup {
    base: String,
    engine: Engine,
    states: Receiver<Snapshot>,
}

fn setup(name: &str) -> Setup {
    let folder = std::env::temp_dir().join(format!("swissecho-film-{name}-{}", std::process::id()));
    let (send, states) = channel();
    let speaker = |_, _| Some(Box::new(Clocked { start: Instant::now(), taken: 0 }) as Box<dyn Speaker>);
    let engine = Engine::with(Places { cache: folder.join("cache"), recordings: folder }, move |state| drop(send.send(state)), speaker);
    Setup { base: server(), engine, states }
}

impl Setup {
    fn play(&self, film: &str, from: f64) {
        let film = if film.is_empty() { String::new() } else { format!("{}/{film}", self.base) };
        self.engine.send(Command::Episode(Box::new(Clip { url: format!("{}/folge.mp3", self.base), film, from, ..Default::default() })));
    }

    fn wait(&self, what: &str, test: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let end = Instant::now() + Duration::from_secs(10);
        while let Ok(state) = self.states.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if test(&state) {
                return state;
            }
        }
        panic!("Nie eingetreten: {what}");
    }

    /// Die Stelle, zu der das sichtbare Bild gehört, abgelesen an seiner Helligkeit.
    fn seen(&self) -> Option<f64> {
        let picture = self.engine.screen.now()?;
        let place = f64::from(picture.planes[0].saturating_sub(30)) / 25.0;
        assert!((place - picture.time).abs() < 0.09, "Bild {place}, Zeit {}", picture.time);
        Some(picture.time)
    }

    fn until(&self, what: &str, test: impl Fn(f64) -> bool) -> f64 {
        let end = Instant::now() + Duration::from_secs(8);
        while Instant::now() < end {
            if let Some(seen) = self.seen().filter(|seen| test(*seen)) {
                return seen;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        panic!("Nie gesehen: {what}, zuletzt {:?}", self.seen());
    }
}

fn plays(name: &str, film: &str) {
    let s = setup(name);
    s.play(film, 0.0);
    s.until("der Anfang", |at| at < 0.2);
    let begun = Instant::now();
    s.until("eine Sekunde später", |at| at >= 1.0);
    assert!((700..2500).contains(&begun.elapsed().as_millis()), "{:?}", begun.elapsed());
    let state = s.wait("Spielt", |state| state.phase == Phase::Playing && state.position >= 1);
    assert!(state.film.ends_with(film) && state.duration == 6, "{state:?}");

    s.engine.send(Command::Seek(4.5));
    let there = s.until("nach dem Sprung", |at| at > 3.0);
    assert!((4.4..4.8).contains(&there), "{there}");
    s.engine.send(Command::Pause);
    s.wait("Pause", |state| state.phase == Phase::Paused);
    // Ein Bild, das gerade noch gerechnet wurde, darf noch kommen; danach steht es.
    std::thread::sleep(Duration::from_millis(200));
    let still = s.seen();
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(still, s.seen());

    s.engine.send(Command::Resume);
    s.until("weiter", |at| at > there + 0.4);
    let state = s.wait("Schluss", |state| state.over.is_some());
    assert!(state.film.is_empty() && s.engine.screen.now().is_none());
}

#[test]
fn a_film_in_pieces_stays_with_its_sound() {
    plays("teile", "film.m3u8");
}

#[test]
fn a_film_in_a_stream_stays_with_its_sound() {
    plays("strom", "strom.m3u8");
}

#[test]
fn a_film_in_one_file_stays_with_its_sound() {
    plays("datei", "film.mp4");
}

#[test]
fn it_changes_between_sound_and_film_at_the_same_place() {
    let s = setup("wechsel");
    s.play("", 0.0);
    s.wait("Ton", |state| state.phase == Phase::Playing && state.position >= 1);
    assert!(s.engine.screen.now().is_none());
    s.engine.send(Command::Watch(format!("{}/film.m3u8", s.base)));
    let seen = s.until("Bild", |_| true);
    assert!((0.9..2.0).contains(&seen), "{seen}");
    // Angehalten verlassen heisst angehalten bleiben.
    s.engine.send(Command::Pause);
    s.wait("Pause", |state| state.phase == Phase::Paused);
    s.engine.send(Command::Watch(String::new()));
    let state = s.wait("Ton allein", |state| state.film.is_empty() && state.phase == Phase::Paused);
    assert!((1..3).contains(&state.position) && s.engine.screen.now().is_none(), "{state:?}");
    s.engine.send(Command::Resume);
    s.wait("weiter", |state| state.phase == Phase::Playing && state.position >= 3);
}

#[test]
fn a_broken_film_leaves_the_sound() {
    let s = setup("kaputt");
    s.play("fehlt.m3u8", 2.0);
    let state = s.wait("Ton statt Bild", |state| state.film.is_empty() && state.phase == Phase::Playing && state.duration == 12);
    assert!(state.position >= 1, "{state:?}");
    // Auch wenn nur das Bild fehlt.
    s.play("halb.m3u8", 0.0);
    s.wait("Ton ohne Bild", |state| state.film.is_empty() && state.phase == Phase::Playing && state.position >= 1);
}
