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
    /// Grund für ein freigestelltes Zeichen; ein schwarzes verschwände sonst auf dunklen Seiten.
    pub ground: Option<Color>,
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

fn load(name: &str) -> Option<Logo> {
    let picture = image::load_from_memory_with_format(LOGOS.get_file(name)?.contents(), ImageFormat::WebP).ok()?.into_rgba8();
    let ground = ground(&picture);
    Some(Logo { picture: Handle::from_rgba(picture.width(), picture.height(), picture.into_raw()), ground })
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
        for station in crate::page::stations().iter().filter(|s| !s.logo.is_empty()) {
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
