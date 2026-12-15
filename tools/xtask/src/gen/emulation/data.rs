// SPDX-License-Identifier: MPL-2.0

//! The emulator's data (`src/emulator/data/`), read and held to its form: every file in the catalog's YAML subset and
//! in its canonical form (`gen emulation` writes it back so), of schema 1, with the keys and values below and no
//! other; `hardware.yaml` row for row the facts' inventory, in its order; `products/<generation>.yaml` one row per
//! product type of the generation that has something to say, by designator, in designator order.

use std::path::Path;

use anyhow::Result;
use ngfxe_catalog_facts::Facts;
use ngfxe_catalog_facts::yaml::{self, Value};

use super::{DESIGNED, GENERATIONS, HARDWARE, SOURCES, products_path};
use crate::util::report::Report;

/// The data's schema.
const VERSION: i64 = 1;
/// The emulation status of a family, a node or an item.
#[rustfmt::skip]
pub(crate) const STATUS: &[&str] = &[
    "modelled", "reusable", "no-model", "part-model", "block-revision", "core-variant", "node", "family", "unknown", "out-of-scope",
];
/// How a kind's items enter a product's cost class.
const NEEDS: &[&str] = &["all", "any", "none"];
/// How a processor of its own is modelled first.
const FIRST_MODEL: &[&str] = &["absent", "part-model", "peer", "lle-node", "listed"];
/// What a product file's cell says.
pub(crate) const PRODUCT_FILE: &[&str] = &["optional", "needed"];
/// The evidence tags a statement of the data may carry.
const TAGS: &[&str] = &["[C]", "[C:hw]", "[C:fw]", "[C:run]", "[D]", "[S]", "[U]", "[R]", "[W]"];

/// The emulator's data as read.
pub(crate) struct Data {
    pub(crate) hardware: Value,
    pub(crate) designed: Value,
    pub(crate) sources: Value,
    /// Each generation's products file, in [`GENERATIONS`]' order.
    pub(crate) products: Vec<(&'static str, Value)>,
}

/// One file read and parsed; its canonical text queued.
fn load(root: &Path, rel: &str, r: &mut Report, outputs: &mut Vec<(String, String)>) -> Option<Value> {
    let Ok(text) = std::fs::read_to_string(root.join(rel)) else {
        r.fail(format!("{rel}: missing"));
        return None;
    };
    match yaml::parse(&text) {
        Ok(v) => {
            if v.int("schema") != Some(VERSION) {
                r.fail(format!("{rel}: schema: this xtask reads schema {VERSION}"));
            }
            outputs.push((rel.to_owned(), yaml::emit(&v)));
            Some(v)
        }
        Err(e) => {
            r.fail(format!("{rel}: {e}"));
            None
        }
    }
}

/// The keys of a mapping that are not among `known`.
fn unknown_keys<'a>(v: &'a Value, known: &[&str]) -> Vec<&'a str> {
    v.entries()
        .iter()
        .map(|(k, _)| k.as_str())
        .filter(|k| !known.contains(k))
        .collect()
}

/// A text, or `null`.
fn text_or_null(v: &Value, key: &str) -> bool {
    matches!(v.get(key), None | Some(Value::Null)) || v.get(key).and_then(Value::as_str).is_some()
}

