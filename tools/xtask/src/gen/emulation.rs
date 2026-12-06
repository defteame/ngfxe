// SPDX-License-Identifier: MPL-2.0

//! The emulator's data and the tables ngfxe writes from the product catalog's facts.
//!
//! `src/emulator/data/` says, of each family, node, kind and item of the catalog's hardware inventory, how the emulator
//! stands with it ([`HARDWARE`]: its status, what models it, where a model of it lands, the code that implements it);
//! the crates designed and not built ([`DESIGNED`]); ngfxe's own sources ([`SOURCES`]); and each product type's
//! status and notes ([`products_path`]). Joined with the facts (`src/product-catalog/data/`, read by
//! `ngfxe-catalog-facts`), they make:
//!
//! - the tables `cargo xtask catalog gen` writes ([`tables`]): the kb's product table and the model-name vocabulary
//!   ([`kb`]), the catalogue's product lists and the `dct4/` builds ([`lists`]), from the facts alone, a product
//!   type's scope by [`out_of_scope`]'s rule;
//! - `cargo xtask gen emulation` ([`run`]): the data held to its form and joined both ways with the facts ([`data`]),
//!   every crate it names held to the workspace ([`places`]), its `code` lists to the code ([`code`]), its sources
//!   ([`sources`]); the product files' list ([`lists::product_files`]) and [`COVERAGE`] ([`overview`]: the classes of
//!   board, what each product type costs, what each model unlocks, where everything lands).
//!
//! `--check` (both in `validate`'s fast tier) writes nothing and fails on a finding or a stale file.

mod code;
mod data;
pub(crate) mod hardware;
pub(crate) mod kb;
pub(crate) mod lists;
mod overview;
mod places;
mod render;
mod sources;

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::Result;
use ngfxe_catalog_facts::Facts;
use ngfxe_catalog_facts::yaml::Value;

use crate::util::generated::{Block, FileState, write_or_check};
use crate::util::report::Report;
use hardware::{Derived, Inventory};
use places::Crates;
use render::Product;
pub(crate) use render::statements;

/// The emulator's data, from the repository's root.
pub(crate) const DATA: &str = "src/emulator/data";
/// How the emulator stands with each family, node, kind and item of the catalog's hardware inventory.
pub(crate) const HARDWARE: &str = "src/emulator/data/hardware.yaml";
/// The crates the architecture designs and the workspace does not hold.
pub(crate) const DESIGNED: &str = "src/emulator/data/designed-crates.yaml";
/// ngfxe's own sources: its design, its scope rules, its surveys.
pub(crate) const SOURCES: &str = "src/emulator/data/sources.yaml";
/// What the emulator covers of the catalog's hardware, generated.
pub(crate) const COVERAGE: &str = "docs/architecture/hardware-coverage.md";
/// The product catalog's facts.
pub(crate) const FACTS: &str = ngfxe_catalog_facts::ROOT;
/// The generations, in the catalog's order.
pub(crate) const GENERATIONS: &[&str] = ngfxe_catalog_facts::GENERATIONS;
/// The catalog's word for a family nobody settled.
pub(crate) const UNKNOWN_FAMILY: &str = "unknown";
/// The command a coverage block's begin marker names.
const COMMAND: &str = "gen emulation";
/// How a page under `docs/architecture/` links to a product's facts.
const FACTS_FROM_DOCS: &str = "../../src/product-catalog/data/";

/// A generation's products file of the emulator's data.
pub(crate) fn products_path(generation: &str) -> String {
    format!("{DATA}/products/{generation}.yaml")
}

/// Why a product type is out of the implementation scope, by the rule: a TDMA radio, then a CDMA one; the `juno`
/// family; a car phone or a terminal. `None`: in scope.
pub(crate) fn out_of_scope(summary: &Value) -> Option<&'static str> {
    let radio = summary.texts("radio");
    if radio.contains(&"tdma") {
        Some("tdma")
    } else if radio.contains(&"cdma") {
        Some("cdma")
    } else if summary.text("family") == "juno" {
        Some("juno")
    } else {
        match summary.text("category") {
            "car-phone" => Some("car"),
            "terminal" => Some("terminal"),
            _ => None,
        }
    }
}

