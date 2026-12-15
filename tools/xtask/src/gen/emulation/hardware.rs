// SPDX-License-Identifier: MPL-2.0

//! The hardware inventory as the tables read it (the catalog's, with the emulator's rows: [`super::data::joined`]), and
//! what it derives for a product from it: the cost class (what adding it costs), what has to be written before the
//! product is data, and what blocks it.
//!
//! The inventory is data: the families and nodes of every generation, the kinds of items, and one entry per chip, part
//! or class with its emulation status. A product's `hardware` list names the items it carries; nothing derived from the
//! two is stored, so a status that changes when a model lands changes the coverage page on the next `gen emulation`.

use std::collections::BTreeSet;

use ngfxe_catalog_facts::yaml::Value;

use super::{GENERATIONS, UNKNOWN_FAMILY};
use crate::util::report::Report;

/// The cost classes of adding a product, cheapest first: the letter and what it stands for.
pub(crate) const CLASSES: [(&str, &str); 5] = [
    ("D", "data only"),
    ("P", "data and part models"),
    ("R", "a block revision"),
    ("N", "a node crate or a core variant"),
    ("F", "a family"),
];

/// The class a status costs: an index into [`CLASSES`]. A status that needs nothing written costs nothing.
pub(crate) fn rank(status: &str) -> usize {
    match status {
        "part-model" => 1,
        "block-revision" => 2,
        "core-variant" | "node" => 3,
        "family" => 4,
        _ => 0,
    }
}

/// The inventory: the catalog's with the emulator's rows.
pub(crate) struct Inventory {
    /// The document, in its canonical form.
    pub(crate) doc: Value,
}

const NULL: Value = Value::Null;

impl Inventory {
    fn list(&self, key: &str) -> &[Value] {
        self.doc.get(key).map(Value::items).unwrap_or_default()
    }

    /// The families, in the index's order.
    pub(crate) fn families(&self) -> &[Value] {
        self.list("families")
    }

    /// The nodes.
    pub(crate) fn nodes(&self) -> &[Value] {
        self.list("nodes")
    }

    /// The kinds of items, in the overview's order.
    pub(crate) fn kinds(&self) -> &[Value] {
        self.list("kinds")
    }

    /// The items.
    pub(crate) fn items(&self) -> &[Value] {
        self.list("items")
    }

