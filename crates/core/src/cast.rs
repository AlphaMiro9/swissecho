//! Spricht mit einem Chromecast (Protokoll CASTV2), ohne Google-Bibliothek. Nur das Gespräch: Bytes hinein, Bytes
//! hinaus. Netz und Verschlüsselung liefert die App, deshalb lässt sich hier alles ohne Gerät prüfen.
//! Vorlage für das Protokoll: <https://github.com/azasypkin/rust-cast> (MIT).
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Der Standard-Player, den jeder Chromecast mitbringt.
const APP: &str = "CC1AD845";
const SENDER: &str = "sender-0";
const RECEIVER: &str = "receiver-0";
const CONNECTION: &str = "urn:x-cast:com.google.cast.tp.connection";
const HEARTBEAT: &str = "urn:x-cast:com.google.cast.tp.heartbeat";
const CONTROL: &str = "urn:x-cast:com.google.cast.receiver";
const MEDIA: &str = "urn:x-cast:com.google.cast.media";
/// Mehr erlaubt das Protokoll nicht; alles darüber ist kein Chromecast.
const LIMIT: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Phase {
    /// Verbindet und startet den Player auf dem Gerät.
    Connecting,
    /// Bereit, es spielt nichts.
    Idle,
    Loading,
    Playing,
    Paused,
    Ended,
    /// Das Gerät kann diesen Sender oder diese Folge nicht abspielen.
    Failed,
    /// Das Gerät hat beendet, oder jemand anderes hat es übernommen.
    Closed,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Media {
    pub url: String,
    pub content_type: String,
    pub title: String,
    pub subtitle: String,
    pub image: String,
    pub live: bool,
    /// Beginn in Sekunden; nur für Folgen.
    pub position: f64,
    pub speed: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Status {
    pub phase: Phase,
    pub position: f64,
    /// Steigt mit jeder Meldung zur Stelle. Dazwischen, etwa bei einem Herzschlag, ist `position` veraltet.
    pub reports: u64,
    pub duration: f64,
    pub speed: f64,
    pub volume: f64,
    pub muted: bool,
    /// Manche Geräte, etwa an Verstärkern, haben eine feste Lautstärke.
    pub fixed_volume: bool,
}

/// Was ankam, war kein gültiges Gespräch; die Verbindung ist nicht mehr zu gebrauchen.
#[derive(Debug, PartialEq, Eq)]
pub struct Broken;

pub struct Cast {
    inbox: Vec<u8>,
    out: Vec<u8>,
    request: u64,
    /// Sitzung vor einem Verbindungsabbruch; läuft sie noch, wird sie fortgesetzt.
    resume: Option<String>,
    session: Option<String>,
    media: Option<i64>,
    /// Nummer des letzten Ladeauftrags: Antworten auf ältere zählen nicht mehr.
    load: u64,
    waiting: Option<Media>,
    status: Status,
}

impl Cast {
    pub fn new(resume: Option<String>) -> Self {
        let mut cast = Cast {
            inbox: Vec::new(),
            out: Vec::new(),
            request: 0,
            resume,
            session: None,
            media: None,
            load: 0,
            waiting: None,
            status: Status {
                phase: Phase::Connecting,
                position: 0.0,
                reports: 0,
                duration: 0.0,
                speed: 1.0,
                volume: 1.0,
                muted: false,
                fixed_volume: false,
            },
        };
        cast.send(CONNECTION, RECEIVER, &json!({"type": "CONNECT"}));
        if cast.resume.is_some() {
            cast.ask(CONTROL, RECEIVER, json!({"type": "GET_STATUS"}));
        } else {
            cast.launch();
        }
        cast
    }

    /// Was jetzt ans Gerät geschickt werden muss.
    pub fn output(&mut self) -> Vec<u8> {
        std::mem::take(&mut self.out)
    }

    pub fn status(&self) -> Status {
        self.status.clone()
    }

    pub fn session(&self) -> Option<String> {
        self.session.clone()
    }

    pub fn ping(&mut self) {
        self.send(HEARTBEAT, RECEIVER, &json!({"type": "PING"}));
    }

    pub fn load(&mut self, media: Media) {
        if self.status.phase == Phase::Closed {
            return;
        }
        let Some(session) = self.session.clone() else {
            // Der Player startet noch; danach geht es los.
            self.waiting = Some(media);
            return;
        };
        self.media = None;
        self.status.phase = Phase::Loading;
        self.status.position = media.position;
        self.status.duration = 0.0;
        let mut metadata = json!({"metadataType": 3, "title": media.title, "artist": media.subtitle});
        if media.image.starts_with("http") {
            metadata["images"] = json!([{"url": media.image}]);
        }
        let mut message = json!({
            "type": "LOAD",
            "sessionId": session,
            "autoplay": true,
            "media": {
                "contentId": media.url,
                "contentUrl": media.url,
                "contentType": media.content_type,
                "streamType": if media.live { "LIVE" } else { "BUFFERED" },
                "metadata": metadata,
            },
        });
        if !media.live {
            message["currentTime"] = json!(media.position);
            message["playbackRate"] = json!(media.speed);
        }
        self.load = self.ask(MEDIA, &session, message);
    }

    pub fn play(&mut self) {
        self.media_command(json!({"type": "PLAY"}));
    }

    pub fn pause(&mut self) {
        self.media_command(json!({"type": "PAUSE"}));
    }

    pub fn stop(&mut self) {
        self.waiting = None;
        self.media_command(json!({"type": "STOP"}));
    }

    pub fn seek(&mut self, seconds: f64) {
        self.status.position = seconds;
        self.media_command(json!({"type": "SEEK", "currentTime": seconds}));
    }

    pub fn speed(&mut self, rate: f64) {
        self.media_command(json!({"type": "SET_PLAYBACK_RATE", "playbackRate": rate}));
    }

    pub fn volume(&mut self, level: f64) {
        if self.status.fixed_volume {
            return;
        }
        let level = level.clamp(0.0, 1.0);
        self.status.volume = level;
        self.ask(CONTROL, RECEIVER, json!({"type": "SET_VOLUME", "volume": {"level": level}}));
    }

    pub fn mute(&mut self, muted: bool) {
        self.status.muted = muted;
        self.ask(CONTROL, RECEIVER, json!({"type": "SET_VOLUME", "volume": {"muted": muted}}));
    }

    /// Beendet den Player auf dem Gerät, damit dort nichts weiterläuft.
    pub fn end(&mut self) {
        if let Some(session) = self.session.take() {
            self.ask(CONTROL, RECEIVER, json!({"type": "STOP", "sessionId": session}));
        }
        self.send(CONNECTION, RECEIVER, &json!({"type": "CLOSE"}));
        self.status.phase = Phase::Closed;
    }

    /// Verarbeitet, was vom Gerät kam; Nachrichten dürfen beliebig zerstückelt sein.
    pub fn feed(&mut self, bytes: &[u8]) -> Result<(), Broken> {
        self.inbox.extend_from_slice(bytes);
        while let Some((head, rest)) = self.inbox.split_first_chunk::<4>() {
            let length = u32::from_be_bytes(*head) as usize;
            if length > LIMIT {
                return Err(Broken);
            }
            if rest.len() < length {
                break;
            }
            let message = decode(&rest[..length]).ok_or(Broken)?;
            self.inbox.drain(..4 + length);
            self.receive(&message);
        }
        Ok(())
    }

    fn receive(&mut self, message: &Message) {
        // Unlesbares von einem Dienst, den wir nicht kennen, stört nicht.
        let Ok(body) = serde_json::from_str::<Value>(&message.payload) else { return };
        let kind = body["type"].as_str().unwrap_or_default();
        match (message.namespace.as_str(), kind) {
            (HEARTBEAT, "PING") => self.send(HEARTBEAT, &message.source, &json!({"type": "PONG"})),
            (CONNECTION, "CLOSE") if self.session.as_deref() == Some(&message.source) || message.source == RECEIVER => {
                self.status.phase = Phase::Closed;
            }
            (CONTROL, "RECEIVER_STATUS") => self.receiver_status(&body["status"]),
            (CONTROL, "LAUNCH_ERROR") => self.status.phase = Phase::Closed,
            (MEDIA, "MEDIA_STATUS") => self.media_status(&body),
            (MEDIA, "LOAD_FAILED" | "LOAD_CANCELLED" | "INVALID_REQUEST") if body["requestId"].as_u64() == Some(self.load) => {
                self.status.phase = Phase::Failed;
            }
            _ => {}
        }
    }

    fn receiver_status(&mut self, status: &Value) {
        let volume = &status["volume"];
        if let Some(level) = volume["level"].as_f64() {
            self.status.volume = level;
        }
        if let Some(muted) = volume["muted"].as_bool() {
            self.status.muted = muted;
        }
        self.status.fixed_volume = volume["controlType"] == "fixed";
        // Eine reine Lautstärkemeldung kann ohne Liste der Programme kommen.
        if self.status.phase == Phase::Closed || status["applications"].is_null() && self.session.is_none() && self.resume.is_none() {
            return;
        }
        let ours = status["applications"].as_array().into_iter().flatten().find(|a| a["appId"] == APP);
        let running = ours.and_then(|a| a["transportId"].as_str().or(a["sessionId"].as_str()));
        if self.session.is_some() {
            if running != self.session.as_deref() {
                self.session = None;
                self.status.phase = Phase::Closed;
            }
            return;
        }
        match (self.resume.take(), running) {
            (Some(before), Some(now)) if before == now => {
                self.join(now);
                // Während des Unterbruchs etwas Neues gewählt? Dann gilt das.
                match self.waiting.take() {
                    Some(media) => self.load(media),
                    None => {
                        self.ask(MEDIA, now, json!({"type": "GET_STATUS"}));
                    }
                }
            }
            // Inzwischen läuft dort etwas anderes: Nicht dazwischenfunken.
            (Some(_), _) => self.status.phase = Phase::Closed,
            (None, Some(now)) => {
                self.join(now);
                self.status.phase = Phase::Idle;
                if let Some(media) = self.waiting.take() {
                    self.load(media);
                }
            }
            (None, None) => {}
        }
    }

    fn join(&mut self, session: &str) {
        self.session = Some(session.to_owned());
        self.send(CONNECTION, session, &json!({"type": "CONNECT"}));
    }

    fn media_status(&mut self, body: &Value) {
        let Some(status) = body["status"].as_array().and_then(|s| s.first()) else {
            if self.status.phase == Phase::Connecting {
                self.status.phase = Phase::Idle;
            }
            return;
        };
        let id = status["mediaSessionId"].as_i64();
        // Nach einem Senderwechsel meldet sich noch der alte Sender; erst die Antwort auf unseren Auftrag zählt.
        if self.status.phase == Phase::Loading && self.media.is_none() && body["requestId"].as_u64() != Some(self.load) {
            return;
        }
        if self.media.is_some() && id != self.media {
            return;
        }
        self.media = id;
        if let Some(position) = status["currentTime"].as_f64() {
            self.status.position = position;
            self.status.reports += 1;
        }
        // Bei Live-Sendern steht hier nichts oder -1.
        if let Some(duration) = status["media"]["duration"].as_f64() {
            self.status.duration = duration.max(0.0);
        }
        if let Some(rate) = status["playbackRate"].as_f64().filter(|r| *r > 0.0) {
            self.status.speed = rate;
        }
        self.status.phase = match status["playerState"].as_str().unwrap_or_default() {
            "PLAYING" => Phase::Playing,
            "PAUSED" => Phase::Paused,
            "BUFFERING" | "LOADING" => Phase::Loading,
            "IDLE" => {
                self.media = None;
                match status["idleReason"].as_str().unwrap_or_default() {
                    "FINISHED" => Phase::Ended,
                    "ERROR" => Phase::Failed,
                    // Gestoppt oder durch etwas Neues ersetzt.
                    _ => Phase::Idle,
                }
            }
            _ => self.status.phase,
        };
    }

    fn media_command(&mut self, mut message: Value) {
        let (Some(session), Some(media)) = (self.session.clone(), self.media) else { return };
        message["mediaSessionId"] = json!(media);
        self.ask(MEDIA, &session, message);
    }

    fn launch(&mut self) {
        self.ask(CONTROL, RECEIVER, json!({"type": "LAUNCH", "appId": APP}));
    }

    fn ask(&mut self, namespace: &str, to: &str, mut message: Value) -> u64 {
        self.request += 1;
        message["requestId"] = json!(self.request);
        self.send(namespace, to, &message);
        self.request
    }

    fn send(&mut self, namespace: &str, to: &str, message: &Value) {
        let body = encode(SENDER, to, namespace, &message.to_string());
        self.out.extend_from_slice(&(body.len() as u32).to_be_bytes());
        self.out.extend_from_slice(&body);
    }
}

#[derive(Debug, Default, PartialEq)]
struct Message {
    source: String,
    namespace: String,
    payload: String,
}

/// Die Hülle ist Protobuf mit sechs Feldern; dafür lohnt sich keine Bibliothek.
fn encode(source: &str, to: &str, namespace: &str, payload: &str) -> Vec<u8> {
    // Feld 1 (Version) und Feld 5 (Art: Text) sind 0.
    let mut out = vec![0x08, 0];
    let mut text = |field: u8, value: &str| {
        out.push(field << 3 | 2);
        let mut length = value.len();
        while length > 0x7f {
            out.push(length as u8 | 0x80);
            length >>= 7;
        }
        out.push(length as u8);
        out.extend_from_slice(value.as_bytes());
    };
    text(2, source);
    text(3, to);
    text(4, namespace);
    text(6, payload);
    out.extend_from_slice(&[0x28, 0]);
    out
}

fn varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0;
    for shift in (0..64).step_by(7) {
        let (first, rest) = bytes.split_first()?;
        *bytes = rest;
        value |= u64::from(first & 0x7f) << shift;
        if first & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

fn decode(mut bytes: &[u8]) -> Option<Message> {
    let mut message = Message::default();
    while !bytes.is_empty() {
        let key = varint(&mut bytes)?;
        match key & 7 {
            0 => {
                varint(&mut bytes)?;
            }
            2 => {
                let length = usize::try_from(varint(&mut bytes)?).ok()?;
                let (value, rest) = bytes.split_at_checked(length)?;
                bytes = rest;
                let text = || std::str::from_utf8(value).ok().map(str::to_owned);
                match key >> 3 {
                    2 => message.source = text()?,
                    4 => message.namespace = text()?,
                    6 => message.payload = text()?,
                    _ => {}
                }
            }
            _ => return None,
        }
    }
    Some(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Was die App schickte: Empfänger-Dienst und Inhalt.
    fn sent(cast: &mut Cast) -> Vec<(String, Value)> {
        let out = cast.output();
        let mut rest = &out[..];
        let mut list = Vec::new();
        while let Some((head, tail)) = rest.split_first_chunk::<4>() {
            let (body, tail) = tail.split_at(u32::from_be_bytes(*head) as usize);
            let message = decode(body).unwrap();
            list.push((message.namespace, serde_json::from_str(&message.payload).unwrap()));
            rest = tail;
        }
        list
    }

    fn packet(source: &str, namespace: &str, payload: &Value) -> Vec<u8> {
        let body = encode(source, SENDER, namespace, &payload.to_string());
        [&(body.len() as u32).to_be_bytes()[..], &body].concat()
    }

    fn say(cast: &mut Cast, source: &str, namespace: &str, payload: Value) {
        cast.feed(&packet(source, namespace, &payload)).unwrap();
    }

    fn running(app: &str, id: &str) -> Value {
        json!({"type": "RECEIVER_STATUS", "status": {
            "applications": [{"appId": app, "sessionId": id, "transportId": id}],
            "volume": {"level": 0.4, "muted": false, "controlType": "attenuation"},
        }})
    }

    fn state(request: u64, id: i64, player: &str) -> Value {
        json!({"type": "MEDIA_STATUS", "requestId": request, "status": [{"mediaSessionId": id, "playerState": player, "currentTime": 3.5}]})
    }

    fn station() -> Media {
        Media {
            url: "https://a/b.mp3".into(),
            content_type: "audio/mpeg".into(),
            title: "Radio".into(),
            live: true,
            speed: 1.0,
            ..Default::default()
        }
    }

    /// Verbunden und am Spielen; Nummer des Ladeauftrags.
    fn playing(cast: &mut Cast) -> u64 {
        say(cast, RECEIVER, CONTROL, running(APP, "s1"));
        cast.load(station());
        let load = cast.load;
        say(cast, "s1", MEDIA, state(load, 1, "PLAYING"));
        sent(cast);
        load
    }

    #[test]
    fn starts_the_player_and_loads_what_was_waiting() {
        let mut cast = Cast::new(None);
        cast.load(station());
        let first = sent(&mut cast);
        assert_eq!(first[0], (CONNECTION.into(), json!({"type": "CONNECT"})));
        assert_eq!(first[1].1["appId"], APP);
        assert_eq!(first.len(), 2);
        say(&mut cast, RECEIVER, CONTROL, running(APP, "s1"));
        let next = sent(&mut cast);
        assert_eq!(next[0].1["type"], "CONNECT");
        assert_eq!(next[1].1["media"]["contentId"], "https://a/b.mp3");
        assert_eq!(next[1].1["media"]["streamType"], "LIVE");
        assert_eq!(cast.status().phase, Phase::Loading);
        assert_eq!(cast.status().volume, 0.4);
        let load = cast.load;
        say(&mut cast, "s1", MEDIA, state(load, 7, "PLAYING"));
        assert_eq!(cast.status().phase, Phase::Playing);
        cast.pause();
        assert_eq!(sent(&mut cast)[0].1["mediaSessionId"], 7);
    }

    #[test]
    fn survives_messages_in_pieces_and_refuses_nonsense() {
        let mut cast = Cast::new(None);
        for byte in packet(RECEIVER, CONTROL, &running(APP, "s1")) {
            cast.feed(&[byte]).unwrap();
        }
        assert_eq!(cast.session().as_deref(), Some("s1"));
        assert_eq!(cast.feed(b"HTTP/1.1 400 Bad Request"), Err(Broken));
        assert_eq!(Cast::new(None).feed(&[0, 0, 0, 2, 0x12, 0x7f]), Err(Broken));
    }

    #[test]
    fn answers_the_heartbeat() {
        let mut cast = Cast::new(None);
        sent(&mut cast);
        say(&mut cast, RECEIVER, HEARTBEAT, json!({"type": "PING"}));
        assert_eq!(sent(&mut cast), [(HEARTBEAT.into(), json!({"type": "PONG"}))]);
    }

    #[test]
    fn a_heartbeat_says_nothing_about_the_position() {
        let mut cast = Cast::new(None);
        playing(&mut cast);
        let load = cast.load;
        say(&mut cast, "s1", MEDIA, json!({"type": "MEDIA_STATUS", "requestId": load, "status": [{"mediaSessionId": 1, "playerState": "PLAYING", "currentTime": 12.0}]}));
        let before = cast.status();
        say(&mut cast, RECEIVER, HEARTBEAT, json!({"type": "PONG"}));
        assert_eq!(before.reports, cast.status().reports);
        say(&mut cast, "s1", MEDIA, json!({"type": "MEDIA_STATUS", "requestId": 0, "status": [{"mediaSessionId": 1, "playerState": "PLAYING", "currentTime": 20.0}]}));
        assert!(cast.status().reports > before.reports);
    }

    #[test]
    fn ignores_the_old_station_after_switching() {
        let mut cast = Cast::new(None);
        let old = playing(&mut cast);
        cast.load(station());
        // Der alte Sender meldet sein Ende, der alte Auftrag seinen Abbruch.
        say(&mut cast, "s1", MEDIA, json!({"type": "MEDIA_STATUS", "requestId": 0, "status": [{"mediaSessionId": 1, "playerState": "IDLE", "idleReason": "INTERRUPTED"}]}));
        say(&mut cast, "s1", MEDIA, json!({"type": "LOAD_CANCELLED", "requestId": old}));
        assert_eq!(cast.status().phase, Phase::Loading);
        let load = cast.load;
        say(&mut cast, "s1", MEDIA, state(load, 2, "BUFFERING"));
        say(&mut cast, "s1", MEDIA, state(0, 2, "PLAYING"));
        assert_eq!(cast.status().phase, Phase::Playing);
    }

    #[test]
    fn tells_failure_from_the_end() {
        let mut cast = Cast::new(None);
        playing(&mut cast);
        say(&mut cast, "s1", MEDIA, json!({"type": "MEDIA_STATUS", "requestId": 0, "status": [{"mediaSessionId": 1, "playerState": "IDLE", "idleReason": "FINISHED"}]}));
        assert_eq!(cast.status().phase, Phase::Ended);
        cast.load(station());
        let load = cast.load;
        say(&mut cast, "s1", MEDIA, json!({"type": "LOAD_FAILED", "requestId": load}));
        assert_eq!(cast.status().phase, Phase::Failed);
    }

    #[test]
    fn notices_when_someone_else_takes_over() {
        let mut cast = Cast::new(None);
        // Was vorher auf dem Gerät lief, ist noch nicht unser Player.
        say(&mut cast, RECEIVER, CONTROL, running("YouTube", "x"));
        assert_eq!(cast.status().phase, Phase::Connecting);
        playing(&mut cast);
        say(&mut cast, RECEIVER, CONTROL, running("YouTube", "x"));
        assert_eq!(cast.status().phase, Phase::Closed);
    }

    #[test]
    fn continues_the_same_session_after_a_dropout() {
        let mut cast = Cast::new(Some("s1".into()));
        assert_eq!(sent(&mut cast)[1].1["type"], "GET_STATUS");
        say(&mut cast, RECEIVER, CONTROL, running(APP, "s1"));
        assert_eq!(sent(&mut cast)[1].1["type"], "GET_STATUS");
        say(&mut cast, "s1", MEDIA, state(9, 4, "PLAYING"));
        assert_eq!(cast.status().phase, Phase::Playing);
        let mut changed = Cast::new(Some("s1".into()));
        changed.load(station());
        sent(&mut changed);
        say(&mut changed, RECEIVER, CONTROL, running(APP, "s1"));
        assert_eq!(sent(&mut changed)[1].1["type"], "LOAD");
        // Läuft dort inzwischen etwas anderes, wird nichts gestartet.
        let mut late = Cast::new(Some("s1".into()));
        sent(&mut late);
        say(&mut late, RECEIVER, CONTROL, running(APP, "s2"));
        assert_eq!(late.status().phase, Phase::Closed);
        assert!(sent(&mut late).is_empty());
    }

    #[test]
    fn leaves_fixed_volume_alone_and_ends_its_player() {
        let mut cast = Cast::new(None);
        playing(&mut cast);
        cast.volume(2.0);
        assert_eq!(sent(&mut cast)[0].1["volume"]["level"], 1.0);
        say(&mut cast, RECEIVER, CONTROL, json!({"type": "RECEIVER_STATUS", "status": {
            "applications": [{"appId": APP, "sessionId": "s1", "transportId": "s1"}],
            "volume": {"level": 1.0, "controlType": "fixed"},
        }}));
        cast.volume(0.2);
        assert!(sent(&mut cast).is_empty());
        cast.end();
        let last = sent(&mut cast);
        assert_eq!((&last[0].1["type"], &last[0].1["sessionId"]), (&json!("STOP"), &json!("s1")));
        assert_eq!(last[1].1["type"], "CLOSE");
    }
}
