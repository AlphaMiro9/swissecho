//! Die Blüte zur Musik: drei Lagen, die langsam gegeneinander drehen und mit der Musik atmen. Von ihr lösen sich Wellen
//! in derselben Form. Jeder Sender hat seine Blüte, auf dem Handy dieselbe.
use std::f32::consts::TAU;
use std::time::{Duration, Instant};

use cosmic::iced::widget::canvas::{Action, Event, Frame, Geometry, Path, Program};
use cosmic::iced::{Color, Point, Rectangle, mouse, window};
use swissecho_engine::Pulse;

use crate::state::Message;

/// Dreissig Bilder je Sekunde wirken flüssig und lassen den Rechner kühl.
pub const FRAME: Duration = Duration::from_millis(33);
const POINTS: usize = 180;
const WAVES: usize = 5;
const WAVE_SECONDS: f32 = 1.9;
/// Zahl der Blütenblätter und wie tief sie eingeschnitten sind.
const FLOWERS: [(f32, f32); 6] = [(8.0, 0.075), (9.0, 0.07), (10.0, 0.06), (7.0, 0.08), (12.0, 0.05), (6.0, 0.085)];

pub struct Ring<'a> {
    pub station: &'a str,
    pub playing: bool,
    pub pulse: Pulse,
    pub calm: bool,
}

/// Macht aus einem Pegel einen sichtbaren Ausschlag von 0 bis 1. Radiomusik ist stark verdichtet und schwankt kaum;
/// darum zählt nicht der Pegel, sondern seine Lage zwischen leise und laut der letzten Sekunden.
struct Level {
    attack: f32,
    release: f32,
    low: f32,
    high: f32,
    value: f32,
}

impl Level {
    fn new(attack: f32, release: f32) -> Self {
        Level { attack, release, low: 1.0, high: 0.0, value: 0.0 }
    }

    fn step(&mut self, level: f32, dt: f32) {
        let toward = |from: f32, to: f32, time: f32| from + (to - from) * (1.0 - (-dt / time).exp());
        self.low = level.min(toward(self.low, level, 3.0));
        self.high = level.max(toward(self.high, level, 6.0));
        // Mindestspanne, damit Rauschen und Stille nicht aufgeblasen werden.
        let place = ((level - self.low) / (self.high - self.low).max(0.16)).clamp(0.0, 1.0);
        let target = place.powf(1.7) * (self.high / 0.35).min(1.0);
        self.value = toward(self.value, target, if target > self.value { self.attack } else { self.release });
    }
}

pub struct Bloom {
    last: Option<Instant>,
    /// Sekunden, in denen die Blüte sich bewegt hat.
    time: f32,
    /// 0 steht, 1 lebt.
    alive: f32,
    levels: [Level; 3],
    /// Je Welle Startzeit und Stärke.
    waves: [(f32, f32); WAVES],
    waved: f32,
    beat: f32,
    from: (f32, f32),
    to: (f32, f32),
    blend: f32,
}

impl Default for Bloom {
    fn default() -> Self {
        Bloom {
            last: None,
            time: 0.0,
            alive: 0.0,
            levels: [Level::new(0.05, 0.35), Level::new(0.08, 0.45), Level::new(0.07, 0.35)],
            waves: [(-99.0, 0.0); WAVES],
            waved: -99.0,
            beat: 0.0,
            from: (0.0, 0.0),
            to: (0.0, 0.0),
            blend: 1.0,
        }
    }
}

/// Dieselbe Rechnung wie auf Android, damit ein Sender überall gleich blüht.
fn flower(station: &str) -> (f32, f32) {
    let hash = station.encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c.into()));
    FLOWERS[hash.rem_euclid(FLOWERS.len() as i32) as usize]
}

impl Bloom {
    fn step(&mut self, ring: &Ring, now: Instant) {
        let dt = self.last.replace(now).map_or(0.0, |last| (now - last).as_secs_f32().min(0.1));
        let target = flower(ring.station);
        if target != self.to {
            self.from = if self.to.0 == 0.0 { target } else { self.to };
            self.to = target;
            self.blend = 0.0;
        }
        self.blend = (self.blend + dt / 0.5).min(1.0);
        self.alive = (self.alive + if ring.playing { dt } else { -dt } / 0.9).clamp(0.0, 1.0);
        if ring.calm {
            self.blend = 1.0;
            self.alive = 0.0;
            return;
        }
        let frame = ring.pulse.now().unwrap_or_default();
        self.time += dt;
        for (level, value) in self.levels.iter_mut().zip([frame.bass, frame.mid, frame.high]) {
            level.step(value, dt);
        }
        // Jeder kräftige Schlag löst eine Welle; ohne Schläge kommt trotzdem ab und zu eine.
        let hit = frame.beat > 0.95 && self.beat <= 0.95;
        self.beat = frame.beat;
        let since = self.time - self.waved;
        if ring.playing && (hit && since > 0.4 || since > 2.4) {
            let power = if hit { 0.55 + 0.45 * (frame.bass * 0.6 + frame.mid * 0.4).clamp(0.0, 1.0) } else { 0.25 };
            self.waves.rotate_right(1);
            self.waves[0] = (self.time, power);
            self.waved = self.time;
        }
    }

