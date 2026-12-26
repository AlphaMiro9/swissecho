//! Sender auf der Karte: Was zu dicht liegt, wird eine Blase mit Anzahl.
use std::collections::HashMap;

use crate::places::position;
use crate::Station;

/// Auf 47° Breite ist ein Längengrad rund 0,68 Breitengrade lang.
const ASPECT: f64 = 0.68;
/// Freier Rand zwischen zwei Blasen in Bildpunkten.
const GAP: f64 = 3.0;

type Point = (f64, f64);

/// Kartenkoordinaten: Breitengrade als Einheit, Ursprung oben links.
pub fn world(lon: f64, lat: f64) -> Point {
    ((lon - 5.92) * ASPECT, 47.84 - lat)
}

#[derive(Clone, Debug)]
pub struct Dot<'a> {
    pub station: &'a Station,
    pub at: Point,
}

#[derive(Clone, Debug)]
pub struct Cluster<'a> {
    pub at: Point,
    pub members: Vec<Dot<'a>>,
}

pub fn dots(stations: &[Station]) -> Vec<Dot<'_>> {
    let dot = |station| {
        let (lon, lat) = position(station)?;
        if station.lon.is_some() && station.lat.is_some() {
            return Some(Dot { station, at: world(lon, lat) });
        }
        // Fest gestreut, damit Sender desselben Orts einzeln antippbar sind.
        let hash = station.id.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3));
        let part = |shift: u32| ((hash >> shift) & 0xffff) as f64 / 65_536.0 - 0.5;
        Some(Dot { station, at: world(lon + part(16) * 0.16, lat + part(40) * 0.11) })
    };
    stations.iter().filter_map(dot).collect()
}

fn distance(a: Point, b: Point) -> f64 {
    (a.0 - b.0).hypot(a.1 - b.1)
}

fn centred(members: Vec<Dot>) -> Cluster {
    let count = members.len() as f64;
    let sum = members.iter().fold((0.0, 0.0), |sum, d| (sum.0 + d.at.0, sum.1 + d.at.1));
    Cluster { at: (sum.0 / count, sum.1 / count), members }
}

/// Fasst Punkte zusammen, die näher als `limit` beieinander liegen.
pub fn cluster<'a>(dots: Vec<Dot<'a>>, limit: f64) -> Vec<Cluster<'a>> {
    let mut cells: HashMap<(i32, i32), Vec<usize>> = HashMap::new();
    let mut groups: Vec<Vec<Dot>> = Vec::new();
    for dot in dots {
        let (x, y) = ((dot.at.0 / limit).floor() as i32, (dot.at.1 / limit).floor() as i32);
        let near = (-1..=1)
            .flat_map(|dx| (-1..=1).map(move |dy| (x + dx, y + dy)))
            .filter_map(|cell| cells.get(&cell))
            .flatten()
            .copied()
            .find(|&g| distance(groups[g][0].at, dot.at) < limit);
        match near {
            Some(group) => groups[group].push(dot),
            None => {
                cells.entry((x, y)).or_default().push(groups.len());
                groups.push(vec![dot]);
            }
        }
    }
    groups.into_iter().map(centred).collect()
}

/// Radius einer Blase in Bildpunkten.
pub fn bubble(members: usize) -> f64 {
    if members == 1 { 7.0 } else { 13.0 + (members as f64).sqrt().min(9.0) }
}

/// Legt Blasen zusammen, bis sich keine zwei mehr berühren; `unit` ist ein Bildpunkt in Kartenkoordinaten.
pub fn untangle<'a>(mut open: Vec<Cluster<'a>>, unit: f64) -> Vec<Cluster<'a>> {
    let mut i = 0;
    while i < open.len() {
        let a = &open[i];
        let touches = |b: &Cluster| distance(a.at, b.at) < (bubble(a.members.len()) + bubble(b.members.len()) + GAP) * unit;
        let Some(j) = (0..open.len()).find(|&j| j != i && touches(&open[j])) else {
            i += 1;
            continue;
        };
        let mut members = open.remove(i.max(j)).members;
        members.append(&mut open[i.min(j)].members);
        open[i.min(j)] = centred(members);
        // Die neue Blase ist grösser und liegt anders: von vorn prüfen.
        i = 0;
    }
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Einfache Zufallsfolge, damit der Test immer dasselbe prüft.
    fn random(state: &mut u64, below: f64) -> f64 {
        *state = state.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (*state >> 40) as f64 / (1u64 << 24) as f64 * below
    }

    #[test]
    fn bubbles_never_overlap_and_keep_every_station() {
        let station = Station::default();
        let mut state = 7;
        for _ in 0..50 {
            let start: Vec<Cluster> = (0..60)
                .map(|_| {
                    let at = (random(&mut state, 400.0), random(&mut state, 250.0));
                    let count = 1 + random(&mut state, 12.0) as usize;
                    Cluster { at, members: vec![Dot { station: &station, at }; count] }
                })
                .collect();
            let all = |list: &[Cluster]| list.iter().map(|c| c.members.len()).sum::<usize>();
            let before = all(&start);
            let done = untangle(start, 1.0);
            assert_eq!(before, all(&done));
            for (i, a) in done.iter().enumerate() {
                for b in &done[i + 1..] {
                    assert!(distance(a.at, b.at) >= bubble(a.members.len()) + bubble(b.members.len()));
                }
            }
        }
    }

    #[test]
    fn neighbours_join_and_far_stations_stay_alone() {
        let at = |id: &str, canton: &str| Station { id: id.into(), canton: canton.into(), ..Default::default() };
        let stations = [at("a", "ZH"), at("b", "ZH"), at("c", "GE"), at("ohne", "")];
        let dots = dots(&stations);
        assert_eq!(3, dots.len());
        assert_ne!(dots[0].at, dots[1].at);
        let sizes: Vec<_> = cluster(dots, 0.3).iter().map(|c| c.members.len()).collect();
        assert_eq!(vec![2, 1], sizes);
    }
}
