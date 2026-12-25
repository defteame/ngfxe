// SPDX-License-Identifier: MPL-2.0

//! The scenario golden's shards: one file per (family, menu set), `tests/golden/scenarios/<family>/<menus>.json`, as
//! its builds' catalogue rows name it (`BuildStatus::Verified`'s `shard`). A checkpoint every build of the shard sees
//! alike is written once, under `*`; a build's own hashes go under its id. A build being brought up
//! (`BuildStatus::Bringup`) has a shard of its own, `<family>/bringup/<build>.json`, never merged into its menu set's.
//!
//! A menu set (`defs::Build::menus`) is the unit the goldens repeat in: the builds of a set hash most screens alike.
//!
//! A shard reads back into the flat golden ([`Golden`]) that runs are held to, compared and accepted into; only the
//! file is sharded. The repository's golden is its shard tree alone, read whole and written by `accept`; a (scenario,
//! build) two shards hold is refused, never merged.
//!
//! A shard's text (the flat form's layout):
//!
//! ```text
//! {
//!  "_comment": [ … ],
//!  "_builds": [ "rh20-0408", "rh20-0634" ],      the builds `*` stands for
//!  "_dies": { "rh20-0408": "<sha256>", … },     each build's die its hashes were recorded on
//!  "_behaviour": { "rh20-0408": 17, … },        each build's machine-behaviour number its hashes were accepted at
//!  "<scenario>": {
//!   "*": { "<checkpoint>": [ "<hash>", … ] },    the same hashes on every build of `_builds`
//!   "<build>": { "<checkpoint>": [ … ] }         the build's own: where they differ, or not every build sees it
//!  }
//! }
//! ```
//!
//! It is canonical: a shard is written from the flat golden alone, so an accept of unchanged hashes leaves every file
//! byte-identical, and a build added to a menu set moves into `*` only what it shares with every other.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use ngfxe_desc::BuildStatus;

use super::golden::{Golden, behaviour_map, indent, json_list, json_str};

/// The shard tree, repository-relative.
pub const TREE: &str = "tests/golden/scenarios";

/// A repository-relative path (`/`-separated) under `repo`.
#[must_use]
pub fn at(repo: &Path, rel: &str) -> PathBuf {
    ngfxe_host::files::under(repo, rel)
}

/// The key a shard writes a checkpoint every one of its builds sees alike under.
pub const EVERY: &str = "*";

/// A shard's `_comment`.
const COMMENT: [&str; 9] = [
    "Expected screen hashes of tests/scenarios/scenarios.toml's checkpoints, one shard per (family, menu",
    "set): scenario -> build -> checkpoint -> [FNV-1a 64 of the region's RGB888 pixels], a",
    "checkpoint every build of _builds sees alike under \"*\", a build's own hashes under its id.  Written by",
    "`ngfxe scenario accept` after a person looked at the frames of `ngfxe scenario record`; never by hand,",
    "and never an image.  _dies: the SHA-256 of the die each build's hashes were recorded on (`ngfxe factory",
    "build`) -- provenance: a die built by another emulator differs in its flash bytes, not its content.  A",
    "build being brought up has its own shard (bringup/<build>.json): its goldens move as the bring-up goes,",
    "not by a golden move.  _behaviour: the machine-behaviour number each build's hashes were accepted at (its",
    "board's node crate's, written by accept) -- provenance too.",
];

/// A build's shard, relative to the tree, by its catalogue row: a verified build's as its status names it, a build
/// being brought up its own under its family's `bringup/`.
///
/// # Errors
/// A build the catalogue does not hold, one with no goldens (`Unverified`), or a shard named outside the tree.
pub fn shard_of(build: &str) -> Result<PathBuf, String> {
    let (family, b) = ngfxe_catalogue::CATALOGUE
        .families
        .iter()
        .find_map(|f| {
            f.products
                .iter()
                .flat_map(|p| p.builds.iter())
                .find(|b| b.id == build)
                .map(|b| (f.name, *b))
        })
        .ok_or_else(|| format!("{build}: not a known build, so it has no golden shard"))?;
    match b.status {
        BuildStatus::Verified { shard, .. } => shard
            .strip_prefix(TREE)
            .and_then(|r| r.strip_prefix('/'))
            .map(|r| r.split('/').collect::<PathBuf>())
            .ok_or_else(|| format!("{build}: its shard {shard} is not under {TREE}")),
        BuildStatus::Bringup { .. } => Ok(bringup_shard(family, build)),
        BuildStatus::Unverified => Err(format!(
            "{build}: an unverified build has no goldens (its runs are held to none)"
        )),
    }
}

