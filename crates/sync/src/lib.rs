//! Abgleich von Gerät zu Gerät über iroh. Ein Relay hilft beim Finden und reicht notfalls verschlüsselte Daten weiter;
//! es kann sie nicht lesen. Beim Relay meldet sich nur, wer ein Gerät verbunden hat oder gerade verbindet.
//!
//! Der Bestand gehört der App: Sie führt das Buch ([`swissecho_core::sync::Ledger`]) und gibt über [`Host`] Auskunft.
pub mod duet;
mod files;
mod link;
#[cfg(not(target_os = "android"))]
mod search;
mod wire;

use std::net::{Ipv4Addr, Ipv6Addr, SocketAddr};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use iroh::endpoint::{BindOpts, Connection, ConnectionError, presets};
use iroh::{Endpoint, EndpointAddr, EndpointId, RelayMode, SecretKey};
use serde::{Deserialize, Serialize};
use swissecho_core::sync::{Choice, Entries, MEMORY, Parcel, Refusal};
use tokio::runtime::Runtime;
use tokio::sync::Notify;
use tokio::task::block_in_place;
use tokio::time::{Instant, sleep, timeout};

use duet::{Duet, News};
use link::Link;
use wire::{Answer, Failure, GREETING, Hello, Verdict, WHOLE, receive, send};

#[cfg(target_os = "android")]
pub use iroh::dns::install_android_jni_context;

/// Ändert sich das Gespräch so, dass alte Apps es nicht mehr verstünden, steigt die Zahl.
const PROTOCOL: &[u8] = b"swissecho/abgleich/1";
/// So lange gilt ein QR-Code.
const INVITE: Duration = Duration::from_secs(5 * 60);
/// So lange darf das Finden des anderen Geräts dauern.
const FIND: Duration = Duration::from_secs(15);
/// Nach einer Änderung warten, ob noch eine kommt.
const CALM: Duration = Duration::from_secs(4);
/// Während eine Folge läuft, ändert sich ihre Stelle dauernd.
const APART: Duration = Duration::from_secs(60);
/// Auch ohne Änderung: Vielleicht ist das andere Gerät inzwischen da.
const AGAIN: Duration = Duration::from_secs(10 * 60);
/// Längster Name eines Geräts.
const NAME: usize = 40;

/// Die App hinter dem Abgleich. Wird nie im Faden der Oberfläche gerufen und darf warten.
pub trait Host: Send + Sync + 'static {
    /// Millisekunden seit 1970.
    fn now(&self) -> i64;
    fn shelves(&self) -> Vec<u64>;
    fn differing(&self, theirs: Vec<u64>) -> Entries;
    /// Übernimmt die Einträge, ganz oder gar nicht.
    fn merge(&self, theirs: Entries, first: bool) -> Result<(), Refusal>;
    /// Was abgeglichen wird.
    fn choice(&self) -> Choice;
    /// Einigt sich mit der Wahl des anderen Geräts und meldet, ob sie verschieden waren.
    fn agree(&self, theirs: Choice) -> bool;
    /// Geladene Folgen und Aufnahmen, die hier liegen.
    fn files(&self) -> Vec<Parcel>;
    /// Was von den Angeboten hier noch nie lag.
    fn missing(&self, theirs: Vec<Parcel>) -> Vec<Parcel>;
    fn open(&self, parcel: &Parcel) -> Option<std::fs::File>;
    /// Eine Datei ist ganz da. Sie muss von `part` weg an ihren Platz.
    fn receive(&self, parcel: Parcel, part: &Path);
    /// Neues vom gemeinsamen Spielen.
    fn duet(&self, news: duet::News);
    /// Etwas für die Anzeige hat sich geändert; siehe [`Service::view`].
    fn changed(&self, view: View);
}

