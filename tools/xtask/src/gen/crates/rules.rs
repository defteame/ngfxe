// SPDX-License-Identifier: MPL-2.0

//! The layer table and the kinds table, from `repo-policy.toml`'s `[layers]`: the layers in their order
//! with their peer edges, listed exceptions, forbidden reaches, direct users by name, grants held ahead and included
//! files; then the prefix → group → layer rules with the crates each holds today.

use super::*;

/// The layer table, in `repo-policy.toml`'s order (its `[layers]` table as written: the policy's `order`).
pub(super) fn block_layers(pol: &Policy, ks: &[Krate]) -> String {
    let mut s = String::from("| Layer | May depend on | Its crates |\n|---|---|---|\n");
    for l in &pol.layers.order {
        let def = &pol.layers.defs[l];
        let mut may = if def.may.is_empty() {
            String::from("—")
        } else {
            def.may.iter().map(|m| format!("`{m}`")).collect::<Vec<_>>().join(", ")
        };
        match def.only_from.as_deref() {
            None => {}
            Some([]) => may.push_str("; leaves: reached from no crate"),
            Some(only) => {
                let from: Vec<String> = only.iter().map(|m| format!("`{m}`")).collect();
                write!(may, "; reached only from {}", from.join(", ")).ok();
            }
        }
        let mut members: Vec<String> = ks
            .iter()
            .filter(|k| k.layer == *l)
            .map(|k| format!("`{}`", k.name))
            .collect();
        members.sort();
        let members = if members.is_empty() {
            String::from("—")
        } else {
            members.join(", ")
        };
        writeln!(s, "| `{l}` | {may} | {members} |").ok();
    }
    let edges: Vec<String> = pol.layers.peers.edges.iter().map(|e| format!("`{e}`")).collect();
    writeln!(
        s,
        "\nThe {} peer edges — dependencies inside one layer, each listed in `[layers.peers]` with why: {}.",
        edges.len(),
        edges.join(", ")
    )
    .ok();
    let x = &pol.layers.exceptions.edges;
    writeln!(
        s,
        "\nThe {} listed exceptions — dependencies the layer table, the products rule, the leaves' rule or the tools-track rule refuses \
         today, each until the change that removes it (`[layers.exceptions]`; `check-layers` fails on one with no \
         dependency behind it or that no rule needs):\n\n| Edge | Until | Why |\n|---|---|---|",
        x.len()
    )
    .ok();
    for e in x {
        writeln!(s, "| `{}` | {} | {} |", e.edge, cell(&e.until), cell(&e.why)).ok();
    }
    let f = &pol.layers.forbidden.rules;
    writeln!(
        s,
        "\nThe {} forbidden reach{} — what a crate must never reach, directly or through any chain of dependencies, \
         whatever its layer may (`[layers.forbidden]`; `check-layers` follows the crate's own dependencies of every \
         kind, then their normal and build ones):\n\n| Crate | Never | Why |\n|---|---|---|",
        f.len(),
        if f.len() == 1 { "" } else { "es" }
    )
    .ok();
    for x in f {
        let never: Vec<String> = x.never.iter().map(|n| format!("`{n}`")).collect();
        writeln!(s, "| `{}` | {} | {} |", x.krate, never.join(", "), cell(&x.why)).ok();
    }
    let users = &pol.layers.users.rules;
    writeln!(
        s,
        "\nThe {} crate{} whose direct users are named — only the crates listed with one may depend on it, by a \
         dependency of any kind, narrower than the layers that may reach it (`[layers.users]`; `check-layers` fails \
         on a dependency from a crate not listed, and on a listed crate with no dependency behind it):\n\n| Crate | \
         Why | Direct user | What it takes |\n|---|---|---|---|",
        users.len(),
        if users.len() == 1 { "" } else { "s" },
    )
    .ok();
    for u in users {
        // the crate and why on its first user's row (a row of no users: nothing may depend on it)
        let mut head = Some((format!("`{}`", u.krate), cell(&u.why)));
        for x in &u.only_from {
            let (c, why) = head.take().unwrap_or_default();
            writeln!(s, "| {c} | {why} | `{}` | {} |", x.krate, cell(&x.why)).ok();
        }
        if let Some((c, why)) = head {
            writeln!(s, "| {c} | {why} | — | — |").ok();
        }
    }
    let ahead = &pol.layers.grants.ahead;
    writeln!(
        s,
        "\nThe {} grant{} held ahead of a dependency — every other grant of the table has a crate that uses it, the \
         leaf layer `base`'s apart (`[layers.grants]`; `check-layers` fails on a grant nothing uses, and on a row here \
         whose grant has become used; `cargo xtask check-layers --list-grants` prints every grant with its \
         dependencies):\n\n| Grant | Until | Why |\n|---|---|---|",
        ahead.len(),
        if ahead.len() == 1 { "" } else { "s" }
    )
    .ok();
    for a in ahead {
        writeln!(s, "| `{}` | {} | {} |", a.grant, cell(&a.until), cell(&a.why)).ok();
    }
    let files = &pol.layers.includes.files;
    writeln!(
        s,
        "\nThe {} files a source compiles in from outside its own package — data, by `include_str!`, \
         `include_bytes!` or `include!`: a dependency no manifest names (`[layers.includes]`; `check-layers` fails \
         on one that is not listed, on a row nothing needs, and on any module by `#[path]` from another package, \
         which no row can list):\n\n| File | Compiled in by | Why |\n|---|---|---|",
        files.len()
    )
    .ok();
    for f in files {
        let by: Vec<String> = f.by.iter().map(|b| format!("`{b}`")).collect();
        writeln!(s, "| `{}` | {} | {} |", f.file, by.join(", "), cell(&f.why)).ok();
    }
    s
}

/// The prefix → group → layer map: `[layers.kinds]`' rules, the crates each holds today and those listed apart.
pub(super) fn block_kinds(pol: &Policy, ks: &[Krate]) -> String {
    let k = &pol.layers.kinds;
    let mut s =
        String::from("| Kind | Crates | Group | Default layer | Today | Listed apart |\n|---|---|---|---|---|---|\n");
    for (i, rule) in k.rules.iter().enumerate() {
        // a crate takes the first rule its name matches
        let first = |name: &str| k.rules.iter().position(|r| policy::name_matches(&r.crates, name)) == Some(i);
        let mut today: Vec<String> = ks
            .iter()
            .filter(|c| first(&c.name))
            .map(|c| format!("`{}`", short(&c.name)))
            .collect();
        today.sort();
        let apart: Vec<String> = k
            .exceptions
            .iter()
            .filter(|x| first(&x.krate))
            .map(|x| {
                let what: Vec<String> = [("group", &x.group), ("layer", &x.layer)]
                    .iter()
                    .filter_map(|(w, v)| v.as_ref().map(|v| format!("{w} `{v}`")))
                    .collect();
                format!("`{}` ({}): {}", short(&x.krate), what.join(", "), x.why)
            })
            .collect();
        let or_dash = |v: Vec<String>, sep: &str| {
            if v.is_empty() { String::from("—") } else { v.join(sep) }
        };
        writeln!(
            s,
            "| {} | `{}` | `{}/` | {} | {} | {} |",
            cell(&rule.kind),
            cell(&rule.crates),
            rule.group,
            rule.layer
                .as_ref()
                .map_or_else(|| String::from("—"), |l| format!("`{l}`")),
            or_dash(today, ", "),
            cell(&or_dash(apart, "; "))
        )
        .ok();
    }
    s
}