/// A build being brought up's own shard, relative to the tree: `<family>/bringup/<build>.json`.
#[must_use]
fn bringup_shard(family: &str, build: &str) -> PathBuf {
    Path::new(family).join("bringup").join(format!("{build}.json"))
}

/// The builds a golden names: its hashes', its dies' and its behaviour numbers'.
fn builds_of(g: &Golden) -> BTreeSet<String> {
    g.hashes
        .values()
        .flat_map(BTreeMap::keys)
        .chain(g.dies.keys())
        .chain(g.behaviour.keys())
        .cloned()
        .collect()
}

/// The part of `g` about `builds`.
#[must_use]
pub fn only(g: &Golden, builds: &BTreeSet<String>) -> Golden {
    let mut out = Golden {
        comment: g.comment.clone(),
        ..Golden::default()
    };
    for (b, d) in &g.dies {
        if builds.contains(b) {
            out.dies.insert(b.clone(), d.clone());
        }
    }
    for (b, n) in &g.behaviour {
        if builds.contains(b) {
            out.behaviour.insert(b.clone(), *n);
        }
    }
    for (sc, per) in &g.hashes {
        let mine: BTreeMap<String, BTreeMap<String, Vec<String>>> = per
            .iter()
            .filter(|(b, _)| builds.contains(*b))
            .map(|(b, cps)| (b.clone(), cps.clone()))
            .collect();
        if !mine.is_empty() {
            out.hashes.insert(sc.clone(), mine);
        }
    }
    out
}

/// A checkpoint's hashes as written: sorted, each once.
fn norm(hs: &[String]) -> Vec<String> {
    let set: BTreeSet<&String> = hs.iter().collect();
    set.into_iter().cloned().collect()
}

/// A map of checkpoints at `depth` (`{}` when empty).
fn checkpoints(o: &mut String, depth: usize, cps: &BTreeMap<String, Vec<String>>) {
    if cps.is_empty() {
        o.push_str("{}");
        return;
    }
    o.push_str("{\n");
    for (n, (c, hs)) in cps.iter().enumerate() {
        if n > 0 {
            o.push_str(",\n");
        }
        indent(o, depth + 1);
        json_str(o, c);
        o.push_str(": ");
        let hs = norm(hs);
        json_list(o, depth + 1, hs.iter().map(String::as_str));
    }
    o.push('\n');
    indent(o, depth);
    o.push('}');
}

