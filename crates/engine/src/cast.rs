//! Die Verbindung zu einem Chromecast und die Suche danach. Das Gespräch führt `swissecho_core::cast`; hier werden nur Bytes
//! getragen. Nach einem Aussetzer im WLAN verbindet sie sich neu und setzt fort, was auf dem Gerät noch läuft.
use std::collections::BTreeMap;
use std::io::{ErrorKind, Read, Write};
use std::net::{IpAddr, SocketAddr, TcpStream};
use std::sync::Arc;
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, TryRecvError, channel};
use std::time::{Duration, Instant};

use mdns_sd::{ServiceDaemon, ServiceEvent};
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, ring};
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, ClientConnection, DigitallySignedStruct, SignatureScheme, StreamOwned};
use swissecho_core::cast::{Cast, Media, Phase, Status};

const SERVICE: &str = "_googlecast._tcp.local.";
const BEAT: Duration = Duration::from_secs(5);
/// Das Gerät antwortet auf jeden Herzschlag; bleibt es länger still, ist es weg.
const SILENCE: Duration = Duration::from_secs(15);
const PATIENCE: Duration = Duration::from_secs(5);
/// So lange wartet ein Auftrag höchstens, bis er hinausgeht.
const TURN: Duration = Duration::from_millis(30);
/// So lange darf das Beenden der App auf das Gerät warten.
const FAREWELL: Duration = Duration::from_millis(800);
const PAUSES: [Duration; 4] = [Duration::from_millis(500), Duration::from_secs(2), Duration::from_secs(5), Duration::from_secs(10)];

/// Ein Chromecast im eigenen Netz.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub name: String,
    pub address: SocketAddr,
}

/// Sucht, solange dieser Wert lebt.
pub struct Search(ServiceDaemon);

impl Search {
    /// `found` bekommt jedes Mal die ganze Liste.
    pub fn start(mut found: impl FnMut(Vec<Device>) + Send + 'static) -> Result<Self, String> {
        let daemon = ServiceDaemon::new().map_err(|e| e.to_string())?;
        let events = daemon.browse(SERVICE).map_err(|e| e.to_string())?;
        std::thread::spawn(move || {
            let mut devices = BTreeMap::new();
            while let Ok(event) = events.recv() {
                match event {
                    ServiceEvent::ServiceResolved(info) => {
                        // Kaum ein Chromecast spricht nur IPv6; dessen Adressen gälten ohnehin nur an einem Anschluss.
                        let Some(host) = info.get_addresses_v4().into_iter().min() else { continue };
                        let known = info.get_property_val_str("fn").filter(|name| !name.trim().is_empty());
                        let name = known.unwrap_or_else(|| info.get_fullname().split('.').next().unwrap_or_default()).to_owned();
                        devices.insert(info.get_fullname().to_owned(), Device { name, address: (IpAddr::V4(host), info.get_port()).into() });
                    }
                    ServiceEvent::ServiceRemoved(_, name) => drop(devices.remove(&name)),
                    _ => continue,
                }
                found(devices.values().cloned().collect());
            }
        });
        Ok(Search(daemon))
    }
}

impl Drop for Search {
    fn drop(&mut self) {
        let _ = self.0.shutdown();
    }
}

#[derive(Debug)]
pub enum Ask {
    Load(Box<Media>),
    Play,
    Pause,
    Stop,
    Seek(f64),
    Speed(f64),
    Volume(f64),
}

#[derive(Debug)]
pub enum News {
    /// Mit der Zahl der Ladeaufträge, die das Gerät da schon bekommen hatte: Ältere Meldungen betreffen noch das Vorige.
    Status(Status, usize),
    /// Das Gerät antwortet nicht mehr.
    Lost,
}

/// Wer sie fallen lässt, beendet auch den Player auf dem Gerät.
pub struct Link {
    asks: Sender<Ask>,
    news: Receiver<News>,
    loads: usize,
}

impl Link {
    pub fn open(address: SocketAddr) -> Self {
        let (asks, inbox) = channel();
        let (out, news) = channel();
        std::thread::spawn(move || run(address, &inbox, &out));
        Link { asks, news, loads: 0 }
    }

    pub fn send(&mut self, ask: Ask) {
        self.loads += usize::from(matches!(ask, Ask::Load(_)));
        // Ist der Faden schon zu Ende, liegt die Meldung darüber bereits in `news`.
        let _ = self.asks.send(ask);
    }

    /// Die nächste Meldung, und ob sie schon das betrifft, was zuletzt geladen wurde.
    pub fn next(&self) -> Option<(News, bool)> {
        let news = self.news.try_recv().ok()?;
        let fresh = !matches!(news, News::Status(_, loads) if loads < self.loads);
        Some((news, fresh))
    }

    /// Legt auf und wartet kurz, bis das Gerät es weiss: Endet das Programm vorher, spielte es dort weiter.
    pub fn close(self) {
        let Link { asks, news, .. } = self;
        drop(asks);
        let end = Instant::now() + FAREWELL;
        while news.recv_timeout(end.saturating_duration_since(Instant::now())).is_ok() {}
    }
}

struct Talk {
    cast: Cast,
    /// Was zuletzt spielen sollte; kam die Verbindung nie zustande, wird es nochmals geladen.
    wanted: Option<Media>,
    session: Option<String>,
    attempts: usize,
    loads: usize,
}

