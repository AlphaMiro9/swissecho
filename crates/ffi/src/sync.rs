//! Abgleich mit dem Computer. Das Buch führt Rust; Kotlin reicht nur den Bestand herein und übernimmt den neuen.
use std::path::{Path, PathBuf};
use std::sync::mpsc::{sync_channel, SyncSender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use swissecho_core::sync::{Entries, Ledger, Refusal, Shared};
use swissecho_sync::{self as sync, Service};

/// Länger wartet der Abgleich nicht auf den Hauptthread.
const PATIENCE: Duration = Duration::from_secs(10);

#[derive(uniffi::Record)]
pub struct SyncDevice {
    pub id: String,
    pub name: String,
    /// Wann der Abgleich zuletzt gelang; 0 heisst noch nie.
    pub synced: i64,
}

#[derive(uniffi::Enum)]
pub enum SyncTrouble {
    Offline,
    Away,
    Clock,
    Code,
    Parted,
    Foreign,
}

/// Womit sich das Handy im WLAN ankündigt.
#[derive(uniffi::Record)]
pub struct SyncBeacon {
    pub name: String,
    pub port: u16,
}

#[derive(uniffi::Record)]
pub struct SyncView {
    pub devices: Vec<SyncDevice>,
    /// Ob auch über das Relay abgeglichen wird.
    pub anywhere: bool,
    pub beacon: Option<SyncBeacon>,
    pub busy: bool,
    pub trouble: Option<SyncTrouble>,
}

impl From<sync::View> for SyncView {
    fn from(view: sync::View) -> Self {
        let trouble = view.trouble.map(|trouble| match trouble {
            sync::Trouble::Offline => SyncTrouble::Offline,
            sync::Trouble::Away => SyncTrouble::Away,
            sync::Trouble::Clock => SyncTrouble::Clock,
            sync::Trouble::Code => SyncTrouble::Code,
            sync::Trouble::Parted => SyncTrouble::Parted,
            sync::Trouble::Foreign => SyncTrouble::Foreign,
        });
        SyncView {
            devices: view.devices.into_iter().map(|d| SyncDevice { id: d.id, name: d.name, synced: d.synced }).collect(),
            anywhere: view.anywhere,
            beacon: view.beacon.map(|(name, port)| SyncBeacon { name, port }),
            busy: view.busy,
            trouble,
        }
    }
}

#[uniffi::export(with_foreign)]
pub trait SyncHost: Send + Sync {
    /// Führt den Auftrag bald auf dem Hauptthread aus. Nur dort ändert sich der Bestand; so überholen sich zwei Änderungen nie.
    fn post(&self, job: Arc<SyncJob>);
    fn changed(&self, view: SyncView);
}

enum Ask {
    Shelves(SyncSender<Vec<u64>>),
    Differing(Vec<u64>, SyncSender<Entries>),
    Merge(Entries, bool, SyncSender<Result<(), Refusal>>),
}

/// Eine Frage des Abgleichs an den Bestand.
#[derive(uniffi::Object)]
pub struct SyncJob {
    ask: Mutex<Option<Ask>>,
    book: Arc<Book>,
}

#[uniffi::export]
impl SyncJob {
    /// `stock`: der Bestand als JSON. Zurück kommt der neue, falls sich etwas geändert hat.
    pub fn run(&self, stock: String) -> Option<String> {
        let ask = self.ask.lock().unwrap_or_else(PoisonError::into_inner).take()?;
        let shared: Shared = serde_json::from_str(&stock).inspect_err(|e| eprintln!("Abgleich: {e}")).ok()?;
        self.book.with(|ledger| {
            ledger.note(&shared, now());
            // Hört niemand mehr zu, ist der Abgleich schon vorbei.
            match ask {
                Ask::Shelves(to) => drop(to.try_send(ledger.shelves())),
                Ask::Differing(theirs, to) => drop(to.try_send(ledger.differing(&theirs))),
                Ask::Merge(theirs, first, to) => {
                    let done = ledger.merge(theirs, first, now());
                    let _ = to.try_send(done);
                    let merged = ledger.shared();
                    if done.is_ok() && merged != shared {
                        return serde_json::to_string(&merged).ok();
                    }
                }
            }
            None
        })
    }
}

/// Wer was wann geändert hat, mit seiner Datei.
struct Book {
    ledger: Mutex<Ledger>,
    file: PathBuf,
}

impl Book {
    fn open(file: PathBuf) -> Self {
        let known = std::fs::read(&file).ok().and_then(|text| serde_json::from_slice(&text).ok());
        // Die Zahl entscheidet, wenn zwei Geräte im selben Augenblick dasselbe ändern.
        let random = std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), now());
        Book { ledger: Mutex::new(known.unwrap_or_else(|| Ledger::new(random as u32))), file }
    }

    /// Schreibt danach auf, was sich geändert hat.
    fn with<T>(&self, work: impl FnOnce(&mut Ledger) -> T) -> T {
        let mut ledger = self.ledger.lock().unwrap_or_else(PoisonError::into_inner);
        let before = ledger.clone();
        let done = work(&mut ledger);
        if *ledger != before {
            if let Err(e) = sync::keep(&self.file, &*ledger) {
                eprintln!("{}: {e}", self.file.display());
            }
        }
        done
    }
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis() as i64)
}