    fn by_id<'a>(list: &'a [Value], id: &str) -> Option<&'a Value> {
        list.iter().find(|x| x.text("id") == id)
    }

    /// The item `id`.
    pub(crate) fn item(&self, id: &str) -> Option<&Value> {
        Self::by_id(self.items(), id)
    }

    /// The family `id` of a generation.
    pub(crate) fn family(&self, generation: &str, id: &str) -> Option<&Value> {
        self.families()
            .iter()
            .find(|x| x.text("id") == id && x.text("generation") == generation)
    }

    /// The node `id`.
    pub(crate) fn node(&self, id: &str) -> Option<&Value> {
        Self::by_id(self.nodes(), id)
    }

    /// How the items of the kind `id` enter a product's cost class: `all`, `any` or `none`.
    pub(crate) fn needs(&self, kind: &str) -> &str {
        Self::by_id(self.kinds(), kind).map_or("all", |k| k.text("needs"))
    }

    /// Where a family stands in the index's order: its generation's place, then its own; an unknown family last.
    pub(crate) fn family_rank(&self, generation: &str, family: &str) -> (usize, usize) {
        let g = GENERATIONS
            .iter()
            .position(|x| *x == generation)
            .unwrap_or(GENERATIONS.len());
        let f = self
            .families()
            .iter()
            .position(|x| x.text("id") == family && x.text("generation") == generation)
            .unwrap_or(usize::MAX);
        (g, f)
    }

    /// The checks between rows: ids once, every item of a known kind, a status with what it stands on.
    pub(crate) fn check(&self, rel: &str, r: &mut Report) {
        let mut seen = BTreeSet::new();
        for (list, what) in [(self.kinds(), "kind"), (self.nodes(), "node"), (self.items(), "item")] {
            seen.clear();
            for x in list {
                if !seen.insert(x.text("id")) {
                    r.fail(format!("{rel}: the {what} `{}` is listed twice", x.text("id")));
                }
            }
        }
        let mut pairs = BTreeSet::new();
        for x in self.families() {
            if !pairs.insert((x.text("generation"), x.text("id"))) {
                r.fail(format!(
                    "{rel}: the family `{}` is listed twice in `{}`",
                    x.text("id"),
                    x.text("generation")
                ));
            }
        }
        for x in self.items() {
            let id = x.text("id");
            if Self::by_id(self.kinds(), x.text("kind")).is_none() {
                r.fail(format!(
                    "{rel}: item `{id}`: `{}` is not a kind of the `kinds` list",
                    x.text("kind")
                ));
            }
        }
        for (list, what) in [
            (self.families(), "family"),
            (self.nodes(), "node"),
            (self.items(), "item"),
        ] {
            for x in list {
                let (id, status) = (x.text("id"), x.text("status"));
                let has = |k: &str| x.get(k).is_some_and(|v| v.as_str().is_some());
                if status == "modelled" && !has("model") {
                    r.fail(format!("{rel}: {what} `{id}` is `modelled`: `model` says where"));
                }
                if rank(status) > 0 && !has("lands_in") {
                    r.fail(format!(
                        "{rel}: {what} `{id}` is `{status}`: `lands_in` says where a model of it lands"
                    ));
                }
            }
        }
        for x in self.items() {
            let Some(on) = x.get("measured_on") else { continue };
            let id = x.text("id");
            if x.text("status") != "modelled" {
                r.fail(format!(
                    "{rel}: item `{id}`: `measured_on` names where its model was measured, so it is `modelled`"
                ));
            }
            let carriers = x.texts("products");
            for d in on.items().iter().filter_map(Value::as_str) {
                if !carriers.contains(&d) {
                    r.fail(format!(
                        "{rel}: item `{id}`: measured_on: `{d}` is no product type carrying it"
                    ));
                }
            }
        }
    }

    /// A unit's name for a page: an item's, `the X family`, a node's.
    pub(crate) fn unit_name(&self, generation: &str, unit: &str) -> String {
        if let Some(id) = unit.strip_prefix("family:") {
            let name = self.family(generation, id).map_or(id, |f| f.text("name"));
            format!("the {name} family")
        } else if let Some(id) = unit.strip_prefix("node:") {
            self.node(id).map_or(id, |n| n.text("name")).to_owned()
        } else {
            self.item(unit).map_or(unit, |i| i.text("name")).to_owned()
        }
    }

    /// A unit's entry: the item, the family or the node behind a unit id.
    pub(crate) fn unit(&self, generation: &str, unit: &str) -> &Value {
        if let Some(id) = unit.strip_prefix("family:") {
            self.family(generation, id).unwrap_or(&NULL)
        } else if let Some(id) = unit.strip_prefix("node:") {
            self.node(id).unwrap_or(&NULL)
        } else {
            self.item(unit).unwrap_or(&NULL)
        }
    }
}

/// What the inventory says of one product.
#[derive(Default, Clone, Debug, PartialEq, Eq)]
pub(crate) struct Derived {
    /// The cost class: an index into [`CLASSES`].
    pub(crate) class: usize,
    /// The class is a floor: the family or an item is unknown, so more may be owed.
    pub(crate) open: bool,
    /// What has to be written before the product is data: item ids, `family:<id>`, `node:<id>`.
    pub(crate) needs: Vec<String>,
    /// The items of unknown status.
    pub(crate) unknown: Vec<String>,
    /// What blocks the product, in words: what no model resolves.
    pub(crate) blocked: Vec<String>,
    /// The modelled items it carries whose model was measured on other product types alone (their `measured_on`):
    /// each item's id and the model it is assumed to be \[S\], "the `<designator>` model".
    pub(crate) assumed: Vec<(String, String)>,
}

