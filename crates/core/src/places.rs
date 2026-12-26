//! Wo ein Sender zu Hause ist und welche in der Nähe liegen.
use crate::Station;
use std::collections::HashSet;

/// Kantonshauptorte (Länge, Breite) als Ersatz für Sender ohne Koordinaten.
pub const CANTONS: [(&str, f64, f64); 26] = [
    ("ZH", 8.54, 47.38), ("BE", 7.45, 46.95), ("LU", 8.31, 47.05), ("UR", 8.64, 46.88), ("SZ", 8.65, 47.02),
    ("OW", 8.25, 46.90), ("NW", 8.37, 46.96), ("GL", 9.07, 47.04), ("ZG", 8.52, 47.17), ("FR", 7.16, 46.81),
    ("SO", 7.54, 47.21), ("BS", 7.59, 47.56), ("BL", 7.73, 47.48), ("SH", 8.63, 47.70), ("AR", 9.28, 47.39),
    ("AI", 9.41, 47.33), ("SG", 9.38, 47.42), ("GR", 9.53, 46.85), ("AG", 8.05, 47.39), ("TG", 8.90, 47.56),
    ("TI", 9.02, 46.19), ("VD", 6.63, 46.52), ("VS", 7.36, 46.23), ("NE", 6.93, 46.99), ("GE", 6.14, 46.20),
    ("JU", 7.34, 47.37),
];

fn capital(canton: &str) -> Option<(f64, f64)> {
    CANTONS.iter().find(|c| c.0 == canton).map(|c| (c.1, c.2))
}

/// Länge und Breite des Senders, sonst die seines Kantons.
pub fn position(station: &Station) -> Option<(f64, f64)> {
    station.lon.zip(station.lat).or_else(|| capital(&station.canton))
}

/// Entfernung in Kilometern; für die Schweiz genügt die ebene Näherung.
fn kilometres(a: (f64, f64), b: (f64, f64)) -> f64 {
    ((a.0 - b.0) * 76.0).hypot((a.1 - b.1) * 111.0)
}

fn families<'a>(stations: impl Iterator<Item = &'a Station>) -> Vec<&'a Station> {
    let mut seen = HashSet::new();
    stations.filter(|s| seen.insert(s.family())).collect()
}

/// Sender des Kantons in der gegebenen Reihenfolge; sind es wenige, wächst der Umkreis um den Hauptort.
pub fn near<'a>(stations: &'a [Station], canton: &str, count: usize) -> Vec<&'a Station> {
    let own: Vec<_> = stations.iter().filter(|s| s.canton == canton).collect();
    let Some(centre) = capital(canton) else { return Vec::new() };
    let mut found = Vec::new();
    if own.len() >= count / 2 {
        found = families(own.into_iter());
    } else {
        for radius in [25.0, 45.0, 80.0] {
            found = families(stations.iter().filter(|s| position(s).is_some_and(|p| kilometres(p, centre) <= radius)));
            if found.len() >= count / 2 {
                break;
            }
        }
    }
    found.truncate(count);
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn station(id: &str, canton: &str, at: Option<(f64, f64)>) -> Station {
        Station {
            id: id.into(),
            name: format!("Sender {id}"),
            canton: canton.into(),
            lon: at.map(|p| p.0),
            lat: at.map(|p| p.1),
            ..Default::default()
        }
    }

    #[test]
    fn nearby_keeps_order_and_radius() {
        let all = [
            station("genf", "GE", Some((6.14, 46.2))),
            station("bern", "BE", None),
            station("thun", "BE", Some((7.63, 46.75))),
            station("koeniz", "", Some((7.41, 46.92))),
        ];
        let ids = |canton, count| near(&all, canton, count).iter().map(|s| s.id.as_str()).collect::<Vec<_>>();
        assert_eq!(vec!["bern", "thun", "koeniz"], ids("BE", 12));
        // Genug eigene: Dann bleibt es beim Kanton.
        assert_eq!(vec!["bern", "thun"], ids("BE", 4));
        assert!(ids("XX", 12).is_empty());
    }
}
