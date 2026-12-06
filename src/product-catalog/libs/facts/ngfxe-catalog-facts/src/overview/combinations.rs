// SPDX-License-Identifier: MPL-2.0

//! The combinations: each generation's main ASIC by PMIC matrix, its platform recipes and rare
//! combinations, and the alternatives inside one product type.

use super::*;

/// The combinations: the SoC by PMIC matrix and the recipes per generation, the alternatives inside one product type.
pub(super) fn recipes(products: &[Product], inv: &Inventory) -> String {
    let mut out = String::new();
    for g in generations(products) {
        let of: Vec<&Product> = products.iter().filter(|p| p.generation == g).collect();
        out.push_str(&recipes_of(g, &of, inv));
    }
    alternatives(products, inv, &mut out);
    out
}

/// The matrix, the recipes and the rare combinations of one generation's products.
fn recipes_of(generation: &str, products: &[&Product], inv: &Inventory) -> String {
    let mut out = String::new();
    let carried = |i: &&Value| products.iter().any(|p| p.carries(i.text("id")));
    let socs: Vec<&Value> = inv
        .items()
        .iter()
        .filter(|i| i.text("kind") == "soc")
        .filter(carried)
        .collect();
    let pmics: Vec<&Value> = inv
        .items()
        .iter()
        .filter(|i| i.text("kind") == "pmic")
        .filter(carried)
        .collect();
    let _ = writeln!(out, "\n### Main ASIC by PMIC: `{generation}/`\n");
    out.push_str("Product types that carry both, by the documents and the images; a type with alternatives counts in each cell.\n\n");
    let _ = write!(out, "| Main ASIC |");
    for pm in &pmics {
        let _ = write!(out, " {} |", md(pm.text("name")));
    }
    out.push_str(" no PMIC read | all |\n|---|");
    for _ in &pmics {
        out.push_str("---:|");
    }
    out.push_str("---:|---:|\n");
    for soc in &socs {
        let of: Vec<&&Product> = products.iter().filter(|p| p.carries(soc.text("id"))).collect();
        if of.is_empty() {
            continue;
        }
        let _ = write!(out, "| {} |", md(soc.text("name")));
        for pm in &pmics {
            let n = of.iter().filter(|p| p.carries(pm.text("id"))).count();
            let _ = write!(out, " {} |", if n == 0 { "·".to_owned() } else { n.to_string() });
        }
        let none = of
            .iter()
            .filter(|p| !pmics.iter().any(|pm| p.carries(pm.text("id"))))
            .count();
        let _ = writeln!(
            out,
            " {} | {} |",
            if none == 0 { "·".to_owned() } else { none.to_string() },
            of.len()
        );
    }
    // the recipes
    type Recipe = (String, String, String, String, String);
    let mut by: BTreeMap<Recipe, Vec<&Product>> = BTreeMap::new();
    for p in products.iter().copied() {
        let key = (
            joined(&of_kind(p, inv, "soc")),
            joined(&of_kind(p, inv, "pmic")),
            joined(&of_kind(p, inv, "rf")),
            joined(&of_kind(p, inv, "memory")),
            joined(&of_kind(p, inv, "display")),
        );
        by.entry(key).or_default().push(p);
    }
    let mut list: Vec<(&Recipe, &Vec<&Product>)> = by.iter().collect();
    list.sort_by_key(|(k, v)| (usize::MAX - v.len(), (*k).clone()));
    let one = list.iter().filter(|(_, v)| v.len() == 1).count();
    let _ = writeln!(
        out,
        "\n### Platform recipes: `{generation}/`\n\n{} distinct combinations of main ASIC, PMIC, RF IC, memory arrangement \
         and display over {} product types; {one} of them are carried by one product type alone. Those carried by three or \
         more:\n",
        list.len(),
        products.len()
    );
    let head = "| Product types | Main ASIC | PMIC | RF | Memory | Display | UI | Carried by |\n\
                |---:|---|---|---|---|---|---|---|\n";
    let row = |k: &Recipe, v: &[&Product]| -> String {
        let ui: BTreeSet<&str> = v
            .iter()
            .map(|p| p.summary().text("ui"))
            .filter(|u| !u.is_empty())
            .collect();
        format!(
            "| {} | {} | {} | {} | {} | {} | {} | {} |\n",
            v.len(),
            k.0,
            k.1,
            k.2,
            k.3,
            k.4,
            md(&ui.into_iter().collect::<Vec<_>>().join(", ")),
            some(v, 4)
        )
    };
    out.push_str(head);
    for (k, v) in list.iter().filter(|(_, v)| v.len() >= 3) {
        out.push_str(&row(k, v));
    }
    let _ = writeln!(
        out,
        "\n### Rare combinations: `{generation}/`\n\nWith builds read, and alone in their combination:\n"
    );
    out.push_str(head);
    for (k, v) in list
        .iter()
        .filter(|(_, v)| v.len() == 1 && v.iter().all(|p| !p.build_list().is_empty()))
    {
        out.push_str(&row(k, v));
    }
    out
}

/// The product types whose documents or builds give more than one main ASIC, PMIC or RF IC.
fn alternatives(products: &[Product], inv: &Inventory, out: &mut String) {
    out.push_str(
        "\n### Alternatives inside one product type\n\nProduct types whose documents or builds give more than one main \
         ASIC, PMIC or RF IC (by hardware id, by board, or by build):\n\n| Product | Type | Main ASIC | PMIC | RF |\n|---|---|---|---|---|\n",
    );
    for p in ordered(products, inv) {
        let (s, m, r) = (of_kind(p, inv, "soc"), of_kind(p, inv, "pmic"), of_kind(p, inv, "rf"));
        // an application processor beside the cellular die is a second node, not an alternative
        let dies = s.len() - usize::from(p.summary().texts("nodes").len() > 1 && s.len() > 1);
        if dies > 1 || m.len() > 1 || r.len() > 1 {
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} |",
                link(p, ""),
                code(p.designator()),
                joined(&s),
                joined(&m),
                joined(&r)
            );
        }
    }
    out.push('\n');
}
