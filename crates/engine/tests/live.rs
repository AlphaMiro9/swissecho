//! Echte Sender: cargo test -p swissecho-engine --test live -- --ignored --nocapture
use std::sync::Mutex;
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use swissecho_core::{Catalog, Station};
use swissecho_core::podcasts::Topic;
use swissecho_engine::podcasts::Podcasts;
use swissecho_engine::cast::Search;
use swissecho_engine::{Clip, Command, Engine, Phase, Places, Snapshot, Speaker};

const CATALOG: &str = include_str!("../../../android/app/src/main/assets/catalog.json");

fn places() -> Places {
    let folder = std::env::temp_dir().join("swissecho-live");
    Places { cache: folder.clone(), recordings: folder }
}

#[test]
#[ignore = "braucht Netz und Lautsprecher"]
fn one_station_of_each_kind_plays() {
    let stations = serde_json::from_str::<Catalog>(CATALOG).unwrap().stations;
    let first = |test: &dyn Fn(&Station) -> bool| stations.iter().filter(|s| test(s)).max_by_key(|s| s.listeners).cloned();
    let kinds = [
        ("MP3", first(&|s| s.codec == "MP3" && !s.hls)),
        ("AAC", first(&|s| s.codec == "AAC" && !s.hls)),
        ("AAC+", first(&|s| s.codec == "AAC+" && !s.hls)),
        ("Ogg", first(&|s| s.codec.starts_with("OGG") || s.url.ends_with(".ogg"))),
        ("Liste", first(&|s| s.hls && s.name.contains("Photeo"))),
    ];
    let (send, states) = channel();
    let engine = Engine::start(places(), move |state| drop(send.send(state)));
    engine.send(Command::Volume(0.0));
    let mut silent = Vec::new();
    for (kind, station) in kinds {
        let Some(station) = station else {
            println!("{kind}: kein Sender im Katalog");
            continue;
        };
        let start = Instant::now();
        engine.send(Command::Play(Box::new(station.clone())));
        let end = start + Duration::from_secs(10);
        let mut title = String::new();
        let mut plays = None;
        // Nach dem ersten Ton noch zwei Sekunden: So fällt auch auf, wenn er gleich wieder abbricht.
        loop {
            let until = plays.map_or(end, |at: Instant| at + Duration::from_secs(2));
            let Ok(state) = states.recv_timeout(until.saturating_duration_since(Instant::now())) else { break };
            if state.station.is_none_or(|s| s.id != station.id) {
                continue;
            }
            title = state.title;
            match state.phase {
                Phase::Playing => plays = plays.or(Some(Instant::now())),
                Phase::Reconnecting | Phase::Mute => plays = None,
                _ => {}
            }
        }
        match plays {
            Some(at) => println!("{kind}: {} nach {} ms, Titel: {title:?}", station.name, (at - start).as_millis()),
            None => silent.push(format!("{kind}: {} {}", station.name, station.url)),
        }
    }
    assert!(silent.is_empty(), "stumm: {silent:#?}");
}

/// Nimmt Ton im Tempo der Uhr an und zählt, was nicht still ist.
struct Ear {
    start: Instant,
    taken: usize,
}

impl Speaker for Ear {
    fn rate(&self) -> u32 {
        48_000
    }
    fn lost(&self) -> bool {
        false
    }
    fn push(&mut self, samples: &[f32]) -> usize {
        let room = (self.start.elapsed().as_secs_f32() * 96_000.0) as usize + 24_000 - self.taken;
        let n = samples.len().min(room) / 2 * 2;
        self.taken += n;
        n
    }
    fn heard(&self) -> Option<(u64, Instant)> {
        Some((((self.start.elapsed().as_secs_f64() * 48_000.0) as u64).min(self.taken as u64 / 2), Instant::now()))
    }
}