impl Talk {
    fn ask(&mut self, ask: Ask) {
        match ask {
            Ask::Load(media) => {
                self.loads += 1;
                self.wanted = Some((*media).clone());
                self.cast.load(*media);
            }
            Ask::Play => self.cast.play(),
            Ask::Pause => self.cast.pause(),
            Ask::Stop => {
                self.wanted = None;
                self.cast.stop();
            }
            Ask::Seek(at) => self.cast.seek(at),
            Ask::Speed(rate) => self.cast.speed(rate),
            Ask::Volume(level) => self.cast.volume(level),
        }
    }

    /// Eine laufende Sitzung geht weiter; sonst beginnt das Gespräch von vorn und lädt, was gewünscht war.
    fn again(&mut self) {
        self.session = self.cast.session().or(self.session.take());
        self.cast = Cast::new(self.session.clone());
        if let (None, Some(media)) = (&self.session, &self.wanted) {
            self.cast.load(media.clone());
        }
    }
}

fn run(address: SocketAddr, asks: &Receiver<Ask>, news: &Sender<News>) {
    let mut talk = Talk { cast: Cast::new(None), wanted: None, session: None, attempts: 0, loads: 0 };
    loop {
        match converse(address, &mut talk, asks, news) {
            Ok(()) => return,
            Err(why) => tracing::info!("Chromecast: {why}"),
        }
        let Some(pause) = PAUSES.get(talk.attempts) else { break };
        talk.attempts += 1;
        talk.again();
        let end = Instant::now() + *pause;
        loop {
            match asks.recv_timeout(end.saturating_duration_since(Instant::now())) {
                Ok(ask) => talk.ask(ask),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => return,
            }
        }
    }
    let _ = news.send(News::Lost);
}

/// Bis jemand auflegt; ein Fehler heisst, dass die Verbindung abriss.
fn converse(address: SocketAddr, talk: &mut Talk, asks: &Receiver<Ask>, news: &Sender<News>) -> Result<(), String> {
    let mut line = connect(address).map_err(|e| e.to_string())?;
    let (mut beat, mut heard) = (Instant::now(), Instant::now());
    let mut buffer = [0; 8192];
    loop {
        let mut hung_up = false;
        loop {
            match asks.try_recv() {
                Ok(ask) => talk.ask(ask),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    talk.cast.end();
                    hung_up = true;
                    break;
                }
            }
        }
        if beat.elapsed() > BEAT {
            talk.cast.ping();
            beat = Instant::now();
        }
        line.write_all(&talk.cast.output()).and_then(|()| line.flush()).map_err(|e| e.to_string())?;
        if hung_up {
            line.conn.send_close_notify();
            let _ = line.flush();
            return Ok(());
        }
        match line.read(&mut buffer) {
            Ok(0) => return Err("beendet".into()),
            Ok(count) => {
                heard = Instant::now();
                talk.cast.feed(&buffer[..count]).map_err(|_| "kein Chromecast")?;
                let status = talk.cast.status();
                let phase = status.phase;
                if phase != Phase::Connecting {
                    talk.attempts = 0;
                }
                if news.send(News::Status(status, talk.loads)).is_ok() && phase == Phase::Closed {
                    return Ok(());
                }
            }
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::Interrupted) => {
                if heard.elapsed() > SILENCE {
                    return Err("still".into());
                }
            }
            Err(e) => return Err(e.to_string()),
        }
    }
}

fn connect(address: SocketAddr) -> std::io::Result<StreamOwned<ClientConnection, TcpStream>> {
    let mut plain = TcpStream::connect_timeout(&address, PATIENCE)?;
    plain.set_nodelay(true)?;
    plain.set_read_timeout(Some(PATIENCE))?;
    plain.set_write_timeout(Some(PATIENCE))?;
    // Veraltet nur, weil Verfahren gegen Quantenrechner fehlen; die kennt kein Chromecast.
    #[expect(deprecated)]
    let provider = Arc::new(ring::default_provider());
    let anyone = Arc::new(Anyone(provider.clone()));
    let config = ClientConfig::builder_with_provider(provider).with_safe_default_protocol_versions().map_err(std::io::Error::other)?;
    let config = config.dangerous().with_custom_certificate_verifier(anyone).with_no_client_auth();
    let mut secure = ClientConnection::new(Arc::new(config), ServerName::from(address.ip())).map_err(std::io::Error::other)?;
    while secure.is_handshaking() {
        secure.complete_io(&mut plain)?;
    }
    plain.set_read_timeout(Some(TURN))?;
    Ok(StreamOwned::new(secure, plain))
}

/// Jeder Chromecast stellt sich sein Zertifikat selbst aus; prüfen lässt es sich nicht. Darüber geht nur, was spielen soll:
/// öffentliche Adressen, nichts über den Nutzer. Gilt allein für diese Verbindung.
#[derive(Debug)]
struct Anyone(Arc<CryptoProvider>);

impl ServerCertVerifier for Anyone {
    fn verify_server_cert(&self, _: &CertificateDer<'_>, _: &[CertificateDer<'_>], _: &ServerName<'_>, _: &[u8], _: UnixTime) -> Result<ServerCertVerified, rustls::Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn verify_tls13_signature(&self, _: &[u8], _: &CertificateDer<'_>, _: &DigitallySignedStruct) -> Result<HandshakeSignatureValid, rustls::Error> {
        Ok(HandshakeSignatureValid::assertion())
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}