/// A product's facts with its scope by the rule set on the summary, where the tables read it: `scope` (`in`, `out`)
/// and `scope_reason`.
fn scoped(facts: &Value) -> Value {
    let Value::Map(top) = facts else {
        return facts.clone();
    };
    let reason = facts.get("summary").and_then(out_of_scope);
    let set = |summary: &Value| -> Value {
        let mut entries = summary.entries().to_vec();
        entries.retain(|(k, _)| k != "scope" && k != "scope_reason");
        entries.push((
            "scope".to_owned(),
            Value::Str(if reason.is_some() { "out" } else { "in" }.to_owned()),
        ));
        entries.push((
            "scope_reason".to_owned(),
            reason.map_or(Value::Null, |r| Value::Str(r.to_owned())),
        ));
        Value::Map(entries)
    };
    Value::Map(
        top.iter()
            .map(|(k, v)| (k.clone(), if k == "summary" { set(v) } else { v.clone() }))
            .collect(),
    )
}

/// The facts' product types as the tables read them, each with what `inv` says of it.
fn products(facts: &Facts, inv: Option<&Inventory>) -> Vec<Product> {
    facts
        .folders
        .iter()
        .map(|f| {
            let facts = scoped(&f.facts);
            let derived = inv.map_or_else(Derived::default, |inv| {
                hardware::derive(&f.generation, &facts, &f.builds, inv)
            });
            Product {
                generation: f.generation.clone(),
                folder: f.folder.clone(),
                facts,
                builds: f.builds.clone(),
                derived,
            }
        })
        .collect()
}

/// Writes (or with `check`, holds) each file; the stale ones' findings name `command`.
fn hold(root: &Path, outputs: &[(String, String)], check: bool, command: &str, r: &mut Report) -> Result<()> {
    let mut stale = Vec::new();
    for (rel, text) in outputs {
        if write_or_check(&root.join(rel), text, check)? != FileState::Current {
            stale.push(rel.as_str());
        }
    }
    if stale.is_empty() {
        r.note(format!("{} files, up to date", outputs.len()));
    } else if check {
        for rel in stale {
            r.fail(format!(
                "{rel} is stale or not in its canonical form: run `cargo xtask {command}`"
            ));
        }
    } else {
        r.note(format!("{} files; {} written", outputs.len(), stale.len()));
    }
    Ok(())
}

/// The tables written from the facts: the kb's product table, the vocabulary, the inventory's families for the kb's
/// test, each generation's product list and the `dct4/` builds (`catalog gen`; `catalog check` holds them).
///
/// # Errors
/// The facts cannot be read, or a file cannot be written.
pub(crate) fn tables(root: &Path, check: bool) -> Result<Report> {
    let mut r = Report::new(if check {
        "catalog check: ngfxe's tables"
    } else {
        "catalog gen: ngfxe's tables"
    });
    let facts = ngfxe_catalog_facts::read(root)?;
    let inv = Inventory {
        doc: facts.hardware.clone(),
    };
    let products = products(&facts, None);
    let rows = kb::rows(&products, &inv, &mut r);
    if !r.ok() {
        return Ok(r);
    }
    let mut outputs = vec![
        (kb::TABLE_PATH.to_owned(), kb::table(&rows)),
        (kb::VOCABULARY_PATH.to_owned(), kb::vocabulary(&products)),
        (kb::FAMILIES_PATH.to_owned(), kb::families(&inv)),
    ];
    for generation in GENERATIONS {
        outputs.push((lists::products_path(generation), lists::products(&products, generation)));
    }
    outputs.push((lists::BUILDS_PATH.to_owned(), lists::builds(&products)));
    hold(root, &outputs, check, "catalog gen", &mut r)?;
    Ok(r)
}

/// A document's text with its generated blocks replaced, queued.
fn blocks(root: &Path, rel: &str, list: &[(&str, String)], r: &mut Report, outputs: &mut Vec<(String, String)>) {
    let Ok(mut doc) = std::fs::read_to_string(root.join(rel)) else {
        r.fail(format!(
            "{rel}: missing (its prose is written by hand; its blocks are generated)"
        ));
        return;
    };
    for (name, body) in list {
        match Block::markdown(name, COMMAND).splice(&doc, body) {
            Ok(fresh) => doc = fresh,
            Err(e) => {
                r.fail(format!("{rel}: {e}"));
                return;
            }
        }
    }
    outputs.push((rel.to_owned(), doc));
}

