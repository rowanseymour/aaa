//! `docs/divergences.toml` holds together: its entries can be told apart, say
//! what they are in the format's own terms, and point at spec rules and code
//! that exist.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct Divergences {
    intro: String,
    group: Vec<Group>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[allow(dead_code)]
struct Group {
    title: String,
    intro: Option<String>,
    divergence: Vec<Divergence>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
#[allow(dead_code)]
struct Divergence {
    id: String,
    title: String,
    kind: Kind,
    plays_out: PlaysOut,
    rules: Vec<String>,
    option: Option<String>,
    text: String,
    why: Option<String>,
    see: Vec<String>,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "kebab-case")]
enum Kind {
    Presentation,
    Control,
    Fix,
    Tolerance,
    Platform,
    Addition,
    Omission,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "kebab-case")]
enum PlaysOut {
    Same,
    SameOnStock,
    Differs,
}

#[derive(Deserialize)]
struct Spec {
    #[serde(default)]
    topic: Vec<Topic>,
}

#[derive(Deserialize)]
struct Topic {
    #[serde(default)]
    rule: Vec<Rule>,
}

#[derive(Deserialize)]
struct Rule {
    id: String,
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Each subject's rule IDs.
fn spec_rules(dir: &Path) -> BTreeMap<String, BTreeSet<String>> {
    let mut rules = BTreeMap::new();
    for entry in fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "toml") {
            continue;
        }
        let spec: Spec = toml::from_str(&fs::read_to_string(&path).unwrap())
            .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let ids = spec.topic.into_iter().flat_map(|t| t.rule).map(|r| r.id);
        let subject = path.file_stem().unwrap().to_string_lossy().into_owned();
        rules.insert(subject, ids.collect());
    }
    rules
}

fn is_kebab(id: &str) -> bool {
    !id.is_empty()
        && id.split('-').all(|w| {
            !w.is_empty()
                && w.chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
        })
}

/// What's wrong with `d`, given the specs' rules and the repo's root.
fn problems(
    d: &Divergence,
    rules: &BTreeMap<String, BTreeSet<String>>,
    root: &Path,
) -> Vec<String> {
    let mut found = Vec::new();
    if !is_kebab(&d.id) {
        found.push("id isn't kebab-case".to_string());
    }
    if d.plays_out == PlaysOut::Differs && !matches!(d.kind, Kind::Fix | Kind::Addition) {
        found.push(format!("a {:?} can't play out differently", d.kind));
    }
    for rule in &d.rules {
        let known = rule
            .split_once('#')
            .and_then(|(subject, id)| rules.get(subject).map(|ids| ids.contains(id)));
        if known != Some(true) {
            found.push(format!("{rule} isn't a rule in docs/spec/"));
        }
    }
    for see in &d.see {
        let (path, symbol) = see
            .split_once('#')
            .map_or((see.as_str(), None), |(p, s)| (p, Some(s)));
        match fs::read_to_string(root.join(path)) {
            Err(_) if !root.join(path).exists() => found.push(format!("{path} doesn't exist")),
            Ok(text) if symbol.is_some_and(|s| !text.contains(s)) => {
                found.push(format!("{see}: {path} doesn't mention it"))
            }
            _ => {}
        }
    }
    found
}

#[test]
fn divergences_hold_together() {
    let root = root();
    let path = root.join("docs/divergences.toml");
    let file: Divergences = toml::from_str(&fs::read_to_string(&path).unwrap())
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
    let rules = spec_rules(&root.join("docs/spec"));

    let mut seen = BTreeSet::new();
    let mut found = Vec::new();
    for d in file.group.iter().flat_map(|g| &g.divergence) {
        if !seen.insert(&d.id) {
            found.push(format!("{}: id repeats", d.id));
        }
        found.extend(
            problems(d, &rules, &root)
                .into_iter()
                .map(|p| format!("{}: {p}", d.id)),
        );
    }
    assert!(
        found.is_empty(),
        "docs/divergences.toml:\n{}",
        found.join("\n")
    );
}

#[test]
fn finds_problems() {
    let rules = BTreeMap::from([(
        "supply".to_string(),
        BTreeSet::from(["hq-badge".to_string()]),
    )]);
    let root = root();
    let entry = |kind, plays_out, rules: &[&str], see: &[&str]| Divergence {
        id: "an-entry".to_string(),
        title: String::new(),
        kind,
        plays_out,
        rules: rules.iter().map(|r| r.to_string()).collect(),
        option: None,
        text: String::new(),
        why: None,
        see: see.iter().map(|s| s.to_string()).collect(),
    };
    // Built up so the spec reference scan doesn't find them.
    let r = |s: &str, f: &str| format!("{s}#{f}");

    let good = entry(
        Kind::Fix,
        PlaysOut::Differs,
        &[&r("supply", "hq-badge")],
        &["README.md"],
    );
    assert!(problems(&good, &rules, &root).is_empty());

    let bad = entry(
        Kind::Presentation,
        PlaysOut::Differs,
        &[&r("supply", "nope"), &r("combat", "x"), "supply"],
        &["no/such/file.rs", "README.md#no_such_symbol_here"],
    );
    assert_eq!(problems(&bad, &rules, &root).len(), 6);

    assert!(is_kebab("plane-attitude"));
    assert!(!is_kebab("Plane-attitude"));
    assert!(!is_kebab("plane--attitude"));
    assert!(!is_kebab("plane_attitude"));
}
