//! Wie sich die App ausserhalb ihres Fensters zeigt: Medientasten, Symbol in der Leiste, wach halten.
use std::path::PathBuf;

use crate::state::State;
use crate::texts::Texts;

/// Was das System wissen muss. Windows regelt die Lautstärke selbst, die Leiste dort kennt darum weniger Befehle.
#[cfg_attr(windows, allow(dead_code))]
#[derive(Clone)]
pub struct Face {
    pub texts: &'static Texts,
    /// Was im Player steht; ohne bekommt eine andere App die Medientasten.
    pub now: Option<Now>,
    pub playing: bool,
    /// Ob der Wecker läutet.
    pub alarm: bool,
    /// Nicht von selbst schlafen gehen. Der Bildschirm darf dunkel werden.
    pub awake: bool,
    /// Bei einem Video bleibt auch er hell.
    pub watching: bool,
    pub volume: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Now {
    pub title: String,
    pub detail: String,
    pub picture: Option<PathBuf>,
    /// Sekunden; ohne Länge läuft ein Sender.
    pub length: u32,
    pub position: u32,
    pub speed: f64,
    /// Ob es einen nächsten und vorigen Sender gibt.
    pub dial: bool,
}

/// Was jemand ausserhalb des Fensters drückt.
#[cfg_attr(windows, allow(dead_code))]
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    /// Das Fenster zeigen. Unter Wayland darf es nur mit einer Erlaubnis nach vorn.
    Show(Option<String>),
    Toggle,
    Play,
    Pause,
    /// So viele Sender weiter.
    Dial(i32),
    Jump(f32),
    Seek(f32),
    Volume(f32),
    Snooze,
    Quit,
}

impl State {
    pub fn face(&self, picture: Option<PathBuf>) -> Face {
        let station = self.now.station.as_ref();
        let title = self.title();
        let live = self.clip.is_none();
        let now = (self.now.phase != swissecho_engine::Phase::Idle && !title.is_empty()).then(|| {
            // Beim Sender steht das Lied vorn, wie auf dem Handy.
            let song = self.song().filter(|_| live);
            Now {
                title: song.unwrap_or(title).into(),
                detail: match (&self.clip, song) {
                    (Some(clip), _) => clip.show.title.clone(),
                    (None, Some(_)) => station.map_or_else(String::new, |s| s.name.clone()),
                    (None, None) => self.airing().map_or_else(String::new, |a| a.title.clone()),
                },
                picture,
                length: if live { 0 } else { self.now.duration },
                position: if live { 0 } else { self.now.position },
                speed: if live { 1.0 } else { f64::from(self.settings().speed) / 100.0 },
                dial: live,
            }
        });
        Face { texts: self.texts, now, playing: self.active(), alarm: self.now.alarm, awake: self.active() || self.alarm_soon(), watching: self.active() && self.cinema.is_some(), volume: self.level() }
    }
}

/// Was im Menü des Symbols steht.
pub fn menu(face: &Face) -> Vec<(&'static str, Press)> {
    let t = face.texts;
    let mut list = Vec::new();
    if face.alarm {
        list.push((t.snooze, Press::Snooze));
        list.push((t.alarm_stop, Press::Pause));
    } else {
        list.push(if face.playing { (t.pause, Press::Pause) } else { (t.play, Press::Play) });
    }
    list.push((t.open_window, Press::Show(None)));
    list.push((t.quit, Press::Quit));
    list
}

/// Das Zeichen der App als Bildpunkte in RGBA.
pub fn symbol(side: u32) -> Vec<u8> {
    // Das Zeichen steckt im Programm; dass es sich malen lässt, belegt ein Test.
    let tree = resvg::usvg::Tree::from_data(crate::SYMBOL, &resvg::usvg::Options::default()).expect("Zeichen der App");
    let mut picture = resvg::tiny_skia::Pixmap::new(side, side).expect("Fläche");
    let scale = side as f32 / tree.size().width();
    resvg::render(&tree, resvg::tiny_skia::Transform::from_scale(scale, scale), &mut picture.as_mut());
    picture.pixels().iter().flat_map(|p| { let c = p.demultiply(); [c.red(), c.green(), c.blue(), c.alpha()] }).collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_symbol_can_be_drawn() {
        let picture = super::symbol(32);
        assert_eq!(32 * 32 * 4, picture.len());
        assert!(picture.chunks(4).filter(|p| p[3] > 200).count() > 200);
    }
}
