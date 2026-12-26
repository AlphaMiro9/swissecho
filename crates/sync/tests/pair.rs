//! Zwei Geräte auf diesem Rechner, ohne Relay und ohne Internet.
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use iroh::RelayMode;
use swissecho_core::Library;
use swissecho_core::sync::{Entries, Ledger, Refusal};
use swissecho_sync::{Host, Service, Trouble, View};

const NOW: i64 = 1_800_000_000_000;

struct App {
    book: Mutex<(Ledger, Library)>,
    skew: i64,
    view: Mutex<View>,
}

impl App {
    fn noted<T>(&self, then: impl FnOnce(&mut Ledger, &mut Library) -> T) -> T {
        let mut book = self.book.lock().unwrap();
        let (ledger, library) = &mut *book;
        ledger.note(&library.shared(), self.now());
        then(ledger, library)
    }
}

impl Host for App {
    fn now(&self) -> i64 {
        // Eine gemeinsame Uhr, die läuft.
        static START: std::sync::OnceLock<Instant> = std::sync::OnceLock::new();
        NOW + self.skew + START.get_or_init(Instant::now).elapsed().as_millis() as i64
    }
    fn shelves(&self) -> Vec<u64> {
        self.noted(|ledger, _| ledger.shelves())
    }
    fn differing(&self, theirs: Vec<u64>) -> Entries {
        self.noted(|ledger, _| ledger.differing(&theirs))
    }
    fn merge(&self, theirs: Entries, first: bool) -> Result<(), Refusal> {
        self.noted(|ledger, library| {
            ledger.merge(theirs, first, self.now())?;
            library.share(ledger.shared(), |_| None);
            Ok(())
        })
    }
    fn changed(&self, view: View) {
        *self.view.lock().unwrap() = view;
    }
}

struct Device {
    app: Arc<App>,
    service: Service,
    file: PathBuf,
}

fn start(file: PathBuf, app: Arc<App>) -> Device {
    meet(file, app, RelayMode::Disabled)
}

fn meet(file: PathBuf, app: Arc<App>, relay: RelayMode) -> Device {
    Device { service: Service::with(file.clone(), "Gerät", app.clone(), relay), app, file }
}

fn device(id: u32, skew: i64) -> Device {
    static COUNT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let number = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file = std::env::temp_dir().join(format!("swissecho-abgleich-{}-{number}.json", std::process::id()));
    let _ = std::fs::remove_file(&file);
    start(file, Arc::new(App { book: Mutex::new((Ledger::new(id), Library::default())), skew, view: Mutex::default() }))
}

impl Device {
    fn wait<T>(&self, what: &str, test: impl Fn(&View) -> Option<T>) -> T {
        let start = Instant::now();
        loop {
            if let Some(found) = test(&self.service.view()) {
                return found;
            }
            assert!(start.elapsed() < Duration::from_secs(25), "{what}: {:?}", self.service.view());
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    fn until(&self, what: &str, test: impl Fn(&Library) -> bool) {
        self.wait(what, |_| test(&self.app.book.lock().unwrap().1).then_some(()));
    }
    fn like(&self, id: &str) {
        self.app.book.lock().unwrap().1.toggle_favorite(id);
    }
    fn link(&self) -> String {
        self.service.invite();
        self.wait("Link", |view| view.link.clone())
    }
    /// Was auf der Platte liegt, sobald der gelungene Abgleich dort vermerkt ist.
    fn kept(&self) -> serde_json::Value {
        self.wait("Datei", |_| {
            let kept: serde_json::Value = serde_json::from_slice(&std::fs::read(&self.file).unwrap()).unwrap();
            (kept["peers"][0]["synced"].as_i64() > Some(0)).then_some(kept)
        })
    }
    fn trouble(&self) -> Trouble {
        self.wait("Meldung", |view| view.trouble)
    }
}

impl Drop for Device {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.file);
    }
}

fn pair() -> (Device, Device) {
    let (pc, phone) = (device(1, 0), device(2, 0));
    pc.like("vom Computer");
    phone.like("vom Handy");
    phone.service.join(&pc.link());
    for device in [&pc, &phone] {
        device.wait("verbunden", |view| view.devices.first().filter(|d| d.synced > 0 && d.name == "Gerät").map(|_| ()));
        device.until("beide Favoriten", |l| l.is_favorite("vom Computer") && l.is_favorite("vom Handy"));
    }
    (pc, phone)
}

