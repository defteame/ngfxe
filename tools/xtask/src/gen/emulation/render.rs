// SPDX-License-Identifier: MPL-2.0

//! A product type as the tables read it, and the text helpers of the coverage page: a product links to its
//! `facts.yaml`.

use ngfxe_catalog_facts::yaml::Value;

use super::hardware::{Derived, Inventory};

/// One product type: its folder and its two files, its scope set by the rule.
pub(crate) struct Product {
    /// The generation folder (`dct4`).
    pub(crate) generation: String,
    /// The product's folder (`<model>-<designator>`).
    pub(crate) folder: String,
    /// `facts.yaml`.
    pub(crate) facts: Value,
    /// `builds.yaml`.
    pub(crate) builds: Value,
    /// What the inventory says of it: the cost class, what it needs, what blocks it.
    pub(crate) derived: Derived,
}

const NULL: Value = Value::Null;

impl Product {
    /// The summary mapping.
    pub(crate) fn summary(&self) -> &Value {
        self.facts.get("summary").unwrap_or(&NULL)
    }

    /// The type designator.
    pub(crate) fn designator(&self) -> &str {
        self.summary().text("designator")
    }

    /// The marketing model.
    pub(crate) fn model(&self) -> &str {
        self.summary().text("model")
    }

    /// The family.
    pub(crate) fn family(&self) -> &str {
        self.summary().text("family")
    }

    /// The inventory items it carries: its `hardware` list.
    pub(crate) fn hardware(&self) -> &[Value] {
        self.facts.get("hardware").map(Value::items).unwrap_or_default()
    }

    /// The builds the census read.
    pub(crate) fn build_list(&self) -> &[Value] {
        self.builds.get("builds").map(Value::items).unwrap_or_default()
    }

    /// Whether it is in the implementation scope.
    pub(crate) fn in_scope(&self) -> bool {
        self.summary().text("scope") == "in"
    }

    /// Whether it carries the inventory item `id`.
    pub(crate) fn carries(&self, id: &str) -> bool {
        self.hardware().iter().any(|h| h.text("item") == id)
    }

    /// Its `facts.yaml`, from the catalog's root: where a link to the product type goes.
    pub(crate) fn facts_file(&self) -> String {
        format!("{}/{}/facts.yaml", self.generation, self.folder)
    }
}

/// The statements of a cell: the fact, or the facts of the list.
pub(crate) fn statements(cell: &Value) -> Vec<&Value> {
    match cell {
        Value::Seq(items) => items.iter().collect(),
        Value::Map(_) => vec![cell],
        _ => Vec::new(),
    }
}

/// Text for a Markdown table cell or a paragraph: nothing in it opens a link, a tag, an emphasis or a column.
pub(crate) fn md(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 8);
    let mut prev = '\0';
    for c in s.chars() {
        match c {
            '|' => out.push_str("\\|"),
            '<' => out.push_str("&lt;"),
            '*' => out.push_str("\\*"),
            '`' => out.push('\''),
            '(' if prev == ']' => out.push_str("\\("),
            '\n' | '\r' | '\t' => out.push(' '),
            c => out.push(c),
        }
        prev = c;
    }
    out
}

/// A string as inline code (backticks cannot be escaped inside a code span: they become apostrophes).
pub(crate) fn code(s: &str) -> String {
    format!("`{}`", s.replace('`', "'").replace('|', "/"))
}

/// A sort key that reads numbers as numbers (`2220 slide` before `10000`; names after numbers).
pub(crate) fn natural_key(s: &str) -> Vec<(u8, u64, String)> {
    let mut out = Vec::new();
    let mut chars = s.chars().peekable();
    while let Some(&c) = chars.peek() {
        if c.is_ascii_digit() {
            let mut n: u64 = 0;
            while let Some(d) = chars.peek().and_then(|c| c.to_digit(10)) {
                n = n.saturating_mul(10).saturating_add(u64::from(d));
                chars.next();
            }
            out.push((0, n, String::new()));
        } else {
            let mut t = String::new();
            while let Some(&c) = chars.peek() {
                if c.is_ascii_digit() {
                    break;
                }
                t.push(c.to_ascii_lowercase());
                chars.next();
            }
            out.push((1, 0, t));
        }
    }
    out
}

/// The products in the index's order: generation, family (the inventory's order), model, designator.
pub(crate) fn ordered<'a>(products: &'a [Product], inv: &Inventory) -> Vec<&'a Product> {
    let mut v: Vec<&Product> = products.iter().collect();
    v.sort_by_key(|p| {
        (
            inv.family_rank(&p.generation, p.family()),
            natural_key(p.model()),
            natural_key(p.designator()),
        )
    });
    v
}

/// A product as a link to its `facts.yaml`, `up` the path from the linking page to the facts' root.
pub(crate) fn link(p: &Product, up: &str) -> String {
    format!("[{}]({up}{})", md(p.model()), p.facts_file())
}

#[cfg(test)]
mod tests {
    use super::{md, natural_key};

    #[test]
    fn markdown_text_opens_nothing() {
        assert_eq!(md("a|b <c> *d* `e`"), "a\\|b &lt;c> \\*d\\* 'e'");
        assert_eq!(md("see [x](y) and [C:fw] (p. 1)"), "see [x]\\(y) and [C:fw] (p. 1)");
    }

    #[test]
    fn numbers_sort_as_numbers() {
        let mut v = vec!["a 10", "a 9", "b", "100", "20 slide", "20"];
        v.sort_by_key(|s| natural_key(s));
        assert_eq!(v, vec!["20", "20 slide", "100", "a 9", "a 10", "b"]);
    }
}
