// SPDX-License-Identifier: MPL-2.0

//! What is left to write: the cost classes, and what each thing still to write unlocks per generation,
//! with an order that completes the most product types soonest.

use super::*;

/// The cost classes.
pub(super) fn cost(products: &[Product], inv: &Inventory) -> String {
    let mut out = String::from("| Family |");
    for (letter, words) in CLASSES {
        let _ = write!(out, " {letter}: {words} |");
    }
    out.push_str(
        " In scope | of which a floor (`+`) | Out of scope |\n|---|---:|---:|---:|---:|---:|---:|---:|---:|\n",
    );
    let mut fams: Vec<(&str, &str)> = products.iter().map(|p| (p.generation.as_str(), p.family())).collect();
    fams.sort_by_key(|(g, f)| inv.family_rank(g, f));
    fams.dedup();
    let line = |name: &str, of: &[&Product]| -> String {
        let inn: Vec<&&Product> = of.iter().filter(|p| p.in_scope()).collect();
        let mut s = format!("| {name} |");
        for class in 0..CLASSES.len() {
            let _ = write!(s, " {} |", inn.iter().filter(|p| p.derived.class == class).count());
        }
        let _ = writeln!(
            s,
            " {} | {} | {} |",
            inn.len(),
            inn.iter().filter(|p| p.derived.open).count(),
            of.len() - inn.len()
        );
        s
    };
    for (g, f) in fams {
        let of: Vec<&Product> = products
            .iter()
            .filter(|p| p.generation == g && p.family() == f)
            .collect();
        out.push_str(&line(&format!("{} {}", code(g), code(f)), &of));
    }
    let all: Vec<&Product> = products.iter().collect();
    out.push_str(&line("**all**", &all));
    for (class, title) in [
        (0, "Data only: every item read is modelled"),
        (1, "Data and part models"),
    ] {
        let _ = writeln!(out, "\n#### {title}\n");
        out.push_str("| Product | Type | Builds | To write | Blocked by |\n|---|---|---:|---|---|\n");
        for p in ordered(products, inv) {
            if !p.in_scope() || p.derived.class != class {
                continue;
            }
            let needs: Vec<String> = p
                .derived
                .needs
                .iter()
                .map(|u| md(&inv.unit_name(&p.generation, u)))
                .collect();
            let mut to_write = if needs.is_empty() {
                "nothing".to_owned()
            } else {
                needs.join("; ")
            };
            // a model measured on other product types alone serves this one by assumption (`measured_on`): with
            // nothing else to write the cell says only whose model; beside other needs it names the item too
            if !p.derived.assumed.is_empty() {
                let assumed: Vec<String> = p
                    .derived
                    .assumed
                    .iter()
                    .map(|(item, model)| {
                        if needs.is_empty() {
                            model.clone()
                        } else {
                            format!("{} as {model}", inv.unit_name(&p.generation, item))
                        }
                    })
                    .collect();
                let _ = write!(to_write, " ([S] assumed: {})", md(&assumed.join("; ")));
            }
            let _ = writeln!(
                out,
                "| {} | {} | {} | {} | {} |",
                link(p),
                code(p.designator()),
                p.build_list().len(),
                to_write,
                if p.derived.blocked.is_empty() {
                    "—".to_owned()
                } else {
                    md(&p.derived.blocked.join("; "))
                },
            );
        }
    }
    out.push('\n');
    out
}

/// What each thing still to write unlocks, per generation: the ranking, and an order that completes the most product
/// types soonest.
pub(super) fn unlocks(products: &[Product], inv: &Inventory) -> String {
    let mut out = String::new();
    for g in generations(products) {
        let scope: Vec<&Product> = products.iter().filter(|p| p.generation == g && p.in_scope()).collect();
        if scope.is_empty() {
            continue;
        }
        let _ = writeln!(out, "\n#### `{g}/`\n");
        out.push_str(&unlocks_of(&scope, inv));
    }
    out
}