struct Bridge {
    host: Arc<dyn SyncHost>,
    book: Arc<Book>,
}

impl Bridge {
    fn ask<T>(&self, question: impl FnOnce(SyncSender<T>) -> Ask) -> Option<T> {
        let (send, answer) = sync_channel(1);
        self.host.post(Arc::new(SyncJob { ask: Mutex::new(Some(question(send))), book: self.book.clone() }));
        answer.recv_timeout(PATIENCE).ok()
    }
}

impl sync::Host for Bridge {
    fn now(&self) -> i64 {
        now()
    }

    // Ohne Antwort geht die App gerade zu. Leer ist dann harmlos: Das andere Gerät schickt höchstens zu viel.
    fn shelves(&self) -> Vec<u64> {
        self.ask(Ask::Shelves).unwrap_or_default()
    }

    fn differing(&self, theirs: Vec<u64>) -> Entries {
        self.ask(|send| Ask::Differing(theirs, send)).unwrap_or_default()
    }

    fn merge(&self, theirs: Entries, first: bool) -> Result<(), Refusal> {
        self.ask(|send| Ask::Merge(theirs, first, send)).unwrap_or(Err(Refusal::Broken))
    }

    fn changed(&self, view: sync::View) {
        self.host.changed(view.into());
    }
}

/// Der Abgleich. Er läuft, bis Kotlin ihn mit `destroy` beendet.
#[derive(uniffi::Object)]
pub struct SyncService {
    service: Service,
    book: Arc<Book>,
}

#[uniffi::export]
impl SyncService {
    /// `folder` darf in keiner Sicherung landen: Darin liegt der Schlüssel dieses Geräts.
    #[uniffi::constructor]
    pub fn new(folder: String, name: String, host: Arc<dyn SyncHost>) -> Self {
        let folder = Path::new(&folder);
        let book = Arc::new(Book::open(folder.join("abgleich.json")));
        let bridge = Bridge { host, book: book.clone() };
        SyncService { service: Service::start(folder.join("geraete.json"), &name, Arc::new(bridge)), book }
    }

    pub fn view(&self) -> SyncView {
        self.service.view().into()
    }

    /// Verbindet sich mit dem Computer hinter dem Link aus dem QR-Code.
    pub fn join(&self, link: String) {
        self.service.join(&link);
    }

    pub fn part(&self, id: String) {
        self.service.part(&id);
    }

    pub fn sync(&self) {
        self.service.sync();
    }

    pub fn reach(&self, anywhere: bool) {
        self.service.reach(anywhere);
    }

    /// Das Netz hat gewechselt; mit `held` kostet es Daten und der Abgleich ruht.
    pub fn network(&self, held: bool) {
        self.service.network(held);
    }

    /// Der Bestand hat sich vielleicht geändert. Mit `quick` geht es gleich hinaus.
    pub fn note(&self, stock: String, quick: bool) {
        let Ok(shared) = serde_json::from_str(&stock) else { return };
        if self.book.with(|ledger| ledger.note(&shared, now())) {
            self.service.touch(quick);
        }
    }
}

/// Gibt Rust Zugang zu den Namensservern des Handys. Ohne ihn fragte iroh fremde.
#[cfg(target_os = "android")]
#[no_mangle]
pub extern "system" fn Java_ch_swissecho_Native_install(env: *mut jni_sys::JNIEnv, _: jni_sys::jclass, context: jni_sys::jobject) {
    let mut vm = std::ptr::null_mut();
    // SAFETY: Java ruft uns mit gültigem `env` und `context`; die globale Referenz bleibt bis zum Ende der App.
    unsafe {
        let context = ((**env).v1_2.NewGlobalRef)(env, context);
        if ((**env).v1_2.GetJavaVM)(env, &mut vm) == jni_sys::JNI_OK {
            sync::install_android_jni_context(vm.cast(), context.cast());
        }
    }
}
