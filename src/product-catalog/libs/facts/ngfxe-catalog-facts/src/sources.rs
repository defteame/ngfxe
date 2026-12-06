// SPDX-License-Identifier: MPL-2.0

//! The catalog's sources: `sources.yaml` lists, once, every source a statement cites by id. A `source` (or any other
//! string of the catalog) cites one by its id, what follows the id naming the part, the page or the row
//! (`census:dct4 core`, `doc:zz37/L3 L4 Issue 2 2004-11 ZZ-37 ZZ-38/02-zz37-parts p. 11`).
//!
//! The checks the schema cannot make: an id is a known prefix, `:`, and lower-case letters, digits and `-`, and is
//! listed once; a source's kind is one of `kinds`, each kind once; an address is `http(s)`; a day is a real day
//! `YYYY-MM-DD`; a set of service documents names the product types it covers; every id a string of the catalog
//! cites is an entry, and every entry is cited. A web address in a string is never read for ids. ngfxe shares the id
//! grammar (this package's `grammar.tsv`).

use std::collections::{BTreeMap, BTreeSet};

use regex::Regex;

use super::dates;
use super::yaml::Value;

/// The prefixes of an id, by what the source is.
pub(crate) const PREFIXES: &[&str] = &["census", "prior", "doc", "reading", "survey", "listing", "web"];
/// The kind of a set of Nokia's service documents: the `doc:` sources.
const DOCUMENTS: &str = "service-documents";
/// The patterns that find the ids a text cites, made once per check.
pub(crate) struct Ids {
    /// An id where it is cited: a prefix, `:`, a name; not inside a word, a path or an address.
    cited: Regex,
    /// A web address, which is not read for ids.
    url: Regex,
}

impl Ids {
    pub(crate) fn new() -> Ids {
        Ids {
            cited: Regex::new(&format!(
                r"(?:^|[^\w/.:-])((?:{}):[a-z0-9][a-z0-9-]*)",
                PREFIXES.join("|")
            ))
            .expect("the id pattern"),
            url: Regex::new(r"https?://\S+").expect("the address pattern"),
        }
    }

    /// The ids a text cites, in order.
    pub(crate) fn cited(&self, text: &str) -> Vec<String> {
        let text = self.url.replace_all(text, " ");
        self.cited.captures_iter(&text).map(|c| c[1].to_owned()).collect()
    }
}

/// Whether `s` is an id in form.
pub(crate) fn is_id(s: &str) -> bool {
    let Some((prefix, name)) = s.split_once(':') else {
        return false;
    };
    PREFIXES.contains(&prefix)
        && name
            .split('-')
            .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit()))
}

