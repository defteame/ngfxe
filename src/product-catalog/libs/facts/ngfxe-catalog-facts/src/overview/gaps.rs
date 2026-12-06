// SPDX-License-Identifier: MPL-2.0

//! What stays open (the questions and conflicts the products' files keep), the product types that are not phones, and
//! what the shelves hold of other platforms.

use super::*;

/// What stays open: the questions and the conflicts the products' files keep.
pub(super) fn open(products: &[Product]) -> String {
    let mut out = String::new();
    let mut closes: BTreeMap<&str, usize> = BTreeMap::new();
    let mut answered = 0;
    let mut narrowed = 0;
    for p in products {
        for q in p.questions() {
            *closes.entry(q.text("closes_by")).or_default() += 1;
            match (q.text("closes_by"), q.get("answer")) {
                ("answered", _) => answered += 1,
                (_, Some(Value::Str(_))) => narrowed += 1,
                _ => {}
            }
        }
    }
    let parts: Vec<String> = closes
        .iter()
        .filter(|(k, _)| **k != "answered")
        .map(|(k, n)| format!("{n} close by {k}"))
        .collect();
    let conflicts = |kind: &str| -> usize { products.iter().map(|p| p.conflicts(kind).len()).sum() };
    let _ = writeln!(
        out,
        "\nQuestions in the products' files: {} open ({}), {narrowed} of them narrowed by the census; {answered} \
         answered. Conflicts kept, both statements each: {} of the record with the documents, {} of the images with the \
         record or the documents, {} of Nokia's documents with each other.",
        closes
            .iter()
            .filter(|(k, _)| **k != "answered")
            .map(|(_, n)| n)
            .sum::<usize>(),
        parts.join(", "),
        conflicts("record"),
        conflicts("firmware"),
        conflicts("documents"),
    );
    out
}

/// The product types that are not phones, by category, and what the shelves hold of other platforms.
pub(super) fn outside(products: &[Product], corrections: &Value) -> String {
    let mut out = String::from(
        "| Category | Product types | With builds read | Families | Examples |
|---|---:|---:|---|---|
",
    );
    for category in CATEGORIES.iter().filter(|c| **c != "phone") {
        let of: Vec<&Product> = products
            .iter()
            .filter(|p| p.summary().text("category") == *category)
            .collect();
        if of.is_empty() {
            continue;
        }
        let fams: BTreeSet<&str> = of.iter().map(|p| p.family()).collect();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} |",
            md(category),
            of.len(),
            of.iter().filter(|p| !p.build_list().is_empty()).count(),
            fams.into_iter().collect::<Vec<_>>().join(", "),
            some(&of, 5)
        );
    }
    let other = corrections.get("other_platforms").map(Value::items).unwrap_or_default();
    if !other.is_empty() {
        out.push_str(
            "
| On the shelves, of another platform | Model | Platform | The census |
|---|---|---|---|
",
        );
        for x in other {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} |",
                code(x.text("designator")),
                md(x.text("model")),
                md(x.text("platform")),
                md(x.text("finding"))
            );
        }
    }
    out
}