/// `gen emulation [--check]` (the module's).
///
/// # Errors
/// A file cannot be read or written.
pub(crate) fn run(root: &Path, check: bool) -> Result<Report> {
    let mut r = Report::new(if check {
        "gen emulation --check"
    } else {
        "gen emulation"
    });
    let facts = ngfxe_catalog_facts::read(root)?;
    let mut outputs: Vec<(String, String)> = Vec::new();
    let Some(ours) = data::read(root, &facts, &mut r, &mut outputs)? else {
        return Ok(r);
    };
    let inv = Inventory {
        doc: data::joined(&facts.hardware, &ours.hardware),
    };
    inv.check(HARDWARE, &mut r);
    let workspace = crate::util::workspace::load(root)?;
    let dirs: BTreeMap<String, String> = workspace
        .members
        .iter()
        .map(|m| (m.name.clone(), m.dir.clone()))
        .collect();
    let crates = Crates::new(dirs.keys().cloned().collect(), &ours.designed);
    crates.check(DESIGNED, &ours.designed, &mut r);
    inv.check_places(HARDWARE, &crates, &mut r);
    let code = code::Sources::read(root, &dirs, &inv.code_crates())?;
    let keys: BTreeSet<String> = ngfxe_catalogue::CATALOGUE
        .model_keys()
        .iter()
        .map(|k| k.0.to_owned())
        .collect();
    inv.check_code(HARDWARE, &code, &keys, &mut r);
    sources::check_all(root, &facts, &ours, &mut r)?;
    if !r.ok() {
        return Ok(r);
    }
    let products = products(&facts, Some(&inv));
    let files = data::product_files(&facts, &ours);
    outputs.push((lists::PRODUCT_FILE_PATH.to_owned(), lists::product_files(&files)));
    blocks(
        root,
        COVERAGE,
        &overview::blocks(&products, &inv, &crates),
        &mut r,
        &mut outputs,
    );
    if !r.ok() {
        return Ok(r);
    }
    hold(root, &outputs, check, "gen emulation", &mut r)?;
    Ok(r)
}

/// A family of the hardware inventory as the repository map's family index lists it (`gen crates`): built or not.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct FamilyRow {
    /// Its slug: `summary.family` of its products, a `FamilySlug`.
    pub(crate) id: String,
    /// The generation folder its products live in.
    pub(crate) generation: String,
    /// The crates its `model` and its `lands_in` name, each once, in the order met: the workspace's where the family
    /// is built, the designed ones where it is not, none for a family that is listed with no crate.
    pub(crate) crates: Vec<String>,
    /// Its product types, and those of them in the implementation scope.
    pub(crate) products: usize,
    pub(crate) in_scope: usize,
}

/// The families of `inv` (the facts' inventory with the emulator's rows), in its order, each with the count of its
/// product types among `summaries` (each a product's `summary` and generation).
pub(crate) fn family_rows_of(inv: &Value, summaries: &[(&str, &Value)]) -> Vec<FamilyRow> {
    let families = inv.get("families").map(Value::items).unwrap_or_default();
    families
        .iter()
        .map(|f| {
            let (id, generation) = (f.text("id"), f.text("generation"));
            let of: Vec<&&Value> = summaries
                .iter()
                .filter(|(g, s)| s.text("family") == id && *g == generation)
                .map(|(_, s)| s)
                .collect();
            let mut crates: Vec<String> = Vec::new();
            for key in ["model", "lands_in"] {
                for n in places::named(f.text(key)) {
                    if let places::Named::Crate(c) = n
                        && !crates.contains(&c)
                    {
                        crates.push(c);
                    }
                }
            }
            FamilyRow {
                id: id.to_owned(),
                generation: generation.to_owned(),
                crates,
                products: of.len(),
                in_scope: of.iter().filter(|s| out_of_scope(s).is_none()).count(),
            }
        })
        .collect()
}

