// SPDX-License-Identifier: MPL-2.0

//! Where everything lands: the crates the hardware inventory names, held to the workspace and to the crates designed
//! but not yet built.
//!
//! `hardware.yaml` says of every family, node and item what models it today (`model`) and where a model of it lands
//! (`lands_in`), and of every kind of item the crate its items land in (`crate`). Those were free sentences; here they
//! are checked, so the map cannot name a crate that was folded away or never designed:
//!
//! - **every crate a text names exists**: a `model` names workspace crates only; a `lands_in`, a kind's `crate` and an
//!   item's own `crate` name a workspace crate or a row of `designed-crates.yaml` ([`Crates`]). A crate is named by its
//!   package name (`ngfxe-part-rf`, with or without a path after it); a family of crates by a pattern
//!   (`ngfxe-pmic-<lineage>`), which stands as long as one crate of the prefix is known;
//! - **every item has one home** ([`home`]): its own `crate`, else its kind's — and its `model` or `lands_in` names
//!   that crate, so the sentence and the key cannot part. An item that needs no model (`no-model`) or is out of the
//!   implementation scope (`out-of-scope`) has no home, and an item nothing is known of yet (`unknown`, with neither
//!   text) none either: every item is in exactly one row of the table [`lands_block`] writes, and the rows add up to
//!   the inventory;
//! - **the designed list only shrinks to the truth**: a row whose crate has joined the workspace is stale and fails.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use super::hardware::Inventory;
use ngfxe_catalog_facts::yaml::Value;

use super::render::{code, md};
use crate::util::report::Report;

/// A crate named in a text of the inventory.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Named {
    /// A crate by its package name (`ngfxe-part-rf`).
    Crate(String),
    /// A family of crates, written `ngfxe-pmic-<lineage>`: the prefix up to and with its last `-`.
    Pattern(String),
}

/// The prefix every crate of the workspace bears.
const PREFIX: &str = "ngfxe-";

