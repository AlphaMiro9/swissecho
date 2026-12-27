//! Zwei Finger auf dem Touchpad spreizen. libcosmic kennt die Geste nicht, darum fragt die App Wayland selbst danach, auf
//! derselben Verbindung wie das Fenster. Fehlt sie dort, bleibt das Mausrad.
use std::io::ErrorKind;
use std::os::fd::AsFd;
use std::os::unix::net::UnixStream;
use std::thread::JoinHandle;

use rustix::event::{PollFd, PollFlags, poll};
use wayland_client::backend::{Backend, WaylandError};
use wayland_client::protocol::wl_pointer::WlPointer;
use wayland_client::protocol::wl_registry::{self, WlRegistry};
use wayland_client::protocol::wl_seat::{self, Capability, WlSeat};
use wayland_client::{Connection, Dispatch, EventQueue, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gesture_pinch_v1::{self, ZwpPointerGesturePinchV1};
use wayland_protocols::wp::pointer_gestures::zv1::client::zwp_pointer_gestures_v1::ZwpPointerGesturesV1;

/// Hört zu, solange es lebt.
pub struct Pinch {
    /// Schliesst sich die Leitung, hört der Faden auf.
    stop: Option<UnixStream>,
    thread: Option<JoinHandle<()>>,
}

impl Pinch {
    /// `display` ist die Verbindung des Fensters und muss länger leben als der Rückgabewert.
    /// `tell` bekommt, um wie viel sich der Abstand der Finger seit der letzten Meldung geändert hat.
    pub fn start(display: usize, tell: impl Fn(f32) + Send + 'static) -> Option<Self> {
        let (stop, stopped) = UnixStream::pair().ok()?;
        let thread = std::thread::Builder::new().name("Touchpad".into()).spawn(move || {
            // SAFETY: Die Verbindung gehört dem Fenster; `Drop` wartet auf diesen Faden, bevor sie zugeht.
            let backend = unsafe { Backend::from_foreign_display((display as *mut std::ffi::c_void).cast()) };
            if let Err(e) = listen(&Connection::from_backend(backend), &stopped, Hand { tell: Box::new(tell), gestures: None, seats: Vec::new(), apart: 1.0 }) {
                tracing::info!("Touchpad: {e}");
            }
        });
        Some(Pinch { stop: Some(stop), thread: Some(thread.ok()?) })
    }
}

impl Drop for Pinch {
    fn drop(&mut self) {
        self.stop = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Hand {
    tell: Box<dyn Fn(f32)>,
    gestures: Option<ZwpPointerGesturesV1>,
    /// Jeder Sitz mit seinem Zeiger, sobald er einen hat.
    seats: Vec<(WlSeat, Option<WlPointer>)>,
    /// Abstand der Finger bei der letzten Meldung, 1 am Anfang der Geste.
    apart: f64,
}

fn listen(connection: &Connection, stopped: &UnixStream, mut hand: Hand) -> Result<(), Box<dyn std::error::Error>> {
    let mut queue: EventQueue<Hand> = connection.new_event_queue();
    connection.display().get_registry(&queue.handle(), ());
    loop {
        queue.dispatch_pending(&mut hand)?;
        queue.flush()?;
        let Some(guard) = queue.prepare_read() else { continue };
        let display = guard.connection_fd();
        let mut both = [PollFd::new(&display, PollFlags::IN), PollFd::from_borrowed_fd(stopped.as_fd(), PollFlags::IN)];
        match poll(&mut both, None) {
            Err(rustix::io::Errno::INTR) => continue,
            done => done?,
        };
        if !both[1].revents().is_empty() {
            return Ok(());
        }
        match guard.read() {
            // Der Faden des Fensters war schneller.
            Err(WaylandError::Io(e)) if e.kind() == ErrorKind::WouldBlock => {}
            read => drop(read?),
        }
    }
}

impl Hand {
    fn attend(&self, pointer: &WlPointer, queue: &QueueHandle<Self>) {
        if let Some(gestures) = &self.gestures {
            gestures.get_pinch_gesture(pointer, queue, ());
        }
    }
}

impl Dispatch<WlRegistry, ()> for Hand {
    fn event(hand: &mut Self, registry: &WlRegistry, event: wl_registry::Event, (): &(), _: &Connection, queue: &QueueHandle<Self>) {
        let wl_registry::Event::Global { name, interface, .. } = event else { return };
        match interface.as_str() {
            "wl_seat" => hand.seats.push((registry.bind(name, 1, queue, ()), None)),
            "zwp_pointer_gestures_v1" => {
                hand.gestures = Some(registry.bind(name, 1, queue, ()));
                hand.seats.iter().filter_map(|(_, pointer)| pointer.as_ref()).for_each(|pointer| hand.attend(pointer, queue));
            }
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for Hand {
    fn event(hand: &mut Self, seat: &WlSeat, event: wl_seat::Event, (): &(), _: &Connection, queue: &QueueHandle<Self>) {
        let wl_seat::Event::Capabilities { capabilities: WEnum::Value(can) } = event else { return };
        let Some(at) = hand.seats.iter().position(|(known, _)| known == seat) else { return };
        if !can.contains(Capability::Pointer) {
            hand.seats[at].1 = None;
        } else if hand.seats[at].1.is_none() {
            let pointer = seat.get_pointer(queue, ());
            hand.attend(&pointer, queue);
            hand.seats[at].1 = Some(pointer);
        }
    }
}

impl Dispatch<ZwpPointerGesturePinchV1, ()> for Hand {
    fn event(hand: &mut Self, _: &ZwpPointerGesturePinchV1, event: zwp_pointer_gesture_pinch_v1::Event, (): &(), _: &Connection, _: &QueueHandle<Self>) {
        match event {
            zwp_pointer_gesture_pinch_v1::Event::Begin { .. } => hand.apart = 1.0,
            zwp_pointer_gesture_pinch_v1::Event::Update { scale, .. } if scale > 0.0 => {
                (hand.tell)((scale / hand.apart) as f32);
                hand.apart = scale;
            }
            _ => {}
        }
    }
}

delegate_noop!(Hand: ignore WlPointer);
delegate_noop!(Hand: ZwpPointerGesturesV1);
