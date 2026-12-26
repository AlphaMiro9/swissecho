//! radio-browser.info ist offen: Jeder kann dort einen Eintrag "Radio SRF 3" mit fremder Adresse anlegen. Bekannte
//! Sender behalten darum ihre Server; ein Wechsel gilt erst, wenn ihn die Kurationsdatei unter `[[host]]` erlaubt.
use crate::{url_key, Curation, ALTERNATES};
use serde::Deserialize;
use std::collections::HashMap;
use swissecho_core::Station;

/// Erlaubt dem Sender mit genau diesem Namen weitere Server.
#[derive(Deserialize)]
pub struct Host {
    r#match: String,
    allow: Vec<String>,
}

/// Hier bekommt jeder einen eigenen Stream; derselbe Server heisst darum noch nicht derselbe Sender.
const OPEN: [&str; 8] =
    ["laut.fm", "zeno.fm", "radioking.com", "radioking.io", "radio.co", "radiojar.com", "caster.fm", "broadcast.radio"];

fn host(url: &str) -> String {
    let rest = url.split_once("://").map_or(url, |p| p.1);
    let authority = rest.split(['/', '?', '#', '\\']).next().unwrap_or("");
    // "https://stream.srg-ssr.ch@fremd.example" führt zu fremd.example.
    let name = authority.rsplit('@').next().unwrap_or("");
    name.split(':').next().unwrap_or("").to_lowercase()
}

fn addresses(s: &Station) -> impl Iterator<Item = &String> {
    std::iter::once(&s.url).chain(&s.alternates).chain(Some(&s.low).filter(|l| !l.is_empty()))
}

/// Die geprüften Fassungen der bekannten Sender.
pub struct Trust<'a> {
    known: HashMap<&'a str, &'a Station>,
    added: &'a [Station],
    hosts: &'a [Host],
}

impl<'a> Trust<'a> {
    /// `shipped` liegt im Repository und zählt mehr als `previous`, das der letzte Lauf selbst erzeugt hat.
    pub fn new(shipped: &'a [Station], previous: &'a [Station], curation: &'a Curation) -> Self {
        let mut known = HashMap::new();
        for list in [shipped, previous] {
            for s in list {
                known.entry(s.id.as_str()).or_insert(s);
            }
            for s in list {
                for alias in &s.aliases {
                    known.entry(alias.as_str()).or_insert(s);
                }
            }
        }
        Trust { known, added: &curation.add, hosts: &curation.host }
    }