#[test]
fn two_devices_meet_and_stay_in_step() {
    let (pc, phone) = pair();
    assert_eq!(None, pc.service.view().link);
    // Von beiden Seiten, ohne dass jemand etwas drückt.
    phone.like("neu");
    phone.service.touch(true);
    pc.until("vom Handy", |l| l.is_favorite("neu"));
    pc.like("vom Handy");
    pc.service.touch(true);
    phone.until("am Computer entfernt", |l| !l.is_favorite("vom Handy") && l.is_favorite("neu"));
    let books = [&pc, &phone].map(|d| d.app.book.lock().unwrap().1.shared());
    assert_eq!(books[0], books[1]);
}

#[test]
fn offline_changes_meet_after_a_restart() {
    let (pc, phone) = pair();
    let (file, app) = (phone.file.clone(), phone.app.clone());
    let kept = phone.kept().to_string();
    // Das Handy ist aus; beide ändern Verschiedenes.
    drop(phone);
    pc.like("unterwegs A");
    pc.like("vom Computer");
    app.book.lock().unwrap().1.toggle_favorite("unterwegs B");
    pc.service.sync();
    assert_eq!(Trouble::Away, pc.trouble());
    std::fs::write(&file, kept).unwrap();
    let phone = start(file, app);
    for device in [&pc, &phone] {
        device.until("alles da", |l| l.is_favorite("unterwegs A") && l.is_favorite("unterwegs B") && !l.is_favorite("vom Computer"));
    }
}

#[test]
fn a_code_works_once_and_only_the_right_one() {
    let (pc, phone, thief) = (device(1, 0), device(2, 0), device(3, 0));
    let link = pc.link();
    // Gleiches Gerät, falsche Zahl.
    let mut parts: Vec<&str> = link.split('/').collect();
    parts[5] = "00000000000000000000000000000000";
    thief.service.join(&parts.join("/"));
    assert_eq!(Trouble::Code, thief.trouble());
    phone.service.join(&link);
    phone.wait("verbunden", |view| (!view.busy && !view.devices.is_empty()).then_some(()));
    thief.service.join(&link);
    thief.wait("abgewiesen", |view| (!view.busy && view.trouble == Some(Trouble::Code)).then_some(()));
    assert!(thief.service.view().devices.is_empty());
    assert_eq!(1, pc.service.view().devices.len());
    for nonsense in ["", "https://example.org"] {
        thief.service.join(nonsense);
        assert_eq!(Trouble::Code, thief.trouble());
    }
}

#[test]
fn parting_ends_it_for_both() {
    let (pc, phone) = pair();
    let id = pc.service.view().devices[0].id.clone();
    pc.service.part(&id);
    assert!(pc.service.view().devices.is_empty());
    // Der Computer meldet sich ab; mit einem offenen Code hört er wieder zu und kennt das Handy nicht mehr.
    pc.link();
    phone.like("geheim");
    phone.service.sync();
    phone.wait("getrennt", |view| (view.trouble == Some(Trouble::Parted) && view.devices.is_empty()).then_some(()));
    assert!(!pc.app.book.lock().unwrap().1.is_favorite("geheim"));
}

#[test]
fn wrong_clocks_are_named() {
    let (pc, phone) = (device(1, 0), device(2, 30 * 24 * 3_600_000));
    pc.like("a");
    phone.like("b");
    phone.service.join(&pc.link());
    assert_eq!(Trouble::Clock, phone.trouble());
    assert!(!pc.app.book.lock().unwrap().1.is_favorite("b"));
}

#[test]
fn nothing_happens_while_data_costs() {
    let (pc, phone) = pair();
    phone.service.network(true);
    phone.like("später");
    phone.service.touch(true);
    std::thread::sleep(Duration::from_secs(2));
    assert!(!pc.app.book.lock().unwrap().1.is_favorite("später"));
    phone.service.network(false);
    pc.until("nachgeholt", |l| l.is_favorite("später"));
}