/// Was die Oberfläche zeigt.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct View {
    pub devices: Vec<Device>,
    /// Der Link für den QR-Code, solange er gilt.
    pub link: Option<String>,
    /// Ob auch über das Relay abgeglichen wird.
    pub anywhere: bool,
    /// Womit sich das Handy im WLAN ankündigt: ein Kürzel seiner Kennung und der Anschluss. Nichts, solange es niemand sucht.
    pub beacon: Option<(String, u16)>,
    pub busy: bool,
    /// Es sind Dateien unterwegs.
    pub trading: bool,
    pub trouble: Option<Trouble>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Device {
    pub id: String,
    pub name: String,
    /// Wann der Abgleich zuletzt gelang; 0 heisst noch nie.
    pub synced: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trouble {
    /// Kein Weg ins Netz.
    Offline,
    /// Das andere Gerät antwortet nicht.
    Away,
    /// Die Uhren liegen zu weit auseinander.
    Clock,
    /// Der Code ist abgelaufen oder gehört nicht zu SwissEcho.
    Code,
    /// Das andere Gerät hat die Verbindung getrennt.
    Parted,
    /// Das andere Gerät spricht eine andere Fassung oder schickte Unsinn.
    Foreign,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Peer {
    id: EndpointId,
    name: String,
    places: Vec<String>,
    synced: i64,
}

/// Der eigene Schlüssel und die der anderen. Liegt nur auf diesem Gerät und in keiner Sicherung.
#[derive(Clone, Debug, Serialize, Deserialize)]
struct Identity {
    key: [u8; 32],
    /// Bleibt gleich, damit die zuletzt bekannte Adresse nach einem Neustart noch stimmt.
    #[serde(default)]
    port: u16,
    /// Auch über das Relay, also von unterwegs.
    #[serde(default = "yes")]
    anywhere: bool,
    #[serde(default)]
    peers: Vec<Peer>,
}

fn yes() -> bool {
    true
}

struct Invite {
    secret: String,
    until: Instant,
    link: String,
}

struct State {
    identity: Identity,
    endpoint: Option<Endpoint>,
    invite: Option<Invite>,
    busy: usize,
    trading: bool,
    trouble: Option<Trouble>,
    /// Das Netz kostet Daten und die App soll sparen.
    held: bool,
    /// Wann von selbst abgeglichen wird, und wann zuletzt.
    due: Instant,
    last: Option<Instant>,
}

struct Inner {
    state: Mutex<State>,
    file: PathBuf,
    writing: Mutex<()>,
    name: String,
    host: Arc<dyn Host>,
    relay: RelayMode,
    wake: Notify,
    /// Eine Leitung nach der andern, sonst riefen sich beide Seiten mehrfach an.
    turn: tokio::sync::Mutex<()>,
    binding: tokio::sync::Mutex<()>,
    /// Das gemeinsame Spielen, solange es läuft.
    duet: Mutex<Option<Arc<Duet>>>,
}

pub struct Service {
    inner: Arc<Inner>,
    runtime: Option<Runtime>,
}

fn random<const N: usize>() -> [u8; N] {
    // iroh bringt den Zufall des Systems mit; ein frischer Schlüssel sind 32 Bytes davon.
    let mut out = [0; N];
    out.copy_from_slice(&SecretKey::generate().to_bytes()[..N]);
    out
}

/// Schreibt neben das Ziel und tauscht dann aus; nur der eigene Nutzer darf lesen.
pub fn keep(path: &Path, what: &impl Serialize) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(folder) = path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    let part = path.with_extension("neu");
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&part)?;
    file.write_all(&serde_json::to_vec(what)?)?;
    file.sync_all()?;
    drop(file);
    std::fs::rename(part, path)
}

fn clean(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).take(NAME).collect::<String>().trim().to_owned()
}

/// Vergleicht, ohne über die Dauer zu verraten, wie viel stimmt.
fn equal(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |sum, (a, b)| sum | (a ^ b)) == 0
}

impl Service {
    /// `file`: wo Schlüssel und verbundene Geräte liegen. `name`: So heisst dieses Gerät beim anderen.
    pub fn start(file: PathBuf, name: &str, host: Arc<dyn Host>) -> Self {
        Self::with(file, name, host, RelayMode::Default)
    }

