// SPDX-License-Identifier: MPL-2.0

//! The layer rule and the products rule, edge by edge (`check_edges`); every `[layers.peers]` edge between two
//! crates of one layer with a dependency behind it (`check_peers`); and every `[layers.exceptions]`
//! entry a dependency and a rule still need (`check_exceptions`).

use super::*;

/// The layer rule and the products rule, edge by edge; an edge the rules refuse passes when `[layers.exceptions]` lists
/// it (recorded in `used`).
pub(super) fn check_edges(
    layers: &Layers,
    crates: &BTreeMap<String, Vec<String>>,
    members: &BTreeMap<String, Member>,
    used: &mut BTreeSet<String>,
    r: &mut Report,
) {
    for (a, m) in members {
        let Some(la) = layer_of(crates, a) else { continue };
        let may = layers.defs.get(la).map(|d| d.may.clone()).unwrap_or_default();
        for (b, kind) in &m.deps {
            if !members.contains_key(b) {
                continue;
            }
            let Some(lb) = layer_of(crates, b) else { continue };
            let is_dev = *kind == DepKind::Dev;
            // a package's dev-dependency on itself turns on its own features for its tests (`ngfxe-node-upp`'s
            // `dsp-lle`): no edge between two crates
            if is_dev && b == a {
                continue;
            }
            let edge = format!("{a} -> {b}");
            let dev = if is_dev { " (dev)" } else { "" };
            // the products rule: some layers are reached only from the layers they name, dev included; and from none at
            // all where none is named (apps are leaves)
            if let Some(only) = layers.defs.get(lb).and_then(|d| d.only_from.as_deref())
                && !only.iter().any(|l| l == la)
            {
                if excepted(layers, &edge) {
                    used.insert(edge);
                } else if only.is_empty() {
                    r.fail(format!(
                        "{edge}{dev}: a `{lb}` crate is a leaf, reached from no crate (a program is nobody's \
                         library): take what is needed from a crate below it, or list the edge in \
                         [layers.exceptions] with the change that removes it"
                    ));
                } else {
                    r.fail(format!(
                        "{edge}{dev}: a `{lb}` crate is reached only from the layer{} {} (the products rule, \
                         the products rule): list the edge in [layers.exceptions] with the change that removes it",
                        if only.len() == 1 { "" } else { "s" },
                        only.iter().map(|l| format!("`{l}`")).collect::<Vec<_>>().join(", ")
                    ));
                }
                continue;
            }
            let allowed = may.iter().any(|l| l == "*" || l == lb)
                || (la == lb && layers.peers.edges.iter().any(|e| e == &edge))
                || (is_dev && lb == "dev");
            if allowed {
                continue;
            }
            if excepted(layers, &edge) {
                used.insert(edge);
                continue;
            }
            let why = if la == lb {
                format!("same layer `{la}`: list the edge in [layers.peers] if it is intended")
            } else {
                format!("layer `{la}` may not depend on layer `{lb}`")
            };
            r.fail(format!("{edge}{dev}: {why} (the layer rule)"));
        }
    }
}

/// Every `[layers.peers]` edge joins two crates of one layer and has a dependency behind it.
pub(super) fn check_peers(
    crates: &BTreeMap<String, Vec<String>>,
    layers: &Layers,
    members: &BTreeMap<String, Member>,
    r: &mut Report,
) {
    for e in &layers.peers.edges {
        let Some((a, b)) = e
            .split_once(" -> ")
            .filter(|(a, b)| layer_of(crates, a).is_some() && layer_of(crates, a) == layer_of(crates, b))
        else {
            r.fail(format!(
                "[layers.peers] `{e}`: not an edge between two crates of one layer"
            ));
            continue;
        };
        // A listed edge is a dependency someone reviewed, so one with no dependency behind it (normal, dev or build) is
        // a stale pre-authorisation, not a harmless spare
        if !depends_on(members, a, b) {
            r.fail(format!(
                "[layers.peers] `{e}`: `{a}` does not depend on `{b}` in its manifest (a stale edge: drop it)"
            ));
        }
    }
}

/// Every `[layers.exceptions]` entry names an edge of two workspace crates with a dependency behind it, says until when
/// and why, appears once, and is needed by a rule (`used`).
pub(super) fn check_exceptions(
    layers: &Layers,
    members: &BTreeMap<String, Member>,
    used: &BTreeSet<String>,
    r: &mut Report,
) {
    let mut seen = BTreeSet::new();
    for x in &layers.exceptions.edges {
        let e = &x.edge;
        let at = format!("[layers.exceptions] `{e}`");
        if !seen.insert(e.as_str()) {
            r.fail(format!("{at}: listed twice"));
            continue;
        }
        if x.until.trim().is_empty() || x.why.trim().is_empty() {
            r.fail(format!("{at}: say until when (the change that removes it) and why"));
        }
        let Some((a, b)) = e.split_once(" -> ") else {
            r.fail(format!("{at}: not an edge `a -> b`"));
            continue;
        };
        if let Some(n) = [a, b].into_iter().find(|n| !members.contains_key(*n)) {
            r.fail(format!("{at}: `{n}` is not a workspace crate"));
            continue;
        }
        if !depends_on(members, a, b) {
            r.fail(format!(
                "{at}: `{a}` does not depend on `{b}` in its manifest (a stale exception: {} removed it, drop the row)",
                x.until
            ));
        } else if !used.contains(e) {
            r.fail(format!(
                "{at}: no rule refuses the edge (the layer table, the peers or the allow-list hold it): drop the row"
            ));
        }
    }
}

/// Whether `a`'s manifest names `b` as a dependency of any kind (normal, dev or build).
pub(super) fn depends_on(members: &BTreeMap<String, Member>, a: &str, b: &str) -> bool {
    members.get(a).is_some_and(|m| m.deps.iter().any(|(d, _)| d == b))
}
