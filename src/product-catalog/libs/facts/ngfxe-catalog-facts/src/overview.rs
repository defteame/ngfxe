// SPDX-License-Identifier: MPL-2.0

//! The generated tables of the data's `OVERVIEW.md`: the library at a glance, the families and nodes, every chip and part
//! kind by kind, what the images say, the combinations, and what stays open. Every table is computed from the
//! products' YAML and `hardware.yaml`; the prose around them is written by hand.

mod chips;
mod combinations;
mod gaps;
mod images;
mod library;

use chips::hardware;
use combinations::recipes;
use gaps::{open, outside};
use images::firmware;
use library::{families, glance, years};

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use super::dates;
use super::hardware::Inventory;
use super::render::{Product, code, counts_block, link, md, natural_key, ordered, processor};
use super::schema::{CATEGORIES, GENERATIONS};
use super::yaml::Value;

/// The generations that have products, in the index's order.
fn generations(products: &[Product]) -> Vec<&'static str> {
    GENERATIONS
        .iter()
        .copied()
        .filter(|g| products.iter().any(|p| p.generation == *g))
        .collect()
}

/// The generations of a set of products, in the index's order, as code spans.
fn generations_of(of: &[&Product]) -> String {
    let gens: Vec<String> = GENERATIONS
        .iter()
        .filter(|g| of.iter().any(|p| p.generation == **g))
        .map(|g| code(g))
        .collect();
    gens.join(" ")
}

/// Up to `max` products as links, then how many more.
fn some(list: &[&Product], max: usize) -> String {
    let mut v: Vec<&&Product> = list.iter().collect();
    v.sort_by_key(|p| (natural_key(p.model()), natural_key(p.designator())));
    let shown: Vec<String> = v
        .iter()
        .take(max)
        .map(|p| format!("{} {}", link(p, ""), code(p.designator())))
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
    v.first().map_or("—".to_owned(), |p| {
        format!("{} {}", link(p, ""), code(p.designator()))
    })
}

/// What the builds' flash drivers list of one JEDEC manufacturer.
#[derive(Default)]
struct Maker<'a> {
    devices: BTreeSet<&'a str>,
    types: BTreeSet<&'a str>,
    families: BTreeSet<&'a str>,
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

/// The overview's generated blocks, by name.
pub(crate) fn blocks(products: &[Product], inv: &Inventory, corrections: &Value) -> Vec<(&'static str, String)> {
    vec![
        ("overview-glance", glance(products, inv)),
        ("overview-families", families(products, inv)),
        ("overview-years", years(products)),
        ("overview-hardware", hardware(products, inv)),
        ("overview-firmware", firmware(products, inv)),
        ("overview-recipes", recipes(products, inv)),
        ("overview-outside", outside(products, corrections)),
        ("overview-open", open(products)),
    ]
}

#[cfg(test)]
mod tests {
    use super::super::hardware::Inventory;
    use super::super::render::Product;
    use super::super::yaml::parse;
    use super::blocks;

    const INV: &str = "families:\n  - id: \"fa\"\n    generation: \"dct4\"\n    name: \"FA\"\n    what: \"w\"\n    status: \
        \"modelled\"\n    model: \"m\"\nnodes:\n  - id: \"fa\"\n    name: \"the FA node\"\n    what: \"w\"\n    status: \
        \"modelled\"\n    model: \"m\"\nkinds:\n  - id: \"soc\"\n    title: \"Main ASICs\"\n    needs: \"all\"\n  - id: \
        \"pmic\"\n    title: \"PMICs\"\n    needs: \"all\"\nitems:\n  - id: \"die-a\"\n    kind: \"soc\"\n    name: \"Die A\"\n    \
        names: []\n    part_numbers: []\n    what: \"a die\"\n    status: \"modelled\"\n    model: \"m\"\n  - id: \"pm-b\"\n    \
        kind: \"pmic\"\n    name: \"PM B\"\n    names: []\n    part_numbers: []\n    what: \"a PMIC\"\n    status: \
        \"part-model\"\n    lands_in: \"a crate\"\n  - id: \"pm-u\"\n    kind: \"pmic\"\n    name: \"PM U\"\n    names: []\n    \
        part_numbers: []\n    what: \"a PMIC nobody read\"\n    status: \"unknown\"\n";