    /// Mit eigener Wahl der Relays, für Tests.
    pub fn with(file: PathBuf, name: &str, host: Arc<dyn Host>, relay: RelayMode) -> Self {
        let read = || serde_json::from_slice::<Identity>(&std::fs::read(&file).ok()?).ok();
        let identity = read().unwrap_or_else(|| Identity { key: random(), port: 0, anywhere: true, peers: Vec::new() });
        let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).thread_name("Abgleich").enable_all().build();
        let runtime = runtime.inspect_err(|e| tracing::error!("Abgleich: {e}")).ok();
        let state = State { identity, endpoint: None, invite: None, busy: 0, trading: false, trouble: None, held: false, due: Instant::now(), last: None };
        let inner = Arc::new(Inner {
            state: Mutex::new(state), file, writing: Mutex::default(), name: clean(name), host, relay, wake: Notify::new(), turn: Default::default(), binding: Default::default(), duet: Mutex::default(),
        });
        let service = Service { inner, runtime };
        service.spawn(|inner| inner.beat());
        service
    }

    fn spawn<F: Future<Output = ()> + Send + 'static>(&self, work: impl FnOnce(Arc<Inner>) -> F) {
        if let Some(runtime) = &self.runtime {
            runtime.spawn(work(self.inner.clone()));
        }
    }

    pub fn view(&self) -> View {
        self.inner.view()
    }

    /// Ob ein Gerät verbunden ist; ohne braucht die App kein Buch zu führen.
    pub fn paired(&self) -> bool {
        !self.inner.lock().identity.peers.is_empty()
    }

    /// Macht einen neuen QR-Code; er steht gleich danach in [`View::link`].
    pub fn invite(&self) {
        self.spawn(|inner| async move { inner.invite().await });
    }

    pub fn end_invite(&self) {
        self.inner.lock().invite = None;
        self.inner.tell();
        self.spawn(|inner| async move { inner.rest().await });
    }

    /// Verbindet sich mit dem Computer hinter diesem Link.
    pub fn join(&self, link: &str) {
        let link = Link::read(link);
        self.spawn(|inner| async move {
            let Some(link) = link else { return inner.fail(Trouble::Code) };
            inner.begin();
            let done = inner.join(link).await;
            inner.end(done.err());
        });
    }

    /// Spielt mit diesem Gerät zugleich. `leads`: Der Ton kommt von hier. Wie es ausging, erfährt [`Host::duet`].
    pub fn together(&self, id: &str, leads: bool) {
        let peer = self.inner.lock().identity.peers.iter().find(|p| p.id.to_string() == id).cloned();
        self.spawn(|inner| async move {
            let Some(peer) = peer else { return };
            if let Err(e) = inner.together(&peer, leads).await {
                tracing::info!("Gemeinsam spielen: {e}");
                inner.host.duet(News::Failed(peer.name));
            }
        });
    }

    /// Spielt wieder allein.
    pub fn apart(&self) {
        let duet = self.inner.duet.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(duet) = duet.as_ref() {
            duet.end();
        }
    }

    /// Sagt dem mitspielenden Gerät etwas.
    pub fn say(&self, what: duet::Said) {
        let duet = self.inner.duet.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(duet) = duet.as_ref() {
            duet.say(what);
        }
    }

    /// Kennt dieses Gerät nicht mehr. Was schon übertragen ist, bleibt.
    pub fn part(&self, id: &str) {
        self.inner.forget(id);
        self.spawn(|inner| async move { inner.rest().await });
    }

    /// Der Bestand hat sich geändert. `now`: nicht lange warten, etwa weil eine Folge angehalten wurde.
    pub fn touch(&self, now: bool) {
        let mut state = self.inner.lock();
        let calm = Instant::now() + if now { Duration::from_millis(500) } else { CALM };
        let next = if now { calm } else { state.last.map_or(calm, |last| calm.max(last + APART)) };
        state.due = state.due.min(next);
        drop(state);
        self.inner.wake.notify_one();
    }

    /// Sofort abgleichen, weil der Nutzer es will.
    pub fn sync(&self) {
        self.spawn(|inner| async move { inner.round(true).await });
    }

    /// Das Netz hat gewechselt. Mit `held` ruht alles, weil es Daten kostet und die App sparen soll.
    pub fn network(&self, held: bool) {
        let mut state = self.inner.lock();
        state.held = held;
        state.due = Instant::now();
        let endpoint = state.endpoint.clone();
        drop(state);
        self.spawn(|inner| async move {
            // Android sagt es nur der App, nicht dem Rust-Teil.
            if let Some(endpoint) = endpoint {
                endpoint.network_change().await;
            }
            inner.wake.notify_one();
        });
    }

    /// Ob auch über das Relay abgeglichen wird. Ohne geht es nur im gleichen WLAN.
    pub fn reach(&self, anywhere: bool) {
        self.inner.lock().identity.anywhere = anywhere;
        self.inner.store();
        self.inner.tell();
        self.spawn(|inner| async move {
            let _turn = inner.turn.lock().await;
            inner.leave().await;
            inner.lock().due = Instant::now();
            inner.wake.notify_one();
        });
    }

    /// Im WLAN hat sich ein Gerät mit diesem Kürzel gemeldet. Gehört es dazu, wird gleich abgeglichen.
    pub fn nearby(&self, name: &str, at: SocketAddr) {
        self.inner.nearby(name, at);
    }
}

