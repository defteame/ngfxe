// SPDX-License-Identifier: MPL-2.0

//! ngfxe's own sources (`src/emulator/data/sources.yaml`): its design (`design:`), its scope rules (`scope:`) and its
//! surveys of the phones it models (`survey:`), each listed once with what it says. A string of the emulator's data,
//! and ngfxe's code that cites sources ([`CRATES`]: the descriptors' evidence, the DSP's stand-in, the firmware
//! tools' knowledge base, the C55x deltas), cites one by its id, what follows the id naming the part, the page or the
//! row (`design:architecture manifest row 12`).
//!
//! The checks: an id is a known prefix, `:`, and lower-case letters, digits and `-`, listed once; a kind once, and
//! every source of a listed kind; every id the data or the code cites is ngfxe's or the product catalog's (its
//! `sources.yaml`); every entry of ngfxe's is cited by the data or the code (an entry nothing cites is stale); and no
//! id is both ngfxe's and the catalog's. A web address in a string is never read for ids.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::LazyLock;

use anyhow::{Context, Result};
use ngfxe_catalog_facts::Facts;
use ngfxe_catalog_facts::yaml::Value;
use regex::Regex;

use super::data::Data;
use super::{DESIGNED, HARDWARE, SOURCES, products_path};
use crate::util::report::Report;

/// The prefixes of an id, the catalog's and ngfxe's: what a text is read for.
const PREFIXES: &[&str] = &[
    "census", "prior", "doc", "reading", "design", "scope", "survey", "listing", "web",
];
/// The prefixes of ngfxe's own ids.
const OURS: &[&str] = &["design", "scope", "survey"];
/// Where ngfxe's code cites the sources, from the repository's root: the descriptor crates.
pub(crate) const CRATES: &[&str] = &[
    "src/emulator/libs/phones",
    "src/emulator/libs/dsp/ngfxe-dsp-hle-mdi",
    "src/firmware-tools/libs/foundation/ngfxe-fw-kb",
    "src/shared/libs/isa/ngfxe-c55x-deltas",
];

/// An id where it is cited: a prefix, `:`, a name; not inside a word, a path or an address.
static CITED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(&format!(
        r"(?:^|[^\w/.:-])((?:{}):[a-z0-9][a-z0-9-]*)",
        PREFIXES.join("|")
    ))
    .expect("the id pattern")
});
/// A web address, which is not read for ids.
static URL: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"https?://\S+").expect("the address pattern"));

