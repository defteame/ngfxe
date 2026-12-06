// SPDX-License-Identifier: MPL-2.0

//! Each generation's classes: its distinct arrangements of nodes, boards, cores and DSPs, memory and media, links
//! between processors.

use super::*;

/// One table of classes: the product types of a generation grouped by the items they carry of each of `columns`'
/// kinds (and by their nodes where `nodes`), every distinct combination with its count and an example.
fn class_table(
    out: &mut String,
    title: &str,
    intro: &str,
    nodes: bool,
    columns: &[(&str, &str)],
    products: &[&Product],
    inv: &Inventory,
) {
    let mut by: BTreeMap<Vec<String>, Vec<&Product>> = BTreeMap::new();
    for p in products.iter().copied() {
        let mut key = Vec::new();
        if nodes {
            let n = p.summary().texts("nodes");
            key.push(if n.is_empty() { "[U]".to_owned() } else { n.join(" + ") });
        }
        for (_, kind) in columns {
            key.push(joined(&of_kind(p, inv, kind)));
        }
        by.entry(key).or_default().push(p);
    }
    let mut list: Vec<(&Vec<String>, &Vec<&Product>)> = by.iter().collect();
    list.sort_by_key(|(k, v)| (usize::MAX - v.len(), (*k).clone()));
    let _ = writeln!(out, "\n#### {title}\n\n{intro} {} distinct.\n", list.len());
    out.push('|');
    if nodes {
        out.push_str(" Nodes |");
    }
    for (head, _) in columns {
        let _ = write!(out, " {head} |");
    }
    out.push_str(" Product types | In scope | With builds read | Example |\n|");
    for _ in 0..columns.len() + usize::from(nodes) {
        out.push_str("---|");
    }
    out.push_str("---:|---:|---:|---|\n");
    for (k, v) in list {
        out.push('|');
        for cell in k {
            let _ = write!(out, " {cell} |");
        }
        let _ = writeln!(
            out,
            " {} | {} | {} | {} |",
            v.len(),
            v.iter().filter(|p| p.in_scope()).count(),
            v.iter().filter(|p| !p.build_list().is_empty()).count(),
            example(v)
        );
    }
}

/// The hardware classes of each generation: every distinct arrangement of nodes, board (nodes, main ASICs, PMICs),
/// core and DSP arrangement, memory and media arrangement and link between processors, with how many product types
/// are of it and one of them. `[U]` in a cell: no item of that kind is read for those product types.
pub(super) fn classes(products: &[Product], inv: &Inventory) -> String {
    let mut out = String::new();
    for g in generations(products) {
        let of: Vec<&Product> = products.iter().filter(|p| p.generation == g).collect();
        let _ = writeln!(out, "\n### `{g}/` ({} product types)", of.len());
        class_table(
            &mut out,
            "Processor nodes",
            "Every arrangement of processor nodes: the cellular node, then an application or auxiliary node.",
            true,
            &[],
            &of,
            inv,
        );
        class_table(
            &mut out,
            "Boards: nodes, main ASICs and PMICs",
            "Every combination of processor nodes, main ASIC or application processor, and PMIC.",
            true,
            &[("Main ASIC, application processor", "soc"), ("PMIC", "pmic")],
            &of,
            inv,
        );
        class_table(
            &mut out,
            "Cores and DSPs",
            "Every combination of core, by what the code does, and DSP arrangement.",
            true,
            &[("Core", "core"), ("DSP", "dsp")],
            &of,
            inv,
        );
        class_table(
            &mut out,
            "Memory and media",
            "Every combination of flash and RAM arrangement and memory card.",
            false,
            &[("Flash, RAM, mass memory", "memory"), ("Card", "card")],
            &of,
            inv,
        );
        let linked: Vec<&Product> = of
            .iter()
            .copied()
            .filter(|p| p.summary().texts("nodes").len() > 1 || !of_kind(p, inv, "link").is_empty())
            .collect();
        if !linked.is_empty() {
            class_table(
                &mut out,
                "Links between processors",
                "The product types with more than one processor node, by the link between the nodes.",
                true,
                &[("Link", "link")],
                &linked,
                inv,
            );
        }
    }
    out.push('\n');
    out
}
