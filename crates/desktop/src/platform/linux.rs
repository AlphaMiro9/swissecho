use std::collections::HashMap;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::LazyLock;
use std::time::Duration;

use cosmic::app::Settings;
use cosmic::dialog::file_chooser::FileFilter;
use cosmic::iced::Subscription;
use cosmic::iced::window::raw_window_handle::RawDisplayHandle;
use cosmic::{Application, Theme};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;
use zbus::blocking::connection::Builder;
use zbus::blocking::{Connection, Proxy};
use zbus::interface;
use zbus::zvariant::{ObjectPath, OwnedFd, OwnedValue, Value};

use crate::presence::{Face, Now, Press, menu, symbol};

/// Hier liegt die App, wenn sie als `.deb` eingerichtet ist.
const PROGRAM: &str = "/usr/bin/swissecho";
/// Antwortet ein Dienst nicht, geht es ohne ihn weiter.
const PATIENCE: Duration = Duration::from_secs(2);

/// Ein zweiter Start holt das laufende Fenster nach vorn.
pub fn run<A: Application<Flags = Start>>(settings: Settings) -> cosmic::iced::Result {
    cosmic::app::run_single_instance::<A>(settings, Start)
}

/// Unter diesem Namen kennt die Oberfläche das Fenster.
pub fn mark(settings: &mut cosmic::iced::window::Settings) {
    settings.platform_specific.application_id = crate::APP_ID.into();
}

/// Die Verbindung des Fensters zu Wayland; unter X11 gibt es sie nicht.
pub fn display(window: &dyn cosmic::iced::window::Window) -> Option<usize> {
    match window.display_handle().ok()?.as_raw() {
        RawDisplayHandle::Wayland(handle) => Some(handle.display.as_ptr() as usize),
        _ => None,
    }
}

/// COSMIC und das Portal der anderen Oberflächen meldet libcosmic selbst.
pub fn themes() -> Subscription<Theme> {
    Subscription::none()
}

/// Der Start braucht keine Angaben; libcosmic will dafür aber einen eigenen Typ.
#[derive(Clone, Debug, Default)]
pub struct Start;

impl cosmic::app::CosmicFlags for Start {
    type SubCommand = String;
    type Args = Vec<String>;
}

/// Daten und Zwischenspeicher liegen getrennt, wie es unter Linux üblich ist.
pub fn folders() -> Option<(PathBuf, PathBuf)> {
    Some((dirs::data_dir()?.join("swissecho"), dirs::cache_dir()?.join("swissecho")))
}

pub fn json() -> FileFilter {
    FileFilter::new("SwissEcho").glob("*.json")
}

/// Womit die App sich selbst erneuern kann. Ein Flatpak darf das nicht, und was jemand selbst gebaut hat, bleibt in Ruhe.
pub fn parcel() -> Option<&'static str> {
    let own = std::env::current_exe().is_ok_and(|path| path == Path::new(PROGRAM));
    (cfg!(target_arch = "x86_64") && own && Path::new("/var/lib/dpkg/info/swissecho.list").exists()).then_some("_amd64.deb")
}

/// Richtet das geladene Paket ein; das Passwort fragt das System. `false` heisst: Der Nutzer wollte doch nicht.
pub fn install(package: &Path) -> Result<bool, String> {
    let done = Command::new("pkexec").args(["apt-get", "install", "-y"]).arg(package).stdin(Stdio::null()).status().map_err(|e| e.to_string())?;
    match done.code() {
        Some(0) => Ok(true),
        // So meldet pkexec ein geschlossenes Fenster; 127 heisst falsches Passwort oder kein Recht.
        Some(126) => Ok(false),
        _ => Err(format!("apt-get: {done}")),
    }
}

/// Startet die neue Version, sobald diese hier beendet ist; vorher holte der neue Start nur das alte Fenster nach vorn.
pub fn restart() -> std::io::Result<()> {
    let wait = "while kill -0 \"$0\" 2>/dev/null; do sleep 0.1; done; exec \"$1\"";
    Command::new("sh").args(["-c", wait, &std::process::id().to_string(), PROGRAM]).stdin(Stdio::null()).process_group(0).spawn().map(drop)
}

/// Ob das Netz Daten kostet; ohne NetworkManager gilt nein.
pub fn metered() -> bool {
    static BUS: LazyLock<Option<Connection>> = LazyLock::new(|| Builder::system().ok()?.method_timeout(PATIENCE).build().ok());
    let name = "org.freedesktop.NetworkManager";
    let ask = || Proxy::new(BUS.as_ref()?, name, "/org/freedesktop/NetworkManager", name).ok()?.get_property::<u32>("Metered").ok();
    // 1 heisst ja, 3 vermutlich ja.
    matches!(ask(), Some(1 | 3))
}

