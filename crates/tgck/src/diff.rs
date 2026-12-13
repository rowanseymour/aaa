//! Comparing two maps or saves field by field, for finding what a game
//! drops or changes when it loads a save and writes it out again.
//!
//! Each file is decoded whole and flattened into the paths of its fields,
//! with things matched by id rather than by where they stand in the list.
//! Differences are grouped by path, with sequence indices taken out and
//! things by template, so a field that differs on every tree reads as one
//! line.

use std::collections::BTreeMap;
use std::fmt::Write;

use crate::map::{MapFile, Thing};

/// Fields flattened into their paths, each with its value as written by
/// `Debug`.
type Fields = BTreeMap<String, String>;

/// How two files differ, grouped by the general path of each field:
/// `file.` and the path for a field outside the things, `things[template].`
/// and the path for one of a thing's, and `things[template] only in the
/// first` (or `second`) for things one file has and the other doesn't.
#[derive(Default)]
pub struct Diff {
    /// Per general path: how many fields differ, and an example of one.
    pub changed: BTreeMap<String, (usize, String)>,
}

impl Diff {
    pub fn of(a: &MapFile, b: &MapFile) -> Diff {
        let mut diff = Diff::default();
        diff.fields("file", "file", &rest(a), &rest(b));
        let (things_a, things_b) = (by_id(&a.things), by_id(&b.things));
        for (id, thing) in &things_a {
            let group = format!("things[{}]", thing.head.template);
            match things_b.get(id) {
                Some(other) => {
                    let place = format!("things[#{id} {}]", thing.head.template);
                    diff.fields(&group, &place, &flatten(thing), &flatten(other));
                }
                None => diff.add(format!("{group} only in the first"), || format!("#{id}")),
            }
        }
        for (id, thing) in &things_b {
            if !things_a.contains_key(id) {
                let group = format!("things[{}] only in the second", thing.head.template);
                diff.add(group, || format!("#{id}"));
            }
        }
        diff
    }

    pub fn is_empty(&self) -> bool {
        self.changed.is_empty()
    }

    fn add(&mut self, general: String, example: impl FnOnce() -> String) {
        self.changed
            .entry(general)
            .or_insert_with(|| (0, example()))
            .0 += 1;
    }

    fn fields(&mut self, group: &str, place: &str, a: &Fields, b: &Fields) {
        let missing = String::from("(none)");
        let paths = a.keys().chain(b.keys().filter(|k| !a.contains_key(*k)));
        for path in paths {
            let (x, y) = (
                a.get(path).unwrap_or(&missing),
                b.get(path).unwrap_or(&missing),
            );
            if same(x, y) {
                continue;
            }
            let general = format!("{group}.{}", general(path));
            self.add(general, || {
                format!("{place}.{path}: {} -> {}", short(x), short(y))
            });
        }
    }

    pub fn report(&self) -> String {
        let mut out = String::new();
        for (path, (count, example)) in &self.changed {
            let _ = writeln!(out, "{count:6}  {path}\n        e.g. {example}");
        }
        out
    }
}

/// Everything but the things, and where sections lie in the file, which
/// follows from what they hold, flattened.
fn rest(file: &MapFile) -> Fields {
    let mut file = file.clone();
    file.things.clear();
    let mut fields = flatten(&file);
    fields.retain(|path, _| !path.starts_with("sections"));
    fields
}

/// Things and the members inside them, by id.
fn by_id(things: &[Thing]) -> BTreeMap<u32, &Thing> {
    let all = things
        .iter()
        .flat_map(|t| std::iter::once(t).chain(t.members()));
    all.map(|t| (t.head.id, t)).collect()
}

/// Two values the same, or floats within rounding of each other. Integers,
/// flags among them, must match exactly.
fn same(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    let float = |v: &str| v.parse::<f64>().ok().filter(|_| v.contains(['.', 'e']));
    match (float(a), float(b)) {
        (Some(x), Some(y)) if x.is_finite() && y.is_finite() => {
            (x - y).abs() <= 1e-4 * x.abs().max(y.abs()).max(1.0)
        }
        _ => false,
    }
}

