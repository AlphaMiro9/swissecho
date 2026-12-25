use crate::station::{Region, Station};
use std::collections::HashMap;

#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub query: String,
    pub region: Option<Region>,
    pub genre: Option<String>,
    pub canton: Option<String>,
}

/// Kleinbuchstaben ohne Akzente, damit "zurich" auch "Zürich" findet.
pub fn fold(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars().flat_map(char::to_lowercase) {
        match c {
            'ä' | 'à' | 'â' | 'á' => out.push('a'),
            'é' | 'è' | 'ê' | 'ë' => out.push('e'),
            'î' | 'ï' | 'ì' | 'í' => out.push('i'),
            'ö' | 'ô' | 'ò' | 'ó' => out.push('o'),
            'ü' | 'û' | 'ù' | 'ú' => out.push('u'),
            'ç' => out.push('c'),
            c if c.is_alphanumeric() => out.push(c),
            _ => {
                if !out.ends_with(' ') && !out.is_empty() {
                    out.push(' ')
                }
            }
        }
    }
    out.trim_end().to_string()
}

/// Kleinste Editierdistanz zwischen `word` und einem Anfangsstück von `text`.
fn prefix_distance(word: &[char], text: &[char]) -> usize {
    let mut row: Vec<usize> = (0..=text.len()).collect();
    for (i, w) in word.iter().enumerate() {
        let mut prev = row[0];
        row[0] = i + 1;
        for (j, t) in text.iter().enumerate() {
            let cost = prev + usize::from(w != t);
            prev = row[j + 1];
            row[j + 1] = cost.min(row[j] + 1).min(prev + 1);
        }
    }
    row.into_iter().min().unwrap_or(word.len())
}

/// Trefferwert für ein Suchwort; kleiner ist besser, `None` heisst kein Treffer.
fn word_score(word: &str, name: &str, extra: &str) -> Option<u32> {
    if name.split(' ').any(|w| w.starts_with(word)) {
        return Some(0);
    }
    if name.contains(word) || name.replace(' ', "").contains(word) {
        return Some(1);
    }
    if extra.contains(word) {
        return Some(2);
    }
    let w: Vec<char> = word.chars().collect();
    let allowed = match w.len() {
        0..=3 => return None,
        4..=7 => 1,
        _ => 2,
    };
    name.split(' ')
        .map(|n| prefix_distance(&w, &n.chars().collect::<Vec<_>>()))
        .min()
        .filter(|d| *d <= allowed)
        .map(|d| 2 + d as u32)
}

/// Gefilterte Sender: nach Treffergüte, dann nach gemessenen Hörerzahlen, dann nach Abrufen.
/// Führt ein Anbieter viele Programme, zählt jedes weitere weniger, damit er die Liste nicht füllt.
pub fn search<'a>(stations: &'a [Station], filter: &Filter) -> Vec<&'a Station> {
    let query = fold(&filter.query);
    let mut hits: Vec<(u32, u32, String, &Station)> = stations
        .iter()
        .filter(|s| filter.region.is_none_or(|r| s.region == r))
        .filter(|s| filter.genre.as_ref().is_none_or(|g| s.genres.contains(g)))
        .filter(|s| filter.canton.as_ref().is_none_or(|c| &s.canton == c))
        .filter_map(|s| {
            let name = fold(&s.name);
            let extra = fold(&format!("{} {} {}", s.tags.join(" "), s.canton, s.genres.join(" ")));
            let score = query
                .split_whitespace()
                .try_fold(0, |sum, w| word_score(w, &name, &extra).map(|v| sum + v))?;
            Some((score, s.popularity, name, s))
        })
        .collect();
    hits.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.2.cmp(&b.2)));
    let mut seen: HashMap<&str, u32> = HashMap::new();
    for hit in &mut hits {
        if let Some(provider) = hit.3.provider() {
            let before = seen.entry(provider).or_default();
            hit.1 /= *before + 1;
            *before += 1;
        }
    }
    hits.sort_by(|a, b| {
        a.0.cmp(&b.0)
            .then(b.3.listeners.cmp(&a.3.listeners))
            .then(b.1.cmp(&a.1))
            .then_with(|| a.2.cmp(&b.2))
    });
    hits.into_iter().map(|h| h.3).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(name: &str, region: Region, popularity: u32) -> Station {
        Station { name: name.into(), region, popularity, ..Default::default() }
    }

    fn names(list: &[Station], q: &str) -> Vec<String> {
        let f = Filter { query: q.into(), ..Default::default() };
        search(list, &f).iter().map(|s| s.name.clone()).collect()
    }

    #[test]
    fn folds_accents_and_punctuation() {
        assert_eq!(fold("Zürich - Première!"), "zurich premiere");
    }

    #[test]
    fn finds_despite_typos_and_accents() {
        let l = [st("Radio Zürisee", Region::De, 1), st("RTS La Première", Region::Fr, 5)];
        assert_eq!(names(&l, "zurise"), ["Radio Zürisee"]);
        assert_eq!(names(&l, "premiere"), ["RTS La Première"]);
        assert_eq!(names(&l, "premiree"), ["RTS La Première"]);
        assert!(names(&l, "jazz").is_empty());
    }

    #[test]
    fn filters_region_and_sorts_by_popularity() {
        let l = [st("A", Region::De, 1), st("B", Region::De, 9), st("C", Region::It, 50)];
        let f = Filter { region: Some(Region::De), ..Default::default() };
        let got: Vec<_> = search(&l, &f).iter().map(|s| s.name.as_str()).collect();
        assert_eq!(got, ["B", "A"]);
    }

    #[test]
    fn listeners_come_before_clicks_and_names() {
        let mut l = [st("Abc", Region::De, 90), st("Klein", Region::De, 0), st("Gross", Region::De, 0)];
        l[1].listeners = 10;
        l[2].listeners = 500;
        assert_eq!(names(&l, ""), ["Gross", "Klein", "Abc"]);
    }

    #[test]
    fn one_provider_does_not_fill_the_list() {
        let mut l = [st("A1", Region::De, 100), st("A2", Region::De, 90), st("A3", Region::De, 90), st("B", Region::De, 50)];
        for s in &mut l[..3] {
            s.homepage = "https://www.a.ch/x".into();
        }
        assert_eq!(names(&l, ""), ["A1", "B", "A2", "A3"]);
    }
}
