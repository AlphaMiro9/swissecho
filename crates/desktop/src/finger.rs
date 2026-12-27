//! Was libcosmic mit dem Finger noch nicht kann: lange drücken, seitwärts drehen, wegwischen, und in einer waagrechten Reihe
//! die Seite nach oben schieben. Mit der Maus ändert sich nichts.
use std::time::{Duration, Instant};

use cosmic::iced::advanced::widget::{Operation, Tree, tree};
use cosmic::iced::advanced::{Clipboard, Layout, Shell, Widget, layout, overlay, renderer};
use cosmic::iced::{Event, Length, Point, Rectangle, Size, Vector, mouse, touch, window};

use crate::state::Message;
use crate::view::Element;

/// Wie auf dem Handy.
const HOLD: Duration = Duration::from_millis(450);
/// Vorher ist es ein Zittern.
const SLOP: f32 = 10.0;
/// So weit muss ein Wisch gehen, der etwas öffnet oder schliesst.
const SWIPE: f32 = 36.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    Across,
    Down,
}

impl Axis {
    fn of(way: Vector) -> Self {
        if way.x.abs() > way.y.abs() { Axis::Across } else { Axis::Down }
    }

    fn part(self, way: Vector) -> f32 {
        if self == Axis::Across { way.x } else { way.y }
    }
}

enum Wish<'a> {
    Hold(Message),
    /// Bekommt den Weg seit der letzten Meldung.
    Drag(Axis, Box<dyn Fn(f32) -> Message + 'a>),
    /// Einmal, sobald der Finger senkrecht weit genug ist; das Vorzeichen sagt, wohin.
    Swipe(f32, Message),
    /// Der Inhalt schiebt sich selbst, aber nur waagrecht.
    Strip,
}

pub struct Finger<'a> {
    content: Element<'a>,
    wish: Wish<'a>,
}

/// Langes Drücken tut, was sonst der Rechtsklick tut.
pub fn hold<'a>(content: impl Into<Element<'a>>, message: Message) -> Element<'a> {
    wrap(content, Wish::Hold(message))
}

pub fn drag<'a>(content: impl Into<Element<'a>>, axis: Axis, tell: impl Fn(f32) -> Message + 'a) -> Element<'a> {
    wrap(content, Wish::Drag(axis, Box::new(tell)))
}

pub fn swipe_up<'a>(content: impl Into<Element<'a>>, message: Message) -> Element<'a> {
    wrap(content, Wish::Swipe(-1.0, message))
}

pub fn swipe_down<'a>(content: impl Into<Element<'a>>, message: Message) -> Element<'a> {
    wrap(content, Wish::Swipe(1.0, message))
}

/// Eine waagrechte Reihe behielte sonst jeden Finger für sich, und die Seite liesse sich dort nicht schieben.
pub fn across<'a>(content: impl Into<Element<'a>>) -> Element<'a> {
    wrap(content, Wish::Strip)
}

