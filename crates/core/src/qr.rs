//! QR-Codes aus dem Bild der Kamera lesen.
use rxing::common::HybridBinarizer;
use rxing::qrcode::cpp_port::QrReader;
use rxing::{BinaryBitmap, DecodeHints, Luma8LuminanceSource, Reader};

/// Text eines Codes in einem Graustufenbild. `stride`: Bytes pro Zeile, oft mehr als `width`.
pub fn read(luma: &[u8], width: usize, height: usize, stride: usize) -> Option<String> {
    let mut tight = Vec::with_capacity(width * height);
    for y in 0..height {
        // Die letzte Zeile darf kürzer sein; was fehlt, gilt als weiss.
        let row = luma.get(y * stride..).unwrap_or_default();
        tight.extend_from_slice(&row[..width.min(row.len())]);
        tight.resize((y + 1) * width, u8::MAX);
    }
    let source = Luma8LuminanceSource::new(tight, width.try_into().ok()?, height.try_into().ok()?).ok()?;
    // Gründlich, weil jemand das Handy hält und wartet; ein Bild dauert trotzdem nur wenige Millisekunden.
    let hints = DecodeHints { TryHarder: Some(true), ..Default::default() };
    // Kein Code im Bild ist der Normalfall, bis die Kamera richtig steht.
    let found = QrReader.decode_with_hints(&mut BinaryBitmap::new(HybridBinarizer::new(source)), &hints).ok()?;
    Some(found.getText().to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    const WIDTH: usize = 1280;
    const HEIGHT: usize = 960;
    const STRIDE: usize = 1344;

    /// Wie von Hand vor einen Bildschirm gehalten: gedreht, schräg, etwas unscharf, mit Rauschen und dunklem Rand.
    /// `size`: Bildpunkte pro Kästchen. Die Zeilen sind breiter als das Bild, die letzte ist abgeschnitten.
    fn photo(text: &str, turn: f32, size: f32) -> Vec<u8> {
        let code = qrcode::QrCode::with_error_correction_level(text, qrcode::EcLevel::L).unwrap();
        let (side, colors) = (code.width() as f32, code.to_colors());
        let (sin, cos) = turn.to_radians().sin_cos();
        let light = |x: f32, y: f32| {
            let (dx, dy) = (x - 650.4, y - 470.2);
            let far = size * (1.0 + dx / 3000.0);
            let (u, v) = ((dx * cos + dy * sin) / far + side / 2.0, (dy * cos - dx * sin) / far + side / 2.0);
            let within = |edge: f32| [u, v].iter().all(|at| *at >= -edge && *at < side + edge);
            match (within(0.0), within(4.0)) {
                (true, _) if colors[v as usize * code.width() + u as usize] == qrcode::Color::Dark => 45.0,
                (_, true) => 225.0,
                _ => 35.0,
            }
        };
        let mut noise = 88_172_645_463_325_252u64;
        let mut image = vec![0; STRIDE * (HEIGHT - 1) + WIDTH];
        for (i, pixel) in image.iter_mut().enumerate().filter(|(i, _)| i % STRIDE < WIDTH) {
            let (x, y) = ((i % STRIDE) as f32, (i / STRIDE) as f32);
            let blur = size * 0.2;
            let soft = [(-blur, -blur), (blur, -blur), (-blur, blur), (blur, blur)].map(|(a, b)| light(x + a, y + b));
            noise ^= noise << 13;
            noise ^= noise >> 7;
            noise ^= noise << 17;
            *pixel = (soft.iter().sum::<f32>() / 4.0) as u8 + (noise >> 60) as u8;
        }
        image
    }

    #[test]
    fn reads_the_link_as_a_camera_sees_it() {
        let link = format!("swissecho://verbinden/1/{}", "a7Kq-_".repeat(40));
        // Füllt der Code den Rahmen im Sucher, sind es etwa 12; bei 6 ist er halb so gross.
        for size in [6.0, 7.5, 10.0, 12.0] {
            for turn in [0.0, 7.0, 45.0, 93.0, 200.0] {
                assert_eq!(Some(link.clone()), read(&photo(&link, turn, size), WIDTH, HEIGHT, STRIDE), "{turn}° {size}");
            }
        }
    }

    #[test]
    fn nothing_to_read_is_no_error() {
        assert_eq!(None, read(&[], WIDTH, HEIGHT, STRIDE));
        assert_eq!(None, read(&[], 0, 0, 0));
        assert_eq!(None, read(&vec![90; WIDTH * HEIGHT], WIDTH, HEIGHT, WIDTH));
    }
}