/// The crates a text names, in the order met: every word `ngfxe-<segment>(-<segment>)*` of lower-case letters and
/// digits, and a pattern where a `<placeholder>` stands for the last segment. A word inside a longer identifier
/// (`my-ngfxe-x`, `ngfxe_x`) is not one.
pub(crate) fn named(text: &str) -> Vec<Named> {
    let mut out = Vec::new();
    let mut rest = text;
    let mut before = None::<char>;
    while let Some(at) = rest.find(PREFIX) {
        let lead = rest[..at].chars().next_back().or(before);
        let word = &rest[at..];
        // the segments after `ngfxe`: each a `-` and letters or digits
        let mut len = PREFIX.len() - 1;
        let mut pattern = false;
        loop {
            let tail = &word[len..];
            let Some(after) = tail.strip_prefix('-') else { break };
            let seg = after
                .bytes()
                .take_while(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                .count();
            if seg == 0 {
                pattern = after.starts_with('<');
                break;
            }
            len += 1 + seg;
        }
        let own = !lead.is_some_and(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if own && len > PREFIX.len() - 1 {
            out.push(if pattern {
                Named::Pattern(format!("{}-", &word[..len]))
            } else {
                Named::Crate(word[..len].to_owned())
            });
        }
        before = word[..len].chars().next_back();
        rest = &word[len..];
    }
    out
}

/// The crates a text of the inventory may name.
#[derive(Default)]
pub(crate) struct Crates {
    /// The workspace's packages.
    pub(crate) built: BTreeSet<String>,
    /// The crates the plans design and the workspace does not hold: `designed-crates.yaml`'s rows by name.
    pub(crate) designed: BTreeMap<String, Value>,
}

impl Crates {
    /// The designed crates of `designed-crates.yaml`'s document, beside the workspace's `built`.
    pub(crate) fn new(built: BTreeSet<String>, designed: &Value) -> Crates {
        let rows = designed.get("crates").map(Value::items).unwrap_or_default();
        Crates {
            built,
            designed: rows.iter().map(|x| (x.text("name").to_owned(), x.clone())).collect(),
        }
    }

    /// Whether the workspace holds the crate.
    pub(crate) fn is_built(&self, name: &str) -> bool {
        self.built.contains(name)
    }

    /// Whether the crate is in the workspace or designed.
    pub(crate) fn knows(&self, name: &str) -> bool {
        self.built.contains(name) || self.designed.contains_key(name)
    }

    /// Whether a crate of the prefix is in the workspace or designed.
    fn knows_prefix(&self, prefix: &str) -> bool {
        self.built
            .iter()
            .chain(self.designed.keys())
            .any(|c| c.starts_with(prefix))
    }

    /// The findings of the designed list itself: a name twice, a name that is no crate's, a crate the workspace holds.
    pub(crate) fn check(&self, rel: &str, designed: &Value, r: &mut Report) {
        let mut seen = BTreeSet::new();
        for row in designed.get("crates").map(Value::items).unwrap_or_default() {
            let name = row.text("name");
            if named(name) != [Named::Crate(name.to_owned())] {
                r.fail(format!(
                    "{rel}: `{name}` is not a crate's name (`{PREFIX}<segment>-...`)"
                ));
            }
            if !seen.insert(name) {
                r.fail(format!("{rel}: the crate `{name}` is listed twice"));
            }
            if self.is_built(name) {
                r.fail(format!(
                    "{rel}: the crate `{name}` is in the workspace: it is designed no longer (remove its row)"
                ));
            }
        }
    }
}

/// A kind's `crate` as it is read: a crate, a pattern, or none.
fn kind_home(kind: &Value) -> Option<Named> {
    let text = kind.get("crate").and_then(Value::as_str)?;
    named(text).into_iter().next()
}

/// Whether the crate `name` is the home `want`.
fn is_home(want: &Named, name: &str) -> bool {
    match want {
        Named::Crate(c) => c == name,
        Named::Pattern(p) => name.starts_with(p.as_str()),
    }
}

/// Where an item lands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Home {
    /// In its kind's crate (or one of its kind's pattern).
    Kind,
    /// In a crate of its own (`crate` on the item).
    Own(String),
    /// Nothing the software sees: no model.
    NoModel,
    /// Out of the implementation scope.
    OutOfScope,
    /// Not known well enough to say, and nothing is said yet.
    Unknown,
}

/// The home of an item.
pub(crate) fn home(item: &Value) -> Home {
    let said =
        item.get("model").and_then(Value::as_str).is_some() || item.get("lands_in").and_then(Value::as_str).is_some();
    match (item.text("status"), item.get("crate").and_then(Value::as_str)) {
        ("no-model", _) => Home::NoModel,
        ("out-of-scope", _) => Home::OutOfScope,
        (_, Some(own)) => Home::Own(own.to_owned()),
        ("unknown", None) if !said => Home::Unknown,
        _ => Home::Kind,
    }
}

/// The crates a row's `model` and `lands_in` name.
fn texts(row: &Value) -> Vec<Named> {
    let mut out = Vec::new();
    for key in ["model", "lands_in"] {
        if let Some(t) = row.get(key).and_then(Value::as_str) {
            out.extend(named(t));
        }
    }
    out
}

/// Holds one text to the crates it may name.
fn check_text(what: &str, key: &str, text: &str, built_only: bool, crates: &Crates, fail: &mut dyn FnMut(String)) {
    for n in named(text) {
        match n {
            Named::Crate(c) if built_only && !crates.is_built(&c) => fail(format!(
                "{what}: `{key}` names `{c}`, which is not a crate of the workspace (`{key}` says what models it today)"
            )),
            Named::Crate(c) if !crates.knows(&c) => fail(format!(
                "{what}: `{key}` names `{c}`, which is neither a crate of the workspace nor a row of \
                 designed-crates.yaml"
            )),
            Named::Pattern(p) if built_only => fail(format!(
                "{what}: `{key}` names the pattern `{p}<...>`: what models it today is a crate"
            )),
            Named::Pattern(p) if !crates.knows_prefix(&p) => fail(format!(
                "{what}: `{key}` names the pattern `{p}<...>`, and no crate of the workspace or of \
                 designed-crates.yaml begins so"
            )),
            _ => {}
        }
    }
}

impl Inventory {
    /// The checks of where everything lands (the module's): the crates the texts name, every kind's crate, every
    /// item's home.
    pub(crate) fn check_places(&self, rel: &str, crates: &Crates, r: &mut Report) {
        let mut fail = |m: String| r.fail(format!("{rel}: {m}"));
        for (list, what) in [
            (self.families(), "family"),
            (self.nodes(), "node"),
            (self.items(), "item"),
        ] {
            for x in list {
                let who = format!("{what} `{}`", x.text("id"));
                if let Some(t) = x.get("model").and_then(Value::as_str) {
                    check_text(&who, "model", t, true, crates, &mut fail);
                }
                if let Some(t) = x.get("lands_in").and_then(Value::as_str) {
                    check_text(&who, "lands_in", t, false, crates, &mut fail);
                }
            }
        }
        for k in self.kinds() {
            let who = format!("kind `{}`", k.text("id"));
            let Some(t) = k.get("crate").and_then(Value::as_str) else {
                continue;
            };
            check_text(&who, "crate", t, false, crates, &mut fail);
            match named(t).as_slice() {
                [Named::Crate(c)] if c == t => {}
                [Named::Pattern(p)] if t.starts_with(p.as_str()) && t.ends_with('>') => {}
                _ => fail(format!(
                    "{who}: `crate` is one crate's name or one pattern (`{PREFIX}<role>-<...>`), found `{t}`"
                )),
            }
        }
        for item in self.items() {
            let who = format!("item `{}`", item.text("id"));
            let kind = self.kinds().iter().find(|k| k.text("id") == item.text("kind"));
            let of_kind = kind.and_then(kind_home);
            if let Some(own) = item.get("crate").and_then(Value::as_str) {
                if named(own) != [Named::Crate(own.to_owned())] {
                    fail(format!("{who}: `crate` is one crate's name, found `{own}`"));
                } else if !crates.knows(own) {
                    fail(format!(
                        "{who}: `crate` names `{own}`, which is neither a crate of the workspace nor a row of \
                         designed-crates.yaml"
                    ));
                }
                if of_kind.as_ref().is_some_and(|k| is_home(k, own)) {
                    fail(format!(
                        "{who}: `crate` is its kind's (`{own}`): the key is for an item that lands elsewhere"
                    ));
                }
            }
            let want = match home(item) {
                Home::Own(c) => Named::Crate(c),
                Home::Kind => match of_kind {
                    Some(k) => k,
                    None => {
                        fail(format!(
                            "{who}: its kind `{}` has no crate of its own: the item names the crate it lands in \
                             (`crate`)",
                            item.text("kind")
                        ));
                        continue;
                    }
                },
                Home::NoModel | Home::OutOfScope | Home::Unknown => continue,
            };
            let names = texts(item);
            let said = names.iter().any(|n| match n {
                Named::Crate(c) => is_home(&want, c),
                Named::Pattern(p) => want == Named::Pattern(p.clone()),
            });
            if !said {
                let spelled = match &want {
                    Named::Crate(c) => format!("`{c}`"),
                    Named::Pattern(p) => format!("a crate `{p}<...>`"),
                };
                fail(format!(
                    "{who}: it lands in {spelled} (its {}), and neither its `model` nor its `lands_in` names that",
                    if item.get("crate").is_some() {
                        "own `crate`"
                    } else {
                        "kind's `crate`"
                    }
                ));
            }
        }
    }
}

/// One row of the table of homes: a crate (or a pattern, or a reason for none) and the items in it.
#[derive(Default)]
struct Row<'a> {
    /// The kinds whose crate it is, each with how many of its items land here.
    kinds: BTreeMap<&'a str, usize>,
    /// The items that land here by a `crate` of their own, each with its kind.
    own: Vec<(&'a str, &'a str)>,
}