/// Every string of a file's values, as `(<file>: <path of keys>, text)` (`…/facts.yaml: identity.generation[1].source`).
pub(crate) fn strings<'a>(file: &str, v: &'a Value, out: &mut Vec<(String, &'a str)>) {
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

/// Whether `s` is a real day written `YYYY-MM-DD`.
fn day(s: &str) -> bool {
    s.len() == 10 && dates::span_in(s, 1990..=2100).is_some_and(|(a, b)| a == b)
}

/// The checks of `sources.yaml` (`rel`) against itself and against `texts`, every string of the catalog's other
/// files as `(file: path, text)`.
pub(crate) fn check(rel: &str, doc: &Value, texts: &[(String, &str)]) -> Vec<String> {
    let mut out = Vec::new();
    if doc.int("schema") != Some(super::schema::VERSION) {
        out.push(format!(
            "{rel}: schema: this tool reads schema {}",
            super::schema::VERSION
        ));
    }
    let mut kinds = BTreeSet::new();
    for k in doc.get("kinds").map(Value::items).unwrap_or_default() {
        if !kinds.insert(k.text("kind")) {
            out.push(format!("{rel}: kinds: `{}` twice", k.text("kind")));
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
        let at = format!("{rel}: sources[{i}] `{id}`");
        if !is_id(id) {
            out.push(format!(
                "{at}: an id is a prefix ({}), `:`, and lower-case letters, digits and `-`",
                PREFIXES.join(", ")
            ));
        }
        if ids.insert(id, 0).is_some() {
            out.push(format!("{at}: listed twice"));
        }
        let kind = s.text("kind");
        if !kinds.contains(kind) {
            out.push(format!("{at}: kind `{kind}` is no kind of `kinds`"));
        }
        for key in ["url", "archived"] {
            if let Some(u) = s.get(key).and_then(Value::as_str)
                && !(u.starts_with("http://") || u.starts_with("https://"))
            {
                out.push(format!("{at}: {key}: an address is http(s)"));
            }
        }
        for key in ["read", "date"] {
            if let Some(d) = s.get(key).and_then(Value::as_str)
                && !day(d)
            {
                out.push(format!("{at}: {key}: `{d}` is not a day YYYY-MM-DD"));
            }
        }
        let documents = id.starts_with("doc:");
        if documents != (kind == DOCUMENTS) {
            out.push(format!(
                "{at}: a `doc:` id is a source of the kind `{DOCUMENTS}`, and only it"
            ));
        }
        if documents && id != "doc:service-bulletins" && s.texts("designators").is_empty() {
            out.push(format!(
                "{at}: a set of service documents names the product types it covers (designators)"
            ));
        }
        if s.get("url").is_some() != s.get("read").is_some() {
            out.push(format!(
                "{at}: a web page has its address and the day it was read, both"
            ));
        }
    }
    let patterns = Ids::new();
    for (at, text) in texts {
        for id in patterns.cited(text) {
            match ids.get_mut(id.as_str()) {
                Some(n) => *n += 1,
                None => out.push(format!("{at}: cites `{id}`, which is no source of {rel}")),
            }
        }
    }
    for (id, n) in &ids {
        if *n == 0 {
            out.push(format!(
                "{rel}: `{id}` is cited by no statement of the catalog (a stale entry)"
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::yaml;

    const FILE: &str = "schema: 7\nkinds:\n  - kind: \"measurement\"\n    description: \"m\"\n  - kind: \
                        \"service-documents\"\n    description: \"d\"\nsources:\n  - id: \"census:dct4\"\n    kind: \
                        \"measurement\"\n    title: \"t\"\n    date: \"2026-10-08\"\n  - id: \"doc:zz37\"\n    kind: \
                        \"service-documents\"\n    title: \"t\"\n    designators:\n      - \"ZZ-37\"\n";

    fn run(file: &str, texts: &[&str]) -> Vec<String> {
        let doc = yaml::parse(file).expect("the test's file");
        let texts: Vec<(String, &str)> = texts.iter().map(|t| ("f: s".to_owned(), *t)).collect();
        check("sources.yaml", &doc, &texts)
    }

    #[test]
    fn the_ids_a_text_cites() {
        let ids = Ids::new();
        let cited = |t| ids.cited(t);
        assert_eq!(
            cited("census:dct4 core; doc:zz37/L3 L4 p. 11"),
            ["census:dct4", "doc:zz37"]
        );
        // in an address, a path or a word, no id
        assert!(cited("https://example.org/doc:zz37 a/doc:zz37 xdoc:zz37 abc:g08").is_empty());
        assert_eq!(cited("(prior:manifest row 12)"), ["prior:manifest"]);
        for good in ["census:dct4", "doc:zz37-b", "web:forum-nokia-devices"] {
            assert!(is_id(good), "{good}");
        }
        for bad in ["census", "ngfxe:x1", "doc:ZZ37", "doc:", "doc:a--b", "plan:0011"] {
            assert!(!is_id(bad), "{bad}");
        }
    }

    #[test]
    fn every_cited_id_is_listed_and_every_entry_cited() {
        assert!(run(FILE, &["census:dct4 core", "doc:zz37/02-parts p. 3"]).is_empty());
        let out = run(FILE, &["census:dct4", "doc:zz37", "census:bb5 SoC"]);
        assert_eq!(out, ["f: s: cites `census:bb5`, which is no source of sources.yaml"]);
        let out = run(FILE, &["census:dct4"]);
        assert_eq!(
            out,
            ["sources.yaml: `doc:zz37` is cited by no statement of the catalog (a stale entry)"]
        );
    }

    #[test]
    fn an_entry_is_held_to_its_form() {
        let all = ["census:dct4", "doc:zz37", "doc:zz38"];
        let bad = FILE.replace("2026-10-08", "2026-13-01")
            + "  - id: \"doc:zz38\"\n    kind: \"measurement\"\n    title: \"t\"\n";
        let out = run(&bad, &all);
        assert!(out.iter().any(|f| f.contains("is not a day")), "{out:?}");
        assert!(
            out.iter()
                .any(|f| f.contains("`doc:zz38`: a `doc:` id is a source of the kind")),
            "{out:?}"
        );
        let twice = FILE.to_owned() + "  - id: \"census:dct4\"\n    kind: \"measurement\"\n    title: \"t\"\n";
        assert!(run(&twice, &all[..2]).iter().any(|f| f.contains("listed twice")));
    }
}
