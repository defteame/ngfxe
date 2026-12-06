// SPDX-License-Identifier: MPL-2.0

//! The hardware table: every chip and part class, kind by kind.

use super::*;

/// Every chip and part class, kind by kind.
pub(super) fn hardware(products: &[Product], inv: &Inventory) -> String {
    let mut out = String::new();
    for kind in inv.kinds() {
        let items: Vec<&Value> = inv
            .items()
            .iter()
            .filter(|i| i.text("kind") == kind.text("id"))
            .collect();
        if items.is_empty() {
            continue;
        }
        let _ = writeln!(out, "\n### {}\n", md(kind.text("title")));
        out.push_str(
            "| Item | Generation | Also printed | Nokia codes | What it is | Product types | Its own processor | Carried \
             by |\n|---|---|---|---|---|---:|---|---|\n",
        );
        for item in items {
            let of: Vec<&Product> = products.iter().filter(|p| p.carries(item.text("id"))).collect();
            let what = match item.get("note").and_then(Value::as_str) {
                Some(note) => format!("{} — {}", md(item.text("what")), md(note)),
                None => md(item.text("what")),
            };
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {what} | {} | {} | {} |",
                md(item.text("name")),
                generations_of(&of),
                md(&item.texts("names").join(", ")),
                md(&item.texts("part_numbers").join(", ")),
                of.len(),
                processor(item),
                some(&of, 4),
            );
        }
    }
    out.push('\n');
    out
}
