// SPDX-License-Identifier: MPL-2.0

//! The hardware inventory (the data's `hardware.yaml`): the families and nodes of every generation, the kinds of
//! items, and one entry per chip, part or class. A product's `hardware` list names the items it carries.

use std::collections::BTreeSet;

use super::render::{Product, natural_key};
use super::schema;
use super::yaml::Value;
use crate::report::Report;

/// `hardware.yaml`, read and held to its schema.
pub(crate) struct Inventory {
    /// The document, in its canonical form.
    pub(crate) doc: Value,
}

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

    /// Where a family stands in the index's order: its generation's place, then its own; an unknown family last.
    pub(crate) fn family_rank(&self, generation: &str, family: &str) -> (usize, usize) {
        let g = schema::GENERATIONS
            .iter()
            .position(|x| *x == generation)
            .unwrap_or(schema::GENERATIONS.len());
        let f = self
            .families()
            .iter()
            .position(|x| x.text("id") == family && x.text("generation") == generation)
            .unwrap_or(usize::MAX);
        (g, f)
    }

    /// The checks a schema cannot make: ids once, every item of a known kind with an evidence tag.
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
            if !schema::is_evidence(x.text("evidence")) {
                r.fail(format!(
                    "{rel}: item `{id}`: `{}` is not an evidence tag",
                    x.text("evidence")
                ));
            }
        }
    }

    /// The document with every item's `products` list written from the products' `hardware` lists.
    pub(crate) fn with_products(&self, products: &[Product]) -> Value {
        let Value::Map(entries) = &self.doc else {
            return self.doc.clone();
        };
        let fill = |item: &Value| -> Value {
            let id = item.text("id");
            let mut who: Vec<&str> = products
                .iter()
                .filter(|p| p.hardware().iter().any(|h| h.text("item") == id))
                .map(Product::designator)
                .collect();
            who.sort_by_key(|d| natural_key(d));
            who.dedup();
            let list = Value::Seq(who.iter().map(|d| Value::Str((*d).to_owned())).collect());
            match item {
                Value::Map(fields) => Value::Map(
                    fields
                        .iter()
                        .map(|(k, v)| (k.clone(), if k == "products" { list.clone() } else { v.clone() }))
                        .collect(),
                ),
                other => other.clone(),
            }
        };
        Value::Map(
            entries
                .iter()
                .map(|(k, v)| {
                    if k == "items" {
                        (k.clone(), Value::Seq(v.items().iter().map(fill).collect()))
                    } else {
                        (k.clone(), v.clone())
                    }
                })
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::super::yaml::parse;
    use super::Inventory;

    const INV: &str = "schema: 7
families:
  - id: \"fa\"
    generation: \"dct4\"
    name: \"FA\"
    what: \"w\"
  - id:         \"fb\"
    generation: \"dct4\"
    name: \"FB\"
    what: \"w\"
nodes: []
kinds:
  - id: \"soc\"
    title:         \"t\"
items:
  - id: \"die-a\"
    kind: \"soc\"
    name: \"A\"
    evidence: \"[D]\"
  - id: \"die-a\"
    kind:         \"pmic\"
    name: \"A\"
    evidence: \"[X]\"
";

    #[test]
    fn families_rank_and_items_are_held() {
        let inv = Inventory {
            doc: parse(INV).expect("parses"),
        };
        assert_eq!(inv.family_rank("dct4", "fb"), (1, 1));
        assert_eq!(inv.family_rank("bb5", "fa").1, usize::MAX);
        let mut r = crate::report::Report::new("t");
        inv.check("hardware.yaml", &mut r);
        let got = r.failures.join(
            "
",
        );
        assert!(got.contains("`die-a` is listed twice"), "{got}");
        assert!(got.contains("`pmic` is not a kind"), "{got}");
        assert!(got.contains("`[X]` is not an evidence tag"), "{got}");
    }
}