fn beacon(id: EndpointId) -> String {
    id.to_string()[..16].to_owned()
}

impl Drop for Service {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            let endpoint = self.inner.lock().endpoint.take();
            // Dem anderen Gerät noch Bescheid geben, aber das Beenden nicht aufhalten.
            if let Some(endpoint) = endpoint {
                runtime.spawn(async move { endpoint.close().await });
            }
            runtime.shutdown_timeout(Duration::from_millis(500));
        }
    }
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn view(&self) -> View {
        let state = self.lock();
        let device = |p: &Peer| Device { id: p.id.to_string(), name: p.name.clone(), synced: p.synced };
        View {
            devices: state.identity.peers.iter().map(device).collect(),
            link: state.invite.as_ref().filter(|i| i.until > Instant::now()).map(|i| i.link.clone()),
            anywhere: state.identity.anywhere,
            beacon: state.endpoint.as_ref().map(|e| (beacon(e.id()), state.identity.port)),
            busy: state.busy > 0,
            trading: state.trading,
            trouble: state.trouble,
        }
    }

    fn tell(&self) {
        self.host.changed(self.view());
    }

    fn begin(&self) {
        let mut state = self.lock();
        state.busy += 1;
        state.trouble = None;
        drop(state);
        self.tell();
    }

    fn end(&self, trouble: Option<Trouble>) {
        let mut state = self.lock();
        state.busy -= 1;
        state.trouble = trouble;
        drop(state);
        self.tell();
    }

    fn fail(&self, trouble: Trouble) {
        self.lock().trouble = Some(trouble);
        self.tell();
    }

    fn store(&self) {
        // Einer nach dem andern, sonst schrieben zwei Fäden zugleich in dieselbe Datei.
        let _one = self.writing.lock().unwrap_or_else(|e| e.into_inner());
        let identity = self.lock().identity.clone();
        if let Err(e) = keep(&self.file, &identity) {
            tracing::error!("{}: {e}", self.file.display());
        }
    }

    fn forget(&self, id: &str) {
        self.lock().identity.peers.retain(|p| p.id.to_string() != id);
        self.store();
        self.tell();
    }

    /// Merkt sich, wo das Gerät zu finden ist; ein neues kommt dazu.
    fn know(&self, id: EndpointId, hello: &Hello, synced: Option<i64>) {
        let mut state = self.lock();
        let peers = &mut state.identity.peers;
        let at = peers.iter().position(|p| p.id == id).unwrap_or_else(|| {
            peers.push(Peer { id, name: String::new(), places: Vec::new(), synced: 0 });
            peers.len() - 1
        });
        let peer = &mut peers[at];
        peer.name = clean(&hello.name);
        if !hello.places.is_empty() {
            peer.places = hello.places.clone();
        }
        peer.synced = synced.unwrap_or(peer.synced);
        drop(state);
        self.store();
        self.tell();
    }

    fn knows(&self, id: EndpointId) -> bool {
        self.lock().identity.peers.iter().any(|p| p.id == id)
    }

    /// Nie getroffen, oder so lange nicht, dass Gelöschtes schon vergessen ist.
    fn stranger(&self, id: EndpointId) -> bool {
        let now = self.host.now();
        self.lock().identity.peers.iter().find(|p| p.id == id).is_none_or(|p| p.synced == 0 || now - p.synced > MEMORY)
    }

    /// Meldet sich im Netz, falls das nicht schon geschehen ist.
    async fn endpoint(self: &Arc<Self>) -> Result<Endpoint, Trouble> {
        let _one = self.binding.lock().await;
        if let Some(endpoint) = self.lock().endpoint.clone() {
            return Ok(endpoint);
        }
        let (key, port, relay) = {
            let state = self.lock();
            let relay = if state.identity.anywhere { self.relay.clone() } else { RelayMode::Disabled };
            (SecretKey::from_bytes(&state.identity.key), state.identity.port, relay)
        };
        // `Minimal`: ohne den Adressdienst von iroh. Beide Geräte kennen sich aus dem QR-Code.
        let builder = || Endpoint::builder(presets::Minimal).secret_key(key.clone()).alpns(vec![PROTOCOL.to_vec(), files::PROTOCOL.to_vec(), duet::PROTOCOL.to_vec()]).relay_mode(relay.clone());
        let usual = async {
            let six = BindOpts::default().set_is_required(false);
            let both = builder().bind_addr((Ipv4Addr::UNSPECIFIED, port)).ok()?.bind_addr_with_opts((Ipv6Addr::UNSPECIFIED, port), six).ok()?;
            both.bind().await.ok()
        };
        let endpoint = match usual.await {
            Some(endpoint) => endpoint,
            // Den gewohnten Anschluss benutzt gerade jemand anders.
            None => builder().bind().await.map_err(|e| {
                tracing::warn!("Abgleich: {e}");
                Trouble::Offline
            })?,
        };
        let port = endpoint.bound_sockets().iter().find(|at| at.is_ipv4()).map_or(port, SocketAddr::port);
        let mut state = self.lock();
        state.identity.port = port;
        state.endpoint = Some(endpoint.clone());
        drop(state);
        // Der Schlüssel muss bleiben, bevor ihn jemand kennt.
        self.store();
        self.tell();
        let (inner, door) = (Arc::downgrade(self), endpoint.clone());
        tokio::spawn(async move {
            while let Some(call) = door.accept().await {
                let Some(inner) = inner.upgrade() else { return };
                tokio::spawn(async move {
                    let Ok(Ok(line)) = timeout(FIND, async { call.await }).await else { return };
                    if line.alpn() == files::PROTOCOL {
                        if inner.knows(line.remote_id()) {
                            inner.trade(&line, false).await;
                            let _ = timeout(Duration::from_secs(5), line.closed()).await;
                        }
                        return;
                    }
                    if line.alpn() == duet::PROTOCOL {
                        let name = inner.lock().identity.peers.iter().find(|p| p.id == line.remote_id()).map(|p| p.name.clone());
                        // Wer nicht dazugehört, kommt nicht zu Wort.
                        if let Some(name) = name
                            && let Ok(leads) = duet::opened(&line).await
                        {
                            inner.play(line, name, leads, true).await;
                        }
                        return;
                    }
                    if let Err(e) = inner.answer(line).await {
                        tracing::info!("Abgleich angenommen und gescheitert: {e}");
                    }
                });
            }
        });
        Ok(endpoint)
    }

    /// Wartet kurz auf das Relay. Ohne Relay geht es im gleichen Netz trotzdem.
    async fn online(&self, endpoint: &Endpoint) -> bool {
        self.relay == RelayMode::Disabled || !self.lock().identity.anywhere || timeout(Duration::from_secs(8), endpoint.online()).await.is_ok()
    }

    /// Ohne verbundenes Gerät und ohne QR-Code verschwindet die App wieder aus dem Netz.
    async fn rest(&self) {
        let needed = {
            let state = self.lock();
            !state.held && !state.identity.peers.is_empty() || state.invite.as_ref().is_some_and(|i| i.until > Instant::now()) || state.busy > 0
        };
        if !needed {
            self.leave().await;
        }
    }

    async fn leave(&self) {
        // Erst wenn der Anschluss frei ist, darf ihn der nächste belegen.
        let _one = self.binding.lock().await;
        let endpoint = self.lock().endpoint.take();
        if let Some(endpoint) = endpoint {
            endpoint.close().await;
            self.tell();
        }
    }

    fn nearby(&self, name: &str, at: SocketAddr) {
        let mut state = self.lock();
        let Some(peer) = state.identity.peers.iter_mut().find(|p| beacon(p.id) == name) else { return };
        let place = at.to_string();
        peer.places.retain(|p| *p != place);
        peer.places.insert(0, place);
        state.due = Instant::now();
        drop(state);
        self.wake.notify_one();
    }

    async fn invite(self: Arc<Self>) {
        self.begin();
        let done = async {
            let endpoint = self.endpoint().await?;
            if !self.online(&endpoint).await {
                return Err(Trouble::Offline);
            }
            let secret: String = random::<16>().iter().map(|b| format!("{b:02x}")).collect();
            let link = Link { to: endpoint.addr(), secret: secret.clone() }.write();
            self.lock().invite = Some(Invite { secret, link, until: Instant::now() + INVITE });
            Ok(())
        };
        let done = done.await;
        self.end(done.err());
        // Danach ist der Code wertlos und verschwindet.
        sleep(INVITE + Duration::from_secs(1)).await;
        if self.lock().invite.take_if(|i| i.until <= Instant::now()).is_some() {
            self.tell();
            self.rest().await;
        }
    }

    fn hello(&self, endpoint: &Endpoint, first: bool, secret: Option<String>) -> Hello {
        Hello { name: self.name.clone(), places: link::places(&endpoint.addr()), first, shelves: block_in_place(|| self.host.shelves()), secret, choice: Some(block_in_place(|| self.host.choice())) }
    }

    async fn join(self: &Arc<Self>, link: Link) -> Result<(), Trouble> {
        let endpoint = self.endpoint().await?;
        if link.to.id == endpoint.id() {
            return Err(Trouble::Code);
        }
        self.online(&endpoint).await;
        let _turn = self.turn.lock().await;
        // Sagt der Computer beim Verbinden Nein, liegt es am Code.
        self.call(&endpoint, link.to, Some(link.secret)).await.map_err(|t| if t == Trouble::Parted { Trouble::Code } else { t })
    }

    /// Von selbst abgleichen, sobald es etwas gibt oder genug Zeit vergangen ist.
    fn beat(self: Arc<Self>) -> impl Future<Output = ()> {
        let weak = Arc::downgrade(&self);
        drop(self);
        async move {
            #[cfg(not(target_os = "android"))]
            let mut search = None;
            loop {
                let Some(inner) = weak.upgrade() else { return };
                let (due, idle) = {
                    let state = inner.lock();
                    (state.due, state.held || state.identity.peers.is_empty())
                };
                #[cfg(not(target_os = "android"))]
                if idle {
                    search = None;
                } else if search.is_none() {
                    search = search::Search::start(weak.clone());
                }
                if idle {
                    inner.rest().await;
                    inner.wake.notified().await;
                } else if due > Instant::now() {
                    tokio::select! { () = tokio::time::sleep_until(due) => {}, () = inner.wake.notified() => {} }
                } else {
                    inner.round(false).await;
                }
            }
        }
    }

    /// Einmal zu jedem verbundenen Gerät. Nur wer danach gefragt hat, erfährt, dass keines da war.
    async fn round(self: &Arc<Self>, asked: bool) {
        let _turn = self.turn.lock().await;
        let peers = {
            let mut state = self.lock();
            state.last = Some(Instant::now());
            state.due = Instant::now() + AGAIN;
            if state.held && !asked { Vec::new() } else { state.identity.peers.clone() }
        };
        if peers.is_empty() {
            return;
        }
        self.begin();
        let mut trouble = None;
        match self.endpoint().await {
            Err(e) => trouble = Some(e),
            Ok(endpoint) => {
                let online = self.online(&endpoint).await;
                for peer in peers {
                    match self.call(&endpoint, link::address(peer.id, &peer.places), None).await {
                        // Läuft für sich weiter, damit der übrige Abgleich nicht darauf wartet.
                        Ok(()) if block_in_place(|| self.host.choice()).files && !self.lock().trading => {
                            let (inner, endpoint, to) = (self.clone(), endpoint.clone(), link::address(peer.id, &peer.places));
                            tokio::spawn(async move {
                                if let Ok(Ok(line)) = timeout(FIND, endpoint.connect(to, files::PROTOCOL)).await {
                                    inner.trade(&line, true).await;
                                    line.close(0_u32.into(), b"");
                                }
                            });
                        }
                        Ok(()) => {}
                        Err(Trouble::Away) if !online => trouble = Some(Trouble::Offline),
                        Err(Trouble::Parted) => {
                            self.forget(&peer.id.to_string());
                            trouble = Some(Trouble::Parted);
                        }
                        Err(e) => trouble = Some(e),
                    }
                }
            }
        }
        // Von selbst Versuchtes stört niemanden, solange nur das andere Gerät gerade nicht läuft.
        self.end(trouble.filter(|t| asked || !matches!(t, Trouble::Away | Trouble::Offline)));
    }

    async fn call(&self, endpoint: &Endpoint, to: EndpointAddr, secret: Option<String>) -> Result<(), Trouble> {
        let id = to.id;
        let line = match timeout(FIND, endpoint.connect(to, PROTOCOL)).await {
            Ok(Ok(line)) => line,
            Ok(Err(e)) => {
                tracing::info!("Abgleich: {e}");
                return Err(Trouble::Away);
            }
            Err(_) => return Err(Trouble::Away),
        };
        let first = self.stranger(id);
        let talk = async {
            let (mut tx, mut rx) = line.open_bi().await?;
            send(&mut tx, &self.hello(endpoint, first, secret)).await?;
            let Answer { hello, entries } = receive(&mut rx, WHOLE).await?;
            let first = self.agree(&hello) || first || hello.first;
            // Zuerst ausrechnen, was fehlt; nach dem Zusammenlegen sähe man den Unterschied nicht mehr.
            let mine = block_in_place(|| self.host.differing(hello.shelves.clone()));
            send(&mut tx, &mine).await?;
            self.know(id, &hello, None);
            let here = block_in_place(|| self.host.merge(entries, first));
            let there: Verdict = receive(&mut rx, GREETING).await?;
            Ok::<_, Failure>((hello, here, there))
        };
        let done = talk.await;
        let reason = line.close_reason();
        line.close(0_u32.into(), b"");
        match done {
            Ok((hello, Ok(()), Verdict::Done)) => {
                self.know(id, &hello, Some(self.host.now()));
                Ok(())
            }
            Ok((_, Err(Refusal::Clock), _) | (_, _, Verdict::Clock)) => Err(Trouble::Clock),
            Ok(_) => Err(Trouble::Foreign),
            Err(e) => {
                tracing::info!("Abgleich: {e}");
                let parted = matches!(reason, Some(ConnectionError::ApplicationClosed(close)) if close.error_code == UNKNOWN.into());
                Err(if parted { Trouble::Parted } else { Trouble::Away })
            }
        }
    }

    /// Eine App vor 1.2 kennt keine Wahl; dann gilt die eigene.
    fn agree(&self, hello: &Hello) -> bool {
        hello.choice.is_some_and(|theirs| block_in_place(|| self.host.agree(theirs)))
    }

    /// Tauscht Dateien, falls gewünscht. Immer nur einmal zugleich.
    async fn trade(&self, line: &Connection, caller: bool) {
        if !block_in_place(|| self.host.choice()).files || std::mem::replace(&mut self.lock().trading, true) {
            return;
        }
        self.tell();
        let go = || !self.lock().held;
        let part = self.file.with_extension("teil");
        if files::direct(line).await && let Err(e) = files::trade(line, &self.host, &part, caller, go).await {
            tracing::info!("Dateien: {e}");
        }
        self.lock().trading = false;
        self.tell();
    }

    async fn together(self: &Arc<Self>, peer: &Peer, leads: bool) -> Result<(), Failure> {
        if self.lock().held {
            return Err("das Netz kostet Daten".into());
        }
        let endpoint = self.endpoint().await.map_err(|t| format!("{t:?}"))?;
        self.online(&endpoint).await;
        let line = timeout(FIND, endpoint.connect(link::address(peer.id, &peer.places), duet::PROTOCOL)).await??;
        if !files::direct(&line).await {
            return Err("nur über Umwege erreichbar".into());
        }
        duet::open(&line, leads).await?;
        self.play(line, peer.name.clone(), leads, false).await;
        Ok(())
    }

    /// Spielt gemeinsam, bis eine Seite aufhört.
    async fn play(&self, line: Connection, name: String, leads: bool, invited: bool) {
        let (duet, ends) = Duet::new(line.clone(), name, leads, invited);
        let slot = || self.duet.lock().unwrap_or_else(|e| e.into_inner());
        // Mehr als zu zweit geht nicht: Das neue löst das alte ab.
        let old = slot().replace(duet.clone());
        if let Some(old) = old {
            old.end();
        }
        self.host.duet(News::Begun(duet.clone()));
        if let Err(e) = duet::talk(&duet, ends, |said| self.host.duet(News::Said(said)), || !self.lock().held).await {
            tracing::info!("Gemeinsam spielen: {e}");
        }
        line.close(0_u32.into(), b"");
        // Wurde es abgelöst, läuft schon das nächste.
        if slot().take_if(|now| Arc::ptr_eq(now, &duet)).is_some() {
            self.host.duet(News::Ended(duet.name.clone()));
        }
    }

    async fn answer(self: Arc<Self>, line: Connection) -> Result<(), Failure> {
        let id = line.remote_id();
        // Wer weder bekannt ist noch einen gültigen Code haben kann, kommt nicht zu Wort.
        let invited = self.lock().invite.as_ref().is_some_and(|i| i.until > Instant::now());
        if !self.knows(id) && !invited {
            line.close(UNKNOWN.into(), b"");
            return Err("unbekannt".into());
        }
        let (mut tx, mut rx) = timeout(FIND, line.accept_bi()).await??;
        let theirs: Hello = receive(&mut rx, GREETING).await?;
        let first = self.stranger(id) || theirs.first;
        if !self.knows(id) {
            // Er gilt nur einmal.
            let right = |i: &mut Invite| i.until > Instant::now() && theirs.secret.as_ref().is_some_and(|s| equal(s, &i.secret));
            if self.lock().invite.take_if(right).is_none() {
                line.close(UNKNOWN.into(), b"");
                return Err("falscher Code".into());
            }
        }
        self.know(id, &theirs, None);
        let first = self.agree(&theirs) || first;
        let Some(endpoint) = self.lock().endpoint.clone() else { return Ok(()) };
        let answer = Answer { hello: self.hello(&endpoint, first, None), entries: block_in_place(|| self.host.differing(theirs.shelves.clone())) };
        send(&mut tx, &answer).await?;
        let entries: Entries = receive(&mut rx, WHOLE).await?;
        let news = !entries.is_empty();
        let verdict = match block_in_place(|| self.host.merge(entries, first)) {
            Ok(()) => Verdict::Done,
            Err(Refusal::Clock) => Verdict::Clock,
            Err(Refusal::Broken) => Verdict::Broken,
        };
        send(&mut tx, &verdict).await?;
        tx.finish()?;
        if verdict == Verdict::Done {
            self.know(id, &theirs, Some(self.host.now()));
            let mut state = self.lock();
            state.last = Some(Instant::now());
            // Neues geht gleich weiter an die übrigen Geräte.
            if news && state.identity.peers.len() > 1 {
                state.due = Instant::now();
                self.wake.notify_one();
            }
        }
        // Erst wenn der Anrufer auflegt, ist die Antwort sicher angekommen.
        let _ = timeout(Duration::from_secs(5), line.closed()).await;
        Ok(())
    }
}

/// Damit legt ein Gerät auf, das den Anrufer nicht (mehr) kennt.
const UNKNOWN: u32 = 1;