/// Ob das System wenig Bewegung wünscht.
pub fn calm() -> bool {
    static BUS: LazyLock<Option<Connection>> = LazyLock::new(|| Builder::session().ok()?.method_timeout(PATIENCE).build().ok());
    let read = |space: &str, key: &str| -> Option<OwnedValue> {
        let portal = Proxy::new(BUS.as_ref()?, "org.freedesktop.portal.Desktop", "/org/freedesktop/portal/desktop", "org.freedesktop.portal.Settings").ok()?;
        portal.call("ReadOne", &(space, key)).ok()
    };
    let wish = read("org.freedesktop.appearance", "reduced-motion").and_then(|v| u32::try_from(v).ok());
    let moves = read("org.gnome.desktop.interface", "enable-animations").and_then(|v| bool::try_from(v).ok());
    wish == Some(1) || moves == Some(false)
}

/// Name auf dem Bus; so finden Tastatur, Sperrbildschirm und Leiste die Wiedergabe (MPRIS).
const MEDIA: &str = "org.mpris.MediaPlayer2.swissecho";
const MEDIA_PATH: &str = "/org/mpris/MediaPlayer2";

/// Zeigt die App ausserhalb des Fensters und meldet, was dort gedrückt wird. Endet mit dem Programm.
pub fn present(face: watch::Receiver<Face>, press: UnboundedSender<Press>) {
    std::thread::spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
        let Ok(runtime) = runtime.inspect_err(|e| tracing::error!("Medientasten: {e}")) else { return };
        runtime.block_on(async {
            let keys = async {
                // Ohne Sitzungsbus fehlen nur die Medientasten; spielen geht trotzdem.
                if let Err(e) = media(face.clone(), press.clone()).await {
                    tracing::warn!("Medientasten: {e}");
                }
            };
            cosmic::iced::futures::future::join4(keys, tray(face.clone(), press.clone()), awake(face.clone()), bright(face.clone())).await;
        });
    });
}

struct Root(UnboundedSender<Press>);

