// SPDX-License-Identifier: MPL-2.0

//! The library at a glance, the product types announced and released year by year, and the families
//! and the nodes.

use super::*;

/// The library at a glance.
pub(super) fn glance(products: &[Product], inv: &Inventory) -> String {
    let mut out = counts_block(products, inv, None);
    out.push_str("\n| Firmware | Product types |\n|---|---:|\n");
    for (state, words) in [
        ("joined", "builds read by the census"),
        ("no-build", "packages on its shelf, no build read"),
        ("locked", "on a locked shelf"),
        ("none", "no firmware in the library"),
        ("pending", "census pending"),
    ] {
        let of: Vec<&Product> = products
            .iter()
            .filter(|p| p.summary().text("census") == state)
            .collect();
        if of.is_empty() {
            continue;
        }
        let _ = writeln!(out, "| {words} | {} |", of.len());
    }
    out
}

/// The products by year: how many product types were announced and how many released in each year, generation by
/// generation, by the published dates (a variant's inherited one counted with it; a quarter, a month or a day counted
/// in its year), and how many have no date yet.
pub(super) fn years(products: &[Product]) -> String {
    let gens = generations(products);
    // (year or None, generation, the cell) -> product types
    let mut count: BTreeMap<(Option<u32>, &str, &str), usize> = BTreeMap::new();
    let mut years: BTreeSet<u32> = BTreeSet::new();
    for p in products {
        for key in dates::CELLS {
            let year = dates::published(p, key).and_then(dates::span).map(|((y, _, _), _)| y);
            if let Some(y) = year {
                years.insert(y);
            }
            for g in [p.generation.as_str(), ""] {
                *count.entry((year, g, key)).or_default() += 1;
            }
        }
    }
    let mut out = String::from("| Year |");
    let mut rule = String::from("|---|");
    for g in gens.iter().map(|g| code(g)).chain(std::iter::once("all".to_owned())) {
        let _ = write!(out, " {g} announced | {g} released |");
        rule.push_str("---:|---:|");
    }
    out.push('\n');
    out.push_str(&rule);
    out.push('\n');
    let rows = years.iter().map(|y| Some(*y)).chain(std::iter::once(None));
    for year in rows {
        let label = year.map_or("no date found".to_owned(), |y| y.to_string());
        let _ = write!(out, "| {label} |");
        for g in gens.iter().copied().chain(std::iter::once("")) {
            for key in dates::CELLS {
                let n = count.get(&(year, g, key)).copied().unwrap_or(0);
                let _ = write!(out, " {} |", if n == 0 { "—".to_owned() } else { n.to_string() });
            }
        }
        out.push('\n');
    }
    out
}

/// The families and the nodes.
pub(super) fn families(products: &[Product], inv: &Inventory) -> String {
    let mut out =
        String::from("| Family | Generation | What it is | Product types | Example |\n|---|---|---|---:|---|\n");
    for f in inv.families() {
        let of: Vec<&Product> = products
            .iter()
            .filter(|p| p.generation == f.text("generation") && p.family() == f.text("id"))
            .collect();
        let _ = writeln!(
            out,
            "| {} ({}) | {} | {} | {} | {} |",
            md(f.text("name")),
            code(f.text("id")),
            code(f.text("generation")),
            md(f.text("what")),
            of.len(),
            example(&of)
        );
    }
    let unknown = products
        .iter()
        .filter(|p| inv.family(&p.generation, p.family()).is_none())
        .count();
    if unknown > 0 {
        let _ = writeln!(
            out,
            "| unknown | | no image and no document names the main ASIC | {unknown} | — |"
        );
    }
    out.push_str(
        "\n| Node | Role | Generation | What it is | Product types | Its own processor | Example |\n\
         |---|---|---|---|---:|---|---|\n",
    );
    for n in inv.nodes() {
        let of: Vec<&Product> = products
            .iter()
            .filter(|p| p.summary().texts("nodes").contains(&n.text("id")))
            .collect();
        let _ = writeln!(
            out,
            "| {} ({}) | {} | {} | {} | {} | {} | {} |",
            md(n.text("name")),
            code(n.text("id")),
            n.text("role"),
            generations_of(&of),
            md(n.text("what")),
            of.len(),
            processor(n),
            example(&of)
        );
    }
    out
}
