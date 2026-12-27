//! Das Testvideo wird mit jedem Bild um eine Stufe heller: 150 Bilder, 25 je Sekunde, jede zweite Sekunde ein ganzes Bild.
//! Es ist selbst gemacht, und seine Bilder liegen wie bei echten Podcasts nicht in der Reihenfolge, in der man sie sieht.
use std::io::Cursor;

use swissecho_video::{Decoder, File, Picture, Unit, units};

const PIECES: &[u8] = include_bytes!("data/bild.mp4");
const STREAM: &[u8] = include_bytes!("data/film.ts");
const FILE: &[u8] = include_bytes!("data/film.mp4");

/// Welches Bild es ist.
fn number(picture: &Picture) -> usize {
    assert_eq!((160, 96, 160 * 96 * 3 / 2), (picture.width, picture.height, picture.planes.len()));
    let light = &picture.planes[..160 * 96];
    (light.iter().map(|p| usize::from(*p)).sum::<usize>() as f64 / light.len() as f64).round() as usize - 30
}

fn seen(list: &[Unit]) -> Vec<(usize, f64)> {
    let mut decoder = Decoder::new().unwrap();
    let mut out: Vec<_> = list.iter().filter_map(|unit| decoder.decode(unit, 0.0)).collect();
    out.extend(decoder.rest());
    out.iter().map(|picture| (number(picture), picture.time)).collect()
}

fn check(found: &[(usize, f64)], first: usize, count: usize) {
    assert_eq!((first..first + count).collect::<Vec<_>>(), found.iter().map(|f| f.0).collect::<Vec<_>>());
    for (i, (_, time)) in found.iter().enumerate() {
        assert!((time - i as f64 * 0.04).abs() < 0.001, "{i}: {time}");
    }
}

#[test]
fn every_picture_comes_in_order_and_on_time() {
    check(&seen(&units(PIECES.to_vec()).unwrap()), 0, 150);
    check(&seen(&units(STREAM.to_vec()).unwrap()), 0, 150);
    // Nur Kopf und zweites Stück: Die Zeiten zählen ab dessen Beginn.
    let second = [&PIECES[..893], &PIECES[3794..5931]].concat();
    check(&seen(&units(second).unwrap()), 50, 50);
}

#[test]
fn a_file_goes_on_at_the_next_whole_picture() {
    let mut file = File::open(Box::new(Cursor::new(FILE))).unwrap();
    file.seek(2.5).unwrap();
    let mut decoder = Decoder::new().unwrap();
    let first = std::iter::from_fn(|| file.next()).find_map(|unit| decoder.decode(&unit, 0.0)).unwrap();
    assert_eq!(100, number(&first));
    assert!((first.time - 4.0).abs() < 0.05, "{}", first.time);
}

#[test]
fn damage_is_an_error_but_never_a_crash() {
    assert!(units(Vec::new()).is_err() && units(b"<html>".to_vec()).is_err() && units(vec![0x47; 1000]).is_err());
    for (data, step) in [(PIECES, 37), (STREAM, 811)] {
        for at in (0..data.len()).step_by(step) {
            let mut bad = data.to_vec();
            bad[at] ^= 0xFF;
            if let Ok(list) = units(bad) {
                let mut decoder = Decoder::new().unwrap();
                list.iter().for_each(|unit| drop(decoder.decode(unit, 0.0)));
            }
        }
    }
}