    fn product(_inv: &Inventory, designator: &str, items: &[&str], builds: usize) -> Product {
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
        Product {
            generation: "dct4".to_owned(),
            folder: format!("abc-{}", designator.to_ascii_lowercase()),
            facts,
            builds,
        }
    }

    #[test]
    fn the_combinations_are_per_generation() {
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
        let products = [product(&inv, "P1", &["die-a", "pm-b"], 1), other];
        let all = blocks(&products, &inv, &parse("other_platforms: []\n").expect("corrections"));
        let block = |name: &str| -> &str {
            all.iter()
                .find(|(n, _)| *n == name)
                .map_or("", |(_, text)| text.as_str())
        };
        // each generation has its matrix, of its own dies and PMICs only
        let rec = block("overview-recipes");
        assert!(rec.contains("### Main ASIC by PMIC: `dct4/`"), "{rec}");
        assert!(rec.contains("### Main ASIC by PMIC: `bb5/`"), "{rec}");
        assert!(rec.contains("| Main ASIC | PM B | no PMIC read | all |"), "{rec}");
        assert!(rec.contains("| Main ASIC | PM Z | no PMIC read | all |"), "{rec}");
        assert!(rec.contains("### Platform recipes: `bb5/`"), "{rec}");
        // an item's row says which generations carry it
        let hw = block("overview-hardware");
        assert!(hw.contains("| Die Z | `bb5` |"), "{hw}");
        // a family and a node come with an example; each generation has its classes of board, each with one
        let fam = block("overview-families");
        assert!(fam.contains("| [Abc Q1](bb5/abc-q1/facts.yaml) `Q1` |"), "{fam}");
    }

    #[test]
    fn the_overview_counts_what_the_products_carry() {
        let inv = Inventory {
            doc: parse(INV).expect("inventory"),
        };
        let products = [
            product(&inv, "P1", &["die-a"], 2),
            product(&inv, "P2", &["die-a", "pm-b"], 1),
            product(&inv, "P3", &["die-a", "pm-b"], 1),
            product(&inv, "P4", &["die-a", "pm-u"], 1),
        ];
        let all = blocks(&products, &inv, &parse("other_platforms: []\n").expect("corrections"));
        let block = |name: &str| -> &str {
            all.iter()
                .find(|(n, _)| *n == name)
                .map_or("", |(_, text)| text.as_str())
        };
        assert_eq!(all.len(), 8);
        // the products by year: four product types with no date yet, in their generation's column and in all
        assert!(
            block("overview-years").contains("| no date found | 4 | 4 | 4 | 4 |"),
            "{}",
            block("overview-years")
        );
        // every item with who carries it, kind by kind
        let hw = block("overview-hardware");
        assert!(hw.contains("### Main ASICs") && hw.contains("### PMICs"), "{hw}");
        assert!(hw.contains("| Die A | `dct4` |  |  | a die | 4 | — |"), "{hw}");
        assert!(hw.contains("| PM B | `dct4` |  |  | a PMIC | 2 | — |"), "{hw}");
        // five distinct builds, one ASIC id, one flash maker with two devices
        let fw = block("overview-firmware");
        assert!(fw.contains("| FA | 5 | supported 5 | `dsp` 5 |"), "{fw}");
        assert!(fw.contains("| `0A01` | 4 | fa | Die A 4 |"), "{fw}");
        assert!(fw.contains("| `00AA` | 2 | 4 | fa |"), "{fw}");
        // the matrix, and one recipe for the two products that share everything
        let rec = block("overview-recipes");
        assert!(rec.contains("### Main ASIC by PMIC: `dct4/`"), "{rec}");
        assert!(rec.contains("| Die A | 2 | 1 | 1 | 4 |"), "{rec}");
        assert!(rec.contains("3 distinct combinations"), "{rec}");
        // what stays open: no question and no conflict in these files
        let open = block("overview-open");
        assert!(open.contains("Questions in the products' files: 0 open"), "{open}");
        // the product types that are not phones: none here
        assert!(!block("overview-outside").contains("| terminal |"));
    }
}