/// The families of the facts' inventory, with the emulator's rows, for the map's family index.
///
/// # Errors
/// The facts or the emulator's data cannot be read.
pub(crate) fn family_rows(root: &Path) -> Result<Vec<FamilyRow>> {
    let facts = ngfxe_catalog_facts::read(root)?;
    let text =
        std::fs::read_to_string(root.join(HARDWARE)).map_err(|e| anyhow::anyhow!("cannot read {HARDWARE}: {e}"))?;
    let ours = ngfxe_catalog_facts::yaml::parse(&text).map_err(|e| anyhow::anyhow!("{HARDWARE}: {e}"))?;
    let inv = data::joined(&facts.hardware, &ours);
    let summaries: Vec<(&str, &Value)> = facts
        .folders
        .iter()
        .filter_map(|f| Some((f.generation.as_str(), f.facts.get("summary")?)))
        .collect();
    Ok(family_rows_of(&inv, &summaries))
}

#[cfg(test)]
mod tests {
    use ngfxe_catalog_facts::yaml::parse;

    use super::{FamilyRow, family_rows_of, out_of_scope};

    /// The map's family index reads every family of the inventory, built or not: its generation, the crates its
    /// texts name, and its product types, a family of one name in two generations counted apart.
    #[test]
    fn the_families_of_the_inventory_with_their_counts() {
        let inv = parse(
            "families:\n  - id: \"fa\"\n    generation: \"dct4\"\n    model: \"ngfxe-node-fa, ngfxe-products-fa \
             (two phones)\"\n    lands_in: null\n  - id: \"fb\"\n    generation: \"bb5\"\n    model: null\n    \
             lands_in: \"ngfxe-products-fb, ngfxe-node-fb (one crate), ngfxe-node-fb again\"\n  - id: \"fc\"\n    \
             generation: \"bb5\"\n    model: null\n    lands_in: \"no crate: listed\"\n",
        )
        .expect("parses");
        let s = |family: &str, radio: &str| {
            parse(&format!(
                "family: \"{family}\"\nradio:\n  - \"{radio}\"\ncategory: \"phone\"\n"
            ))
            .expect("parses")
        };
        let (a, b, c, d) = (s("fa", "gsm"), s("fa", "cdma"), s("fb", "gsm"), s("fa", "gsm"));
        let summaries = [("dct4", &a), ("dct4", &b), ("bb5", &c), ("bb5", &d)];
        let row = |id: &str, generation: &str, crates: &[&str], products, in_scope| FamilyRow {
            id: id.to_owned(),
            generation: generation.to_owned(),
            crates: crates.iter().map(|c| (*c).to_owned()).collect(),
            products,
            in_scope,
        };
        assert_eq!(
            family_rows_of(&inv, &summaries),
            [
                row("fa", "dct4", &["ngfxe-node-fa", "ngfxe-products-fa"], 2, 1),
                row("fb", "bb5", &["ngfxe-products-fb", "ngfxe-node-fb"], 1, 1),
                row("fc", "bb5", &[], 0, 0),
            ]
        );
    }

    /// The scope's rule: a TDMA radio before a CDMA one, then the `juno` family, then a car phone or a terminal; and
    /// its reasons are the kb's `OutOfScope`, in its order.
    #[test]
    fn a_product_type_is_out_of_scope_by_the_rule() {
        let s = |radio: &[&str], family: &str, category: &str| {
            let radio: String = radio.iter().map(|r| format!("  - \"{r}\"\n")).collect();
            parse(&format!(
                "radio:\n{radio}family: \"{family}\"\ncategory: \"{category}\"\n"
            ))
            .expect("parses")
        };
        assert_eq!(out_of_scope(&s(&["gsm"], "fa", "phone")), None);
        assert_eq!(out_of_scope(&s(&["cdma", "tdma"], "fa", "phone")), Some("tdma"));
        assert_eq!(out_of_scope(&s(&["cdma"], "juno", "terminal")), Some("cdma"));
        assert_eq!(out_of_scope(&s(&["gsm"], "juno", "car-phone")), Some("juno"));
        assert_eq!(out_of_scope(&s(&["gsm"], "fa", "car-phone")), Some("car"));
        assert_eq!(out_of_scope(&s(&["gsm", "wcdma"], "fa", "terminal")), Some("terminal"));
        let kb: Vec<&str> = ngfxe_fw_kb::products::OutOfScope::ALL
            .iter()
            .map(|o| o.slug())
            .collect();
        assert_eq!(
            ["cdma", "tdma", "terminal", "car", "juno"],
            kb.as_slice(),
            "the reasons the rule gives"
        );
    }
}
