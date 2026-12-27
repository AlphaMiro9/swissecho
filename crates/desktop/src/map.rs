//! Karte der Schweiz mit allen Sendern. Das Mausrad oder zwei Finger vergrössern, Ziehen verschiebt.
use std::cell::RefCell;
use std::sync::LazyLock;
use std::time::Instant;

use cosmic::iced::widget::canvas::{Action, Cache, Canvas, Event, Frame, Geometry, LineJoin, Path, Program, Stroke, Text};
use cosmic::iced::widget::stack;
use cosmic::iced::{Alignment, Color, Length, Point, Rectangle, Size, Vector, alignment, mouse, touch, window};
use cosmic::widget::{button, column, container, row, text};
use cosmic::{Apply, theme};
use swissecho_core::Station;
use swissecho_core::map::{bubble, cluster, dots, untangle, world};
use swissecho_engine::Pulse;

use crate::ring::FRAME;
use crate::state::{Message, Row, Sheet, State};
use crate::view::{Element, icons, short, sign, single, steps, strip};

const WIDTH: f32 = (10.55 - 5.92) * 0.68;
const HEIGHT: f32 = 47.84 - 45.79;
const MIDDLE: Point = Point::new(WIDTH / 2.0, HEIGHT / 2.0);
const MAX_ZOOM: f32 = 24.0;
/// So weit neben einer Blase gilt der Klick noch.
const REACH: f32 = 28.0;

/// Ausschnitt: Mitte in Kartenkoordinaten und Vergrösserung.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    centre: Point,
    zoom: f32,
}

impl Default for View {
    fn default() -> Self {
        View { centre: MIDDLE, zoom: 1.0 }
    }
}

impl View {
    /// Das Land bleibt immer im Bild.
    fn new(centre: Point, zoom: f32) -> Self {
        let zoom = zoom.clamp(1.0, MAX_ZOOM);
        let room = |half: f32| half * (1.0 - 1.0 / zoom);
        let hold = |at: f32, half: f32| at.clamp(half - room(half), half + room(half));
        View { centre: Point::new(hold(centre.x, MIDDLE.x), hold(centre.y, MIDDLE.y)), zoom }
    }

    /// So nah, dass alle gut ins Bild passen und man noch erkennt, wo sie liegen.
    pub fn around(stations: &[Station]) -> Self {
        let points: Vec<Point> = dots(stations).iter().map(|dot| point(dot.at)).collect();
        let Some(first) = points.first() else { return View::default() };
        let (low, high) = points.iter().fold((*first, *first), |(low, high), p| {
            (Point::new(low.x.min(p.x), low.y.min(p.y)), Point::new(high.x.max(p.x), high.y.max(p.y)))
        });
        let zoom = (WIDTH / (high.x - low.x).max(0.01)).min(HEIGHT / (high.y - low.y).max(0.01)) * 0.7;
        // Mehrere Treffer am selben Ort brauchen mehr Nähe, um einzeln zu erscheinen.
        let limit = if points.len() == 1 { 5.0 } else { 14.0 };
        View::new(Point::new((low.x + high.x) / 2.0, (low.y + high.y) / 2.0), zoom.min(limit))
    }

    fn far(&self) -> bool {
        self.zoom < 1.05
    }

    fn scale(&self, size: Size) -> f32 {
        (size.width / WIDTH).min(size.height / HEIGHT) * 0.94 * self.zoom
    }

    fn place(&self, at: Point, size: Size) -> Point {
        let scale = self.scale(size);
        Point::new(size.width / 2.0 + (at.x - self.centre.x) * scale, size.height / 2.0 + (at.y - self.centre.y) * scale)
    }

    /// Vergrössert um den Punkt unter dem Zeiger.
    pub fn zoomed(&self, factor: f32, on: Point, size: Size) -> Self {
        let from = self.scale(size);
        let at = Point::new(self.centre.x + (on.x - size.width / 2.0) / from, self.centre.y + (on.y - size.height / 2.0) / from);
        let zoom = (self.zoom * factor).clamp(1.0, MAX_ZOOM);
        let part = self.zoom / zoom;
        View::new(Point::new(at.x + (self.centre.x - at.x) * part, at.y + (self.centre.y - at.y) * part), zoom)
    }