/// `g` written as the shard of `builds`.
///
/// # Panics
/// When `g` names a build `builds` does not hold (the caller splits the golden first, [`only`]).
#[must_use]
pub fn render(g: &Golden, builds: &BTreeSet<String>) -> String {
    assert!(builds_of(g).is_subset(builds), "a shard holds its own builds only");
    let mut o = String::from("{\n");
    indent(&mut o, 1);
    json_str(&mut o, "_comment");
    o.push_str(": ");
    json_list(&mut o, 1, COMMENT.iter().copied());
    o.push_str(",\n");
    indent(&mut o, 1);
    json_str(&mut o, "_builds");
    o.push_str(": ");
    json_list(&mut o, 1, builds.iter().map(String::as_str));
    if !g.dies.is_empty() {
        o.push_str(",\n");
        indent(&mut o, 1);
        json_str(&mut o, "_dies");
        o.push_str(": {\n");
        for (n, (b, s)) in g.dies.iter().enumerate() {
            if n > 0 {
                o.push_str(",\n");
            }
            indent(&mut o, 2);
            json_str(&mut o, b);
            o.push_str(": ");
            json_str(&mut o, s);
        }
        o.push('\n');
        indent(&mut o, 1);
        o.push('}');
    }
    if !g.behaviour.is_empty() {
        o.push_str(",\n");
        indent(&mut o, 1);
        json_str(&mut o, "_behaviour");
        o.push_str(": ");
        behaviour_map(&mut o, &g.behaviour);
    }
    for (sc, per) in &g.hashes {
        // a checkpoint every build of the shard sees alike: once, under `*`
        let mut every: BTreeMap<String, Vec<String>> = BTreeMap::new();
        if builds.iter().all(|b| per.contains_key(b))
            && let Some(first) = builds.iter().next().and_then(|b| per.get(b))
        {
            for (c, hs) in first {
                let h = norm(hs);
                if builds
                    .iter()
                    .all(|b| per.get(b).and_then(|cps| cps.get(c)).is_some_and(|x| norm(x) == h))
                {
                    every.insert(c.clone(), h);
                }
            }
        }
        let mut rows: Vec<(&str, BTreeMap<String, Vec<String>>)> = Vec::new();
        if !every.is_empty() {
            rows.push((EVERY, every.clone()));
        }
        for (b, cps) in per {
            let own: BTreeMap<String, Vec<String>> = cps
                .iter()
                .filter(|(c, _)| !every.contains_key(*c))
                .map(|(c, hs)| (c.clone(), hs.clone()))
                .collect();
            // a build with nothing of its own holds the scenario through `*`
            if !own.is_empty() || every.is_empty() {
                rows.push((b.as_str(), own));
            }
        }
        o.push_str(",\n");
        indent(&mut o, 1);
        json_str(&mut o, sc);
        o.push_str(": {\n");
        for (n, (k, cps)) in rows.iter().enumerate() {
            if n > 0 {
                o.push_str(",\n");
            }
            indent(&mut o, 2);
            json_str(&mut o, k);
            o.push_str(": ");
            checkpoints(&mut o, 2, cps);
        }
        o.push('\n');
        indent(&mut o, 1);
        o.push('}');
    }
    o.push_str("\n}\n");
    o
}

/// A golden file's text in either form: a shard (it names its `_builds`) read back into the flat golden, else the
/// flat form ([`Golden::parse`]).
///
/// # Errors
/// Not JSON, not a golden's shape, or a shard that names a build its `_builds` does not hold or a checkpoint both
/// under `*` and under a build.
pub fn parse(text: &str) -> Result<Golden, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| format!("the golden: {e}"))?;
    let top = v.as_object().ok_or("the golden is not an object")?;
    let Some(builds) = top.get("_builds") else {
        return Golden::from_map(top);
    };
    let builds: Vec<String> = builds
        .as_array()
        .ok_or("the shard's _builds is not a list")?
        .iter()
        .map(|b| {
            b.as_str()
                .map(str::to_owned)
                .ok_or("the shard's _builds is not a list of names")
        })
        .collect::<Result<_, _>>()?;
    // the shard's own keys as the flat form has them, its scenarios expanded below
    let mut flat = serde_json::Map::new();
    for (k, v) in top {
        if k.starts_with('_') {
            flat.insert(k.clone(), v.clone());
        }
    }
    let mut g = Golden::from_map(&flat)?;
    for (sc, rows) in top.iter().filter(|(k, _)| !k.starts_with('_')) {
        let rows = rows
            .as_object()
            .ok_or_else(|| format!("the shard's {sc} is not an object"))?;
        let read = |k: &str, cps: &serde_json::Value| -> Result<BTreeMap<String, Vec<String>>, String> {
            let mut m = BTreeMap::new();
            for (c, hs) in cps
                .as_object()
                .ok_or_else(|| format!("the shard's {sc}.{k} is not an object"))?
            {
                let hs: Vec<String> = hs
                    .as_array()
                    .ok_or_else(|| format!("the shard's {sc}.{k}.{c} is not a list"))?
                    .iter()
                    .map(|h| h.as_str().unwrap_or_default().to_owned())
                    .collect();
                m.insert(c.clone(), hs);
            }
            Ok(m)
        };
        let every = match rows.get(EVERY) {
            Some(cps) => Some(read(EVERY, cps)?),
            None => None,
        };
        let mut per: BTreeMap<String, BTreeMap<String, Vec<String>>> = BTreeMap::new();
        if let Some(every) = &every {
            for b in &builds {
                per.insert(b.clone(), every.clone());
            }
        }
        for (b, cps) in rows.iter().filter(|(k, _)| k.as_str() != EVERY) {
            if !builds.contains(b) {
                return Err(format!("the shard's {sc} names {b}, which its _builds does not hold"));
            }
            let own = per.entry(b.clone()).or_default();
            for (c, hs) in read(b, cps)? {
                if own.insert(c.clone(), hs).is_some() {
                    return Err(format!("the shard's {sc}: {c} both under {EVERY} and under {b}"));
                }
            }
        }
        g.hashes.insert(sc.clone(), per);
    }
    Ok(g)
}

