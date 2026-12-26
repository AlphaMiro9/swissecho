//! Echte Sender am echten Lautsprecher, stumm: cargo test -p swissecho-engine --test live -- --ignored --nocapture
use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use swissecho_core::{Catalog, Station};
use swissecho_engine::{Command, Engine, Phase};

const CATALOG: &str = include_str!("../../../android/app/src/main/assets/catalog.json");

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
    let engine = Engine::start(move |state| drop(send.send(state)));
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