impl Row<'_> {
    fn items(&self) -> usize {
        self.kinds.values().sum::<usize>() + self.own.len()
    }
}

/// How a crate stands: in the workspace, designed, or a pattern.
fn standing(n: &Named, crates: &Crates) -> String {
    match n {
        Named::Crate(c) if crates.is_built(c) => "in the workspace".to_owned(),
        Named::Crate(c) => crates.designed.get(c).map_or("unknown".to_owned(), |row| {
            format!("designed: {}", md(row.text("designed_in")))
        }),
        Named::Pattern(p) => {
            let of = |set: &mut dyn Iterator<Item = &String>| -> Vec<String> {
                set.filter(|c| c.starts_with(p.as_str())).map(|c| code(c)).collect()
            };
            let built = of(&mut crates.built.iter());
            let designed = of(&mut crates.designed.keys());
            let mut parts = Vec::new();
            if !built.is_empty() {
                parts.push(format!("in the workspace: {}", built.join(", ")));
            }
            if !designed.is_empty() {
                parts.push(format!("designed: {}", designed.join(", ")));
            }
            parts.join("; ")
        }
    }
}

fn spell(n: &Named) -> String {
    match n {
        Named::Crate(c) => code(c),
        Named::Pattern(p) => code(&format!("{p}<...>")),
    }
}