/// Derives a product's cost class, needs and blockers from its `hardware` list, its family, its nodes and the state
/// of its firmware.
pub(crate) fn derive(generation: &str, facts: &Value, builds: &Value, inv: &Inventory) -> Derived {
    let mut d = Derived::default();
    let summary = facts.get("summary").unwrap_or(&NULL);
    let family = summary.text("family");
    let need = |d: &mut Derived, unit: String, status: &str| {
        if rank(status) > 0 {
            d.class = d.class.max(rank(status));
            if !d.needs.contains(&unit) {
                d.needs.push(unit);
            }
        }
    };
    if family == UNKNOWN_FAMILY {
        d.open = true;
        d.blocked.push("the family is unknown".to_owned());
    } else if let Some(f) = inv.family(generation, family) {
        need(&mut d, format!("family:{family}"), f.text("status"));
    }
    for node in summary.texts("nodes") {
        if node != family
            && let Some(n) = inv.node(node)
        {
            need(&mut d, format!("node:{node}"), n.text("status"));
        }
    }
    let carried: Vec<&Value> = facts
        .get("hardware")
        .map(Value::items)
        .unwrap_or_default()
        .iter()
        .filter_map(|h| inv.item(h.text("item")))
        .collect();
    for kind in inv.kinds() {
        let of_kind: Vec<&&Value> = carried.iter().filter(|i| i.text("kind") == kind.text("id")).collect();
        match kind.text("needs") {
            "none" => {}
            "any" => {
                if let Some(best) = of_kind.iter().min_by_key(|i| rank(i.text("status"))) {
                    need(&mut d, best.text("id").to_owned(), best.text("status"));
                }
            }
            _ => {
                for i in &of_kind {
                    need(&mut d, i.text("id").to_owned(), i.text("status"));
                }
            }
        }
    }
    let designator = summary.text("designator");
    for i in &carried {
        let on = i.texts("measured_on");
        if rank(i.text("status")) == 0 && !on.is_empty() && !on.contains(&designator) {
            let a = (i.text("id").to_owned(), format!("the {} model", on.join(" and ")));
            if !d.assumed.contains(&a) {
                d.assumed.push(a);
            }
        }
    }
    for i in &carried {
        if i.text("status") == "unknown" && inv.needs(i.text("kind")) != "none" {
            d.open = true;
            d.unknown.push(i.text("id").to_owned());
            d.blocked.push(format!("unknown: {}", i.text("name")));
        }
    }
    if !carried.iter().any(|i| i.text("kind") == "soc") {
        d.open = true;
        d.blocked.push("no main ASIC read".to_owned());
    }
    if summary.text("scope") == "out" {
        d.blocked.push(format!(
            "out of the implementation scope ({})",
            summary.text("scope_reason")
        ));
    }
    match summary.text("census") {
        "locked" => d.blocked.push("its firmware is on a locked shelf".to_owned()),
        "none" => d.blocked.push("no firmware in the library".to_owned()),
        "no-build" => d.blocked.push("no build read from its packages".to_owned()),
        "pending" => d.blocked.push("the firmware census is pending".to_owned()),
        _ => {}
    }
    let list = builds.get("builds").map(Value::items).unwrap_or_default();
    let refused = list.iter().filter(|b| b.text("decrypt") == "refused").count();
    if refused > 0 {
        d.blocked
            .push(format!("{refused} of {} builds left encrypted", list.len()));
    }
    if summary.text("documents") == "none" {
        d.blocked.push("no service document read".to_owned());
    }
    d
}

#[cfg(test)]
mod tests {
    use super::{CLASSES, Derived, Inventory, derive, rank};
    use ngfxe_catalog_facts::yaml::parse;

    /// The class letter, with `+` where it is a floor.
    fn letter(d: &Derived) -> String {
        let (letter, _) = CLASSES.get(d.class).copied().unwrap_or(("?", ""));
        format!("{letter}{}", if d.open { "+" } else { "" })
    }

    const INV: &str = "schema: 1\nfamilies:\n  - id: \"fa\"\n    generation: \"dct4\"\n    name: \"FA\"\n    what: \"w\"\n    \
        status: \"modelled\"\n    model: \"m\"\n    lands_in: null\n  - id: \"fb\"\n    generation: \"dct4\"\n    name: \
        \"FB\"\n    what: \"w\"\n    status: \"family\"\n    model: null\n    lands_in: \"l\"\nnodes:\n  - id: \"fa\"\n    \
        name: \"n\"\n    what: \"w\"\n    status: \"modelled\"\n    model: \"m\"\n    lands_in: null\n  - id: \"aux\"\n    \
        name: \"the aux node\"\n    what: \"w\"\n    status: \"node\"\n    model: null\n    lands_in: \"l\"\nkinds:\n  - id: \
        \"soc\"\n    title: \"t\"\n    needs: \"all\"\n  - id: \"panel\"\n    title: \"t\"\n    needs: \"any\"\n  - id: \
        \"driver\"\n    title: \"t\"\n    needs: \"none\"\nitems:\n";

    fn item(id: &str, kind: &str, status: &str) -> String {
        format!(
            "  - id: \"{id}\"\n    kind: \"{kind}\"\n    name: \"{id}\"\n    names: []\n    part_numbers: []\n    what: \
             \"w\"\n    status: \"{status}\"\n    model: null\n    lands_in: null\n    evidence: \"[D]\"\n    source: \
             \"s\"\n    products: []\n"
        )
    }