/// Merges `other` into `g`: a (scenario, build), die or behaviour number both hold is refused, named with `what`.
///
/// # Errors
/// The first thing both hold.
fn merge(g: &mut Golden, other: Golden, what: &str) -> Result<(), String> {
    for (b, d) in other.dies {
        if g.dies.contains_key(&b) {
            return Err(format!("{what}: the die of {b} is held twice"));
        }
        g.dies.insert(b, d);
    }
    for (b, n) in other.behaviour {
        if g.behaviour.contains_key(&b) {
            return Err(format!("{what}: the machine behaviour of {b} is held twice"));
        }
        g.behaviour.insert(b, n);
    }
    for (sc, per) in other.hashes {
        let mine = g.hashes.entry(sc.clone()).or_default();
        for (b, cps) in per {
            if mine.contains_key(&b) {
                return Err(format!("{what}: {sc} on {b} is held twice"));
            }
            mine.insert(b, cps);
        }
    }
    if g.comment.is_empty() {
        g.comment = other.comment;
    }
    Ok(())
}

/// Every `.json` file under `dir`, sorted by path.
fn files_under(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut todo = vec![dir.to_path_buf()];
    while let Some(d) = todo.pop() {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if p.extension().is_some_and(|x| x == "json") {
                out.push(p);
            }
        }
    }
    out.sort();
    out
}

/// The shard tree `dir` read into one golden (none there: empty).
///
/// # Errors
/// A shard that does not read, or two that hold the same (scenario, build).
pub fn load_tree(dir: &Path) -> Result<Golden, String> {
    let mut g = Golden::default();
    for f in files_under(dir) {
        let t = std::fs::read_to_string(&f).map_err(|e| format!("{}: {e}", f.display()))?;
        let one = parse(&t).map_err(|e| format!("{}: {e}", f.display()))?;
        merge(&mut g, one, &f.display().to_string())?;
    }
    Ok(g)
}

/// The golden of a checkout: its shard tree.
///
/// # Errors
/// A shard that does not read, or two that hold the same (scenario, build).
pub fn load_repo(repo: &Path) -> Result<Golden, String> {
    Place::repo(repo).load()
}

/// Writes `g` into the shard tree `dir`, each build's rows into the shard `shard` names for it, each file whole;
/// returns the shards written, in order. A shard holding none of the golden's builds is left as it is, and so is that
/// of a build in `left`.
///
/// # Errors
/// A build `shard` has no shard for, or a file that does not write.
fn save_tree(
    dir: &Path,
    g: &Golden,
    left: &BTreeSet<String>,
    shard: &dyn Fn(&str) -> Result<PathBuf, String>,
) -> Result<Vec<PathBuf>, String> {
    let mut by_shard: BTreeMap<PathBuf, BTreeSet<String>> = BTreeMap::new();
    for b in builds_of(g).difference(left).cloned() {
        by_shard.entry(shard(&b)?).or_default().insert(b);
    }
    let mut wrote = Vec::new();
    for (rel, builds) in by_shard {
        let p = dir.join(&rel);
        if let Some(parent) = p.parent() {
            std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
        }
        std::fs::write(&p, render(&only(g, &builds), &builds)).map_err(|e| format!("{}: {e}", p.display()))?;
        wrote.push(p);
    }
    Ok(wrote)
}