    /// Zwei Finger wandern von `from` nach `to`: Was unter ihnen liegt, bleibt unter ihnen.
    fn pinched(&self, from: [Point; 2], to: [Point; 2], size: Size) -> Self {
        let middle = |[a, b]: [Point; 2]| Point::new((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let apart = |[a, b]: [Point; 2]| a.distance(b).max(1.0);
        self.moved(middle(to) - middle(from), size).zoomed(apart(to) / apart(from), middle(to), size)
    }

    fn moved(&self, by: Vector, size: Size) -> Self {
        View::new(self.centre - by * (1.0 / self.scale(size)), self.zoom)
    }

    /// Ein Stück des Wegs zu `to`; am Schluss genau dort.
    fn toward(&self, to: View, part: f32) -> Self {
        if (self.zoom / to.zoom).ln().abs() < 0.005 && self.centre.distance(to.centre) * to.zoom < 0.005 {
            return to;
        }
        let mix = |a: f32, b: f32| a + (b - a) * part;
        View { centre: Point::new(mix(self.centre.x, to.centre.x), mix(self.centre.y, to.centre.y)), zoom: self.zoom * (to.zoom / self.zoom).powf(part) }
    }
}

fn point((x, y): (f64, f64)) -> Point {
    Point::new(x as f32, y as f32)
}

#[derive(Clone, Copy, PartialEq)]
enum Shape {
    Country,
    Canton,
    Lake,
}

/// Zeilen «Art Name lon,lat lon,lat …»; Kantonsgrenzen sind offene Linienstücke.
static SHAPES: LazyLock<Vec<(Shape, Vec<Point>)>> = LazyLock::new(|| {
    let line = |line: &str| {
        let mut parts = line.split(' ');
        let shape = match parts.next()? {
            "B" => Shape::Country,
            "C" => Shape::Canton,
            "L" => Shape::Lake,
            _ => return None,
        };
        let points = parts.skip(1).filter_map(|p| {
            let (lon, lat) = p.split_once(',')?;
            Some(point(world(lon.parse().ok()?, lat.parse().ok()?)))
        });
        Some((shape, points.collect()))
    };
    include_str!("../../../android/app/src/main/assets/map.txt").lines().filter_map(line).collect()
});

struct Bubble {
    at: Point,
    members: Vec<(String, String)>,
}

struct Map<'a> {
    stations: &'a [Station],
    /// Zeigt gesuchte Sender; sie tragen ihren Namen.
    query: &'a str,
    view: View,
    pinch: f32,
    playing: Option<&'a Station>,
    pulse: Pulse,
    calm: bool,
}

/// Wovon die Blasen abhängen: Zoomstufe, Fenster, Zahl der Sender und Suche.
type Grouping = (i32, u32, usize, String);
/// Wovon das stehende Bild abhängt.
type Look = (View, usize, String, Color);

#[derive(Default)]
struct Memory {
    /// Was zu sehen ist, unterwegs zum gewünschten Ausschnitt.
    seen: View,
    last: Option<Instant>,
    start: Option<Instant>,
    /// Wo die Taste gedrückt wurde und wo der Zeiger zuletzt war.
    grip: Option<(Point, Point)>,
    moved: bool,
    /// Finger auf der Karte und wo sie zuletzt waren.
    fingers: Vec<(touch::Finger, Point)>,
    pinch: Option<f32>,
    bubbles: RefCell<Option<(Grouping, Vec<Bubble>)>>,
    still: Cache,
    look: RefCell<Option<Look>>,
}

impl Map<'_> {
    /// Gruppen nur bei spürbar anderer Vergrösserung neu bilden, nicht bei jedem Bild.
    fn bubbles<T>(&self, memory: &Memory, size: Size, use_them: impl FnOnce(&[Bubble]) -> T) -> T {
        let step = (memory.seen.zoom.log2() * 3.0).floor() as i32;
        let key = (step, (size.width * 4096.0 + size.height) as u32, self.stations.len(), self.query.to_owned());
        let mut known = memory.bubbles.borrow_mut();
        if known.as_ref().is_none_or(|(old, _)| *old != key) {
            // Gerechnet für die kleinste Vergrösserung dieser Stufe; darüber rücken die Blasen nur auseinander.
            let fit = f64::from(View::default().scale(size)) * 2f64.powf(f64::from(step) / 3.0);
            let groups = if fit > 0.0 { untangle(cluster(dots(self.stations), 34.0 / fit), 1.0 / fit) } else { Vec::new() };
            let name = |s: &Station| (s.id.clone(), short(s).to_owned());
            let groups = groups.into_iter().map(|c| Bubble { at: point(c.at), members: c.members.iter().map(|d| name(d.station)).collect() });
            *known = Some((key, groups.collect()));
        }
        use_them(known.as_ref().map_or(&[], |(_, bubbles)| bubbles))
    }

