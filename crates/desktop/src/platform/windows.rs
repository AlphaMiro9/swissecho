use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use cosmic::app::Settings;
use cosmic::dialog::file_chooser::FileFilter;
use cosmic::iced::Subscription;
use cosmic::iced::futures::{Stream, stream};
use cosmic::{Application, Theme};
use tokio::sync::mpsc::UnboundedSender;
use tokio::sync::watch;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Foundation::{TimeSpan, TypedEventHandler};
use windows::Media::Playback::MediaPlayer;
use windows::Media::{MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls, SystemMediaTransportControlsButton as Button, SystemMediaTransportControlsTimelineProperties};
use windows::Networking::Connectivity::{NetworkCostType, NetworkInformation};
use windows::UI::ViewManagement::UISettings;
use windows::Storage::StorageFile;
use windows::Storage::Streams::RandomAccessStreamReference;
use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Power::{ES_CONTINUOUS, ES_DISPLAY_REQUIRED, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
use windows::Win32::System::Threading::{CreateEventW, EVENT_MODIFY_STATE, INFINITE, OpenEventW, SYNCHRONIZATION_SYNCHRONIZE, SetEvent, WaitForSingleObject};
use windows::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow, DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage};
use windows::core::{HSTRING, PCWSTR, w};
use windows_registry::CURRENT_USER;

use crate::appearance::Appearance;
use crate::presence::{Face, Press, menu, symbol};

const PERSONAL: &str = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
const COLOURS: &str = r"Software\Microsoft\Windows\DWM";

#[derive(Clone, Debug, Default)]
pub struct Start;

/// Damit klopft ein zweiter Start beim ersten an.
const KNOCK: PCWSTR = w!("Local\\ch.swissecho.SwissEcho");
/// So oft schaut der Faden des Symbols nach Neuem.
const LOOK: Duration = Duration::from_millis(100);

/// Womit die App sich selbst erneuern kann: nur, wenn unser Installationsprogramm sie eingerichtet hat.
pub fn parcel() -> Option<&'static str> {
    let own = std::env::current_exe().is_ok_and(|path| path.with_file_name("unins000.exe").exists());
    own.then_some("-Windows.exe")
}

/// Startet das Installationsprogramm. Es beendet diese App selbst und öffnet die neue; zurück kommt nur, wer abbricht.
pub fn install(package: &Path) -> Result<bool, String> {
    Command::new(package).status().map(|done| done.success()).map_err(|e| e.to_string())
}

pub fn restart() -> std::io::Result<()> {
    Command::new(std::env::current_exe()?).spawn().map(drop)
}

/// Ein zweiter Start holt das laufende Fenster nach vorn.
pub fn run<A: Application<Flags = Start>>(settings: Settings) -> cosmic::iced::Result {
    // SAFETY: Der Name ist fest und endet mit null; das Ereignis lebt bis zum Ende des Programms.
    let known = unsafe { CreateEventW(None, false, false, KNOCK).is_ok() && GetLastError() == ERROR_ALREADY_EXISTS };
    if known {
        // SAFETY: wie oben. Ohne die Erlaubnis dürfte das andere Fenster nur in der Leiste blinken.
        let told = unsafe {
            let _ = AllowSetForegroundWindow(ASFW_ANY);
            OpenEventW(EVENT_MODIFY_STATE, false, KNOCK).and_then(|event| SetEvent(event))
        };
        if told.is_ok() {
            return Ok(());
        }
    }
    // Schon das erste Bild soll stimmen, sonst blitzt ein helles Fenster dunkel auf.
    cosmic::app::run::<A>(settings.theme(appearance().theme()), Start)
}

/// Windows erkennt das Fenster am Programm.
pub fn mark(_: &mut cosmic::iced::window::Settings) {}

fn appearance() -> Appearance {
    let read = |path, name| CURRENT_USER.open(path).and_then(|key| key.get_u32(name)).ok();
    Appearance::from_registry(read(PERSONAL, "AppsUseLightTheme"), read(COLOURS, "AccentColor"))
}

/// Stellt jemand Windows um, folgt die App innert zweier Sekunden. Zwei Werte zu lesen kostet nichts.
pub fn themes() -> Subscription<Theme> {
    Subscription::run(changes)
}

fn changes() -> impl Stream<Item = Theme> {
    stream::unfold(appearance(), |old| async move {
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let new = appearance();
            if new != old {
                return Some((new.theme(), new));
            }
        }
    })
}

