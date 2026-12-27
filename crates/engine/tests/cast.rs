//! Spielt auf einem nachgebauten Chromecast, der sich benimmt wie ein echter: selbst ausgestelltes Zertifikat, Herzschlag, Abbrüche.
use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::mpsc::{Receiver, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use rustls::{ServerConfig, ServerConnection, StreamOwned};
use serde_json::{Value, json};
use swissecho_core::Station;
use swissecho_engine::cast::Device;
use swissecho_engine::{Clip, Command, Engine, Over, Phase, Places, Snapshot, Speaker};

const MEDIA: &str = "urn:x-cast:com.google.cast.media";
const CONTROL: &str = "urn:x-cast:com.google.cast.receiver";
const BEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";

#[derive(Default)]
struct Wishes {
    /// Diese Nachricht schickt das Gerät bei nächster Gelegenheit.
    say: Vec<(&'static str, Value)>,
    /// Die Leitung kappen.
    cut: bool,
    /// Ladeaufträge ablehnen, deren Adresse das enthält.
    refuse: Option<&'static str>,
}

struct Tv {
    address: SocketAddr,
    heard: Arc<Mutex<Vec<Value>>>,
    wishes: Arc<Mutex<Wishes>>,
}

fn field(out: &mut Vec<u8>, number: u8, text: &str) {
    out.push(number << 3 | 2);
    let mut length = text.len();
    while length > 127 {
        out.push(length as u8 & 127 | 128);
        length >>= 7;
    }
    out.push(length as u8);
    out.extend(text.as_bytes());
}

fn packet(space: &str, body: &Value) -> Vec<u8> {
    let mut out = vec![8, 0];
    field(&mut out, 2, if space == MEDIA { "s1" } else { "receiver-0" });
    field(&mut out, 3, "sender-0");
    field(&mut out, 4, space);
    out.extend([5 << 3, 0]);
    field(&mut out, 6, &body.to_string());
    [&(out.len() as u32).to_be_bytes()[..], &out].concat()
}

/// Überspringt den Kopf; danach können weitere Felder folgen.
fn body(message: &[u8]) -> Value {
    let at = message.windows(2).position(|w| w == b"{\"").unwrap();
    serde_json::Deserializer::from_slice(&message[at..]).into_iter().next().unwrap().unwrap()
}

impl Tv {
    fn new() -> Self {
        let made = rcgen::generate_simple_self_signed(["fernseher".to_owned()]).unwrap();
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(made.signing_key.serialize_der()));
        #[expect(deprecated)]
        let config = ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider())).with_safe_default_protocol_versions().unwrap();
        let config = Arc::new(config.with_no_client_auth().with_single_cert(vec![made.cert.der().clone()], key).unwrap());
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let tv = Tv { address: server.local_addr().unwrap(), heard: Arc::default(), wishes: Arc::default() };
        let (heard, wishes) = (tv.heard.clone(), tv.wishes.clone());
        std::thread::spawn(move || {
            for socket in server.incoming().flatten() {
                let line = StreamOwned::new(ServerConnection::new(config.clone()).unwrap(), socket);
                serve(line, &heard, &wishes);
            }
        });
        tv
    }

    fn device(&self) -> Device {
        Device { name: "Stube".into(), address: self.address }
    }

    fn say(&self, space: &'static str, message: Value) {
        self.wishes.lock().unwrap().say.push((space, message));
    }

    fn wait(&self, kind: &str, nth: usize) -> Value {
        let end = Instant::now() + Duration::from_secs(8);
        loop {
            let found = self.heard.lock().unwrap().iter().filter(|m| m["type"] == kind).nth(nth).cloned();
            match found {
                Some(message) => return message,
                None => assert!(Instant::now() < end, "{kind} {nth} kam nie: {:?}", self.heard.lock().unwrap()),
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

fn playing(request: &Value, id: usize, at: f64, state: &str) -> Value {
    json!({"type": "MEDIA_STATUS", "requestId": request, "status": [{"mediaSessionId": id, "playerState": state, "currentTime": at, "media": {"duration": 600.0}}]})
}

fn serve(mut line: StreamOwned<ServerConnection, TcpStream>, heard: &Mutex<Vec<Value>>, wishes: &Mutex<Wishes>) {
    line.sock.set_read_timeout(Some(Duration::from_millis(20))).unwrap();
    let running = json!({"type": "RECEIVER_STATUS", "status": {"volume": {"level": 0.4, "controlType": "attenuation"}, "applications": [{"appId": "CC1AD845", "transportId": "s1", "sessionId": "s1"}]}});
    let mut inbox = Vec::new();
    let mut loads = 0;
    let mut buffer = [0; 4096];
    loop {
        {
            let mut wishes = wishes.lock().unwrap();
            if std::mem::take(&mut wishes.cut) {
                return;
            }
            for (space, message) in wishes.say.drain(..) {
                line.write_all(&packet(space, &message)).unwrap();
            }
        }
        match line.read(&mut buffer) {
            Ok(0) => return,
            Ok(count) => inbox.extend(&buffer[..count]),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                let _ = line.flush();
                continue;
            }
            Err(_) => return,
        }
        while inbox.len() >= 4 {
            let length = u32::from_be_bytes(inbox[..4].try_into().unwrap()) as usize;
            if inbox.len() < 4 + length {
                break;
            }
            let message = body(&inbox[4..4 + length]);
            inbox.drain(..4 + length);
            let request = &message["requestId"];
            let answer = match message["type"].as_str().unwrap() {
                "LAUNCH" => Some((CONTROL, running.clone())),
                "GET_STATUS" if message.get("mediaSessionId").is_none() && loads == 0 => Some((CONTROL, running.clone())),
                "PING" => Some((BEAT, json!({"type": "PONG"}))),
                "LOAD" => {
                    loads += 1;
                    let refused = wishes.lock().unwrap().refuse.is_some_and(|part| message["media"]["contentId"].as_str().unwrap().contains(part));
                    let at = message["currentTime"].as_f64().unwrap_or(0.0);
                    Some((MEDIA, if refused { json!({"type": "LOAD_FAILED", "requestId": request}) } else { playing(request, loads, at, "PLAYING") }))
                }
                "PAUSE" => Some((MEDIA, playing(request, loads, 42.0, "PAUSED"))),
                "PLAY" => Some((MEDIA, playing(request, loads, 42.0, "PLAYING"))),
                _ => None,
            };
            heard.lock().unwrap().push(message.clone());
            if let Some((space, answer)) = answer {
                line.write_all(&packet(space, &answer)).unwrap();
            }
        }
    }
}

/// Verschluckt allen Ton.
struct Quiet;

impl Speaker for Quiet {
    fn rate(&self) -> u32 {
        48_000
    }
    fn lost(&self) -> bool {
        false
    }
    fn push(&mut self, samples: &[f32]) -> usize {
        samples.len()
    }
}

struct Setup {
    engine: Engine,
    states: Receiver<Snapshot>,
}

fn setup(name: &str) -> Setup {
    let folder = std::env::temp_dir().join(format!("swissecho-cast-{}-{name}", std::process::id()));
    let (send, states) = channel();
    let places = Places { cache: folder.clone(), recordings: folder };
    let engine = Engine::with(places, move |state| drop(send.send(state)), |_, _| Some(Box::new(Quiet)));
    Setup { engine, states }
}

impl Setup {
    fn wait(&self, what: &str, test: impl Fn(&Snapshot) -> bool) -> Snapshot {
        let end = Instant::now() + Duration::from_secs(8);
        let mut last = None;
        while let Ok(state) = self.states.recv_timeout(end.saturating_duration_since(Instant::now())) {
            if test(&state) {
                return state;
            }
            last = Some(state);
        }
        panic!("{what} kam nie; zuletzt {last:?}");
    }
}

fn station(alternate: &str) -> Station {
    Station { id: "a".into(), name: "Radio A".into(), url: "http://127.0.0.1:1/gut".into(), alternates: vec![alternate.into()], ..Default::default() }
}

fn clip(from: f64) -> Command {
    Command::Episode(Box::new(Clip { url: "http://127.0.0.1:1/folge.mp3".into(), from, title: "Folge 1".into(), show: "Sendung".into(), ..Default::default() }))
}

fn cast(s: &Setup, tv: &Tv) {
    s.engine.send(Command::Cast(Some(tv.device())));
}

#[test]
fn a_station_moves_over_and_back() {
    let (tv, s) = (Tv::new(), setup("hin"));
    s.engine.send(Command::Play(Box::new(station(""))));
    cast(&s, &tv);
    let there = s.wait("Ton dort", |s| s.phase == Phase::Playing && s.cast.as_ref().is_some_and(|c| c.name == "Stube" && !c.fixed));
    assert_eq!("a", there.station.unwrap().id);
    assert!((there.cast.unwrap().level - 0.4).abs() < 0.01);
    let load = tv.wait("LOAD", 0);
    assert_eq!(("http://127.0.0.1:1/gut", "LIVE"), (load["media"]["contentId"].as_str().unwrap(), load["media"]["streamType"].as_str().unwrap()));
    s.engine.send(Command::Level(0.7));
    assert!((tv.wait("SET_VOLUME", 0)["volume"]["level"].as_f64().unwrap() - 0.7).abs() < 0.01);
    s.engine.send(Command::Cast(None));
    let back = s.wait("wieder hier", |s| s.cast.is_none());
    assert_eq!((Phase::Connecting, None), (back.phase, back.left));
    // Beendet den Player auf dem Gerät, statt ihn weiterlaufen zu lassen.
    tv.wait("STOP", 0);
}

#[test]
fn an_episode_keeps_its_place_in_both_directions() {
    let (tv, s) = (Tv::new(), setup("folge"));
    s.engine.send(clip(90.0));
    cast(&s, &tv);
    s.wait("Ton dort", |s| s.phase == Phase::Playing && s.position >= 90 && s.duration == 600);
    let load = tv.wait("LOAD", 0);
    assert_eq!((90.0, "Folge 1", "Sendung"), (load["currentTime"].as_f64().unwrap(), load["media"]["metadata"]["title"].as_str().unwrap(), load["media"]["metadata"]["artist"].as_str().unwrap()));
    // Der Herzschlag trägt eine veraltete Stelle; die Anzeige läuft trotzdem weiter.
    tv.say(BEAT, json!({"type": "PONG"}));
    s.wait("läuft weiter", |s| s.position == 92);
    tv.say(BEAT, json!({"type": "PONG"}));
    std::thread::sleep(Duration::from_millis(200));
    assert!(s.states.try_iter().all(|s| s.position >= 92));
    s.engine.send(Command::Seek(300.0));
    assert_eq!(300.0, tv.wait("SEEK", 0)["currentTime"]);
    s.wait("gesprungen", |s| s.position == 300);
    s.engine.send(Command::Cast(None));
    let back = s.wait("wieder hier", |s| s.cast.is_none());
    assert_eq!((Phase::Connecting, 300), (back.phase, back.position));
}

#[test]
fn a_pause_stays_a_pause() {
    let (tv, s) = (Tv::new(), setup("pause"));
    s.engine.send(clip(10.0));
    cast(&s, &tv);
    s.wait("Ton", |s| s.phase == Phase::Playing);
    s.engine.send(Command::Pause);
    s.wait("Pause", |s| s.phase == Phase::Paused && s.position == 42);
    s.engine.send(Command::Cast(None));
    let back = s.wait("hier", |s| s.cast.is_none());
    assert_eq!((Phase::Idle, 42), (back.phase, back.position));
    // Angehalten hinüber: dort bleibt es still, bis jemand weiterspielt.
    s.engine.send(clip(20.0));
    s.engine.send(Command::Pause);
    cast(&s, &tv);
    s.wait("drüben", |s| s.cast.is_some() && s.phase == Phase::Paused);
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(1, tv.heard.lock().unwrap().iter().filter(|m| m["type"] == "LOAD").count());
    s.engine.send(Command::Resume);
    assert_eq!(20.0, tv.wait("LOAD", 1)["currentTime"]);
}

#[test]
fn someone_else_takes_the_tv() {
    let (tv, s) = (Tv::new(), setup("weg"));
    s.engine.send(Command::Play(Box::new(station(""))));
    cast(&s, &tv);
    s.wait("Ton", |s| s.phase == Phase::Playing);
    tv.say(CONTROL, json!({"type": "RECEIVER_STATUS", "status": {"volume": {}, "applications": [{"appId": "YouTube", "transportId": "x"}]}}));
    // Der Computer legt nicht ungefragt los.
    let left = s.wait("getrennt", |s| s.left.is_some());
    assert_eq!((Phase::Idle, None, Some("Stube".into())), (left.phase, left.cast, left.left));
}

#[test]
fn a_cut_line_is_picked_up_again() {
    let (tv, s) = (Tv::new(), setup("riss"));
    s.engine.send(clip(100.0));
    cast(&s, &tv);
    s.wait("Ton", |s| s.phase == Phase::Playing);
    tv.wishes.lock().unwrap().cut = true;
    // Setzt die Sitzung fort, statt neu zu laden.
    tv.wait("GET_STATUS", 1);
    tv.say(MEDIA, playing(&json!(0), 1, 130.0, "PLAYING"));
    s.wait("wieder da", |s| s.phase == Phase::Playing && s.position == 130);
    assert!(s.states.try_iter().all(|s| s.position >= 100));
    assert_eq!(1, tv.heard.lock().unwrap().iter().filter(|m| m["type"] == "LOAD").count());
}

#[test]
fn a_refused_address_gives_way_to_the_next() {
    let (tv, s) = (Tv::new(), setup("ersatz"));
    tv.wishes.lock().unwrap().refuse = Some("/gut");
    s.engine.send(Command::Play(Box::new(station("http://127.0.0.1:1/ersatz"))));
    cast(&s, &tv);
    s.wait("Versuch", |s| s.cast.is_some() && s.phase == Phase::Reconnecting);
    s.wait("Ton", |s| s.cast.is_some() && s.phase == Phase::Playing);
    assert_eq!("http://127.0.0.1:1/ersatz", tv.wait("LOAD", 1)["media"]["contentId"]);
}

#[test]
fn an_episode_ends_there_and_the_app_hangs_up_when_it_quits() {
    let (tv, s) = (Tv::new(), setup("ende"));
    s.engine.send(clip(0.0));
    cast(&s, &tv);
    s.wait("Ton", |s| s.phase == Phase::Playing);
    tv.say(MEDIA, json!({"type": "MEDIA_STATUS", "requestId": 0, "status": [{"mediaSessionId": 1, "playerState": "IDLE", "idleReason": "FINISHED"}]}));
    let over = s.wait("Ende", |s| s.over.is_some());
    assert_eq!((Some(Over::Finished), true), (over.over, over.cast.is_some()));
    drop(s);
    // Abgeschickt ist es jetzt; der Empfänger liest es vielleicht erst einen Augenblick später.
    assert_eq!("s1", tv.wait("STOP", 0)["sessionId"]);
}