    fn press(&self, memory: &Memory, on: Point, size: Size) -> Option<Message> {
        let view = memory.seen;
        self.bubbles(memory, size, |bubbles| {
            let far = |b: &&Bubble| view.place(b.at, size).distance(on);
            let hit = bubbles.iter().min_by(|a, b| far(a).total_cmp(&far(b))).filter(|b| far(b) <= REACH)?;
            Some(match &hit.members[..] {
                [(id, _)] => Message::Play(id.clone()),
                many if many.len() <= 12 || view.zoom > MAX_ZOOM * 0.7 => Message::Open(Sheet::Here(many.iter().map(|(id, _)| id.clone()).collect())),
                _ => Message::Map(View::new(hit.at, view.zoom * 2.8)),
            })
        })
    }

    /// Ein Finger verschiebt wie die Maus, zwei vergrössern. Mit dem ersten bewegten Bildpunkt gilt kein Antippen mehr.
    fn touched(&self, memory: &mut Memory, event: &touch::Event, bounds: Rectangle) -> Option<Action<Message>> {
        let size = bounds.size();
        let local = |at: Point| Point::new(at.x - bounds.x, at.y - bounds.y);
        match *event {
            touch::Event::FingerPressed { id, position } => {
                if !bounds.contains(position) {
                    return None;
                }
                let on = local(position);
                memory.fingers.retain(|(finger, _)| *finger != id);
                memory.fingers.push((id, on));
                // Kommt der zweite Finger dazu, war das Erste kein Antippen.
                memory.moved = memory.fingers.len() > 1;
                memory.grip = Some((on, on));
                Some(Action::capture())
            }
            touch::Event::FingerMoved { id, position } => {
                let at = memory.fingers.iter().position(|(finger, _)| *finger == id)?;
                let (from, _) = memory.grip?;
                let on = local(position);
                memory.moved |= from.distance(on) > 10.0;
                if !memory.moved {
                    return Some(Action::capture());
                }
                let before: Vec<Point> = memory.fingers.iter().map(|(_, at)| *at).collect();
                memory.fingers[at].1 = on;
                memory.seen = match before[..] {
                    [a, b, ..] if at < 2 => memory.seen.pinched([a, b], [memory.fingers[0].1, memory.fingers[1].1], size),
                    [last] => memory.seen.moved(on - last, size),
                    _ => return Some(Action::capture()),
                };
                Some(Action::publish(Message::Map(memory.seen)).and_capture())
            }
            touch::Event::FingerLifted { id, .. } | touch::Event::FingerLost { id, .. } => {
                let known = memory.fingers.len();
                memory.fingers.retain(|(finger, _)| *finger != id);
                if memory.fingers.len() == known || !memory.fingers.is_empty() {
                    return None;
                }
                let (from, _) = memory.grip.take()?;
                let tapped = !memory.moved && matches!(event, touch::Event::FingerLifted { .. });
                tapped.then(|| self.press(memory, from, size)).flatten().map(Action::publish)
            }
        }
    }

