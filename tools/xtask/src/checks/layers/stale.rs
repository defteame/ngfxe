// SPDX-License-Identifier: MPL-2.0

//! The layer table's grants with the dependencies behind each (`grants`, what `--list-grants` prints),
//! and a grant no dependency uses refused unless it is the leaf layer's or held ahead (`check_grants`).

use super::*;

/// Every grant with the dependencies behind it: for a layer's `may` entry, the dependencies of any kind from its
/// crates on the granted layer's (a wildcard is no grant); for a layer of `tools_may`, the crates of that layer in the
/// tools track's closure (the tools-track rule's walk).
pub(crate) fn grants(
    layers: &Layers,
    crates: &BTreeMap<String, Vec<String>>,
    members: &BTreeMap<String, Member>,
) -> Vec<Grant> {
    let order: Vec<&String> = if layers.order.is_empty() {
        layers.defs.keys().collect()
    } else {
        layers.order.iter().collect()
    };
    let mut out = Vec::new();
    for la in order {
        let Some(def) = layers.defs.get(la) else { continue };
        for lb in def.may.iter().filter(|l| *l != "*") {
            let (mut normal, mut dev, mut build) = (0usize, 0usize, 0usize);
            let mut example = None;
            for (a, m) in members.iter().filter(|(a, _)| layer_of(crates, a) == Some(la.as_str())) {
                for (b, kind) in &m.deps {
                    if b == a || !members.contains_key(b) || layer_of(crates, b) != Some(lb.as_str()) {
                        continue;
                    }
                    match kind {
                        DepKind::Normal => normal += 1,
                        DepKind::Dev => dev += 1,
                        DepKind::Build => build += 1,
                    }
                    example.get_or_insert_with(|| format!("{a} -> {b}"));
                }
            }
            let uses = normal + dev + build;
            let kinds: Vec<String> = [(normal, "normal"), (dev, "dev"), (build, "build")]
                .iter()
                .filter(|(n, _)| *n > 0)
                .map(|(n, k)| format!("{n} {k}"))
                .collect();
            out.push(Grant {
                name: format!("{la} -> {lb}"),
                uses,
                detail: example.map_or_else(String::new, |e| format!("{}; `{e}`", kinds.join(", "))),
            });
        }
    }
    let t = &layers.tracks;
    let tools = |n: &str| policy::name_matches(&t.tools, n);
    // The tools-track rule's walk, never stopping: a crate behind a refused one still uses its grant (the refusal is
    // `check_tracks`' finding, and fixing it must not leave a second one saying the grant was stale)
    let closures: Vec<(&String, Via)> = members
        .keys()
        .filter(|a| tools(a))
        .map(|a| (a, walk(members, a, |_, _| Step::Follow)))
        .collect();
    for lb in &t.tools_may {
        // the crates of the layer some tools-track crate reaches
        let mut reached: BTreeMap<String, String> = BTreeMap::new();
        for (a, via) in &closures {
            for to in via.keys() {
                if !tools(to) && layer_of(crates, to) == Some(lb.as_str()) {
                    reached.entry(to.clone()).or_insert_with(|| (*a).clone());
                }
            }
        }
        out.push(Grant {
            name: format!("tools -> {lb}"),
            uses: reached.len(),
            detail: reached.iter().next().map_or_else(String::new, |(c, a)| {
                format!("crates of the layer in the tools track's closure; `{a}` reaches `{c}`")
            }),
        });
    }
    out
}

/// A grant no dependency uses is stale (a dependency pre-authorised that nobody reviewed) unless it is the leaf layer's
/// ([`LEAF_LAYER`]) or `[layers.grants] ahead` lists it for the change about to use it. A listed row says until when
/// and why, names a grant of the table, and has no dependency behind it (else the row goes).
pub(super) fn check_grants(layers: &Layers, grants: &[Grant], r: &mut Report) {
    let ahead = &layers.grants.ahead;
    for g in grants.iter().filter(|g| g.uses == 0) {
        let (from, to) = g.name.split_once(" -> ").unwrap_or((&g.name, ""));
        if to == LEAF_LAYER || ahead.iter().any(|a| a.grant == g.name) {
            continue;
        }
        let (at, what) = if from == "tools" {
            (
                format!("[layers.tracks] tools_may `{to}`"),
                format!("no tools-track crate reaches a crate of `{to}`"),
            )
        } else {
            (
                format!("[layers] `{from}` may `{to}`"),
                format!("no crate of `{from}` depends on one of `{to}`"),
            )
        };
        r.fail(format!(
            "{at}: {what} (a stale grant: drop it; a grant comes with its first dependency, or is listed in \
             [layers.grants] ahead with the change that brings it)"
        ));
    }
    let mut seen = BTreeSet::new();
    for a in ahead {
        let at = format!("[layers.grants] ahead `{}`", a.grant);
        if !seen.insert(a.grant.as_str()) {
            r.fail(format!("{at}: listed twice"));
            continue;
        }
        if a.until.trim().is_empty() || a.why.trim().is_empty() {
            r.fail(format!("{at}: say until when (the change that uses it) and why"));
        }
        match grants.iter().find(|g| g.name == a.grant) {
            None => r.fail(format!(
                "{at}: not a grant of the layer table (`layer -> layer`, or `tools -> layer` for tools_may): drop the row"
            )),
            Some(g) if g.uses > 0 => r.fail(format!(
                "{at}: the grant is used ({}; {} landed it): drop the row",
                g.detail, a.until
            )),
            Some(g) if g.name.ends_with(&format!(" -> {LEAF_LAYER}")) => r.fail(format!(
                "{at}: a grant of `{LEAF_LAYER}` is never stale: drop the row"
            )),
            Some(_) => {}
        }
    }
}