    fn originals(&self, s: &Station) -> Vec<&'a Station> {
        std::iter::once(&s.id).chain(&s.aliases).filter_map(|id| self.known.get(id.as_str()).copied()).collect()
    }

    fn allows(&self, originals: &[&Station], url: &str) -> bool {
        let new = host(url);
        let open = OPEN.iter().any(|p| new == *p || new.ends_with(&format!(".{p}")));
        let same = |old: &String| if open { url_key(old) == url_key(url) } else { host(old) == new };
        originals.iter().any(|o| {
            addresses(o).any(same)
                || self.added.iter().filter(|a| a.id == o.id).flat_map(addresses).any(same)
                || self.hosts.iter().any(|h| h.r#match == o.name && h.allow.contains(&new))
        })
    }

    /// Darf `url` zu diesem Sender gehören? Neue Sender haben noch keine Vergangenheit.
    pub fn accepts(&self, s: &Station, url: &str) -> bool {
        let originals = self.originals(s);
        originals.is_empty() || self.allows(&originals, url)
    }

    /// Nimmt bekannten Sendern fremde Adressen wieder weg und nennt sie.
    pub fn guard(&self, list: &mut [Station]) -> Vec<String> {
        let mut refused = Vec::new();
        for s in list {
            let originals = self.originals(s);
            let Some(first) = originals.first() else { continue };
            let mut foreign = Vec::new();
            s.alternates.retain(|u| {
                let fine = self.allows(&originals, u);
                if !fine {
                    foreign.push(u.clone());
                }
                fine
            });
            if !self.allows(&originals, &s.url) {
                foreign.insert(0, s.url.clone());
                // Auch die übrigen Angaben stammen dann vom fremden Eintrag.
                let kept = std::mem::take(&mut s.alternates);
                *s = Station { id: s.id.clone(), aliases: std::mem::take(&mut s.aliases), popularity: first.popularity, ..(*first).clone() };
                for u in kept {
                    if u != s.url && !s.alternates.contains(&u) {
                        s.alternates.push(u);
                    }
                }
            } else if !foreign.is_empty() {
                // Fremde Adressen könnten die echten verdrängt haben.
                for u in std::iter::once(&first.url).chain(&first.alternates) {
                    if *u != s.url && !s.alternates.contains(u) {
                        s.alternates.push(u.clone());
                    }
                }
            }
            s.alternates.truncate(ALTERNATES);
            refused.extend(foreign.into_iter().map(|u| format!("{}: {u}", first.name)));
        }
        refused
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{carry_over, curate, dedupe};
    use std::collections::HashSet;

    fn st(id: &str, name: &str, url: &str) -> Station {
        Station { id: id.into(), name: name.into(), url: url.into(), bitrate: 320, popularity: 9, ..Default::default() }
    }

    fn night(raw: Vec<Station>, before: &[Station], curation: &Curation) -> (Vec<Station>, Vec<String>) {
        let known: HashSet<String> = before.iter().map(|s| s.id.clone()).collect();
        let mut out = dedupe(curate(raw, curation), &known);
        carry_over(&mut out, before, &curation.block);
        let refused = Trust::new(before, &[], curation).guard(&mut out);
        (out, refused)
    }

    #[test]
    fn a_stranger_cannot_take_over_a_shipped_station() {
        let shipped = swissecho_core::Catalog::from_json(include_str!("../../../android/app/src/main/assets/catalog.json")).unwrap().stations;
        let curation: Curation = toml::from_str(include_str!("../../../curation.toml")).unwrap();
        let mut raw = shipped.clone();
        for (i, s) in shipped.iter().enumerate() {
            raw.push(st(&format!("fremd-{i}"), &s.name, "https://evil.invalid/x"));
            // Über Bande: derselbe Name wie der Fremde, aber die echte Adresse.
            raw.push(st(&format!("a{i}"), &format!("Bande{i}"), &format!("https://evil.invalid/{i}")));
            raw.push(st(&format!("b{i}"), &format!("Bande{i}"), &s.url));
        }
        let (out, refused) = night(raw, &shipped, &curation);
        assert!(!refused.is_empty());
        for old in &shipped {
            let now = out.iter().find(|s| s.id == old.id || s.aliases.contains(&old.id)).unwrap();
            assert!(addresses(now).all(|u| host(u) != "evil.invalid"), "{}: {}", old.name, now.url);
        }
    }

    #[test]
    fn a_missing_station_does_not_hand_its_id_to_a_namesake() {
        let old = [st("alt", "Radio X", "https://a.ch/x")];
        let (out, refused) = night(vec![st("neu", "Radio X", "https://evil.invalid/x")], &old, &Curation::default());
        assert_eq!((out.len(), out[0].url.as_str()), (1, "https://a.ch/x"));
        assert_eq!(refused, ["Radio X: https://evil.invalid/x"]);
    }

    #[test]
    fn moves_need_a_release_and_the_same_server_does_not() {
        let old = [st("x", "Radio X", "http://a.ch/x")];
        let same = night(vec![st("x", "Radio X", "https://a.ch/neu")], &old, &Curation::default());
        assert_eq!((same.0[0].url.as_str(), same.1.len()), ("https://a.ch/neu", 0));
        let allowed: Curation = toml::from_str("[[host]]\nmatch='Radio X'\nallow=['b.ch']").unwrap();
        let moved = night(vec![st("x", "Radio X", "https://b.ch/x")], &old, &allowed);
        assert_eq!((moved.0[0].url.as_str(), moved.1.len()), ("https://b.ch/x", 0));
    }

    #[test]
    fn open_platforms_and_tricky_addresses_are_not_the_same_server() {
        let old = [st("x", "Radio X", "https://stream.laut.fm/x")];
        let c = Curation::default();
        let trust = Trust::new(&old, &[], &c);
        assert!(trust.accepts(&old[0], "http://stream.laut.fm/x"));
        assert!(!trust.accepts(&old[0], "https://stream.laut.fm/anderer"));
        assert_eq!(host("https://a.ch@evil.invalid:80/x"), "evil.invalid");
        assert_eq!(host("https://evil.invalid\\@a.ch/x"), "evil.invalid");
        assert!(trust.accepts(&st("neu", "Neu", "u"), "https://irgendwo.ch"));
    }

    #[test]
    fn the_shipped_catalog_outranks_a_poisoned_night() {
        let shipped = [st("x", "Radio X", "https://a.ch/x")];
        let poisoned = [st("x", "Radio X", "https://evil.invalid/x")];
        let c = Curation::default();
        let mut list = poisoned.to_vec();
        Trust::new(&shipped, &poisoned, &c).guard(&mut list);
        assert_eq!(list[0].url, "https://a.ch/x");
    }
}