/// Daten und darin der Zwischenspeicher.
pub fn folders() -> Option<(PathBuf, PathBuf)> {
    let data = dirs::data_local_dir()?.join("SwissEcho");
    Some((data.clone(), data.join("cache")))
}

pub fn json() -> FileFilter {
    FileFilter::new("SwissEcho").extension("json")
}

/// Ob das Netz Daten kostet; weiss Windows es nicht, gilt nein.
pub fn metered() -> bool {
    let ask = || NetworkInformation::GetInternetConnectionProfile()?.GetConnectionCost()?.NetworkCostType();
    ask().is_ok_and(|cost| cost == NetworkCostType::Fixed || cost == NetworkCostType::Variable)
}

/// Ob das System wenig Bewegung wünscht.
pub fn calm() -> bool {
    UISettings::new().and_then(|settings| settings.AnimationsEnabled()).is_ok_and(|on| !on)
}

/// Zeigt die App ausserhalb des Fensters und meldet, was dort gedrückt wird. Endet mit dem Programm.
pub fn present(face: watch::Receiver<Face>, press: UnboundedSender<Press>) {
    let door = press.clone();
    std::thread::spawn(move || {
        // SAFETY: Der Name ist fest und endet mit null; das Ereignis gehört diesem Faden allein.
        let Ok(event) = (unsafe { OpenEventW(SYNCHRONIZATION_SYNCHRONIZE, false, KNOCK) }) else { return };
        // SAFETY: `event` ist gültig und wird nie geschlossen.
        while unsafe { WaitForSingleObject(event, INFINITE) }.0 == 0 {
            if door.send(Press::Show(None)).is_err() {
                return;
            }
        }
    });
    // Symbol, Tasten und Wachhalten hängen in Windows am Faden, der sie angelegt hat; er muss bleiben und Nachrichten holen.
    std::thread::spawn(move || {
        let keys = Keys::new(&press).inspect_err(|e| tracing::warn!("Medientasten: {e}")).ok();
        let tray = tray(&press).inspect_err(|e| tracing::warn!("Symbol in der Leiste: {e}")).ok();
        serve(face, keys.as_ref(), tray.as_ref());
    });
}

fn serve(mut face: watch::Receiver<Face>, keys: Option<&Keys>, tray: Option<&TrayIcon>) {
    let mut old: Option<Face> = None;
    loop {
        let mut message = MSG::default();
        // SAFETY: `message` lebt während der Aufrufe, und die Nachrichten gehören diesem Faden.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
        }
        let new = face.borrow_and_update().clone();
        if old.as_ref().is_none_or(|old| (old.awake, old.watching) != (new.awake, new.watching)) {
            let system = if new.awake { ES_SYSTEM_REQUIRED } else { Default::default() };
            let light = if new.watching { ES_DISPLAY_REQUIRED } else { Default::default() };
            // SAFETY: setzt nur einen Wunsch für diesen Faden.
            unsafe { SetThreadExecutionState(ES_CONTINUOUS | system | light) };
        }
        if let Some(keys) = keys
            && let Err(e) = keys.show(old.as_ref(), &new)
        {
            tracing::warn!("Medientasten: {e}");
        }
        if let Some(tray) = tray {
            let look = |face: &Face| (face.playing, face.alarm, std::ptr::from_ref(face.texts));
            if old.as_ref().map(look) != Some(look(&new)) {
                tray.set_menu(Some(Box::new(entries(&new))));
            }
            let title = |face: &Face| face.now.as_ref().map(|now| now.title.clone());
            if old.as_ref().map(title) != Some(title(&new)) {
                let _ = tray.set_tooltip(Some(title(&new).unwrap_or_else(|| "SwissEcho".into())));
            }
        }
        old = Some(new);
        std::thread::sleep(LOOK);
        if face.has_changed().is_err() {
            return;
        }
    }
}

/// Die Nummer eines Eintrags ist seine Kennung; siehe [`pressed`].
fn entries(face: &Face) -> Menu {
    let list = Menu::new();
    for (label, press) in menu(face) {
        let _ = list.append(&MenuItem::with_id(name(&press), label, true, None));
    }
    list
}

fn name(press: &Press) -> &'static str {
    match press {
        Press::Play => "play",
        Press::Pause => "pause",
        Press::Snooze => "snooze",
        Press::Quit => "quit",
        _ => "show",
    }
}

fn pressed(name: &str) -> Press {
    match name {
        "play" => Press::Play,
        "pause" => Press::Pause,
        "snooze" => Press::Snooze,
        "quit" => Press::Quit,
        _ => Press::Show(None),
    }
}

