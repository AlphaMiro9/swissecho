//! Favoriten in Gruppen: ordnen, ziehen, verschieben. Die Reihenfolge gehört dem Nutzer.
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

/// Eine Gruppe von Favoriten in selbst gewählter Reihenfolge. Die erste hat keinen Namen.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub name: String,
    pub ids: Vec<String>,
}

/// Zeile der Bearbeitungsliste: eine Überschrift oder ein Sender.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Line {
    Header(String),
    Item(String),
}

/// Jeder Sender steht nur einmal, jeder Gruppenname auch, und die erste Gruppe ist die ohne Namen.
pub fn tidy(groups: Vec<Group>) -> Vec<Group> {
    let mut seen = HashSet::new();
    let mut merged = vec![Group::default()];
    for group in groups {
        let name = group.name.trim();
        let at = merged.iter().position(|g| g.name == name).unwrap_or_else(|| {
            merged.push(Group { name: name.to_owned(), ids: Vec::new() });
            merged.len() - 1
        });
        merged[at].ids.extend(group.ids.into_iter().filter(|id| seen.insert(id.clone())));
    }
    merged
}

pub fn rows(groups: &[Group]) -> Vec<Line> {
    let mut out = Vec::new();
    for group in groups {
        if !group.name.is_empty() {
            out.push(Line::Header(group.name.clone()));
        }
        out.extend(group.ids.iter().cloned().map(Line::Item));
    }
    out
}

pub fn groups(rows: Vec<Line>) -> Vec<Group> {
    let mut out = Vec::new();
    let mut open = Group::default();
    for row in rows {
        match row {
            Line::Header(name) => out.push(std::mem::replace(&mut open, Group { name, ids: Vec::new() })),
            Line::Item(id) => open.ids.push(id),
        }
    }
    out.push(open);
    tidy(out)
}

/// Legt `item` beim Ziehen auf `target` ab. Eine Überschrift heisst immer "in diese Gruppe": Würde man mit ihr
/// die Plätze tauschen, spränge der Sender bei jedem Zittern hinein und wieder hinaus.
pub fn dropped(rows: &[Line], item: &Line, target: &Line) -> Vec<Line> {
    let mut out = rows.to_vec();
    let find = |line| rows.iter().position(|row| row == line);
    let (Some(start), Some(end)) = (find(item), find(target)) else { return out };
    if start == end {
        return out;
    }
    let moved = out.remove(start);
    let place = match target {
        Line::Header(_) if start < end => end,
        Line::Header(_) => end + 1,
        Line::Item(_) => end,
    };
    out.insert(place, moved);
    out
}

/// Hängt `id` an die Gruppe `name` an; gibt es sie noch nicht, entsteht sie.
pub fn move_to(groups: &[Group], id: &str, name: &str) -> Vec<Group> {
    let mut rest = groups.to_vec();
    for group in &mut rest {
        group.ids.retain(|known| known != id);
    }
    rest.push(Group { name: name.to_owned(), ids: vec![id.to_owned()] });
    tidy(rest)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn group(name: &str, ids: &[&str]) -> Group {
        Group { name: name.into(), ids: ids.iter().map(|id| id.to_string()).collect() }
    }

    fn item(id: &str) -> Line {
        Line::Item(id.into())
    }

    #[test]
    fn groups_survive_editing() {
        let g = vec![group("", &["a", "b"]), group("Pop", &["c"]), group("Leer", &[])];
        assert_eq!(g, groups(rows(&g)));
        // Überschrift entfernt: die Sender bleiben und rücken auf.
        let without = rows(&g).into_iter().filter(|l| *l != Line::Header("Pop".into())).collect();
        assert_eq!(vec![group("", &["a", "b", "c"]), group("Leer", &[])], groups(without));
        // Doppelte Sender und Namen werden zusammengelegt.
        assert_eq!(
            vec![group("", &["a"]), group("Pop", &["b", "c"])],
            tidy(vec![group("Pop", &["b"]), group("", &["a", "b"]), group(" Pop ", &["c", "a"])])
        );
    }

    #[test]
    fn dropping_on_a_group_stays_there() {
        let start = rows(&[group("", &["a", "b"]), group("Pop", &["c"]), group("Leer", &[])]);
        for name in ["Pop", "Leer"] {
            let header = Line::Header(name.into());
            let once = dropped(&start, &item("a"), &header);
            assert_eq!("a", groups(once.clone()).iter().find(|g| g.name == name).unwrap().ids[0]);
            assert_eq!(once, dropped(&once, &item("a"), &header));
        }
        assert_eq!(group("", &["b", "a"]), groups(dropped(&start, &item("a"), &item("b")))[0]);
        assert_eq!(group("", &["b", "a"]), groups(dropped(&start, &item("b"), &item("a")))[0]);
    }

    #[test]
    fn menu_moves_into_existing_and_new_groups() {
        let g = [group("", &["a", "b"]), group("Pop", &["c"])];
        assert_eq!(vec![group("", &["b"]), group("Pop", &["c", "a"])], move_to(&g, "a", "Pop"));
        assert_eq!(vec![group("", &["a", "b"]), group("Pop", &[]), group("Neu", &["c"])], move_to(&g, "c", "Neu"));
        assert_eq!(group("", &["a", "b", "c"]), move_to(&g, "c", "")[0]);
    }
}