    fn inv() -> Inventory {
        let text = format!(
            "{INV}{}{}{}{}{}{}",
            item("die-a", "soc", "modelled"),
            item("die-b", "soc", "block-revision"),
            item("die-u", "soc", "unknown"),
            item("p1", "panel", "modelled"),
            item("p2", "panel", "part-model"),
            item("d1", "driver", "family"),
        );
        Inventory {
            doc: parse(&text).expect("parses"),
        }
    }

    fn product(family: &str, nodes: &str, census: &str, items: &[&str]) -> (super::Value, super::Value) {
        let mut hw = String::from("hardware:\n");
        for i in items {
            hw.push_str(&format!(
                "  - item: \"{i}\"\n    basis: \"documents\"\n    from:\n      - \"silicon.main_asic\"\n"
            ));
        }
        if items.is_empty() {
            hw = "hardware: []\n".to_owned();
        }
        let nodes = if nodes.is_empty() {
            "  nodes: []\n".to_owned()
        } else {
            format!("  nodes:\n{nodes}")
        };
        let facts =
            format!("summary:\n  family: \"{family}\"\n{nodes}  census: \"{census}\"\n  documents: \"full\"\n{hw}");
        (parse(&facts).expect("facts"), parse("builds: []\n").expect("builds"))
    }

    #[test]
    fn a_status_costs_its_class() {
        assert_eq!(rank("modelled"), 0);
        assert_eq!(rank("reusable"), 0);
        assert_eq!(rank("no-model"), 0);
        assert_eq!(rank("unknown"), 0);
        assert_eq!(rank("part-model"), 1);
        assert_eq!(rank("block-revision"), 2);
        assert_eq!(rank("node"), 3);
        assert_eq!(rank("family"), 4);
    }

    #[test]
    fn the_class_is_the_dearest_thing_owed() {
        let c = inv();
        // everything modelled; a driver the build names costs nothing; one of two panels suffices
        let (f, b) = product("fa", "    - \"fa\"\n", "joined", &["die-a", "p1", "p2", "d1"]);
        let d = derive("dct4", &f, &b, &c);
        assert_eq!((letter(&d).as_str(), d.needs.len(), d.blocked.len()), ("D", 0, 0));
        // a block revision, and the only panel a part model
        let (f, b) = product("fa", "    - \"fa\"\n", "joined", &["die-a", "die-b", "p2"]);
        let d = derive("dct4", &f, &b, &c);
        assert_eq!(letter(&d), "R");
        assert_eq!(d.needs, vec!["die-b".to_owned(), "p2".to_owned()]);
        // a family not written, a second node, an unknown die, no firmware
        let (f, b) = product("fb", "    - \"fb\"\n    - \"aux\"\n", "locked", &["die-u"]);
        let d = derive("dct4", &f, &b, &c);
        assert_eq!(letter(&d), "F+");
        assert_eq!(d.needs, vec!["family:fb".to_owned(), "node:aux".to_owned()]);
        assert_eq!(d.unknown, vec!["die-u".to_owned()]);
        assert!(d.blocked.iter().any(|x| x.contains("locked")));
        assert!(!d.blocked.iter().any(|x| x.contains("scope")));
        // a product the scope leaves out says so
        let out =
            parse("summary:\n  family: \"fa\"\n  nodes: []\n  scope: \"out\"\n  scope_reason: \"car\"\nhardware: []\n")
                .expect("facts");
        let d = derive("dct4", &out, &b, &c);
        assert!(
            d.blocked.contains(&"out of the implementation scope (car)".to_owned()),
            "{d:?}"
        );
        // nothing read at all
        let (f, b) = product("unknown", "", "none", &[]);
        let d = derive("dct4", &f, &b, &c);
        assert_eq!(letter(&d), "D+");
        assert!(d.blocked.iter().any(|x| x.contains("family is unknown")));
        assert!(d.blocked.iter().any(|x| x.contains("no main ASIC")));
    }

    /// An inventory with a panel item `rf-m` of `status`, its model measured on `on`, carried by `A-1` and `B-2`.
    fn measured_inv(status: &str, on: &str) -> Inventory {
        let rf = format!(
            "  - id: \"rf-m\"\n    kind: \"panel\"\n    name: \"rf-m\"\n    names: []\n    part_numbers: []\n    what: \
             \"w\"\n    status: \"{status}\"\n    model: \"m\"\n    lands_in: \"l\"\n    measured_on:\n      - \"{on}\"\n    \
             evidence: \"[D]\"\n    source: \"s\"\n    products:\n      - \"A-1\"\n      - \"B-2\"\n"
        );
        Inventory {
            doc: parse(&format!("{INV}{}{rf}", item("die-a", "soc", "modelled"))).expect("parses"),
        }
    }