    fn draw_still(&self, frame: &mut Frame, view: View, bubbles: &[Bubble], theme: &cosmic::Theme) {
        let size = frame.size();
        let colours = theme.cosmic();
        let accent = Color::from(colours.accent.base);
        let line = |shape: Shape| {
            Path::new(|path| {
                for (_, points) in SHAPES.iter().filter(|(kind, _)| *kind == shape) {
                    let mut last: Option<Point> = None;
                    for (i, at) in points.iter().enumerate() {
                        let at = view.place(*at, size);
                        match last {
                            None => path.move_to(at),
                            // Einzelheiten unter einem Bildpunkt sieht niemand.
                            Some(last) if last.distance(at) < 0.8 && i + 1 < points.len() => continue,
                            Some(_) => path.line_to(at),
                        }
                        last = Some(at);
                    }
                    if shape != Shape::Canton {
                        path.close();
                    }
                }
            })
        };
        let pen = |colour, width| Stroke::default().with_color(colour).with_width(width).with_line_join(LineJoin::Round);
        let country = line(Shape::Country);
        frame.fill(&country, Color::from(colours.primary(false).component.base));
        frame.fill(&line(Shape::Lake), accent.scale_alpha(0.32));
        frame.stroke(&line(Shape::Canton), pen(Color::from(colours.primary(false).on).scale_alpha(0.35), 0.8));
        frame.stroke(&country, pen(accent, 1.8));

        let ground = Color::from(colours.background(false).base);
        let label = |content: String, position, colour| Text {
            content,
            position,
            color: colour,
            size: 13.0.into(),
            font: cosmic::font::semibold(),
            align_x: cosmic::iced::advanced::text::Alignment::Center,
            align_y: alignment::Vertical::Center,
            ..Default::default()
        };
        let mut taken: Vec<Rectangle> = bubbles
            .iter()
            .map(|b| {
                let r = bubble(b.members.len()) as f32;
                Rectangle::new(view.place(b.at, size) - Vector::new(r, r), Size::new(2.0 * r, 2.0 * r))
            })
            .collect();
        for b in bubbles {
            let at = view.place(b.at, size);
            if !Rectangle::with_size(size).expand(60.0).contains(at) {
                continue;
            }
            if let [(_, name)] = &b.members[..] {
                frame.fill(&Path::circle(at, 7.0), ground);
                frame.fill(&Path::circle(at, 5.0), accent);
                // Ein Name erscheint nur, wo er nichts anderes verdeckt.
                let wide = name.chars().count() as f32 * 7.6 + 12.0;
                let place = Rectangle::new(Point::new(at.x - wide / 2.0, at.y + 10.0), Size::new(wide, 20.0));
                if !self.query.is_empty() && taken.iter().all(|t| !t.intersects(&place)) {
                    taken.push(place);
                    frame.fill(&Path::rounded_rectangle(place.position(), place.size(), 8.0.into()), ground.scale_alpha(0.8));
                    frame.fill_text(label(name.clone(), place.center(), Color::from(colours.background(false).on)));
                }
            } else {
                let radius = bubble(b.members.len()) as f32 - 2.0;
                frame.fill(&Path::circle(at, radius + 2.0), ground.scale_alpha(0.6));
                frame.fill(&Path::circle(at, radius), accent);
                frame.fill_text(label(b.members.len().to_string(), at, Color::from(colours.accent.on)));
            }
        }
    }
}