/// Whether `s` is an id of ngfxe's in form.
fn is_ours(s: &str) -> bool {
    let Some((prefix, name)) = s.split_once(':') else {
        return false;
    };
    OURS.contains(&prefix)
        && name
            .split('-')
            .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

/// The ids a text cites, in order.
fn cited(text: &str) -> Vec<String> {
    let text = URL.replace_all(text, " ");
    CITED.captures_iter(&text).map(|c| c[1].to_owned()).collect()
}

/// Every string of a file's values, as `(<file>: <path of keys>, text)`.
fn strings<'a>(file: &str, v: &'a Value, out: &mut Vec<(String, &'a str)>) {
    walk(file, "", v, out);
}

fn walk<'a>(file: &str, at: &str, v: &'a Value, out: &mut Vec<(String, &'a str)>) {
    match v {
        Value::Str(s) | Value::Text(s) => out.push((format!("{file}: {at}"), s)),
        Value::Seq(items) => {
            for (i, x) in items.iter().enumerate() {
                walk(file, &format!("{at}[{i}]"), x, out);
            }
        }
        Value::Map(entries) => {
            for (k, x) in entries {
                let path = if at.is_empty() { k.clone() } else { format!("{at}.{k}") };
                walk(file, &path, x, out);
            }
        }
        Value::Null | Value::Bool(_) | Value::Int(_) => {}
    }
}

/// Every Rust file under `dir`, as `(its path from the root, its text)`; nothing where `dir` is not there.
fn rust_files(root: &Path, dir: &str, out: &mut Vec<(String, String)>) -> std::io::Result<()> {
    let path = root.join(dir);
    if !path.is_dir() {
        return Ok(());
    }
    let mut entries: Vec<_> = std::fs::read_dir(&path)?.collect::<Result<_, _>>()?;
    entries.sort_by_key(std::fs::DirEntry::file_name);
    for e in entries {
        let name = e.file_name().to_string_lossy().into_owned();
        let rel = format!("{dir}/{name}");
        if e.file_type()?.is_dir() {
            if name != "target" && !name.starts_with('.') {
                rust_files(root, &rel, out)?;
            }
        } else if name.ends_with(".rs") {
            out.push((rel, std::fs::read_to_string(e.path())?));
        }
    }
    Ok(())
}

/// The checks of ngfxe's sources (`doc`) against themselves, against `texts` (every string of the emulator's data and
/// every source file of the code, as `(where, text)`) and against `catalog`, the product catalog's ids.
fn check(doc: &Value, texts: &[(String, &str)], catalog: &BTreeSet<&str>) -> Vec<String> {
    let mut out = Vec::new();
    let mut kinds = BTreeSet::new();
    for k in doc.get("kinds").map(Value::items).unwrap_or_default() {
        if !kinds.insert(k.text("kind")) {
            out.push(format!("{SOURCES}: kinds: `{}` twice", k.text("kind")));
        }
    }
    let mut ids: BTreeMap<&str, usize> = BTreeMap::new();
    for (i, s) in doc
        .get("sources")
        .map(Value::items)
        .unwrap_or_default()
        .iter()
        .enumerate()
    {
        let id = s.text("id");
        let at = format!("{SOURCES}: sources[{i}] `{id}`");
        if !is_ours(id) {
            out.push(format!(
                "{at}: an id is a prefix ({}), `:`, and lower-case letters, digits and `-`",
                OURS.join(", ")
            ));
        }
        if ids.insert(id, 0).is_some() {
            out.push(format!("{at}: listed twice"));
        }
        if catalog.contains(id) {
            out.push(format!("{at}: the product catalog lists it too: an id is one list's"));
        }
        if !kinds.contains(s.text("kind")) {
            out.push(format!("{at}: kind `{}` is no kind of `kinds`", s.text("kind")));
        }
    }
    for (at, text) in texts {
        for id in cited(text) {
            match ids.get_mut(id.as_str()) {
                Some(n) => *n += 1,
                None if catalog.contains(id.as_str()) => {}
                None => out.push(format!(
                    "{at}: cites `{id}`, which is no source of {SOURCES} or of the product catalog"
                )),
            }
        }
    }
    for (id, n) in &ids {
        if *n == 0 {
            out.push(format!(
                "{SOURCES}: `{id}` is cited by neither the emulator's data nor the code (a stale entry)"
            ));
        }
    }
    out
}

/// ngfxe's sources held to the emulator's data, the code ([`CRATES`]) and the product catalog's sources.
///
/// # Errors
/// A source file of the code cannot be read.
pub(crate) fn check_all(root: &Path, facts: &Facts, data: &Data, r: &mut Report) -> Result<()> {
    let catalog: BTreeSet<&str> = facts
        .sources
        .get("sources")
        .map(Value::items)
        .unwrap_or_default()
        .iter()
        .map(|s| s.text("id"))
        .collect();
    let mut texts: Vec<(String, &str)> = Vec::new();
    strings(HARDWARE, &data.hardware, &mut texts);
    strings(DESIGNED, &data.designed, &mut texts);
    for (generation, doc) in &data.products {
        strings(&products_path(generation), doc, &mut texts);
    }
    let mut code = Vec::new();
    for dir in CRATES {
        rust_files(root, dir, &mut code).with_context(|| format!("reading {dir}"))?;
    }
    texts.extend(code.iter().map(|(p, t)| (p.clone(), t.as_str())));
    for finding in check(&data.sources, &texts, &catalog) {
        r.fail(finding);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use ngfxe_catalog_facts::yaml::parse;

    use super::{check, cited, is_ours};

    const FILE: &str = "schema: 1\nkinds:\n  - kind: \"design\"\n    description: \"d\"\nsources:\n  - id: \
                        \"design:architecture\"\n    kind: \"design\"\n    title: \"t\"\n    description: \"d\"\n";

    fn run(file: &str, texts: &[&str], catalog: &[&str]) -> Vec<String> {
        let doc = parse(file).expect("the test's file");
        let texts: Vec<(String, &str)> = texts.iter().map(|t| ("f".to_owned(), *t)).collect();
        let catalog: BTreeSet<&str> = catalog.iter().copied().collect();
        check(&doc, &texts, &catalog)
    }

    #[test]
    fn the_ids_a_text_cites() {
        assert_eq!(
            cited("census:dct4 core; design:architecture manifest row 12"),
            ["census:dct4", "design:architecture"]
        );
        assert!(cited("https://example.org/doc:zz37 a/doc:zz37 xdoc:zz37 abc:g08").is_empty());
        assert!(is_ours("scope:radio") && is_ours("survey:dsp"));
        assert!(!is_ours("census:dct4") && !is_ours("design:") && !is_ours("design:a--b"));
    }

    /// Every id cited is ngfxe's or the catalog's, every entry of ngfxe's is cited, and no id is both.
    #[test]
    fn every_cited_id_is_listed_and_every_entry_cited() {
        assert!(
            run(
                FILE,
                &["design:architecture row 3", "census:dct4 SoC"],
                &["census:dct4"]
            )
            .is_empty()
        );
        assert_eq!(
            run(FILE, &["design:architecture", "census:bb5"], &["census:dct4"]),
            ["f: cites `census:bb5`, which is no source of src/emulator/data/sources.yaml or of the product catalog"]
        );
        assert_eq!(
            run(FILE, &["census:dct4"], &["census:dct4"]),
            [
                "src/emulator/data/sources.yaml: `design:architecture` is cited by neither the emulator's data nor the \
              code (a stale entry)"
            ]
        );
        let both = run(FILE, &["design:architecture"], &["design:architecture"]);
        assert!(
            both.iter().any(|f| f.contains("the product catalog lists it too")),
            "{both:?}"
        );
    }

    /// The grammars the emulator shares with the catalog (its `grammar.tsv`): a catalog source id is read whole where
    /// a text cites it, and a designator's slug is the catalogue's one slug.
    #[test]
    fn the_shared_grammars_hold() {
        let path =
            crate::util::tree::repo_root().join("src/product-catalog/libs/facts/ngfxe-catalog-facts/grammar.tsv");
        let text = std::fs::read_to_string(&path).expect("the grammar's cases");
        let mut n = 0;
        for line in text.lines().filter(|l| !l.starts_with('#')).skip(1) {
            let [grammar, input, output] = line.split('\t').collect::<Vec<_>>()[..] else {
                panic!("a case of three cells: `{line}`");
            };
            match (grammar, output) {
                ("source-id", "ok") => assert_eq!(cited(&format!("({input} p. 3)")), [input], "{input}"),
                ("designator-slug", slug) => {
                    assert_eq!(ngfxe_catalogue::ids::slug(input), slug, "{input}");
                    assert_eq!(ngfxe_catalog_facts::designator_slug(input), slug, "{input}");
                }
                _ => continue,
            }
            n += 1;
        }
        assert!(n >= 8, "{n} cases");
    }
}
