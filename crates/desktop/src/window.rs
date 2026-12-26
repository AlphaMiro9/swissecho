//! Verbindet die Seite mit dem Fenster und der Wiedergabe.
use cosmic::app::{Core, Settings, Task};
use cosmic::iced::futures::{Stream, stream};
use cosmic::iced::{Limits, Size, Subscription};
use cosmic::{Application, ApplicationExt, Element, Theme, executor};
use swissecho_engine::{Engine, Snapshot};
use tokio::sync::watch;

use crate::page::{self, Page};
use crate::platform::{self, Start};
use crate::{APP_ID, texts};

pub fn open() -> cosmic::iced::Result {
    let limits = Limits::NONE.min_width(360.0).min_height(480.0);
    platform::run::<Window>(Settings::default().size(Size::new(1000.0, 700.0)).size_limits(limits))
}

#[derive(Clone, Debug)]
pub enum Message {
    Page(page::Message),
    Now(Box<Snapshot>),
    Theme(Theme),
}

struct Window {
    core: Core,
    page: Page,
    engine: Engine,
}

impl Application for Window {
    type Executor = executor::Default;
    type Flags = Start;
    type Message = Message;
    const APP_ID: &'static str = APP_ID;

    fn core(&self) -> &Core {
        &self.core
    }

    fn core_mut(&mut self) -> &mut Core {
        &mut self.core
    }

    fn init(core: Core, _: Start) -> (Self, Task<Message>) {
        let (send, states) = watch::channel(Snapshot::default());
        let engine = Engine::start(move |state| drop(send.send_replace(state)));
        let mut window = Window { core, page: Page::new(texts::system()), engine };
        let mut tasks = vec![cosmic::task::stream(changes(states)).map(|now| Message::Now(Box::new(now)).into())];
        if let Some(id) = window.core.main_window_id() {
            tasks.push(window.set_window_title("SwissEcho".into(), id));
        }
        window.set_header_title("SwissEcho".into());
        (window, Task::batch(tasks))
    }

    fn subscription(&self) -> Subscription<Message> {
        platform::themes().map(Message::Theme)
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Page(message) => {
                if let Some(command) = self.page.update(message) {
                    self.engine.send(command);
                }
            }
            Message::Now(now) => self.page.now = *now,
            Message::Theme(theme) => return cosmic::command::set_theme(theme),
        }
        Task::none()
    }

    /// Escape schliesst den grossen Player.
    fn on_escape(&mut self) -> Task<Message> {
        self.page.update(page::Message::Player(false));
        Task::none()
    }

    /// Strg+F führt von überall ins Suchfeld.
    fn on_search(&mut self) -> Task<Message> {
        self.page.update(page::Message::Player(false));
        cosmic::widget::text_input::focus(Page::search_field())
    }

    fn view(&self) -> Element<'_, Message> {
        self.page.view().map(Message::Page)
    }
}

/// Jeder neue Zustand der Wiedergabe. Kommt das Fenster nicht nach, zählt nur der letzte.
fn changes(source: watch::Receiver<Snapshot>) -> impl Stream<Item = Snapshot> + Send + 'static {
    stream::unfold(source, |mut source| async move {
        source.changed().await.ok()?;
        let state = source.borrow_and_update().clone();
        Some((state, source))
    })
}
