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
    /// Die kräftigste Farbe des Bildes; keine bei Schwarzweiss.
    pub accent: Option<Color>,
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
    let accent = accent(&picture);
    Some(Logo { picture: Handle::from_rgba(picture.width(), picture.height(), picture.into_raw()), ground, floating, accent })
}

/// Die Farbe eines geladenen Bildes, etwa vom Titel eines Podcasts.
pub fn accent_of(data: &[u8]) -> Option<Color> {
    accent(&image::load_from_memory(data).ok()?.thumbnail(96, 96).into_rgba8())
}

/// Dieselbe Rechnung wie auf Android, damit ein Sender überall gleich leuchtet.
fn accent(picture: &RgbaImage) -> Option<Color> {
    let (mut weights, mut hues, mut colourful) = ([0f32; 24], [0f32; 24], 0f32);
    for pixel in picture.pixels().filter(|p| p[3] >= 128) {
        let [r, g, b, _] = pixel.0.map(|ink| f32::from(ink) / 255.0);
        // Grautöne und fast Schwarzes tragen keine Farbe.
        let Some((hue, range)) = hue(r, g, b).filter(|(_, range)| *range >= 0.18) else { continue };
        let bin = ((hue / 15.0) as usize).min(23);
        weights[bin] += range;
        hues[bin] += hue * range;
        colourful += range;
    }
    if colourful < picture.pixels().len() as f32 * 0.01 {
        return None;
    }
    let best = (0..24).max_by(|a, b| weights[*a].total_cmp(&weights[*b]))?;
    Some(hsl(hues[best] / weights[best], 0.62, 0.52))
}

/// Farbton in Grad und wie bunt; nichts bei Grau.
fn hue(r: f32, g: f32, b: f32) -> Option<(f32, f32)> {
    let high = r.max(g).max(b);
    let range = high - r.min(g).min(b);
    if range == 0.0 {
        return None;
    }
    let sixth = if high == r { ((g - b) / range).rem_euclid(6.0) } else if high == g { (b - r) / range + 2.0 } else { (r - g) / range + 4.0 };
    Some((sixth * 60.0, range))
}

fn hsl(hue: f32, saturation: f32, light: f32) -> Color {
    let part = |n: f32| {
        let k = (n + hue / 30.0).rem_euclid(12.0);
        light - saturation * light.min(1.0 - light) * (k - 3.0).min(9.0 - k).clamp(-1.0, 1.0)
    };
    Color::from_rgb(part(0.0), part(8.0), part(4.0))
}

/// Farbton von `accent` in der Helligkeit von `colour`: So bleibt der Kontrast der Systemfarben erhalten.
pub fn in_tone(colour: Color, accent: Color) -> Color {
    let light = (colour.r.max(colour.g).max(colour.b) + colour.r.min(colour.g).min(colour.b)) / 2.0;
    hue(accent.r, accent.g, accent.b).map_or(colour, |(hue, _)| hsl(hue, 0.6, light))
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

    /// Dieselben Fälle wie `AccentTest` auf Android.
    #[test]
    fn the_flower_takes_the_colour_of_the_logo() {
        let logo = RgbaImage::from_fn(80, 50, |x, _| if x % 4 == 0 { Rgba([0xB8, 0, 0x1C, 255]) } else { Rgba([255; 4]) });
        let red = accent(&logo).unwrap();
        assert!(red.r > 0.6 && red.g < 0.4 && red.b < 0.4, "{red:?}");
        assert_eq!(None, accent(&RgbaImage::from_fn(40, 40, |x, _| if x % 2 == 0 { Rgba([0, 0, 0, 255]) } else { Rgba([255; 4]) })));
        let light = |c: Color| (c.r.max(c.g).max(c.b) + c.r.min(c.g).min(c.b)) / 2.0;
        for system in [Color::from_rgb8(0xB0, 0xC6, 0xFF), Color::from_rgb8(0x2C, 0x46, 0x78), Color::from_rgb8(0x44, 0x5E, 0x91)] {
            let tone = in_tone(system, red);
            assert!((light(system) - light(tone)).abs() < 0.02 && tone.r > tone.g && tone.r > tone.b);
        }
        assert_eq!(Color::WHITE, in_tone(Color::WHITE, Color::from_rgb(0.5, 0.5, 0.5)));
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