/// Holds a row of `hardware.yaml` to its section's keys and values.
fn check_row(section: &str, row: &Value, at: &str, r: &mut Report) {
    let known: &[&str] = match section {
        "families" => &["id", "generation", "status", "model", "lands_in"],
        "nodes" => &["id", "status", "model", "lands_in", "processor"],
        "kinds" => &["id", "needs", "crate"],
        _ => &[
            "id",
            "status",
            "model",
            "lands_in",
            "measured_on",
            "crate",
            "code",
            "processor",
            "note",
        ],
    };
    for k in unknown_keys(row, known) {
        r.fail(format!("{HARDWARE}: {at}: `{k}` is no key of a row of `{section}`"));
    }
    if section == "kinds" {
        if !NEEDS.contains(&row.text("needs")) {
            r.fail(format!("{HARDWARE}: {at}: needs: one of {NEEDS:?}"));
        }
    } else if !STATUS.contains(&row.text("status")) {
        r.fail(format!("{HARDWARE}: {at}: status: one of {STATUS:?}"));
    }
    for key in ["model", "lands_in", "crate", "note"] {
        if !text_or_null(row, key) {
            r.fail(format!("{HARDWARE}: {at}: {key}: a text, or null"));
        }
    }
    if let Some(code) = row.get("code")
        && (code.items().len() != row.texts("code").len() || !matches!(code, Value::Seq(_)))
    {
        r.fail(format!("{HARDWARE}: {at}: code: a list of texts"));
    }
    if let Some(on) = row.get("measured_on")
        && (on.items().len() != row.texts("measured_on").len() || !matches!(on, Value::Seq(_)) || on.items().is_empty())
    {
        r.fail(format!(
            "{HARDWARE}: {at}: measured_on: a list of designators, not empty"
        ));
    }
    if let Some(p) = row.get("processor") {
        for k in unknown_keys(p, &["first", "later"]) {
            r.fail(format!("{HARDWARE}: {at}: processor: `{k}` is no key of it"));
        }
        if p.get("first").is_some() && !FIRST_MODEL.contains(&p.text("first")) {
            r.fail(format!("{HARDWARE}: {at}: processor.first: one of {FIRST_MODEL:?}"));
        }
    }
}

/// A row's key in its section: an id, a family's with its generation.
fn key_of(section: &str, row: &Value) -> String {
    if section == "families" {
        format!("{}/{}", row.text("generation"), row.text("id"))
    } else {
        row.text("id").to_owned()
    }
}

/// Holds `hardware.yaml` to the facts' inventory: one row per family, node, kind and item, in its order.
fn check_hardware(facts: &Value, ours: &Value, r: &mut Report) {
    for k in unknown_keys(ours, &["schema", "families", "nodes", "kinds", "items"]) {
        r.fail(format!("{HARDWARE}: `{k}` is no section of it"));
    }
    for section in ["families", "nodes", "kinds", "items"] {
        let theirs: Vec<String> = facts
            .get(section)
            .map(Value::items)
            .unwrap_or_default()
            .iter()
            .map(|x| key_of(section, x))
            .collect();
        let rows = ours.get(section).map(Value::items).unwrap_or_default();
        let mine: Vec<String> = rows.iter().map(|x| key_of(section, x)).collect();
        for (i, row) in rows.iter().enumerate() {
            check_row(section, row, &format!("{section}[{i}] `{}`", mine[i]), r);
        }
        for k in &theirs {
            if !mine.contains(k) {
                r.fail(format!(
                    "{HARDWARE}: {section}: no row for `{k}`, which the catalog's inventory lists (`unknown` is a status)"
                ));
            }
        }
        for k in &mine {
            if !theirs.contains(k) {
                r.fail(format!(
                    "{HARDWARE}: {section}: `{k}` is no entry of the catalog's inventory"
                ));
            }
        }
        if theirs.iter().all(|k| mine.contains(k)) && mine.iter().all(|k| theirs.contains(k)) && theirs != mine {
            r.fail(format!(
                "{HARDWARE}: {section}: its rows are not in the catalog's inventory's order"
            ));
        }
    }
}

/// Holds a statement of a products file: a value and an evidence tag, perhaps a source and a note.
fn check_statement(st: &Value, at: &str, r: &mut Report) {
    for k in unknown_keys(st, &["value", "evidence", "source", "note"]) {
        r.fail(format!("{at}: `{k}` is no key of a statement"));
    }
    let tags = st.text("evidence");
    let unknown = matches!(st.get("value"), Some(Value::Null)) && tags == "[U]";
    if st.get("value").and_then(Value::as_str).is_none() && !unknown {
        r.fail(format!("{at}: value: a text, or null with `[U]`"));
    }
    if tags.is_empty() || !tags.split(' ').all(|t| TAGS.contains(&t)) {
        r.fail(format!("{at}: evidence: tags of {TAGS:?}"));
    }
}

