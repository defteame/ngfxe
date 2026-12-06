// SPDX-License-Identifier: MPL-2.0

//! The coverage page's tables (`docs/architecture/hardware-coverage.md`): each generation's classes of board, what
//! each product type costs to emulate, what each model still to write unlocks, and where everything lands. Each table
//! is computed from the facts and the emulator's data; the prose around them is written by hand. Its parts: `chips`
//! (the classes), `work` (the cost classes and what a model unlocks), and `super::places` (where everything lands).

mod chips;
mod work;

use chips::classes;
use work::{cost, unlocks};

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ngfxe_catalog_facts::yaml::Value;

use super::hardware::{CLASSES, Inventory, rank};
use super::places::{Crates, lands_block};
use super::render::{Product, code, md, natural_key, ordered};
use super::{FACTS_FROM_DOCS, GENERATIONS};

/// A product as a link to its facts from the coverage page.
fn link(p: &Product) -> String {
    super::render::link(p, FACTS_FROM_DOCS)
}

/// The generations that have products, in the index's order.
fn generations(products: &[Product]) -> Vec<&'static str> {
    GENERATIONS
        .iter()
        .copied()
        .filter(|g| products.iter().any(|p| p.generation == *g))
        .collect()
}

/// Up to `max` products as links, then how many more.
fn some(list: &[&Product], max: usize) -> String {
    let mut v: Vec<&&Product> = list.iter().collect();
    v.sort_by_key(|p| (natural_key(p.model()), natural_key(p.designator())));
    let shown: Vec<String> = v
        .iter()
        .take(max)
        .map(|p| format!("{} {}", link(p), code(p.designator())))
        .collect();
    match v.len().saturating_sub(max) {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

/// One product of a set, as a link: the first in the index's order whose builds the census read, else the first.
fn example(list: &[&Product]) -> String {
    let mut v: Vec<&&Product> = list.iter().collect();
    v.sort_by_key(|p| {
        (
            p.build_list().is_empty(),
            natural_key(p.model()),
            natural_key(p.designator()),
        )
    });
    v.first()
        .map_or("—".to_owned(), |p| format!("{} {}", link(p), code(p.designator())))
}

fn class_of(status: &str) -> &'static str {
    match status {
        "modelled" | "reusable" | "no-model" => CLASSES[0].0,
        "unknown" => "?",
        "out-of-scope" => "—",
        other => CLASSES.get(rank(other)).map_or("?", |c| c.0),
    }
}

/// The names of a product's items of one kind, joined: its place in a recipe.
fn of_kind(p: &Product, inv: &Inventory, kind: &str) -> Vec<String> {
    let mut v = Vec::new();
    for item in inv.items() {
        if item.text("kind") == kind && p.carries(item.text("id")) {
            v.push(item.text("name").to_owned());
        }
    }
    v
}

fn joined(names: &[String]) -> String {
    if names.is_empty() {
        "[U]".to_owned()
    } else {
        md(&names.join(" / "))
    }
}

/// The coverage page's generated blocks, by name.
pub(crate) fn blocks(products: &[Product], inv: &Inventory, crates: &Crates) -> Vec<(&'static str, String)> {
    vec![
        ("coverage-classes", classes(products, inv)),
        ("coverage-cost", cost(products, inv)),
        ("coverage-unlocks", unlocks(products, inv)),
        ("coverage-lands", lands_block(inv, crates)),
    ]
}

#[cfg(test)]
mod tests {
    use ngfxe_catalog_facts::yaml::parse;

    use super::super::hardware::{Inventory, derive};
    use super::super::places::Crates;
    use super::super::render::Product;
    use super::blocks;

    const INV: &str = "families:\n  - id: \"fa\"\n    generation: \"dct4\"\n    name: \"FA\"\n    what: \"w\"\n    status: \
        \"modelled\"\n    model: \"m\"\nnodes:\n  - id: \"fa\"\n    name: \"the FA node\"\n    what: \"w\"\n    status: \
        \"modelled\"\n    model: \"m\"\nkinds:\n  - id: \"soc\"\n    title: \"Main ASICs\"\n    needs: \"all\"\n  - id: \
        \"pmic\"\n    title: \"PMICs\"\n    needs: \"all\"\nitems:\n  - id: \"die-a\"\n    kind: \"soc\"\n    name: \"Die A\"\n    \
        names: []\n    part_numbers: []\n    what: \"a die\"\n    status: \"modelled\"\n    model: \"m\"\n  - id: \"pm-b\"\n    \
        kind: \"pmic\"\n    name: \"PM B\"\n    names: []\n    part_numbers: []\n    what: \"a PMIC\"\n    status: \
        \"part-model\"\n    lands_in: \"a crate\"\n  - id: \"pm-u\"\n    kind: \"pmic\"\n    name: \"PM U\"\n    names: []\n    \
        part_numbers: []\n    what: \"a PMIC nobody read\"\n    status: \"unknown\"\n";

    fn product(inv: &Inventory, designator: &str, items: &[&str], builds: usize) -> Product {
        let mut facts = format!(
            "summary:\n  designator: \"{designator}\"\n  model: \"Abc {designator}\"\n  family: \"fa\"\n  nodes:\n    - \
             \"fa\"\n  scope: \"in\"\n  census: \"joined\"\n  documents: \"full\"\n  ui: \"UI 1\"\nhardware:\n"
        );
        for i in items {
            facts.push_str(&format!(
                "  - item: \"{i}\"\n    basis: \"documents\"\n    from:\n      - \"silicon.pmic\"\n"
            ));
        }
        let mut b = String::from("flash_ids:\n  - \"00AA:0001\"\n  - \"00AA:0002\"\nbuilds:\n");
        for n in 0..builds {
            b.push_str(&format!(
                "  - build: \"{designator}-{n}\"\n    decrypt: \"supported\"\n    asic_ids:\n      - \"0A01\"\n    \
                 dsp_programs:\n      - slot: \"dsp\"\n        code_id: \"c-{designator}-{n}\"\n"
            ));
        }
        let (facts, builds) = (parse(&facts).expect("facts"), parse(&b).expect("builds"));
        let derived = derive("dct4", &facts, &builds, inv);
        Product {
            generation: "dct4".to_owned(),
            folder: format!("abc-{}", designator.to_ascii_lowercase()),
            facts,
            builds,
            derived,
        }
    }

    #[test]
    fn the_classes_and_the_unlocks_are_per_generation() {
        const TWO: &str = "families:\n  - id: \"fa\"\n    generation: \"dct4\"\n    name: \"FA\"\n    what: \"w\"\n    status: \
            \"modelled\"\n    model: \"m\"\n  - id: \"fz\"\n    generation: \"bb5\"\n    name: \"FZ\"\n    what: \"w\"\n    \
            status: \"family\"\n    lands_in: \"z crates\"\nnodes:\n  - id: \"fa\"\n    name: \"the FA node\"\n    what: \
            \"w\"\n    status: \"modelled\"\n    model: \"m\"\n  - id: \"fz\"\n    name: \"the FZ node\"\n    what: \"w\"\n    \
            status: \"family\"\n    lands_in: \"z\"\nkinds:\n  - id: \"soc\"\n    title: \"Main ASICs\"\n    needs: \"all\"\n  \
            - id: \"pmic\"\n    title: \"PMICs\"\n    needs: \"all\"\nitems:\n  - id: \"die-a\"\n    kind: \"soc\"\n    name: \
            \"Die A\"\n    names: []\n    part_numbers: []\n    what: \"a die\"\n    status: \"modelled\"\n    model: \"m\"\n  \
            - id: \"die-z\"\n    kind: \"soc\"\n    name: \"Die Z\"\n    names: []\n    part_numbers: []\n    what: \"a die\"\n    \
            status: \"family\"\n    lands_in: \"z\"\n  - id: \"pm-b\"\n    kind: \"pmic\"\n    name: \"PM B\"\n    names: []\n    \
            part_numbers: []\n    what: \"a PMIC\"\n    status: \"part-model\"\n    lands_in: \"a crate\"\n  - id: \"pm-z\"\n    \
            kind: \"pmic\"\n    name: \"PM Z\"\n    names: []\n    part_numbers: []\n    what: \"a PMIC\"\n    status: \
            \"part-model\"\n    lands_in: \"z\"\n";
        let inv = Inventory {
            doc: parse(TWO).expect("inventory"),
        };
        let mut other = product(&inv, "Q1", &["die-z", "pm-z"], 1);
        other.generation = "bb5".to_owned();
        other.facts = parse(
            "summary:\n  designator: \"Q1\"\n  model: \"Abc Q1\"\n  family: \"fz\"\n  nodes:\n    - \"fz\"\n  scope: \"in\"\n  \
             census: \"joined\"\n  documents: \"full\"\nhardware:\n  - item: \"die-z\"\n    basis: \"documents\"\n    from:\n      \
             - \"silicon.main_asic\"\n  - item: \"pm-z\"\n    basis: \"documents\"\n    from:\n      - \"silicon.pmic\"\n",
        )
        .expect("facts");
        other.derived = derive("bb5", &other.facts, &other.builds, &inv);
        let products = [product(&inv, "P1", &["die-a", "pm-b"], 1), other];
        let all = blocks(&products, &inv, &Crates::default());
        let block = |name: &str| -> &str {
            all.iter()
                .find(|(n, _)| *n == name)
                .map_or("", |(_, text)| text.as_str())
        };
        // each generation has its ranking: a generation's family is not ranked against another's parts
        let un = block("coverage-unlocks");
        let (dct4, bb5) = un.split_once("#### `bb5/`").expect("a section per generation");
        assert!(
            dct4.contains("#### `dct4/`") && dct4.contains("| PM B | P | 1 |"),
            "{un}"
        );
        assert!(!dct4.contains("the FZ family"), "{un}");
        assert!(bb5.contains("| the FZ family | F | 1 |"), "{un}");
        let cls = block("coverage-classes");
        let (dct4, bb5) = cls.split_once("### `bb5/`").expect("a section per generation");
        assert!(dct4.contains("### `dct4/` (1 product types)"), "{cls}");
        assert!(
            dct4.contains("| fa | Die A | PM B | 1 | 1 | 1 | [Abc P1](../../src/product-catalog/data/dct4/abc-p1/facts.yaml) `P1` |"),
            "{cls}"
        );
        assert!(
            bb5.contains("| fz | Die Z | PM Z | 1 | 1 | 1 | [Abc Q1](../../src/product-catalog/data/bb5/abc-q1/facts.yaml) `Q1` |"),
            "{cls}"
        );
        assert!(bb5.contains("#### Memory and media"), "{cls}");
        // the arrangements of nodes head each generation
        assert!(
            bb5.contains("| fz | 1 | 1 | 1 | [Abc Q1](../../src/product-catalog/data/bb5/abc-q1/facts.yaml) `Q1` |"),
            "{cls}"
        );
        // no product has a second node: no table of links
        assert!(!cls.contains("#### Links between processors"), "{cls}");
    }

    #[test]
    fn the_coverage_counts_what_the_products_carry() {
        let inv = Inventory {
            doc: parse(INV).expect("inventory"),
        };
        let products = [
            product(&inv, "P1", &["die-a"], 2),
            product(&inv, "P2", &["die-a", "pm-b"], 1),
            product(&inv, "P3", &["die-a", "pm-b"], 1),
            product(&inv, "P4", &["die-a", "pm-u"], 1),
        ];
        let all = blocks(&products, &inv, &Crates::default());
        let block = |name: &str| -> &str {
            all.iter()
                .find(|(n, _)| *n == name)
                .map_or("", |(_, text)| text.as_str())
        };
        assert_eq!(all.len(), 4);
        // where everything lands: the table closes on the inventory's count
        assert!(
            block("coverage-lands").contains("| **all** | | 2 kinds | | **3** |"),
            "{}",
            block("coverage-lands")
        );
        // the classes: two products data only (one a floor), two a part model away
        let cost = block("coverage-cost");
        assert!(
            cost.contains("| `dct4` `fa` | 2 | 2 | 0 | 0 | 0 | 4 | 1 | 0 |"),
            "{cost}"
        );
        // the one thing to write completes both
        let un = block("coverage-unlocks");
        assert!(un.contains("#### `dct4/`"), "{un}");
        assert!(un.contains("| PM B | P | 2 | 2 | 2 | a crate |"), "{un}");
        assert!(un.contains("| 1 | PM B | P | 2 | 4 |"), "{un}");
    }
}