impl Program<Message, cosmic::Theme, cosmic::Renderer> for Map<'_> {
    type State = Memory;

    fn update(&self, memory: &mut Memory, event: &Event, bounds: Rectangle, cursor: mouse::Cursor) -> Option<Action<Message>> {
        let size = bounds.size();
        match event {
            Event::Window(window::Event::RedrawRequested(now)) => {
                memory.start.get_or_insert(*now);
                let was = memory.pinch.replace(self.pinch).unwrap_or(self.pinch);
                if was != self.pinch && let Some(on) = cursor.position_in(bounds) {
                    memory.seen = memory.seen.zoomed(self.pinch / was, on, size);
                    return Some(Action::publish(Message::Map(memory.seen)));
                }
                let dt = memory.last.replace(*now).map_or(0.0, |last| (*now - last).as_secs_f32().min(0.1));
                if memory.grip.is_none() {
                    memory.seen = if self.calm { self.view } else { memory.seen.toward(self.view, 1.0 - (-dt / 0.12).exp()) };
                }
                if memory.seen != self.view {
                    return Some(Action::request_redraw());
                }
                memory.last = None;
                (self.playing.is_some() && !self.calm).then(|| Action::request_redraw_at(*now + FRAME))
            }
            Event::Mouse(mouse::Event::WheelScrolled { delta }) => {
                let on = cursor.position_in(bounds)?;
                memory.seen = memory.seen.zoomed(1.25f32.powf(steps(*delta).clamp(-3.0, 3.0)), on, size);
                Some(Action::publish(Message::Map(memory.seen)).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                let on = cursor.position_in(bounds)?;
                memory.grip = Some((on, on));
                memory.moved = false;
                Some(Action::capture())
            }
            Event::Mouse(mouse::Event::CursorMoved { .. }) => {
                let (from, last) = memory.grip?;
                let on = cursor.position_from(bounds.position())?;
                // Ein Zittern beim Klicken ist noch kein Ziehen.
                memory.moved |= from.distance(on) > 4.0;
                if !memory.moved {
                    return None;
                }
                memory.seen = memory.seen.moved(on - last, size);
                memory.grip = Some((from, on));
                Some(Action::publish(Message::Map(memory.seen)).and_capture())
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                let (from, _) = memory.grip.take()?;
                if memory.moved { None } else { self.press(memory, from, size).map(Action::publish) }
            }
            Event::Touch(event) => self.touched(memory, event, bounds),
            _ => None,
        }
    }

    fn draw(&self, memory: &Memory, renderer: &cosmic::Renderer, theme: &cosmic::Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let size = bounds.size();
        let look = (memory.seen, self.stations.len(), self.query.to_owned(), Color::from(theme.cosmic().background(false).base));
        if memory.look.replace(Some(look.clone())) != Some(look) {
            memory.still.clear();
        }
        // Diese Ebene entsteht nur bei neuem Ausschnitt, nicht im Takt der Musik.
        let still = self.bubbles(memory, size, |bubbles| memory.still.draw(renderer, size, |frame| self.draw_still(frame, memory.seen, bubbles, theme)));
        let mut layers = vec![still];
        let playing = self.playing.and_then(|s| dots(std::slice::from_ref(s)).first().map(|dot| point(dot.at)));
        if let Some(at) = playing {
            let mut frame = Frame::new(renderer, size);
            let at = memory.seen.place(at, size);
            let colour = Color::from(theme.cosmic().warning.base);
            let time = if self.calm { 0.0 } else { memory.start.map_or(0.0, |start| start.elapsed().as_secs_f32()) };
            for i in 0..3 {
                let t = (time * 0.6 + i as f32 / 3.0).fract();
                frame.stroke(&Path::circle(at, 8.0 + 40.0 * t), Stroke::default().with_color(colour.scale_alpha(1.0 - t)).with_width(2.0));
            }
            let beat = self.pulse.now().map_or(0.0, |f| f.beat);
            frame.fill(&Path::circle(at, 6.0 + 3.0 * beat), colour);
            layers.push(frame.into_geometry());
        }
        layers
    }

    fn mouse_interaction(&self, memory: &Memory, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if memory.grip.is_some() && memory.moved {
            return mouse::Interaction::Grabbing;
        }
        let over = cursor.position_in(bounds).is_some_and(|on| self.press(memory, on, bounds.size()).is_some());
        if over { mouse::Interaction::Pointer } else { mouse::Interaction::default() }
    }
}