/// Holds a generation's products file to the facts: a row per product type of the generation, in designator order.
fn check_products(facts: &Facts, generation: &str, doc: &Value, r: &mut Report) {
    let rel = products_path(generation);
    let designators: Vec<&str> = facts
        .folders
        .iter()
        .filter(|f| f.generation == generation)
        .filter_map(|f| f.facts.at(&["summary", "designator"]).and_then(Value::as_str))
        .collect();
    let rows = doc.get("products").map(Value::items).unwrap_or_default();
    let mut before = "";
    for (i, row) in rows.iter().enumerate() {
        let d = row.text("designator");
        let at = format!("{rel}: products[{i}] `{d}`");
        if !designators.contains(&d) {
            r.fail(format!("{at}: no product type of the catalog's `{generation}/`"));
        }
        if d <= before {
            r.fail(format!("{at}: the rows are in designator order, each once"));
        }
        before = d;
        for k in unknown_keys(
            row,
            &["designator", "status", "vs_reference", "lands_note", "product_file"],
        ) {
            r.fail(format!("{at}: `{k}` is no key of a row"));
        }
        for key in ["status", "vs_reference", "lands_note", "product_file"] {
            let Some(cell) = row.get(key) else { continue };
            let list = super::statements(cell);
            for (j, st) in list.iter().enumerate() {
                check_statement(st, &format!("{at}.{key}[{j}]"), r);
            }
            if key == "product_file" {
                let first = list.first();
                if !first
                    .and_then(|s| s.get("value"))
                    .and_then(Value::as_str)
                    .is_some_and(|v| PRODUCT_FILE.contains(&v))
                {
                    r.fail(format!(
                        "{at}.product_file: its first statement says one of {PRODUCT_FILE:?}"
                    ));
                }
                if first.is_some_and(|s| s.text("evidence") != "[C:run]") {
                    r.fail(format!("{at}.product_file: only a run sets it (`[C:run]`)"));
                }
            }
        }
    }
}

/// Reads the emulator's data and holds it to its form and to the facts; `None` where a file cannot be read.
///
/// # Errors
/// Never as yet: a file that cannot be read is a finding.
pub(crate) fn read(
    root: &Path,
    facts: &Facts,
    r: &mut Report,
    outputs: &mut Vec<(String, String)>,
) -> Result<Option<Data>> {
    let hardware = load(root, HARDWARE, r, outputs);
    let designed = load(root, DESIGNED, r, outputs);
    let sources = load(root, SOURCES, r, outputs);
    let mut products = Vec::new();
    for generation in GENERATIONS {
        if let Some(doc) = load(root, &products_path(generation), r, outputs) {
            check_products(facts, generation, &doc, r);
            products.push((*generation, doc));
        }
    }
    let (Some(hardware), Some(designed), Some(sources)) = (hardware, designed, sources) else {
        return Ok(None);
    };
    check_hardware(&facts.hardware, &hardware, r);
    for row in designed.get("crates").map(Value::items).unwrap_or_default() {
        for k in unknown_keys(row, &["name", "what", "designed_in"]) {
            r.fail(format!("{DESIGNED}: `{}`: `{k}` is no key of a row", row.text("name")));
        }
    }
    Ok(Some(Data {
        hardware,
        designed,
        sources,
        products,
    }))
}

