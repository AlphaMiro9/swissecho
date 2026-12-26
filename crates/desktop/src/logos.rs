//! Die Logos stecken im Programm, damit sie auch beim ersten Start ohne Netz da sind.
use std::cell::RefCell;
use std::collections::HashMap;

use cosmic::iced::Color;
use cosmic::widget::image::Handle;
use image::{ImageFormat, RgbaImage};
use include_dir::{Dir, include_dir};
use swissecho_core::Station;

static LOGOS: Dir = include_dir!("$CARGO_MANIFEST_DIR/../../android/app/src/main/assets/logos");

/// Dieselben zwei Gründe wie auf Android: Beide heben sich von hellen wie von dunklen Seiten ab.
const LIGHT: Color = Color::WHITE;
const DARK: Color = Color::from_rgb8(0x34, 0x33, 0x3B);

#[derive(Clone)]
pub struct Logo {
    pub picture: Handle,
    /// Farbe rund um das Bild: für ein freigestelltes Zeichen eine, auf der es sich abhebt, sonst die seines Randes.
    pub ground: Option<Color>,
    /// Ein freigestelltes Zeichen braucht etwas Luft ringsum.
    pub floating: bool,
}

/// Merkt sich die entpackten Bilder, sonst geschähe das bei jedem Zeichnen neu.
#[derive(Default)]
pub struct Logos(RefCell<HashMap<String, Option<Logo>>>);

impl Logos {
    pub fn get(&self, station: &Station) -> Option<Logo> {
        if station.logo.is_empty() {
            return None;
        }
        self.0.borrow_mut().entry(station.logo.clone()).or_insert_with(|| load(&station.logo)).clone()
    }
}

/// Das Logo als PNG, für die Anzeige des Systems.
pub fn png(name: &str) -> Option<Vec<u8>> {
    let picture = image::load_from_memory_with_format(LOGOS.get_file(name)?.contents(), ImageFormat::WebP).ok()?;
    let mut out = std::io::Cursor::new(Vec::new());
    picture.write_to(&mut out, ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

fn load(name: &str) -> Option<Logo> {
    let picture = image::load_from_memory_with_format(LOGOS.get_file(name)?.contents(), ImageFormat::WebP).ok()?.into_rgba8();
    let ground = ground(&picture);
    let floating = ground.is_some();
    let ground = ground.or_else(|| edge(&picture));
    Some(Logo { picture: Handle::from_rgba(picture.width(), picture.height(), picture.into_raw()), ground, floating })
}

/// Die Farbe des Randes, sofern er ringsum dieselbe hat.
fn edge(picture: &RgbaImage) -> Option<Color> {
    let (w, h) = (picture.width(), picture.height());
    let rim = (0..w).flat_map(|x| [(x, 1), (x, h - 2)]).chain((0..h).flat_map(|y| [(1, y), (w - 2, y)]));
    let mut inks = rim.map(|(x, y)| picture.get_pixel(x, y).0).filter(|p| p[3] > 250);
    let first = inks.next()?;
    let same = inks.all(|p| p.iter().zip(first).all(|(a, b)| a.abs_diff(b) < 14));
    same.then(|| Color::from_rgb8(first[0], first[1], first[2]))
}

/// Heller Grund für dunkle Zeichen, dunkler für helle; keiner, wenn das Logo die Kachel selbst füllt.
fn ground(picture: &RgbaImage) -> Option<Color> {
    let clear = picture.pixels().filter(|p| p[3] < 60).count();
    // Abgerundete Ecken allein machen noch kein freigestelltes Zeichen.
    if clear * 10 < picture.pixels().len() {
        return None;
    }
    let (mut light, mut weight) = (0.0, 0.0);
    for pixel in picture.pixels() {
        let [red, green, blue, alpha] = pixel.0.map(|v| f64::from(v) / 255.0);
        light += alpha * (0.299 * red + 0.587 * green + 0.114 * blue);
        weight += alpha;
    }
    Some(if light > 0.62 * weight { DARK } else { LIGHT })
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn every_named_logo_exists_and_can_be_read() {
        for station in crate::state::shipped().stations.iter().filter(|s| !s.logo.is_empty()) {
            assert!(load(&station.logo).is_some(), "{}: {}", station.name, station.logo);
        }
    }

    #[test]
    fn cut_out_signs_get_a_ground_they_stand_out_from() {
        let sign = |ink: u8, share: u32| {
            RgbaImage::from_fn(10, 10, |_, y| if y < share { Rgba([ink, ink, ink, 255]) } else { Rgba([0, 0, 0, 0]) })
        };
        assert_eq!(Some(LIGHT), ground(&sign(0, 5)));
        assert_eq!(Some(DARK), ground(&sign(255, 5)));
        assert_eq!(None, ground(&sign(0, 10)));
    }
}
