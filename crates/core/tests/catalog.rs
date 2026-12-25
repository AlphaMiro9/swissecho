//! Prüft den ausgelieferten Katalog.
use std::collections::HashSet;
use swissecho_core::{search, Catalog, Filter};

#[test]
fn shipped_catalog_is_usable() {
    let json = include_str!("../../../android/app/src/main/assets/catalog.json");
    let catalog = Catalog::from_json(json).unwrap();
    assert!(catalog.stations.len() > 400);
    let ids: HashSet<_> = catalog.stations.iter().map(|s| &s.id).collect();
    assert_eq!(ids.len(), catalog.stations.len(), "IDs müssen eindeutig sein");
    for query in ["srf 1", "couleur", "rete uno", "rtr", "swiss jazz", "pilatus", "zurisee"] {
        let filter = Filter { query: query.into(), ..Default::default() };
        let hit = search(&catalog.stations, &filter);
        println!("{query}: {:?}", hit.first().map(|s| (&s.name, &s.url)));
        assert!(!hit.is_empty(), "kein Treffer für {query}");
    }
}

#[test]
fn public_broadcasters_sit_where_their_studios_are() {
    let json = include_str!("../../../android/app/src/main/assets/catalog.json");
    let catalog = Catalog::from_json(json).unwrap();
    let canton = |name: &str| {
        catalog.stations.iter().find(|s| s.name == name).unwrap_or_else(|| panic!("{name} fehlt")).canton.clone()
    };
    assert_eq!(canton("Radio SRF 3"), "ZH");
    assert_eq!(canton("Radio SRF 2 Kultur"), "BS");
    assert_eq!(canton("RTS La Première"), "VD");
    assert_eq!(canton("RSI Rete Uno"), "TI");
    assert_eq!(canton("Radio Swiss Pop"), "");
}