/// Der ganze Katalog, viele zugleich und ohne Lautsprecher. Dauert rund eine Minute.
#[test]
#[ignore = "braucht Netz"]
fn every_station_plays() {
    const SIDE_BY_SIDE: usize = 24;
    const PATIENCE: Duration = Duration::from_secs(15);
    let stations = serde_json::from_str::<Catalog>(CATALOG).unwrap().stations;
    let count = stations.len();
    let queue = Mutex::new(stations.into_iter());
    let (times, silent) = (Mutex::new(Vec::new()), Mutex::new(Vec::new()));
    std::thread::scope(|scope| {
        for _ in 0..SIDE_BY_SIDE {
            scope.spawn(|| {
                loop {
                    let Some(station) = queue.lock().unwrap().next() else { return };
                    let (send, states) = channel();
                    let speaker = |_, _| Some(Box::new(Ear { start: Instant::now(), taken: 0 }) as Box<dyn Speaker>);
                    let engine = Engine::with(places(), move |state| drop(send.send(state)), speaker);
                    let start = Instant::now();
                    engine.send(Command::Play(Box::new(station.clone())));
                    let plays = loop {
                        match states.recv_timeout(PATIENCE.saturating_sub(start.elapsed())) {
                            Ok(state) if state.phase == Phase::Playing => break true,
                            Ok(_) => {}
                            Err(_) => break false,
                        }
                    };
                    if plays {
                        times.lock().unwrap().push(start.elapsed().as_millis());
                    } else {
                        silent.lock().unwrap().push(format!("{} [{}] {}", station.name, station.codec, station.url));
                    }
                }
            });
        }
    });
    let (mut times, silent) = (times.into_inner().unwrap(), silent.into_inner().unwrap());
    times.sort_unstable();
    let at = |share: f32| times[(times.len() as f32 * share) as usize];
    println!("{} von {count} spielen; halb {} ms, neun von zehn {} ms, 99 % {} ms", times.len(), at(0.5), at(0.9), at(0.99));
    println!("unter 0,7 s: {} %", times.iter().filter(|t| **t < 700).count() * 100 / times.len());
    println!("stumm:\n{}", silent.join("\n"));
    // Einzelne Sender sind immer gerade ausser Betrieb.
    assert!(silent.len() * 50 < count);
}

