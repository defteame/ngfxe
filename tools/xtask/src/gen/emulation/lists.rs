// SPDX-License-Identifier: MPL-2.0

//! The product catalog as Rust lists, for the catalogue's tests that hold the code to it.
//!
//! The product catalog is documentation; the catalogue is code, and it may read no document and no knowledge table (its
//! layer reaches neither). Its tests read lists the generator
//! writes from the catalog instead — they then read no document at build or test time (they run wherever the crates
//! are built), and the generator, which reads the catalog anyway, keeps the lists current: `--check` fails when one
//! is stale.
//!
//! - [`products_path`], one per generation, for the product catalog test (`ngfxe-catalogue` `tests/product_catalog.rs`): each
//!   product type's folder, designator, aliases, names, the label tokens its `identity.label` cell spells
//!   ([`label_tokens`]: `DCT-4`, `BB5.0`, never the cell's words), family and nodes — what a registered product or a
//!   sketch is held to;
//! - [`BUILDS_PATH`], for the id rules' test (`tests/ids.rs`) and the catalog test: each `dct4/` product type's
//!   builds — the version as its image spells it, the build's digest (whole: a build id spells its first eight
//!   digits; the decrypted MCU image's SHA-256, the key a registered build's pins name) and its DSP programs (slot,
//!   length, `CodeId`) — so that the grammar of build ids is held to every build of the library, with nothing
//!   registered, and a registered build's DSP programs to the census's.
//!
//! - [`PRODUCT_FILE_PATH`], for the catalog test: the product types whose `product_file` the emulator's data states,
//!   each with what it says (`optional`, `needed`) — what a registered product's package rule is held to
//!   (`PackageRule::pm_sources`: whether a die is laid without a product file).
//!
//! Only the `dct4` generation's builds are listed ([`BUILD_GENERATIONS`]): BB5's and DCT-3's ids wait for their
//! identity forms, and no product of theirs is registered; a generation joins the constant with its first registered
//! product.

use std::fmt::Write as _;

use ngfxe_catalog_facts::yaml::Value;

use super::kb::{CATALOG_GEN, header};
use super::render::{Product, statements};

/// Where a generation's product list is written, relative to the repository root.
pub(crate) fn products_path(generation: &str) -> String {
    format!("src/emulator/libs/phones/ngfxe-catalogue/tests/product_catalog/{generation}.rs")
}

/// Where the builds' list is written, relative to the repository root.
pub(crate) const BUILDS_PATH: &str = "src/emulator/libs/phones/ngfxe-catalogue/tests/product_catalog/dct4_builds.rs";

/// The generations whose builds are listed.
pub(crate) const BUILD_GENERATIONS: &[&str] = &["dct4"];

/// Where the list of the stated `firmware.product_file` cells is written, relative to the repository root.
pub(crate) const PRODUCT_FILE_PATH: &str =
    "src/emulator/libs/phones/ngfxe-catalogue/tests/product_catalog/product_file.rs";

/// The list of the product types whose `product_file` the emulator's data states (`files`: designator and value, in
/// the facts' folder order).
pub(crate) fn product_files(files: &[(String, String)]) -> String {
    let mut s = header(
        "gen emulation",
        "the emulator's data (its products' `product_file`)",
        "//! The product types whose `product_file` the emulator's data states, as the catalogue's catalog test reads\n\
         //! them: each one's designator and what the cell says -- `optional` (the factory lays a die of its builds\n\
         //! without a product file) or `needed`. A product type that is not listed states nothing: no trial has said.\n\
         \n\
         /// Every stated cell, by folder: (designator, value).\n\
         #[rustfmt::skip]\n\
         pub(crate) const PRODUCT_FILE: &[(&str, &str)] = &[",
    );
    for (designator, value) in files {
        // Writing into a String cannot fail.
        let _ = writeln!(s, "    ({}, {}),", literal(designator), literal(value));
    }
    s.push_str("];\n");
    s
}

/// A Rust string literal.
pub(super) fn literal(s: &str) -> String {
    format!("\"{}\"", s.escape_default())
}

/// A slice of string literals.
pub(super) fn literals(v: &[&str]) -> String {
    format!("&[{}]", v.iter().map(|s| literal(s)).collect::<Vec<_>>().join(", "))
}

/// The generation's product types, in folder order.
fn of_generation<'a>(products: &'a [Product], generation: &str) -> Vec<&'a Product> {
    products.iter().filter(|p| p.generation == generation).collect()
}

/// The label tokens a label statement spells, each once in the order met: `DCT` or `BB`, an optional `-`, digits and
/// `.digits` (`DCT-4`, `DCT4.5`, `BB5.0`, `BB5.44`), not inside a word. What the descriptor's `Product.label` is held
/// to — the label, never the statement's words around it.
pub(crate) fn label_tokens(text: &str) -> Vec<&str> {
    let b = text.as_bytes();
    let mut out: Vec<&str> = Vec::new();
    let mut i = 0;
    while i < b.len() {
        let head = ["DCT", "BB"]
            .into_iter()
            .find(|h| text.get(i..).is_some_and(|t| t.starts_with(h)));
        let left = i == 0 || !b.get(i - 1).is_some_and(u8::is_ascii_alphanumeric);
        let (Some(head), true) = (head, left) else {
            i += 1;
            continue;
        };
        let mut j = i + head.len();
        if b.get(j) == Some(&b'-') {
            j += 1;
        }
        let digits = b
            .get(j..)
            .map_or(0, |r| r.iter().take_while(|c| c.is_ascii_digit()).count());
        if digits == 0 {
            i += 1;
            continue;
        }
        j += digits;
        while b.get(j) == Some(&b'.') && b.get(j + 1).is_some_and(u8::is_ascii_digit) {
            j += 1;
            j += b[j..].iter().take_while(|c| c.is_ascii_digit()).count();
        }
        if !b.get(j).is_some_and(u8::is_ascii_alphabetic)
            && let Some(t) = text.get(i..j)
            && !out.contains(&t)
        {
            out.push(t);
        }
        i = j;
    }
    out
}