fn wrap<'a>(content: impl Into<Element<'a>>, wish: Wish<'a>) -> Element<'a> {
    Element::new(Finger { content: content.into(), wish })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Mode {
    Open,
    /// Der Inhalt darunter macht weiter.
    Inside,
    /// Gehört diesem Baustein.
    Mine,
    /// Gehört der Seite darum herum.
    Outside,
}

#[derive(Clone, Copy, Debug)]
struct Touch {
    id: touch::Finger,
    start: Point,
    last: Point,
    since: Instant,
    mode: Mode,
}

#[derive(Default)]
struct State(Option<Touch>);

impl Widget<Message, cosmic::Theme, cosmic::Renderer> for Finger<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&mut self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_mut(&mut self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &cosmic::Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &cosmic::Renderer, operation: &mut dyn Operation) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self, tree: &mut Tree, event: &Event, layout: Layout<'_>, cursor: mouse::Cursor, renderer: &cosmic::Renderer, clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>, viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let child = &mut tree.children[0];
        let content = &mut self.content;
        let mut pass = |event: &Event, shell: &mut Shell<'_, Message>| content.as_widget_mut().update(child, event, layout, cursor, renderer, clipboard, shell, viewport);
        // Der Inhalt lässt los, als wäre der Finger weg; sonst löste das Abheben noch einen Knopf aus.
        let lost = |touch: &Touch| Event::Touch(touch::Event::FingerLost { id: touch.id, position: touch.last });
        match event {
            Event::Touch(touch::Event::FingerPressed { id, position }) => {
                // Mit einem zweiten Finger ist es weder Drücken noch Wischen.
                let first = state.0.is_none_or(|touch| touch.id == *id || touch.since.elapsed() > HOLD * 20);
                state.0 = (first && cursor.is_over(layout.bounds())).then(|| Touch { id: *id, start: *position, last: *position, since: Instant::now(), mode: Mode::Open });
                if state.0.is_some() && matches!(self.wish, Wish::Hold(_)) {
                    shell.request_redraw_at(Instant::now() + HOLD);
                }
                pass(event, shell);
            }
            Event::Window(window::Event::RedrawRequested(now)) => {
                if let (Wish::Hold(message), Some(touch)) = (&self.wish, &mut state.0)
                    && touch.mode == Mode::Open
                {
                    if now.saturating_duration_since(touch.since) >= HOLD {
                        touch.mode = Mode::Mine;
                        pass(&lost(touch), shell);
                        shell.publish(message.clone());
                    } else {
                        shell.request_redraw_at(touch.since + HOLD);
                    }
                }
                pass(event, shell);
            }
            Event::Touch(touch::Event::FingerMoved { id, position }) => {
                let Some(touch) = state.0.as_mut().filter(|touch| touch.id == *id) else { return pass(event, shell) };
                let way = *position - touch.start;
                let step = *position - touch.last;
                touch.last = *position;
                if touch.mode == Mode::Open {
                    if way.x.hypot(way.y) < SLOP {
                        // Eine Reihe nähme den Finger sonst schon jetzt für sich.
                        if !matches!(self.wish, Wish::Strip) {
                            pass(event, shell);
                        }
                        return;
                    }
                    touch.mode = match &self.wish {
                        Wish::Drag(axis, _) if *axis == Axis::of(way) => Mode::Mine,
                        Wish::Swipe(sign, _) if Axis::of(way) == Axis::Down && way.y * sign > 0.0 => Mode::Mine,
                        Wish::Strip if Axis::of(way) == Axis::Down => Mode::Outside,
                        _ => Mode::Inside,
                    };
                    if touch.mode != Mode::Inside {
                        pass(&lost(touch), shell);
                    }
                }
                match (touch.mode, &self.wish) {
                    (Mode::Inside | Mode::Open, _) => pass(event, shell),
                    (Mode::Outside, _) => {}
                    (Mode::Mine, wish) => {
                        match wish {
                            Wish::Drag(axis, tell) => shell.publish(tell(axis.part(step))),
                            Wish::Swipe(_, message) if way.y.abs() >= SWIPE => {
                                shell.publish(message.clone());
                                state.0 = None;
                            }
                            _ => {}
                        }
                        shell.capture_event();
                    }
                }
            }
            Event::Touch(touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. }) => {
                let mode = state.0.take_if(|touch| touch.id == *id).map(|touch| touch.mode);
                match mode {
                    Some(Mode::Mine) => shell.capture_event(),
                    Some(Mode::Outside) => {}
                    _ => pass(event, shell),
                }
            }
            _ => pass(event, shell),
        }
    }

    fn mouse_interaction(&self, tree: &Tree, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle, renderer: &cosmic::Renderer) -> mouse::Interaction {
        self.content.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn draw(
        &self, tree: &Tree, renderer: &mut cosmic::Renderer, theme: &cosmic::Theme, style: &renderer::Style, layout: Layout<'_>, cursor: mouse::Cursor, viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
    }

    fn overlay<'b>(
        &'b mut self, tree: &'b mut Tree, layout: Layout<'b>, renderer: &cosmic::Renderer, viewport: &Rectangle, translation: Vector,
    ) -> Option<overlay::Element<'b, Message, cosmic::Theme, cosmic::Renderer>> {
        self.content.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }

    fn drag_destinations(&self, tree: &Tree, layout: Layout<'_>, renderer: &cosmic::Renderer, places: &mut cosmic::iced::advanced::clipboard::DndDestinationRectangles) {
        self.content.as_widget().drag_destinations(&tree.children[0], layout, renderer, places);
    }

    fn a11y_nodes(&self, layout: Layout<'_>, tree: &Tree, cursor: mouse::Cursor) -> iced_accessibility::A11yTree {
        self.content.as_widget().a11y_nodes(layout, &tree.children[0], cursor)
    }
}