#[test]
fn a_new_address_is_found_in_the_same_network() {
    let (pc, phone) = pair();
    let (file, app) = (phone.file.clone(), phone.app.clone());
    let mut kept = phone.kept();
    drop(phone);
    // Anderer Anschluss, und das Handy weiss nicht mehr, wo der Computer ist: Nur die Suche im WLAN hilft.
    kept["port"] = 0.into();
    kept["peers"][0]["places"] = serde_json::json!([]);
    std::fs::write(&file, kept.to_string()).unwrap();
    pc.like("neu");
    let phone = start(file, app);
    phone.service.sync();
    let (name, port) = phone.wait("Ankündigung", |view| view.beacon.clone());
    assert!(!name.contains("Gerät"));
    pc.service.nearby("0000000000000000", ([127, 0, 0, 1], 9).into());
    pc.service.nearby(&name, ([127, 0, 0, 1], port).into());
    phone.until("gefunden", |l| l.is_favorite("neu"));
}

#[test]
fn the_key_survives_many_writers() {
    let (pc, phone) = pair();
    let key = phone.kept()["key"].clone();
    std::thread::scope(|scope| {
        for _ in 0..8 {
            scope.spawn(|| (0..40).for_each(|i| phone.service.reach(i % 2 == 0)));
        }
        for _ in 0..200 {
            // Jederzeit lesbar, auch mitten im Schreiben.
            assert_eq!(key, phone.kept()["key"]);
        }
    });
    drop(pc);
}

/// Braucht Internet: verbindet zwei Geräte, die voneinander nur das Relay kennen.
#[test]
#[ignore = "braucht Internet"]
fn the_relay_is_enough() {
    let [pc, phone] = [1, 2].map(|id| {
        let Device { app, file, .. } = &device(id, 0);
        meet(file.with_extension("relay"), app.clone(), RelayMode::Default)
    });
    pc.like("vom Computer");
    let link: Vec<String> = pc.link().split('/').filter(|part| !part.contains(':') || part.starts_with("swissecho")).map(str::to_owned).collect();
    assert!(link.last().unwrap().starts_with('~'), "{link:?}");
    phone.service.join(&link.join("/"));
    phone.until("über das Relay", |l| l.is_favorite("vom Computer"));
}

/// Mit der echten App: Der Test druckt den Link und wartet, bis das Handy verbunden ist.
/// `adb shell am start -a android.intent.action.VIEW -d <Link>`, dann dort «Verbinden». Danach am Handy
/// SRF 2 Kultur zu den Favoriten nehmen.
#[test]
#[ignore = "braucht ein Handy"]
fn real_phone() {
    let real = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
    let pc = device(1, 0);
    let skew = real - pc.app.now();
    let app = Arc::new(App { book: Mutex::new((Ledger::new(1), Library::default())), skew, view: Mutex::default() });
    let pc = start(pc.file.with_extension("handy"), app);
    let catalog = include_str!("../../../android/app/src/main/assets/catalog.json");
    let catalog = swissecho_core::Catalog::from_json(catalog).unwrap();
    let id = |name: &str| catalog.stations.iter().find(|s| s.name == name).unwrap().id.clone();
    let (mine, theirs) = (id("Radio Swiss Jazz"), id("Radio SRF 2 Kultur"));
    pc.like(&mine);
    println!("LINK {}", pc.link());
    let patient = |what: &str, test: &dyn Fn() -> bool| {
        let start = Instant::now();
        while !test() {
            assert!(start.elapsed() < Duration::from_secs(300), "{what}: {:?}", pc.service.view());
            std::thread::sleep(Duration::from_millis(100));
        }
        println!("{what}: {:.1} s", start.elapsed().as_secs_f32());
    };
    patient("verbunden", &|| pc.service.view().devices.iter().any(|d| d.synced > 0));
    println!("{:?}", pc.app.book.lock().unwrap().1.shared().groups);
    patient("Favorit vom Handy", &|| pc.app.book.lock().unwrap().1.is_favorite(&theirs));
    pc.like(&theirs);
    pc.service.touch(true);
    println!("Favorit wieder entfernt");
    std::thread::sleep(Duration::from_secs(20));
    println!("{:?}", pc.service.view());
}