#[interface(name = "org.mpris.MediaPlayer2")]
impl Root {
    fn raise(&self) {
        let _ = self.0.send(Press::Show(None));
    }
    fn quit(&self) {
        let _ = self.0.send(Press::Quit);
    }
    #[zbus(property)]
    fn can_raise(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_quit(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn has_track_list(&self) -> bool {
        false
    }
    #[zbus(property)]
    fn identity(&self) -> &str {
        "SwissEcho"
    }
    #[zbus(property)]
    fn desktop_entry(&self) -> &str {
        crate::APP_ID
    }
    #[zbus(property)]
    fn supported_uri_schemes(&self) -> Vec<String> {
        Vec::new()
    }
    #[zbus(property)]
    fn supported_mime_types(&self) -> Vec<String> {
        Vec::new()
    }
}

struct Keys {
    face: watch::Receiver<Face>,
    press: UnboundedSender<Press>,
}

fn micros(seconds: u32) -> i64 {
    i64::from(seconds) * 1_000_000
}

impl Keys {
    fn send(&self, press: Press) {
        let _ = self.press.send(press);
    }

    fn now<T>(&self, read: impl FnOnce(&Now) -> T) -> Option<T> {
        self.face.borrow().now.as_ref().map(read)
    }
}

/// Jeder Titel braucht eine eigene Kennung, sonst hält die Leiste ihn für den alten.
fn track(now: &Now) -> String {
    format!("/ch/swissecho/{}", crate::shows::hashed(&format!("{}\n{}", now.title, now.detail)))
}

#[interface(name = "org.mpris.MediaPlayer2.Player")]
impl Keys {
    fn next(&self) {
        self.send(Press::Dial(1));
    }

    fn previous(&self) {
        self.send(Press::Dial(-1));
    }

    fn open_uri(&self, _uri: &str) {}

    fn play(&self) {
        self.send(Press::Play);
    }

    fn pause(&self) {
        self.send(Press::Pause);
    }

    fn play_pause(&self) {
        self.send(Press::Toggle);
    }

    fn stop(&self) {
        self.send(Press::Pause);
    }

    fn seek(&self, offset: i64) {
        self.send(Press::Jump(offset as f32 / 1e6));
    }

    fn set_position(&self, id: ObjectPath<'_>, position: i64) {
        if self.now(track).as_deref() == Some(id.as_str()) {
            self.send(Press::Seek(position as f32 / 1e6));
        }
    }

    #[zbus(property)]
    fn playback_status(&self) -> &str {
        let face = self.face.borrow();
        match face.now {
            None => "Stopped",
            Some(_) if face.playing => "Playing",
            Some(_) => "Paused",
        }
    }

    #[zbus(property)]
    fn metadata(&self) -> HashMap<String, OwnedValue> {
        let Some(now) = self.now(Now::clone) else { return HashMap::new() };
        let mut list: Vec<(&str, Value<'_>)> = vec![("xesam:title", now.title.clone().into())];
        if let Ok(id) = ObjectPath::try_from(track(&now)) {
            list.push(("mpris:trackid", id.into()));
        }
        if !now.detail.is_empty() {
            list.push(("xesam:artist", vec![now.detail.clone()].into()));
        }
        if let Some(address) = now.picture.as_ref().and_then(|path| url::Url::from_file_path(path).ok()) {
            list.push(("mpris:artUrl", address.to_string().into()));
        }
        if now.length > 0 {
            list.push(("mpris:length", micros(now.length).into()));
        }
        list.into_iter().filter_map(|(key, value)| Some((key.to_owned(), value.try_to_owned().ok()?))).collect()
    }

    #[zbus(property)]
    fn volume(&self) -> f64 {
        f64::from(self.face.borrow().volume)
    }

    #[zbus(property)]
    fn set_volume(&self, level: f64) {
        self.send(Press::Volume(level as f32));
    }

    #[zbus(property)]
    fn rate(&self) -> f64 {
        self.now(|now| now.speed).unwrap_or(1.0)
    }

    #[zbus(property(emits_changed_signal = "false"))]
    fn position(&self) -> i64 {
        self.now(|now| micros(now.position)).unwrap_or(0)
    }

    #[zbus(property)]
    fn minimum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn maximum_rate(&self) -> f64 {
        1.0
    }
    #[zbus(property)]
    fn can_go_next(&self) -> bool {
        self.now(|now| now.dial).unwrap_or(false)
    }
    #[zbus(property)]
    fn can_go_previous(&self) -> bool {
        self.now(|now| now.dial).unwrap_or(false)
    }
    #[zbus(property)]
    fn can_play(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_pause(&self) -> bool {
        true
    }
    #[zbus(property)]
    fn can_seek(&self) -> bool {
        self.now(|now| now.length > 0).unwrap_or(false)
    }
    #[zbus(property)]
    fn can_control(&self) -> bool {
        true
    }
}

async fn media(mut face: watch::Receiver<Face>, press: UnboundedSender<Press>) -> zbus::Result<()> {
    let keys = Keys { face: face.clone(), press: press.clone() };
    let bus = zbus::connection::Builder::session()?.serve_at(MEDIA_PATH, Root(press))?.serve_at(MEDIA_PATH, keys)?.build().await?;
    let keys = bus.object_server().interface::<_, Keys>(MEDIA_PATH).await?;
    let emit = keys.signal_emitter();
    let mut old: Option<Now> = None;
    let mut rest = (false, 0.0);
    loop {
        let (new, now_rest) = {
            let face = face.borrow_and_update();
            (face.now.clone(), (face.playing, face.volume))
        };
        // Nur wer etwas im Player hat, bekommt die Tasten; sonst nähme SwissEcho sie dem Musikprogramm weg.
        if old.is_none() && new.is_some() {
            bus.request_name(MEDIA).await?;
        }
        let shown = |now: &Option<Now>| now.as_ref().map(|n| Now { position: 0, ..n.clone() });
        let iface = keys.get().await;
        if shown(&old) != shown(&new) {
            iface.metadata_changed(emit).await?;
            iface.can_seek_changed(emit).await?;
            iface.can_go_next_changed(emit).await?;
            iface.can_go_previous_changed(emit).await?;
            iface.rate_changed(emit).await?;
        }
        if old.is_some() != new.is_some() || rest.0 != now_rest.0 {
            iface.playback_status_changed(emit).await?;
        }
        if rest.1 != now_rest.1 {
            iface.volume_changed(emit).await?;
        }
        drop(iface);
        if old.is_some() && new.is_none() {
            bus.release_name(MEDIA).await?;
        }
        (old, rest) = (new, now_rest);
        if face.changed().await.is_err() {
            return Ok(());
        }
    }
}

struct Tray {
    face: Face,
    press: UnboundedSender<Press>,
}

impl ksni::Tray for Tray {
    fn id(&self) -> String {
        crate::APP_ID.into()
    }

    fn title(&self) -> String {
        "SwissEcho".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        [24, 48].map(|side| {
            // Die Leiste will die Deckkraft zuerst.
            let data = symbol(side).as_chunks::<4>().0.iter().flat_map(|[r, g, b, a]| [*a, *r, *g, *b]).collect();
            ksni::Icon { width: side as i32, height: side as i32, data }
        }).into()
    }

    fn tool_tip(&self) -> ksni::ToolTip {
        ksni::ToolTip { title: self.face.now.as_ref().map_or("SwissEcho", |now| &now.title).into(), ..Default::default() }
    }

    fn activate(&mut self, _: i32, _: i32, token: Option<String>) {
        let _ = self.press.send(Press::Show(token));
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        let line = |(label, press): (&str, Press)| {
            let activate = Box::new(move |tray: &mut Self, token: Option<String>| {
                let press = if matches!(press, Press::Show(_)) { Press::Show(token) } else { press.clone() };
                let _ = tray.press.send(press);
            });
            ksni::menu::StandardItem { label: label.into(), activate, ..Default::default() }.into()
        };
        menu(&self.face).into_iter().map(line).collect()
    }
}

/// Fehlt der Oberfläche der Platz für Symbole, wartet es, bis einer da ist.
async fn tray(mut face: watch::Receiver<Face>, press: UnboundedSender<Press>) {
    use ksni::TrayMethods;
    let first = face.borrow_and_update().clone();
    let handle = match (Tray { face: first, press }).assume_sni_available(true).spawn().await {
        Ok(handle) => handle,
        Err(e) => return tracing::info!("Kein Symbol in der Leiste: {e}"),
    };
    let look = |face: &Face| (face.playing, face.alarm, face.now.as_ref().map(|n| n.title.clone()), std::ptr::from_ref(face.texts) as usize);
    let mut old = look(&face.borrow());
    while face.changed().await.is_ok() {
        let new = face.borrow_and_update().clone();
        if look(&new) != old {
            old = look(&new);
            handle.update(|tray| tray.face = new).await;
        }
    }
}

/// Hält das System wach. Deckel zu und Bildschirm aus gelten weiterhin.
async fn awake(mut face: watch::Receiver<Face>) {
    let mut held: Option<OwnedFd> = None;
    loop {
        let wanted = face.borrow_and_update().awake;
        if !wanted {
            held = None;
        } else if held.is_none() {
            held = hold().await.inspect_err(|e| tracing::info!("Wachhalten: {e}")).ok();
        }
        // Mehr als die Frage, ob, interessiert hier nicht; die Stelle einer Folge ändert sich ständig.
        if face.wait_for(|face| face.awake != wanted).await.is_err() {
            return;
        }
    }
}

/// Hält den Bildschirm hell, solange ein Video läuft.
async fn bright(mut face: watch::Receiver<Face>) {
    loop {
        let wanted = face.borrow_and_update().watching;
        // Die Bitte gilt, solange diese Verbindung offen ist.
        let _held = if wanted { ask_bright().await.inspect_err(|e| tracing::info!("Bildschirm hell halten: {e}")).ok() } else { None };
        if face.wait_for(|face| face.watching != wanted).await.is_err() {
            return;
        }
    }
}

async fn ask_bright() -> zbus::Result<zbus::Connection> {
    // Eine eigene Verbindung; an der gemeinsamen hinge die Bitte, bis die App endet.
    let bus = zbus::connection::Builder::session()?.build().await?;
    let saver = "org.freedesktop.ScreenSaver";
    bus.call_method(Some(saver), "/org/freedesktop/ScreenSaver", Some(saver), "Inhibit", &("SwissEcho", "Video")).await?;
    Ok(bus)
}

/// Solange der Rückgabewert lebt, schläft der Computer nicht von selbst ein.
async fn hold() -> zbus::Result<OwnedFd> {
    let bus = zbus::Connection::system().await?;
    let manager = "org.freedesktop.login1";
    let ask = ("sleep", "SwissEcho", "Radio", "block");
    let answer = bus.call_method(Some(manager), "/org/freedesktop/login1", Some("org.freedesktop.login1.Manager"), "Inhibit", &ask).await?;
    answer.body().deserialize()
}