impl State {
    /// Manche Sender haben keinen Ort, darum stehen die Treffer auch als Reihe da.
    pub fn map<'a>(&'a self, field: Element<'a>) -> Element<'a> {
        let space = theme::spacing();
        let stations = self.found.as_deref().unwrap_or(&self.stations);
        let playing = self.now.station.as_ref().filter(|_| self.active());
        let map = Map { stations, query: self.map_query.trim(), view: self.view, pinch: self.pinch, playing, pulse: self.pulse.clone(), calm: self.calm };
        let t = self.texts;
        let whole = button::icon(sign(icons::MAP)).class(theme::Button::Standard).name(t.map_reset).tooltip(t.map_reset).on_press(Message::Map(View::default()));
        let whole = (!self.view.far()).then(|| container(whole).align_x(Alignment::End).width(Length::Fill).padding(space.space_xs));
        let hits = self.found.as_ref().map(|found| {
            if found.is_empty() {
                return text::body(t.search_empty).apply(container).padding(space.space_s).into();
            }
            let mut list = row::with_capacity(found.len().min(30)).spacing(space.space_xxs).padding([0, space.space_s]);
            for station in found.iter().take(30) {
                let content = row::with_capacity(2).push(self.logo(station, 32.0)).push(single(text::body(short(station)))).spacing(space.space_xxs).align_y(Alignment::Center);
                list = list.push(self.choice(station, Row::Other, content, |b| b.padding(space.space_xxs)));
            }
            strip(list)
        });
        column::with_capacity(3)
            .push(container(field).padding([space.space_xxs, space.space_s]))
            .push_maybe(hits)
            .push(stack(std::iter::once(Canvas::new(map).width(Length::Fill).height(Length::Fill).into()).chain(whole.map(Element::from))))
            .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SIZE: Size = Size::new(800.0, 600.0);

    #[test]
    fn the_country_stays_in_sight() {
        assert_eq!(View::default(), View::new(Point::new(99.0, -99.0), 0.2));
        let close = View::new(Point::new(99.0, -99.0), 8.0);
        assert!(close.centre.x < WIDTH && close.centre.y > 0.0);
        assert_eq!(MAX_ZOOM, View::new(MIDDLE, 1000.0).zoom);
    }

    #[test]
    fn zooming_keeps_the_place_under_the_pointer() {
        let from = View::new(MIDDLE, 4.0);
        let on = Point::new(300.0, 350.0);
        let world = |view: View| {
            let scale = view.scale(SIZE);
            Point::new(view.centre.x + (on.x - 400.0) / scale, view.centre.y + (on.y - 300.0) / scale)
        };
        assert!(world(from).distance(world(from.zoomed(2.0, on, SIZE))) < 1e-4);
    }

    #[test]
    fn two_fingers_zoom_and_one_still_taps() {
        let stations = crate::state::shipped().stations;
        let one: Vec<_> = stations.iter().filter(|s| s.canton == "BE").take(1).cloned().collect();
        let map = Map { stations: &one, query: "", view: View::default(), pinch: 1.0, playing: None, pulse: Pulse::default(), calm: true };
        let bounds = Rectangle::new(Point::new(50.0, 20.0), SIZE);
        let mut memory = Memory::default();
        let on = |at: Point| at + Vector::new(50.0, 20.0);
        let finger = touch::Finger;
        let send = |memory: &mut Memory, event| map.touched(memory, &event, bounds).and_then(|action| action.into_inner().0);

        let (a, b) = (Point::new(300.0, 300.0), Point::new(500.0, 300.0));
        assert!(send(&mut memory, touch::Event::FingerPressed { id: finger(1), position: on(a) }).is_none());
        assert!(send(&mut memory, touch::Event::FingerPressed { id: finger(2), position: on(b) }).is_none());
        send(&mut memory, touch::Event::FingerMoved { id: finger(1), position: on(Point::new(200.0, 300.0)) });
        let done = send(&mut memory, touch::Event::FingerMoved { id: finger(2), position: on(Point::new(600.0, 300.0)) });
        assert!(matches!(done, Some(Message::Map(view)) if (view.zoom - 2.0).abs() < 0.01), "{done:?}");
        for id in [1, 2] {
            assert!(send(&mut memory, touch::Event::FingerLifted { id: finger(id), position: on(a) }).is_none());
        }

        let mut memory = Memory::default();
        let dot = map.bubbles(&memory, SIZE, |b| View::default().place(b[0].at, SIZE));
        send(&mut memory, touch::Event::FingerPressed { id: finger(3), position: on(dot) });
        send(&mut memory, touch::Event::FingerMoved { id: finger(3), position: on(dot + Vector::new(4.0, 3.0)) });
        let done = send(&mut memory, touch::Event::FingerLifted { id: finger(3), position: on(dot) });
        assert!(matches!(done, Some(Message::Play(id)) if id == one[0].id));
    }

    #[test]
    fn flights_arrive() {
        let mut view = View::default();
        let to = View::new(Point::new(1.0, 1.0), 9.0);
        for _ in 0..200 {
            view = view.toward(to, 0.12);
        }
        assert_eq!(to, view);
    }

    #[test]
    fn a_click_picks_a_station_or_comes_closer() {
        let stations = crate::state::shipped().stations;
        let map = |stations| Map { stations, query: "", view: View::default(), pinch: 1.0, playing: None, pulse: Pulse::default(), calm: true };
        let one: Vec<_> = stations.iter().filter(|s| s.canton == "GR").take(1).cloned().collect();
        let memory = Memory::default();
        let at = map(&one).bubbles(&memory, SIZE, |b| View::default().place(b[0].at, SIZE));
        assert!(matches!(map(&one).press(&memory, at, SIZE), Some(Message::Play(id)) if id == one[0].id));
        assert!(map(&one).press(&memory, at + Vector::new(60.0, 0.0), SIZE).is_none());
        let memory = Memory::default();
        let at = map(&stations).bubbles(&memory, SIZE, |b| View::default().place(b.iter().max_by_key(|b| b.members.len()).unwrap().at, SIZE));
        assert!(matches!(map(&stations).press(&memory, at, SIZE), Some(Message::Map(view)) if view.zoom > 2.0));
    }
}