/// The overview's table of where every item lands: one row per crate or pattern a kind names, the items that land
/// there by their kind and those that land there by a `crate` of their own; then the items with no home, by why. The
/// rows add up to the inventory.
pub(crate) fn lands_block(inv: &Inventory, crates: &Crates) -> String {
    let mut rows: BTreeMap<Named, Row<'_>> = BTreeMap::new();
    let (mut no_model, mut out_of_scope, mut unknown, mut unplaced) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for item in inv.items() {
        let (id, kind) = (item.text("id"), item.text("kind"));
        match home(item) {
            Home::Own(c) => rows.entry(Named::Crate(c)).or_default().own.push((id, kind)),
            Home::Kind => {
                let of_kind = inv.kinds().iter().find(|k| k.text("id") == kind).and_then(kind_home);
                match of_kind {
                    Some(k) => *rows.entry(k).or_default().kinds.entry(kind).or_default() += 1,
                    // a finding of the check: the row keeps the table's sum the inventory's
                    None => unplaced.push((id, kind)),
                }
            }
            Home::NoModel => no_model.push((id, kind)),
            Home::OutOfScope => out_of_scope.push((id, kind)),
            Home::Unknown => unknown.push((id, kind)),
        }
    }
    // a kind whose every item is elsewhere still names its crate
    for k in inv.kinds() {
        if let Some(h) = kind_home(k) {
            rows.entry(h).or_default().kinds.entry(k.text("id")).or_default();
        }
    }
    let mut out = String::from(
        "| Lands in | The crate | Kinds whose items land there (items) | Items that land there on their own | Items |\n\
         |---|---|---|---|---:|\n",
    );
    let mut total = 0;
    let order: Vec<&Named> = {
        // the kinds' order, then the crates only single items name
        let mut seen: Vec<&Named> = Vec::new();
        for k in inv.kinds() {
            if let Some(h) = kind_home(k)
                && let Some((key, _)) = rows.get_key_value(&h)
                && !seen.contains(&key)
            {
                seen.push(key);
            }
        }
        for key in rows.keys() {
            if !seen.contains(&key) {
                seen.push(key);
            }
        }
        seen
    };
    let list = |v: &[(&str, &str)]| -> String {
        let s: Vec<String> = v.iter().map(|(id, kind)| format!("{} ({kind})", code(id))).collect();
        if s.is_empty() { "—".to_owned() } else { s.join(", ") }
    };
    for key in order {
        let Some(row) = rows.get(key) else { continue };
        let kinds: Vec<String> = inv
            .kinds()
            .iter()
            .filter_map(|k| {
                row.kinds
                    .get(k.text("id"))
                    .map(|n| format!("{} {n}", code(k.text("id"))))
            })
            .collect();
        total += row.items();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} |",
            spell(key),
            standing(key, crates),
            if kinds.is_empty() {
                "—".to_owned()
            } else {
                kinds.join(", ")
            },
            list(&row.own),
            row.items()
        );
    }
    for (why, v) in [
        ("no model: nothing the software sees", &no_model),
        ("out of the implementation scope", &out_of_scope),
        ("unknown: not read well enough to place", &unknown),
        ("no crate named: neither its kind nor the item says", &unplaced),
    ] {
        if !v.is_empty() {
            total += v.len();
            let _ = writeln!(out, "| — | {why} | — | {} | {} |", list(v), v.len());
        }
    }
    let _ = writeln!(out, "| **all** | | {} kinds | | **{total}** |", inv.kinds().len());
    let _ = writeln!(
        out,
        "\nThe designed crates — what the plans name and the workspace does not hold yet (`designed-crates.yaml`); a \
         crate leaves the list when it joins the workspace:\n\n| Crate | What it will hold | Designed in | Named by |\n\
         |---|---|---|---|"
    );
    for (name, row) in &crates.designed {
        let mut by: Vec<String> = Vec::new();
        for (list, one, many) in [
            (inv.families(), "family", "families"),
            (inv.nodes(), "node", "nodes"),
            (inv.kinds(), "kind", "kinds"),
            (inv.items(), "item", "items"),
        ] {
            let n = list
                .iter()
                .filter(|x| {
                    ["model", "lands_in", "crate"].iter().any(|key| {
                        x.get(key)
                            .and_then(Value::as_str)
                            .is_some_and(|t| named(t).contains(&Named::Crate(name.clone())))
                    })
                })
                .count();
            if n > 0 {
                by.push(format!("{n} {}", if n == 1 { one } else { many }));
            }
        }
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} |",
            code(name),
            md(row.text("what")),
            md(row.text("designed_in")),
            if by.is_empty() { "—".to_owned() } else { by.join(", ") }
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::hardware::Inventory;
    use super::{Crates, Home, Named, home, lands_block, named};
    use crate::util::report::Report;
    use ngfxe_catalog_facts::yaml::parse;

    fn c(s: &str) -> Named {
        Named::Crate(s.to_owned())
    }

    #[test]
    fn a_text_names_its_crates() {
        assert_eq!(
            named("ngfxe-part-rf::helgo; RfPart X in ngfxe-parts (a remark)"),
            [c("ngfxe-part-rf"), c("ngfxe-parts")]
        );
        assert_eq!(
            named("ngfxe-ip-tiku / ngfxe-ip-wd2, ngfxe-cpu-c55x."),
            [c("ngfxe-ip-tiku"), c("ngfxe-ip-wd2"), c("ngfxe-cpu-c55x")]
        );
        // a pattern keeps its prefix; a placeholder mid-name too
        assert_eq!(
            named("ngfxe-pmic-<lineage>"),
            [Named::Pattern("ngfxe-pmic-".to_owned())]
        );
        assert_eq!(
            named("a ngfxe-subsys-<megacell> once identified, else ngfxe-subsys-lead3"),
            [Named::Pattern("ngfxe-subsys-".to_owned()), c("ngfxe-subsys-lead3")]
        );
        // not a crate's name: part of a longer word, the bare prefix, another spelling
        assert_eq!(named("my-ngfxe-x and ngfxe_parts and ngfxe- and ngfxe"), []);
        assert_eq!(named("data: rows in ngfxe-parts, a fitting"), [c("ngfxe-parts")]);
        assert_eq!(named("ngfxe-fw-kb's table"), [c("ngfxe-fw-kb")]);
    }

    const DESIGNED: &str = "crates:\n  - name: \"ngfxe-part-new\"\n    what: \"w\"\n    designed_in: \"p\"\n  - name: \
                            \"ngfxe-pmic-b\"\n    what: \"w\"\n    designed_in: \"p\"\n";

    fn crates() -> Crates {
        Crates::new(
            ["ngfxe-part-a", "ngfxe-pmic-a", "ngfxe-parts"]
                .map(str::to_owned)
                .into(),
            &parse(DESIGNED).expect("designed"),
        )
    }

    fn item(id: &str, kind: &str, status: &str, more: &str) -> String {
        format!(
            "  - id: \"{id}\"\n    kind: \"{kind}\"\n    name: \"{id}\"\n    names: []\n    part_numbers: []\n    what: \
             \"w\"\n    status: \"{status}\"\n{more}    evidence: \"[D]\"\n    source: \"s\"\n    products: []\n"
        )
    }

    fn inventory(items: &str) -> Inventory {
        let text = format!(
            "schema: 3\nfamilies: []\nnodes: []\nkinds:\n  - id: \"part\"\n    title: \"t\"\n    needs: \"all\"\n    \
             crate: \"ngfxe-part-a\"\n  - id: \"pmic\"\n    title: \"t\"\n    needs: \"all\"\n    crate: \
             \"ngfxe-pmic-<lineage>\"\n  - id: \"driver\"\n    title: \"t\"\n    needs: \"none\"\n    crate: \
             null\nitems:\n{items}"
        );
        Inventory {
            doc: parse(&text).expect("inventory"),
        }
    }

    fn findings(items: &str) -> Vec<String> {
        let mut r = Report::new("t");
        inventory(items).check_places("h", &crates(), &mut r);
        r.failures
    }

    #[test]
    fn every_item_names_its_home() {
        let good = [
            item(
                "a",
                "part",
                "modelled",
                "    model: \"ngfxe-part-a::x; X in ngfxe-parts\"\n    lands_in: null\n",
            ),
            item(
                "b",
                "part",
                "part-model",
                "    model: null\n    lands_in: \"ngfxe-part-a, a module\"\n",
            ),
            // a pattern is met by a crate of its prefix, built or designed
            item(
                "p",
                "pmic",
                "part-model",
                "    model: null\n    lands_in: \"ngfxe-pmic-b (p)\"\n",
            ),
            // an item that lands elsewhere says so, and its text names that crate
            item(
                "s",
                "part",
                "reusable",
                "    model: null\n    lands_in: \"a switch of ngfxe-part-new\"\n    crate: \"ngfxe-part-new\"\n",
            ),
            // a kind with no crate of its own: each item names its own
            item(
                "d",
                "driver",
                "part-model",
                "    model: null\n    lands_in: \"ngfxe-part-a\"\n    crate: \"ngfxe-part-a\"\n",
            ),
            // nothing to model, out of scope, nothing said yet: no home
            item("n", "part", "no-model", "    model: null\n    lands_in: null\n"),
            item("o", "pmic", "out-of-scope", "    model: null\n    lands_in: null\n"),
            item("u", "part", "unknown", "    model: null\n    lands_in: null\n"),
        ]
        .concat();
        assert_eq!(findings(&good), Vec::<String>::new());
        let inv = inventory(&good);
        let homes: Vec<Home> = inv.items().iter().map(home).collect();
        assert_eq!(
            homes,
            [
                Home::Kind,
                Home::Kind,
                Home::Kind,
                Home::Own("ngfxe-part-new".to_owned()),
                Home::Own("ngfxe-part-a".to_owned()),
                Home::NoModel,
                Home::OutOfScope,
                Home::Unknown
            ]
        );
        // the table's rows add up to the inventory
        let table = lands_block(&inv, &crates());
        assert!(
            table.contains("| `ngfxe-part-a` | in the workspace | `part` 2 | `d` (driver) | 3 |"),
            "{table}"
        );
        assert!(
            table.contains(
                "| `ngfxe-pmic-<...>` | in the workspace: `ngfxe-pmic-a`; designed: `ngfxe-pmic-b` | `pmic` 1 | — | 1 |"
            ),
            "{table}"
        );
        assert!(
            table.contains("| `ngfxe-part-new` | designed: p | — | `s` (part) | 1 |"),
            "{table}"
        );
        assert!(table.contains("| **all** | | 3 kinds | | **8** |"), "{table}");
    }

    #[test]
    fn a_text_that_names_a_crate_nobody_has_fails() {
        for (more, kind, why) in [
            // what models it today is in the workspace
            (
                "    model: \"ngfxe-part-new\"\n    lands_in: \"ngfxe-part-a\"\n",
                "part",
                "`model` names `ngfxe-part-new`, which is not a crate of the workspace",
            ),
            (
                "    model: null\n    lands_in: \"ngfxe-part-a and ngfxe-part-gone\"\n",
                "part",
                "`lands_in` names `ngfxe-part-gone`, which is neither a crate of the workspace nor a row",
            ),
            (
                "    model: null\n    lands_in: \"a ngfxe-node-<line> some day, ngfxe-part-a\"\n",
                "part",
                "the pattern `ngfxe-node-<...>`, and no crate",
            ),
            // the home is named
            (
                "    model: null\n    lands_in: \"a row in ngfxe-parts\"\n",
                "part",
                "it lands in `ngfxe-part-a` (its kind's `crate`), and neither its `model` nor its `lands_in` names",
            ),
            (
                "    model: null\n    lands_in: \"ngfxe-part-a\"\n",
                "pmic",
                "it lands in a crate `ngfxe-pmic-<...>` (its kind's `crate`)",
            ),
            (
                "    model: null\n    lands_in: \"ngfxe-part-a\"\n    crate: \"ngfxe-part-new\"\n",
                "part",
                "it lands in `ngfxe-part-new` (its own `crate`)",
            ),
            // an item's own crate: a crate somebody has, and not its kind's
            (
                "    model: null\n    lands_in: \"ngfxe-part-a\"\n    crate: \"ngfxe-part-a\"\n",
                "part",
                "`crate` is its kind's (`ngfxe-part-a`)",
            ),
            (
                "    model: null\n    lands_in: \"ngfxe-part-a\"\n    crate: \"ngfxe-part-gone\"\n",
                "part",
                "`crate` names `ngfxe-part-gone`",
            ),
            (
                "    model: null\n    lands_in: \"ngfxe-part-a\"\n",
                "driver",
                "its kind `driver` has no crate of its own",
            ),
        ] {
            let all = findings(&item("x", kind, "part-model", more)).join("\n");
            assert!(all.contains(why), "{more:?}: {all}");
        }
    }

    #[test]
    fn the_designed_list_holds_no_crate_the_workspace_has() {
        let doc = parse(
            "crates:\n  - name: \"ngfxe-part-a\"\n    what: \"w\"\n    designed_in: \"p\"\n  - name: \"ngfxe-x\"\n    what: \
             \"w\"\n    designed_in: \"p\"\n  - name: \"ngfxe-x\"\n    what: \"w\"\n    designed_in: \"p\"\n  - name: \"part x\"\n    \
             what: \"w\"\n    designed_in: \"p\"\n",
        )
        .expect("designed");
        let crates = Crates::new(["ngfxe-part-a".to_owned()].into(), &doc);
        let mut r = Report::new("t");
        crates.check("d", &doc, &mut r);
        let all = r.failures.join("\n");
        assert!(all.contains("`ngfxe-part-a` is in the workspace"), "{all}");
        assert!(all.contains("`ngfxe-x` is listed twice"), "{all}");
        assert!(all.contains("`part x` is not a crate's name"), "{all}");
    }
}