/// Die neuste Folge der beliebtesten Podcasts: mittendrin beginnen und weit nach vorn springen.
#[test]
#[ignore = "braucht Netz"]
fn popular_episodes_play_and_jump() {
    let web = Podcasts::new(places().cache);
    let shows = web.topic(Topic::Top, 0).unwrap();
    let failed = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        for show in &shows[..24] {
            let (web, failed) = (&web, &failed);
            scope.spawn(move || {
                let Some(url) = web.episodes(show).and_then(|(_, list)| Some(list.first()?.url.clone())) else {
                    return failed.lock().unwrap().push(format!("{}: keine Folge", show.title));
                };
                let (send, states) = channel();
                let speaker = |_, _| Some(Box::new(Ear { start: Instant::now(), taken: 0 }) as Box<dyn Speaker>);
                let engine = Engine::with(places(), move |state| drop(send.send(state)), speaker);
                let wait = |from: u32| {
                    let start = Instant::now();
                    loop {
                        let state = states.recv_timeout(Duration::from_secs(15).saturating_sub(start.elapsed())).ok()?;
                        if state.phase == Phase::Playing && state.duration > 0 && (from..from + 8).contains(&state.position) {
                            return Some((start.elapsed().as_millis(), state.duration));
                        }
                    }
                };
                engine.send(Command::Episode(Box::new(Clip { url: url.clone(), from: 60.0, ..Default::default() })));
                let first = wait(59);
                let far = first.map_or(0, |(_, length)| length * 3 / 4);
                engine.send(Command::Seek(far as f32));
                let second = first.and_then(|_| wait(far + 1));
                println!("{}: Start {first:?}, Sprung auf {far} s {second:?}", show.title);
                if second.is_none() {
                    failed.lock().unwrap().push(format!("{}: {url}", show.title));
                }
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    assert!(failed.len() <= 2, "{failed:#?}");
}

/// Echte Videos zu Podcasts: Bild und Ton kommen, auch nach einem Sprung, und bleiben zusammen.
#[test]
#[ignore = "braucht Netz"]
fn podcast_videos_play_and_jump() {
    let failed = Mutex::new(Vec::new());
    std::thread::scope(|scope| {
        // Drei Anbieter: MP4 mit Teilen einer Datei, dasselbe mit 50 Bildern je Sekunde, und MPEG-TS.
        for name in ["Digitec Podcasts", "FORZA! podcast", "AppleInsider podcast"] {
            let failed = &failed;
            scope.spawn(move || {
                let web = Podcasts::new(places().cache);
                let found = web.search(name).unwrap_or_default().into_iter().next().and_then(|show| web.episodes(&show));
                let Some(url) = found.and_then(|(_, list)| list.iter().find(|e| !e.video.is_empty()).map(|e| e.video.clone())) else {
                    return failed.lock().unwrap().push(format!("{name}: kein Video"));
                };
                let (send, states) = channel();
                let speaker = |_, _| Some(Box::new(Ear { start: Instant::now(), taken: 0 }) as Box<dyn Speaker>);
                let engine = Engine::with(places(), move |state| drop(send.send(state)), speaker);
                let start = Instant::now();
                engine.send(Command::Episode(Box::new(Clip { url: "https://example.org/".into(), film: url, from: 60.0, ..Default::default() })));
                for place in [60.0, 900.0] {
                    if place > 60.0 {
                        engine.send(Command::Seek(place));
                    }
                    let (asked, mut first, mut list) = (Instant::now(), None, Vec::new());
                    while asked.elapsed() < Duration::from_secs(14) {
                        std::thread::sleep(Duration::from_millis(10));
                        if let Some(picture) = engine.screen.now().filter(|p| (p.time - f64::from(place)).abs() < 14.0) {
                            first.get_or_insert(asked.elapsed());
                            if list.last().is_none_or(|(time, _)| *time != picture.time) {
                                list.push((picture.time, picture.height));
                            }
                        }
                    }
                    let gap = list.windows(2).map(|w| w[1].0 - w[0].0).fold(0.0, f64::max);
                    let state = states.try_iter().last();
                    let position = state.as_ref().map_or(0, |s| s.position);
                    let (last, height) = list.last().copied().unwrap_or_default();
                    println!("{name} ab {place}: erstes Bild nach {first:?}, {} Bilder, grösste Lücke {gap:.2} s, {height}p, Bild {last:.1}, Ton {position}", list.len());
                    if list.len() < 200 || gap > 0.3 || (last - f64::from(position)).abs() > 1.5 || state.is_some_and(|s| s.film.is_empty()) {
                        failed.lock().unwrap().push(format!("{name} ab {place}"));
                    }
                }
                println!("{name}: {:?}", start.elapsed());
            });
        }
    });
    let failed = failed.into_inner().unwrap();
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Ein echtes Gerät im Heimnetz: Radio und Folge übernehmen, regeln und wieder am Computer weiterspielen.
/// GERAET=«Name» cargo test -p swissecho-engine --test live real_receiver -- --ignored --nocapture
#[test]
#[ignore = "braucht einen Chromecast"]
fn a_real_receiver_takes_over_and_gives_back() {
    let name = std::env::var("GERAET").expect("GERAET nennt den Chromecast");
    let (send, found) = channel();
    let search = Search::start(move |devices| drop(send.send(devices))).unwrap();
    let start = Instant::now();
    let device = loop {
        let devices = found.recv_timeout(Duration::from_secs(10).saturating_sub(start.elapsed())).expect("nicht gefunden");
        if let Some(device) = devices.into_iter().find(|d| d.name == name) {
            break device;
        }
    };
    drop(search);
    println!("gefunden nach {} ms: {device:?}", start.elapsed().as_millis());

    let (send, states) = channel();
    let speaker = |_, _| Some(Box::new(Ear { start: Instant::now(), taken: 0 }) as Box<dyn Speaker>);
    let engine = Engine::with(places(), move |state| drop(send.send(state)), speaker);
    let wait = |what: &str, test: &dyn Fn(&Snapshot) -> bool| {
        let start = Instant::now();
        let mut last = None;
        while let Ok(state) = states.recv_timeout(Duration::from_secs(20).saturating_sub(start.elapsed())) {
            if test(&state) {
                println!("{what}: {} ms", start.elapsed().as_millis());
                return state;
            }
            last = Some(state);
        }
        panic!("{what}: {last:?}");
    };
    let plays = |state: &Snapshot| state.phase == Phase::Playing;
    let station = serde_json::from_str::<Catalog>(CATALOG).unwrap().stations.into_iter().max_by_key(|s| s.listeners).unwrap();
    engine.send(Command::Play(Box::new(station)));
    wait("Radio am Computer", &plays);
    engine.send(Command::Cast(Some(device.clone())));
    wait("Radio auf dem Gerät", &|s| plays(s) && s.cast.is_some());
    engine.send(Command::Level(0.3));
    wait("Lautstärke", &|s| s.cast.as_ref().is_some_and(|c| c.fixed || (c.level - 0.3).abs() < 0.02));
    engine.send(Command::Pause);
    wait("Pause", &|s| s.phase == Phase::Paused);
    engine.send(Command::Resume);
    wait("Weiter", &plays);
    engine.send(Command::Cast(None));
    wait("Radio zurück", &|s| plays(s) && s.cast.is_none());

    let web = Podcasts::new(places().cache);
    let show = web.topic(Topic::Top, 0).unwrap().remove(0);
    let url = web.episodes(&show).unwrap().1.remove(0).url;
    engine.send(Command::Episode(Box::new(Clip { url, from: 60.0, title: "Probe".into(), show: show.title, image: show.image, ..Default::default() })));
    wait("Folge am Computer", &|s| plays(s) && s.position >= 60);
    engine.send(Command::Cast(Some(device)));
    let there = wait("Folge auf dem Gerät", &|s| plays(s) && s.cast.is_some() && s.position >= 62);
    engine.send(Command::Seek(300.0));
    // Länger als ein Herzschlag: Die Stelle darf dabei nicht zurückspringen.
    wait("Sprung", &|s| plays(s) && (301..310).contains(&s.position));
    let last = std::cell::Cell::new(0);
    wait("Läuft weiter", &|s| {
        assert!(s.position >= last.get(), "von {} zurück auf {}", last.get(), s.position);
        last.set(s.position);
        s.position >= 312
    });
    engine.send(Command::Cast(None));
    let back = wait("Folge zurück", &|s| plays(s) && s.cast.is_none());
    println!("übergeben bei {} s, zurück bei {} s", there.position, back.position);
    assert!((311..320).contains(&back.position));
}