/// The ranking and the order over one generation's product types in scope.
fn unlocks_of(scope: &[&Product], inv: &Inventory) -> String {
    let mut needed: BTreeMap<&str, Vec<&Product>> = BTreeMap::new();
    for p in scope {
        for u in &p.derived.needs {
            needed.entry(u.as_str()).or_default().push(p);
        }
    }
    let generation_of = |u: &str| -> &str {
        needed
            .get(u)
            .and_then(|v| v.first())
            .map_or("", |p| p.generation.as_str())
    };
    let mut list: Vec<(&str, &Vec<&Product>)> = needed.iter().map(|(k, v)| (*k, v)).collect();
    list.sort_by_key(|(u, v)| (usize::MAX - v.len(), *u));
    let mut out = String::from(
        "| To write | Class | Product types in scope that need it | of which with builds read | Completes alone | \
         Where it lands |\n|---|---|---:|---:|---:|---|\n",
    );
    for (u, v) in &list {
        let g = generation_of(u);
        let x = inv.unit(g, u);
        let alone = v.iter().filter(|p| p.derived.needs.len() == 1).count();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} | {} | {} |",
            md(&inv.unit_name(g, u)),
            class_of(x.text("status")),
            v.len(),
            v.iter().filter(|p| !p.build_list().is_empty()).count(),
            alone,
            x.get("lands_in").and_then(Value::as_str).map_or("—".to_owned(), md),
        );
    }
    // the greedy order
    let mut left: Vec<(&Product, BTreeSet<&str>)> = scope
        .iter()
        .filter(|p| !p.build_list().is_empty())
        .map(|p| (*p, p.derived.needs.iter().map(String::as_str).collect()))
        .collect();
    let with_builds = left.len();
    let done0 = left.iter().filter(|(_, n)| n.is_empty()).count();
    let _ = writeln!(
        out,
        "\nAn order that completes the most product types soonest. Over the {with_builds} product types in scope \
         whose builds the census read ({} are in scope in all): {done0} of them need nothing written today. Each step \
         writes the one thing that completes the most product types; where no single thing completes any, the thing the \
         most unfinished product types need.\n",
        scope.len()
    );
    out.push_str("| Step | Write | Class | Completes | Complete so far | Completed product types |\n|---:|---|---|---:|---:|---|\n");
    let mut done = done0;
    for step in 1..=40 {
        let mut score: BTreeMap<&str, (usize, usize)> = BTreeMap::new();
        for (_, n) in left.iter().filter(|(_, n)| !n.is_empty()) {
            for u in n {
                let e = score.entry(u).or_default();
                e.1 += 1;
                if n.len() == 1 {
                    e.0 += 1;
                }
            }
        }
        let Some((unit, (completes, _))) = score
            .iter()
            .max_by_key(|(u, (c, n))| (*c, *n, std::cmp::Reverse(**u)))
            .map(|(u, s)| (*u, *s))
        else {
            break;
        };
        let completed: Vec<&Product> = left
            .iter()
            .filter(|(_, n)| n.len() == 1 && n.contains(unit))
            .map(|(p, _)| *p)
            .collect();
        for (_, n) in &mut left {
            n.remove(unit);
        }
        done += completes;
        let g = generation_of(unit);
        let _ = writeln!(
            out,
            "| {step} | {} | {} | {completes} | {done} | {} |",
            md(&inv.unit_name(g, unit)),
            class_of(inv.unit(g, unit).text("status")),
            if completed.is_empty() {
                "—".to_owned()
            } else {
                some(&completed, 6)
            },
        );
    }
    let rest = left.iter().filter(|(_, n)| !n.is_empty()).count();
    if rest > 0 {
        let _ = writeln!(
            out,
            "\n{rest} of those product types are still unfinished after these steps."
        );
    }
    out.push('\n');
    out
}