    fn path(&self, centre: Point, radius: f32, depth: f32, turn: f32) -> Path {
        let blend = self.blend * self.blend * (3.0 - 2.0 * self.blend);
        Path::new(|path| {
            for i in 0..POINTS {
                let t = i as f32 * TAU / POINTS as f32;
                let (a, b) = (self.from.1 * (self.from.0 * t).cos(), self.to.1 * (self.to.0 * t).cos());
                let r = radius * (1.0 + depth * (a + (b - a) * blend));
                let at = Point::new(centre.x + r * (t + turn).cos(), centre.y + r * (t + turn).sin());
                if i == 0 { path.move_to(at) } else { path.line_to(at) }
            }
            path.close();
        })
    }
}

fn mix(a: Color, b: Color, part: f32) -> Color {
    let one = |a: f32, b: f32| a + (b - a) * part;
    Color::from_rgb(one(a.r, b.r), one(a.g, b.g), one(a.b, b.b))
}

impl Program<Message, cosmic::Theme, cosmic::Renderer> for Ring<'_> {
    type State = Bloom;

    fn update(&self, bloom: &mut Bloom, event: &Event, _: Rectangle, _: mouse::Cursor) -> Option<Action<Message>> {
        let Event::Window(window::Event::RedrawRequested(now)) = event else { return None };
        bloom.step(self, *now);
        let moving = !self.calm && (self.playing || bloom.alive > 0.0) || bloom.blend < 1.0;
        if !moving {
            bloom.last = None;
        }
        moving.then(|| Action::request_redraw_at(*now + FRAME))
    }

    fn draw(&self, bloom: &Bloom, renderer: &cosmic::Renderer, theme: &cosmic::Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let side = frame.width().min(frame.height());
        let centre = frame.center();
        let colours = theme.cosmic();
        let accent = Color::from(colours.accent.base);
        let ground = Color::from(colours.primary(false).base);
        let (outer, middle, inner) = (mix(ground, accent, 0.28), mix(ground, accent, 0.58), accent);
        let time = bloom.time;
        for (i, (born, power)) in bloom.waves.iter().enumerate() {
            let now = (time - born) / WAVE_SECONDS;
            if (0.0..=1.0).contains(&now) {
                let out = 1.0 - (1.0 - now) * (1.0 - now);
                let fade = (1.0 - now) * (0.25 + 0.45 * power) * bloom.alive;
                let path = bloom.path(centre, side * (0.36 + (0.10 + 0.12 * power) * out), 1.0, time * 0.06);
                frame.fill(&path, if i % 2 == 0 { inner } else { middle }.scale_alpha(fade));
            }
        }
        // Aussen der Bass, in der Mitte die Stimmen, innen die Höhen: Jede Lage schlägt für sich aus.
        let [b, m, h] = [0, 1, 2].map(|i| bloom.levels[i].value * bloom.alive);
        frame.fill(&bloom.path(centre, side * (0.365 + 0.058 * b), 1.0 + 0.6 * b, time * 0.08), outer);
        frame.fill(&bloom.path(centre, side * (0.32 + 0.040 * m), 1.0 + 0.6 * m, -time * 0.11), middle);
        frame.fill(&bloom.path(centre, side * (0.272 + 0.024 * h), 0.8 + 0.5 * h, time * 0.14), inner);
        vec![frame.into_geometry()]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loud_beats_show_and_steady_noise_does_not() {
        let mut level = Level::new(0.05, 0.35);
        for _ in 0..300 {
            level.step(0.5, 0.02);
        }
        assert!(level.value < 0.05, "{}", level.value);
        for _ in 0..10 {
            level.step(0.9, 0.02);
        }
        assert!(level.value > 0.7, "{}", level.value);
    }

    #[test]
    fn reduced_motion_stands_still() {
        let mut bloom = Bloom::default();
        let ring = Ring { station: "srf-1", playing: true, pulse: Pulse::default(), calm: true };
        let now = Instant::now();
        bloom.step(&ring, now);
        bloom.step(&ring, now + Duration::from_secs(1));
        assert_eq!((0.0, 0.0, 1.0), (bloom.time, bloom.alive, bloom.blend));
        assert_eq!(FLOWERS[("srf-1".encode_utf16().fold(0i32, |h, c| h.wrapping_mul(31).wrapping_add(c.into()))).rem_euclid(6) as usize], bloom.to);
    }
}