/// A generation's product list: one row per product type, in folder order.
pub(crate) fn products(products: &[Product], generation: &str) -> String {
    let mut s = header(
        CATALOG_GEN,
        &format!("the product catalog (its `{generation}/` folders)"),
        &format!(
            "//! The product catalog's `{generation}/` product types, as the product catalog test reads them:\n\
             //! each one's folder, designator, aliases, names (its model first), the label tokens of its\n\
             //! `identity.label` cell, family and nodes (the cellular node first).\n\
             \n\
             use super::CatalogFolder;\n\
             \n\
             /// Every product type of the catalog's `{generation}/`, by folder.\n\
             #[rustfmt::skip]\n\
             pub(crate) const PRODUCTS: &[CatalogFolder] = &["
        ),
    );
    for p in of_generation(products, generation) {
        let sum = p.summary();
        let mut labels: Vec<&str> = Vec::new();
        for st in p.facts.at(&["identity", "label"]).map(statements).unwrap_or_default() {
            for t in st
                .get("value")
                .and_then(Value::as_str)
                .map(label_tokens)
                .unwrap_or_default()
            {
                if !labels.contains(&t) {
                    labels.push(t);
                }
            }
        }
        // Writing into a String cannot fail.
        let _ = writeln!(
            s,
            "    CatalogFolder {{ folder: {}, designator: {}, aliases: {}, names: {}, labels: {}, family: {}, nodes: {} }},",
            literal(&format!("{generation}/{}", p.folder)),
            literal(p.designator()),
            literals(&sum.texts("aliases")),
            literals(&sum.texts("names")),
            literals(&labels),
            literal(p.family()),
            literals(&sum.texts("nodes")),
        );
    }
    s.push_str("];\n");
    s
}

/// The builds' list: one row per product type with builds, its builds in the catalog's order.
pub(crate) fn builds(products: &[Product]) -> String {
    let mut s = header(
        CATALOG_GEN,
        "the product catalog (its `dct4/` folders)",
        "//! The builds of the product catalog's `dct4/` product types, as the id rules' test and the catalog test read\n\
         //! them: per product type its designator, family and nodes, and each\n\
         //! build's version as its image spells it (`None`: no version read), the build's digest (its decrypted main\n\
         //! image's SHA-256) and its DSP programs — `(slot, length in bytes, CodeId)`. A build listed under two product\n\
         //! types is in both rows.\n\
         \n\
         use super::CatalogFolderBuilds;\n\
         \n\
         /// Every product type of the catalog's `dct4/` the census read builds of, by folder.\n\
         #[rustfmt::skip]\n\
         pub(crate) const BUILDS: &[CatalogFolderBuilds] = &[",
    );
    for p in products
        .iter()
        .filter(|p| BUILD_GENERATIONS.contains(&p.generation.as_str()))
    {
        let list = p.build_list();
        if list.is_empty() {
            continue;
        }
        let rows: Vec<String> = list
            .iter()
            .map(|b| {
                let version = b
                    .get("version")
                    .and_then(Value::as_str)
                    .map_or_else(|| "None".to_owned(), |v| format!("Some({})", literal(v)));
                let dsp: Vec<String> = b
                    .get("dsp_programs")
                    .map(Value::items)
                    .unwrap_or_default()
                    .iter()
                    .map(|d| {
                        format!(
                            "({}, {}, {})",
                            literal(d.text("slot")),
                            d.int("size").unwrap_or_default(),
                            literal(d.text("code_id"))
                        )
                    })
                    .collect();
                format!("({version}, {}, &[{}])", literal(b.text("build")), dsp.join(", "))
            })
            .collect();
        // Writing into a String cannot fail.
        let _ = writeln!(
            s,
            "    CatalogFolderBuilds {{ designator: {}, family: {}, nodes: {}, builds: &[{}] }},",
            literal(p.designator()),
            literal(p.family()),
            literals(&p.summary().texts("nodes")),
            rows.join(", "),
        );
    }
    s.push_str("];\n");
    s
}

#[cfg(test)]
mod tests {
    use super::label_tokens;

    #[test]
    fn a_label_cell_gives_its_label_tokens() {
        assert_eq!(label_tokens("DCT-4 (\"DCT-4 generation baseband\")"), ["DCT-4"]);
        assert_eq!(label_tokens("DCT4.5 ('BB4.5')"), ["DCT4.5", "BB4.5"]);
        assert_eq!(label_tokens("matrix: BB5"), ["BB5"]);
        assert_eq!(
            label_tokens("BB5: the clocking text opens 'In BB5.44 ...'"),
            ["BB5", "BB5.44"]
        );
        assert_eq!(label_tokens("'DCT4.x' = fourth.x generation"), ["DCT4"]);
        // inside a word, or with a letter after: no label
        assert!(label_tokens("XDCT4 and DCT4b and the BBC").is_empty());
        assert!(label_tokens("nothing marks a later generation").is_empty());
    }
}