fn tray(press: &UnboundedSender<Press>) -> Result<TrayIcon, String> {
    let send = press.clone();
    MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| drop(send.send(pressed(&event.id().0))))));
    let send = press.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
            let _ = send.send(Press::Show(None));
        }
    }));
    let icon = Icon::from_rgba(symbol(32), 32, 32).map_err(|e| e.to_string())?;
    TrayIconBuilder::new().with_icon(icon).with_tooltip("SwissEcho").with_menu_on_left_click(false).build().map_err(|e| e.to_string())
}

/// Medientasten und die Anzeige von Windows über der Lautstärke.
struct Keys {
    controls: SystemMediaTransportControls,
    /// Spielt selbst nichts; ohne ihn gäbe es die Tasten nur an einem Fenster.
    _player: MediaPlayer,
}

impl Keys {
    fn new(press: &UnboundedSender<Press>) -> windows::core::Result<Self> {
        let player = MediaPlayer::new()?;
        player.CommandManager()?.SetIsEnabled(false)?;
        let controls = player.SystemMediaTransportControls()?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsStopEnabled(true)?;
        controls.SetIsEnabled(false)?;
        let send = press.clone();
        controls.ButtonPressed(&TypedEventHandler::new(move |_, event: windows::core::Ref<windows::Media::SystemMediaTransportControlsButtonPressedEventArgs>| {
            let press = match event.ok()?.Button()? {
                Button::Play => Press::Play,
                Button::Pause | Button::Stop => Press::Pause,
                Button::Next => Press::Dial(1),
                Button::Previous => Press::Dial(-1),
                _ => return Ok(()),
            };
            let _ = send.send(press);
            Ok(())
        }))?;
        let send = press.clone();
        controls.PlaybackPositionChangeRequested(&TypedEventHandler::new(move |_, event: windows::core::Ref<windows::Media::PlaybackPositionChangeRequestedEventArgs>| {
            let to = event.ok()?.RequestedPlaybackPosition()?;
            // Windows zählt in Zehnmillionstelsekunden.
            let _ = send.send(Press::Seek(to.duration as f32 / 1e7));
            Ok(())
        }))?;
        Ok(Keys { controls, _player: player })
    }

    fn show(&self, old: Option<&Face>, new: &Face) -> windows::core::Result<()> {
        let before = old.and_then(|face| face.now.as_ref());
        let Some(now) = &new.now else {
            if before.is_some() || old.is_none() {
                self.controls.SetPlaybackStatus(MediaPlaybackStatus::Closed)?;
                self.controls.SetIsEnabled(false)?;
            }
            return Ok(());
        };
        if before.is_none() {
            self.controls.SetIsEnabled(true)?;
        }
        if before.is_none() || old.is_none_or(|old| old.playing != new.playing) {
            self.controls.SetPlaybackStatus(if new.playing { MediaPlaybackStatus::Playing } else { MediaPlaybackStatus::Paused })?;
        }
        if before.is_none_or(|before| (&before.title, &before.detail, &before.picture) != (&now.title, &now.detail, &now.picture)) {
            self.controls.SetIsNextEnabled(now.dial)?;
            self.controls.SetIsPreviousEnabled(now.dial)?;
            let display = self.controls.DisplayUpdater()?;
            display.ClearAll()?;
            display.SetType(MediaPlaybackType::Music)?;
            let music = display.MusicProperties()?;
            music.SetTitle(&HSTRING::from(&now.title))?;
            music.SetArtist(&HSTRING::from(&now.detail))?;
            // Ohne Bild geht es auch.
            let picture = |path: &PathBuf| RandomAccessStreamReference::CreateFromFile(&StorageFile::GetFileFromPathAsync(&HSTRING::from(path.as_path()))?.join()?);
            if let Some(Ok(picture)) = now.picture.as_ref().map(picture) {
                display.SetThumbnail(&picture)?;
            }
            display.Update()?;
        }
        if before.is_none_or(|before| (before.position / 5, before.length) != (now.position / 5, now.length)) {
            let line = SystemMediaTransportControlsTimelineProperties::new()?;
            let span = |seconds: u32| TimeSpan { duration: i64::from(seconds) * 10_000_000 };
            line.SetEndTime(span(now.length))?;
            line.SetMaxSeekTime(span(now.length))?;
            line.SetPosition(span(now.position))?;
            self.controls.UpdateTimelineProperties(&line)?;
        }
        Ok(())
    }
}