fn short(value: &str) -> String {
    match value.chars().count() > 60 {
        true => format!("{}...", value.chars().take(57).collect::<String>()),
        false => value.to_string(),
    }
}

/// `path` with its sequence indices and map keys taken out.
fn general(path: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    for c in path.chars() {
        match c {
            '[' => {
                depth += 1;
                if depth == 1 {
                    out.push_str("[]");
                }
            }
            ']' => depth -= 1,
            _ if depth == 0 => out.push(c),
            _ => {}
        }
    }
    out
}

/// The fields of `value`, by path, read from its pretty `Debug`.
fn flatten(value: &impl std::fmt::Debug) -> Fields {
    let text = format!("{value:#?}");
    let mut fields = Fields::new();
    // Each open value's path, and how many unnamed values it's held so far.
    let mut open: Vec<(String, usize)> = Vec::new();
    for line in text.lines() {
        let line = line.trim().trim_end_matches(',');
        if line.starts_with(['}', ']', ')']) {
            open.pop();
            continue;
        }
        let (label, value) = match split_label(line) {
            Some((label, value)) => (label.to_string(), value),
            None => match open.last_mut() {
                Some((_, n)) => {
                    *n += 1;
                    (format!("[{}]", *n - 1), line)
                }
                None => (String::new(), line),
            },
        };
        let parent = open.last().map_or("", |(p, _)| p.as_str());
        let path = match (parent.is_empty(), label.starts_with('[')) {
            (true, _) => label,
            (false, true) => format!("{parent}{label}"),
            (false, false) => format!("{parent}.{label}"),
        };
        match value.strip_suffix(['{', '[', '(']) {
            Some(kind) => {
                let kind = kind.trim();
                if !kind.is_empty() {
                    fields.insert(format!("{path}#"), kind.to_string());
                }
                open.push((path, 0));
            }
            None => {
                fields.insert(path, value.to_string());
            }
        }
    }
    fields
}

/// A field's name and value, where the line names one: the text before the
/// first `: ` outside a string.
fn split_label(line: &str) -> Option<(&str, &str)> {
    let mut quoted = false;
    let mut escaped = false;
    for (i, c) in line.char_indices() {
        match c {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '"' => quoted = !quoted,
            ':' if !quoted && line[i + 1..].starts_with(' ') => {
                return Some((&line[..i], &line[i + 2..]));
            }
            // A value opens before any name could.
            '(' | '{' | '[' if !quoted => return None,
            _ => {}
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Debug)]
    #[allow(dead_code)]
    struct Unit {
        name: String,
        at: [f32; 2],
        mind: Option<Mind>,
        by_key: BTreeMap<String, u32>,
    }

    #[derive(Debug)]
    #[allow(dead_code)]
    enum Mind {
        Walking { to: (u32, u32) },
    }

    #[test]
    fn fields_are_flattened_into_paths() {
        let unit = Unit {
            name: "a: b".into(),
            at: [1.0, 2.5],
            mind: Some(Mind::Walking { to: (3, 4) }),
            by_key: [("k".to_string(), 7)].into(),
        };
        let fields = flatten(&unit);
        let pairs: Vec<_> = fields.iter().map(|(k, v)| format!("{k}={v}")).collect();
        assert_eq!(
            pairs,
            [
                "#=Unit",
                "at[0]=1.0",
                "at[1]=2.5",
                "by_key.\"k\"=7",
                "mind#=Some",
                "mind[0]#=Walking",
                "mind[0].to[0]=3",
                "mind[0].to[1]=4",
                "name=\"a: b\"",
            ]
        );
    }

    #[test]
    fn general_paths_drop_indices() {
        assert_eq!(general("a[3].b[0][1].c"), "a[].b[][].c");
        assert_eq!(general("things[#5 x].at[1]"), "things[].at[]");
    }

    #[test]
    fn floats_within_rounding_are_the_same() {
        assert!(same("1.0", "1.00001"));
        assert!(!same("1.0", "1.1"));
        assert!(!same("\"a\"", "\"b\""));
        assert!(!same("604022784", "604022785"));
        assert!(!same("inf", "-inf"));
    }
}