    /// A product type `designator` of the family `fa` carrying `items`.
    fn carrier(designator: &str, items: &[&str]) -> (super::Value, super::Value) {
        let mut hw = String::from("hardware:\n");
        for i in items {
            hw.push_str(&format!(
                "  - item: \"{i}\"\n    basis: \"documents\"\n    from:\n      - \"silicon.rf\"\n"
            ));
        }
        let facts = format!(
            "summary:\n  designator: \"{designator}\"\n  family: \"fa\"\n  nodes:\n    - \"fa\"\n  census: \"joined\"\n  \
             documents: \"full\"\n{hw}"
        );
        (parse(&facts).expect("facts"), parse("builds: []\n").expect("builds"))
    }

    #[test]
    fn a_model_measured_on_other_product_types_alone_is_assumed() {
        let c = measured_inv("modelled", "A-1");
        // the product type it was measured on owes nothing and assumes nothing
        let (f, b) = carrier("A-1", &["die-a", "rf-m"]);
        let d = derive("dct4", &f, &b, &c);
        assert_eq!((letter(&d).as_str(), d.needs.len()), ("D", 0));
        assert!(d.assumed.is_empty(), "{d:?}");
        // another that carries it owes nothing either, and says whose model it assumes
        let (f, b) = carrier("B-2", &["die-a", "rf-m"]);
        let d = derive("dct4", &f, &b, &c);
        assert_eq!((letter(&d).as_str(), d.needs.len()), ("D", 0));
        assert_eq!(d.assumed, vec![("rf-m".to_owned(), "the A-1 model".to_owned())]);
        // no `measured_on`, nothing assumed
        let (f, b) = carrier("B-2", &["die-a", "p1"]);
        assert!(derive("dct4", &f, &b, &inv()).assumed.is_empty());
    }

    #[test]
    fn measured_on_stands_on_a_modelled_item_and_its_carriers() {
        // the item's own rows: the fixture's other items are not this test's
        let of_rf = |r: &crate::util::report::Report| -> Vec<String> {
            r.failures.iter().filter(|f| f.contains("`rf-m`")).cloned().collect()
        };
        let mut r = crate::util::report::Report::new("t");
        measured_inv("modelled", "A-1").check("hardware.yaml", &mut r);
        assert!(of_rf(&r).is_empty(), "{:?}", r.failures);
        let mut r = crate::util::report::Report::new("t");
        measured_inv("part-model", "A-1").check("hardware.yaml", &mut r);
        assert!(
            r.failures.iter().any(|f| f.contains("so it is `modelled`")),
            "{:?}",
            r.failures
        );
        let mut r = crate::util::report::Report::new("t");
        measured_inv("modelled", "C-3").check("hardware.yaml", &mut r);
        assert!(
            r.failures
                .iter()
                .any(|f| f.contains("`C-3` is no product type carrying it")),
            "{:?}",
            r.failures
        );
    }

    #[test]
    fn units_have_names() {
        let c = inv();
        assert_eq!(c.unit_name("dct4", "family:fb"), "the FB family");
        assert_eq!(c.unit_name("dct4", "node:aux"), "the aux node");
        assert_eq!(c.unit_name("dct4", "die-b"), "die-b");
        assert_eq!(c.family_rank("dct4", "fb").1, 1);
        assert_eq!(c.needs("panel"), "any");
    }

    /// Every family of the catalog's inventory is a family of the tools' vocabulary, in the same generation (`juno`,
    /// never the vendor's `bcm`; `mad`): a family added to `hardware.yaml` comes with its
    /// `ngfxe_fw_core::FamilySlug`, built or not, and a slug renamed there is renamed here.
    #[test]
    fn every_family_of_the_inventory_is_a_family_slug() {
        let path = crate::util::tree::repo_root()
            .join(ngfxe_catalog_facts::ROOT)
            .join("hardware.yaml");
        let text = std::fs::read_to_string(&path).expect("the catalog's inventory");
        let inv = Inventory {
            doc: parse(&text).expect("the inventory parses"),
        };
        assert!(!inv.families().is_empty());
        for f in inv.families() {
            let (id, generation) = (f.text("id"), f.text("generation"));
            let slug = ngfxe_fw_core::FamilySlug::from_slug(id);
            assert!(slug.is_some(), "the family `{id}` is no `FamilySlug`");
            assert_eq!(
                slug.map(|s| s.generation().slug()),
                Some(generation),
                "the family `{id}` is filed under `{generation}`"
            );
        }
    }
}