/// The inventory as the tables read it: the facts' families, nodes, kinds and items, each with its row of the
/// emulator's data merged in (a `processor`'s keys into the facts' `processor`).
pub(crate) fn joined(facts: &Value, ours: &Value) -> Value {
    let Value::Map(top) = facts else {
        return facts.clone();
    };
    let merge = |section: &str, x: &Value| -> Value {
        let k = key_of(section, x);
        let row = ours
            .get(section)
            .map(Value::items)
            .unwrap_or_default()
            .iter()
            .find(|r| key_of(section, r) == k);
        let (Value::Map(fields), Some(row)) = (x, row) else {
            return x.clone();
        };
        let mut out = fields.clone();
        for (key, v) in row.entries() {
            match key.as_str() {
                "id" | "generation" | "note" => {}
                "processor" => match out.iter_mut().find(|(k, _)| k == "processor") {
                    Some((_, Value::Map(p))) => p.extend(v.entries().iter().cloned()),
                    _ => out.push((key.clone(), v.clone())),
                },
                _ => out.push((key.clone(), v.clone())),
            }
        }
        Value::Map(out)
    };
    Value::Map(
        top.iter()
            .map(|(k, v)| match k.as_str() {
                "families" | "nodes" | "kinds" | "items" => {
                    (k.clone(), Value::Seq(v.items().iter().map(|x| merge(k, x)).collect()))
                }
                _ => (k.clone(), v.clone()),
            })
            .collect(),
    )
}

/// The product types whose `product_file` is stated, in the facts' folder order: (designator, what it says).
pub(crate) fn product_files(facts: &Facts, data: &Data) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for f in &facts.folders {
        let d = f
            .facts
            .at(&["summary", "designator"])
            .and_then(Value::as_str)
            .unwrap_or_default();
        let row = data
            .products
            .iter()
            .filter(|(g, _)| *g == f.generation)
            .flat_map(|(_, doc)| doc.get("products").map(Value::items).unwrap_or_default())
            .find(|r| r.text("designator") == d);
        let value = row
            .and_then(|r| r.get("product_file"))
            .and_then(|c| super::statements(c).first().copied())
            .and_then(|s| s.get("value"))
            .and_then(Value::as_str);
        if let Some(v) = value {
            out.push((d.to_owned(), v.to_owned()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use ngfxe_catalog_facts::yaml::parse;

    use super::{check_hardware, joined};
    use crate::util::report::Report;

    const FACTS: &str = "families:\n  - id: \"fa\"\n    generation: \"dct4\"\n    name: \"FA\"\nnodes: []\nkinds:\n  - id: \
                         \"soc\"\n    title: \"t\"\nitems:\n  - id: \"die-a\"\n    kind: \"soc\"\n    name: \"Die A\"\n    \
                         processor:\n      isa: null\n";
    const OURS: &str = "schema: 1\nfamilies:\n  - id: \"fa\"\n    generation: \"dct4\"\n    status: \"modelled\"\n    \
                        model: \"ngfxe-node-fa\"\n    lands_in: null\nnodes: []\nkinds:\n  - id: \"soc\"\n    needs: \
                        \"all\"\n    crate: null\nitems:\n  - id: \"die-a\"\n    status: \"part-model\"\n    model: null\n    \
                        lands_in: \"ngfxe-ip-fa\"\n    processor:\n      first: \"peer\"\n";

    #[test]
    fn the_data_joins_the_facts_row_for_row() {
        let (facts, ours) = (parse(FACTS).unwrap(), parse(OURS).unwrap());
        let mut r = Report::new("t");
        check_hardware(&facts, &ours, &mut r);
        assert!(r.ok(), "{:?}", r.failures);
        let inv = joined(&facts, &ours);
        let item = &inv.get("items").unwrap().items()[0];
        assert_eq!(item.text("name"), "Die A");
        assert_eq!(item.text("status"), "part-model");
        assert_eq!(item.at(&["processor", "first"]).and_then(|v| v.as_str()), Some("peer"));
        // a row the facts lack, an entry with no row, a key no row has, a status no list has
        let bad = OURS
            .replace("id: \"die-a\"", "id: \"die-b\"")
            .replace("needs: \"all\"", "needs: \"most\"")
            .replace(
                "model: \"ngfxe-node-fa\"",
                "model: \"ngfxe-node-fa\"\n    colour: \"red\"",
            );
        let mut r = Report::new("t");
        check_hardware(&facts, &parse(&bad).unwrap(), &mut r);
        let all = r.failures.join("\n");
        for want in [
            "no row for `die-a`",
            "`die-b` is no entry",
            "`colour` is no key",
            "needs: one of",
        ] {
            assert!(all.contains(want), "{want}: {all}");
        }
    }
}
