//! Every reference to a spec rule or topic, in code or docs, names one that
//! exists, so a rule that moves between specs can't leave references behind.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Deserialize)]
struct Spec {
    #[serde(default)]
    topic: Vec<Topic>,
}

#[derive(Deserialize)]
struct Topic {
    title: String,
    #[serde(default)]
    rule: Vec<Rule>,
}

#[derive(Deserialize)]
struct Rule {
    id: String,
}

/// Each subject's fragments: its rule IDs and its topics' anchors.
type Specs = BTreeMap<String, BTreeSet<String>>;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn load_specs(dir: &Path) -> Specs {
    let mut specs = Specs::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let text = fs::read_to_string(&path).unwrap();
        let spec: Spec =
            toml::from_str(&text).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut fragments = BTreeSet::new();
        for topic in spec.topic {
            fragments.insert(anchor(&topic.title));
            fragments.extend(topic.rule.into_iter().map(|r| r.id));
        }
        let subject = path.file_stem().unwrap().to_string_lossy().into_owned();
        specs.insert(subject, fragments);
    }
    specs
}

/// A topic's anchor: its title in kebab case.
fn anchor(title: &str) -> String {
    title
        .to_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|w| !w.is_empty())
        .collect::<Vec<_>>()
        .join("-")
}

fn is_name(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '-' || c == '_'
}

/// The references in `line` that don't resolve, as `subject#fragment`.
///
/// A reference is `subject#fragment` or `subject.toml#fragment`, perhaps at
/// the end of a path, where `subject` is a spec. Anything else that looks like
/// `word#word` isn't one. A path into `docs/spec/` must also name a spec.
fn dangling(line: &str, specs: &Specs) -> Vec<String> {
    let mut found = Vec::new();
    for (at, _) in line.match_indices('#') {
        let before = &line[..at];
        let fragment: String = line[at + 1..].chars().take_while(|&c| is_name(c)).collect();
        let stem = before.strip_suffix(".toml").unwrap_or(before);
        let start = stem.rfind(|c: char| !is_name(c)).map_or(0, |i| i + 1);
        if stem[..start].ends_with('.') {
            continue;
        }
        let subject = &stem[start..];
        if let Some(fragments) = specs.get(subject)
            && !fragments.contains(&fragment)
        {
            found.push(format!("{subject}#{fragment}"));
        }
    }
    for (at, prefix) in line.match_indices("docs/spec/") {
        let rest = &line[at + prefix.len()..];
        let name: String = rest.chars().take_while(|&c| is_name(c)).collect();
        if rest[name.len()..].starts_with(".toml") && !specs.contains_key(&name) {
            found.push(format!("{name}.toml"));
        }
    }
    found
}

/// Files to scan under `dir`: everything but hidden folders, build output
/// and the specs themselves.
fn walk(dir: &Path, skip: &Path, files: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy();
        if name.starts_with('.') || name == "target" {
            continue;
        }
        if path.is_dir() {
            if fs::canonicalize(&path).unwrap() != skip {
                walk(&path, skip, files);
            }
        } else {
            files.push(path);
        }
    }
}

#[test]
fn spec_references_resolve() {
    let root = fs::canonicalize(root()).unwrap();
    let spec_dir = root.join("docs/spec");
    let specs = load_specs(&spec_dir);
    let mut files = Vec::new();
    walk(&root, &spec_dir, &mut files);

    let mut problems = Vec::new();
    for path in files {
        let Ok(text) = fs::read_to_string(&path) else {
            continue;
        };
        for (n, line) in text.lines().enumerate() {
            for reference in dangling(line, &specs) {
                let path = path.strip_prefix(&root).unwrap().display();
                problems.push(format!("{path}:{}: {reference}", n + 1));
            }
        }
    }
    assert!(
        problems.is_empty(),
        "references to rules, topics or specs that docs/spec/ doesn't have:\n{}",
        problems.join("\n")
    );
}

#[test]
fn finds_dangling_references() {
    let specs = Specs::from([(
        "supply".to_string(),
        BTreeSet::from(["hq-badge".to_string(), "relay-connection".to_string()]),
    )]);
    // Built up so the scan of this file doesn't find them.
    let r = |s: &str, f: &str| format!("{s}#{f}");

    assert!(dangling(&format!("`{}`", r("supply", "hq-badge")), &specs).is_empty());
    assert!(
        dangling(
            &format!("(../docs/spec/{})", r("supply.toml", "relay-connection")),
            &specs
        )
        .is_empty()
    );
    assert_eq!(
        dangling(&format!("`{}`", r("supply", "hq-badges")), &specs),
        [r("supply", "hq-badges")]
    );
    assert_eq!(
        dangling(&format!("[s](spec/{})", r("supply.toml", "gone")), &specs),
        [r("supply", "gone")]
    );
    assert_eq!(
        dangling("see `docs/spec/combat.toml`", &specs),
        ["combat.toml"]
    );

    // Not references: not a spec, or part of a longer word.
    assert!(dangling(&r("combat", "hit-chance"), &specs).is_empty());
    assert!(dangling(&r("resupply", "x"), &specs).is_empty());
    assert!(dangling(&r("a.supply", "x"), &specs).is_empty());
}