/// Where a golden is read from and written to: one file (read in either form, written flat) or a shard tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// One file.
    File(PathBuf),
    /// A shard tree.
    Tree(PathBuf),
}

impl Place {
    /// A checkout's: its shard tree.
    #[must_use]
    pub fn repo(repo: &Path) -> Place {
        Place::Tree(at(repo, TREE))
    }

    /// The golden (empty where there is none).
    ///
    /// # Errors
    /// A file that does not read, or a (scenario, build) two shards hold.
    pub fn load(&self) -> Result<Golden, String> {
        match self {
            Place::File(p) => match std::fs::read_to_string(p) {
                Ok(t) => parse(&t).map_err(|e| format!("{}: {e}", p.display())),
                Err(_) => Ok(Golden::default()),
            },
            Place::Tree(dir) => load_tree(dir),
        }
    }

    /// Writes `g` here: the whole file in the flat form, or every shard of the tree, each build's by [`shard_of`];
    /// progress lines go to `say`. A tree's build this program does not know (a family it was built without) keeps
    /// its shard as it is: no run of this program can have recorded it.
    ///
    /// # Errors
    /// A build with no shard, or a file that does not write.
    pub fn save(&self, g: &Golden, say: &mut dyn FnMut(&str)) -> Result<(), String> {
        match self {
            Place::File(p) => {
                std::fs::write(p, g.render()).map_err(|e| format!("{}: {e}", p.display()))?;
                say(&format!(
                    "wrote {} -- say in the commit WHY each moved hash moved",
                    p.display()
                ));
            }
            Place::Tree(dir) => {
                let left: BTreeSet<String> = builds_of(g)
                    .into_iter()
                    .filter(|b| ngfxe_catalogue::CATALOGUE.build(b).is_none())
                    .collect();
                let wrote = save_tree(dir, g, &left, &shard_of)?;
                for b in &left {
                    say(&format!(
                        "left {b}'s shard as it is: this program does not know the build"
                    ));
                }
                for p in &wrote {
                    say(&format!("wrote {}", p.display()));
                }
                say(&format!(
                    "{} shard(s) under {} -- say in the commit WHY each moved hash moved",
                    wrote.len(),
                    dir.display()
                ));
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn golden(rows: &[(&str, &str, &str, &[&str])], dies: &[(&str, &str)]) -> Golden {
        let mut g = Golden::default();
        for (sc, b, c, hs) in rows {
            g.hashes
                .entry((*sc).to_owned())
                .or_default()
                .entry((*b).to_owned())
                .or_default()
                .insert((*c).to_owned(), hs.iter().map(|h| (*h).to_owned()).collect());
        }
        for (b, d) in dies {
            g.dies.insert((*b).to_owned(), (*d).to_owned());
        }
        g
    }

    fn set(v: &[&str]) -> BTreeSet<String> {
        v.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn a_shard_writes_what_its_builds_share_once_and_reads_back_whole() {
        let g = golden(
            &[
                ("s", "b1", "same", &["A"]),
                ("s", "b2", "same", &["A"]),
                ("s", "b1", "differs", &["B1"]),
                ("s", "b2", "differs", &["B2"]),
                ("s", "b1", "only-b1", &["C"]),
                ("t", "b2", "alone", &["D", "E"]),
                ("u", "b1", "x", &["F"]),
                ("u", "b2", "x", &["F"]),
            ],
            &[("b1", "d1"), ("b2", "d2")],
        );
        let builds = set(&["b1", "b2"]);
        let text = render(&g, &builds);
        assert!(text.contains("\"_builds\": [\n  \"b1\",\n  \"b2\"\n ]"), "{text}");
        // `s`: `same` once under `*`, the rest each build's own; `u` wholly shared: `*` alone
        assert!(
            text.contains("\"s\": {\n  \"*\": {\n   \"same\": [\n    \"A\"\n   ]\n  },\n  \"b1\": {"),
            "{text}"
        );
        assert!(
            text.contains("\"u\": {\n  \"*\": {\n   \"x\": [\n    \"F\"\n   ]\n  }\n }"),
            "{text}"
        );
        assert!(text.contains("\"t\": {\n  \"b2\": {"), "{text}");
        let back = parse(&text).unwrap();
        assert_eq!(back.hashes, g.hashes);
        assert_eq!(back.dies, g.dies);
        // canonical: written again from what it read, byte for byte
        assert_eq!(render(&back, &builds), text);
    }

    /// `_behaviour` beside `_dies`: read back and written again byte for byte; a shard without it reads none; two
    /// places holding one build's number are refused.
    #[test]
    fn a_shard_keeps_each_builds_machine_behaviour() {
        let mut g = golden(
            &[("s", "b1", "c", &["A"]), ("s", "b2", "c", &["A"])],
            &[("b1", "d1"), ("b2", "d2")],
        );
        let builds = set(&["b1", "b2"]);
        let without = render(&g, &builds);
        assert!(!without.contains("\"_behaviour\":"), "{without}");
        assert!(parse(&without).unwrap().behaviour.is_empty());
        g.behaviour.insert("b1".to_owned(), 7);
        g.behaviour.insert("b2".to_owned(), 8);
        let text = render(&g, &builds);
        assert!(
            text.contains(" },\n \"_behaviour\": {\n  \"b1\": 7,\n  \"b2\": 8\n },\n \"s\": {"),
            "{text}"
        );
        let back = parse(&text).unwrap();
        assert_eq!(back.behaviour, g.behaviour);
        assert_eq!(render(&back, &builds), text);
        let mut twice = back.clone();
        let e = merge(&mut twice, only(&g, &set(&["b1"])), "here").unwrap_err();
        assert!(
            e.contains("the die of b1") || e.contains("the machine behaviour of b1"),
            "{e}"
        );
        let mut numbers = Golden::default();
        numbers.behaviour.insert("b1".to_owned(), 7);
        let mut g2 = Golden::default();
        g2.behaviour.insert("b1".to_owned(), 7);
        assert_eq!(
            merge(&mut numbers, g2, "here").unwrap_err(),
            "here: the machine behaviour of b1 is held twice"
        );
        assert!(parse("{\"_builds\": [], \"_behaviour\": {\"b1\": \"x\"}}").is_err());
    }

    /// Every shard in the tree is canonical (written again from what it read, byte for byte), and each build with a
    /// recorded die has a `_behaviour`.
    #[test]
    fn the_trees_shards_record_each_builds_behaviour() {
        let repo = ngfxe_host::roots::repository().expect("the tests are built in the tree");
        let dir = at(&repo, TREE);
        let mut seen = 0;
        for f in files_under(&dir) {
            let text = std::fs::read_to_string(&f).unwrap();
            let g = parse(&text).unwrap();
            let builds: BTreeSet<String> = serde_json::from_str::<serde_json::Value>(&text).unwrap()["_builds"]
                .as_array()
                .unwrap()
                .iter()
                .map(|b| b.as_str().unwrap().to_owned())
                .collect();
            assert_eq!(render(&g, &builds), text, "{}: canonical", f.display());
            for b in g.dies.keys() {
                assert!(
                    g.behaviour.contains_key(b),
                    "{}: {b} records no _behaviour",
                    f.display()
                );
            }
            seen += 1;
        }
        assert!(seen > 0, "no shard under {}", dir.display());
    }

    #[test]
    fn a_build_without_a_scenario_keeps_the_others_rows_their_own() {
        // b3 has no `s`: nothing of `s` is every build's
        let g = golden(
            &[
                ("s", "b1", "c", &["A"]),
                ("s", "b2", "c", &["A"]),
                ("t", "b3", "c", &["A"]),
            ],
            &[],
        );
        let builds = set(&["b1", "b2", "b3"]);
        let text = render(&g, &builds);
        assert!(!text.contains("\"*\""), "{text}");
        assert_eq!(parse(&text).unwrap().hashes, g.hashes);
    }

    #[test]
    fn a_bringup_build_has_a_shard_of_its_own() {
        assert_eq!(
            bringup_shard("fam", "toy-v0100"),
            Path::new("fam").join("bringup").join("toy-v0100.json")
        );
        // every verified build of the catalogue: the shard its status names, under the tree
        let mut verified = 0;
        for (_, b) in ngfxe_catalogue::CATALOGUE.builds() {
            if let BuildStatus::Verified { shard, .. } = b.status {
                let rel: PathBuf = shard
                    .trim_start_matches(TREE)
                    .split('/')
                    .filter(|c| !c.is_empty())
                    .collect();
                assert_eq!(shard_of(b.id).unwrap(), rel, "{}", b.id);
                verified += 1;
            }
        }
        assert!(verified > 0);
        assert!(shard_of("no-such-build").is_err());
    }

    #[test]
    fn a_synthetic_bringup_build_is_written_beside_its_menu_set_never_into_it() {
        // two verified builds of one menu set and a build being brought up on the same set: the bring-up build's
        // rows go to its own shard, and `*` is the verified builds' alone
        let g = golden(
            &[
                ("s", "v1", "c", &["A"]),
                ("s", "v2", "c", &["A"]),
                ("s", "new", "c", &["A"]),
            ],
            &[("v1", "d1"), ("v2", "d2")],
        );
        let dir = std::env::temp_dir().join(format!("ngfxe-shards-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let shard = |b: &str| -> Result<PathBuf, String> {
            Ok(match b {
                "new" => bringup_shard("toy", "new"),
                _ => Path::new("toy").join("set1.json"),
            })
        };
        let wrote = save_tree(&dir, &g, &BTreeSet::new(), &shard).unwrap();
        assert_eq!(
            wrote,
            [
                dir.join("toy").join("bringup").join("new.json"),
                dir.join("toy").join("set1.json")
            ]
        );
        let sets = std::fs::read_to_string(dir.join("toy").join("set1.json")).unwrap();
        assert!(
            sets.contains("\"_builds\": [\n  \"v1\",\n  \"v2\"\n ]") && sets.contains("\"*\""),
            "{sets}"
        );
        assert!(!sets.contains("\"new\""), "{sets}");
        let own = std::fs::read_to_string(dir.join("toy").join("bringup").join("new.json")).unwrap();
        assert!(own.contains("\"_builds\": [\n  \"new\"\n ]"), "{own}");
        // read back, the tree is the golden; a second shard holding the same row is refused
        let back = load_tree(&dir).unwrap();
        assert_eq!(back.hashes, g.hashes);
        assert_eq!(back.dies, g.dies);
        let mut twice = back.clone();
        assert!(merge(&mut twice, back, "test").is_err());
        // a build the program does not know keeps its shard, though its rows are in the golden written
        let mut moved = g.clone();
        moved.hashes.get_mut("s").unwrap().get_mut("new").unwrap().clear();
        let known = |b: &str| {
            if b == "new" {
                Err(String::from("unknown"))
            } else {
                shard(b)
            }
        };
        assert!(save_tree(&dir, &moved, &BTreeSet::new(), &known).is_err());
        let wrote = save_tree(&dir, &moved, &set(&["new"]), &known).unwrap();
        assert_eq!(wrote, [dir.join("toy").join("set1.json")]);
        assert_eq!(load_tree(&dir).unwrap().hashes, g.hashes);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_shard_refuses_what_it_cannot_hold() {
        let bad = "{\"_builds\": [\"b1\"], \"s\": {\"b2\": {\"c\": [\"A\"]}}}";
        assert!(parse(bad).unwrap_err().contains("b2"));
        let twice = "{\"_builds\": [\"b1\"], \"s\": {\"*\": {\"c\": [\"A\"]}, \"b1\": {\"c\": [\"B\"]}}}";
        assert!(parse(twice).unwrap_err().contains("both"));
    }
}
