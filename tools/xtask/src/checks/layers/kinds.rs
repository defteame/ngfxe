// SPDX-License-Identifier: MPL-2.0

//! The crates' own rows: every workspace member listed in `[crates]` with a layer and a class
//! (`check_membership`), a crate's kind fixing its group and default layer, the crates apart listed
//! with what they are (`check_kinds`), and each class's structural promise (`check_classes`).

use super::*;

pub(super) fn check_membership(
    layers: &Layers,
    crates: &BTreeMap<String, Vec<String>>,
    members: &BTreeMap<String, Member>,
    r: &mut Report,
) {
    for name in members.keys() {
        match crates.get(name) {
            None => r.fail(format!(
                "{name}: not listed in repo-policy.toml [crates] (give it a layer and a class)"
            )),
            Some(v) if v.len() != 2 => r.fail(format!("{name}: [crates] entry must be [layer, class]")),
            Some(v) if !layers.defs.contains_key(&v[0]) => {
                r.fail(format!("{name}: unknown layer `{}`", v[0]));
            }
            Some(_) => {}
        }
    }
    for name in crates.keys() {
        if !members.contains_key(name) {
            r.fail(format!("{name}: listed in [crates] but not a workspace member"));
        }
    }
}

/// A crate's kind prefix fixes its group and its default layer; the crates apart are listed, each with what it is.
pub(super) fn check_kinds(
    layers: &Layers,
    crates: &BTreeMap<String, Vec<String>>,
    members: &BTreeMap<String, Member>,
    r: &mut Report,
) {
    let k = &layers.kinds;
    for x in &k.exceptions {
        if !members.contains_key(&x.krate) {
            r.fail(format!("[layers.kinds] exception `{}`: not a workspace crate", x.krate));
        }
        if x.group.is_none() && x.layer.is_none() {
            r.fail(format!(
                "[layers.kinds] exception `{}`: names neither a group nor a layer",
                x.krate
            ));
        }
    }
    for (name, m) in members {
        let rule = k.rules.iter().find(|rule| policy::name_matches(&rule.crates, name));
        let exc = k.exceptions.iter().find(|x| &x.krate == name);
        let Some(rule) = rule else {
            if exc.is_some() {
                r.fail(format!(
                    "[layers.kinds] exception `{name}`: the crate matches no kind (drop the row)"
                ));
            }
            continue;
        };
        let at = format!("{name} ({}: `{}`)", rule.kind, rule.crates);
        let layer = layer_of(crates, name).unwrap_or("?");
        match exc.and_then(|x| x.group.as_deref()) {
            Some(g) if g != m.group => r.fail(format!(
                "[layers.kinds] exception `{name}`: says group `{g}`, the crate is in `{}/`",
                m.group
            )),
            Some(g) if g == rule.group => r.fail(format!(
                "[layers.kinds] exception `{name}`: group `{g}` is its kind's default (drop the group)"
            )),
            Some(_) => {}
            None if m.group != rule.group => r.fail(format!(
                "{at}: lives in `{}/`, its kind's group is `{}/` (move it, or list it in [layers.kinds] \
                 exceptions with why)",
                m.group, rule.group
            )),
            None => {}
        }
        match (rule.layer.as_deref(), exc.and_then(|x| x.layer.as_deref())) {
            (_, Some(l)) if l != layer => r.fail(format!(
                "[layers.kinds] exception `{name}`: says layer `{l}`, the crate's is `{layer}`"
            )),
            (None, Some(l)) => r.fail(format!(
                "[layers.kinds] exception `{name}`: layer `{l}` — its kind fixes no layer (drop the layer)"
            )),
            (Some(d), Some(l)) if policy::layer_matches(d, l) => r.fail(format!(
                "[layers.kinds] exception `{name}`: layer `{l}` is its kind's default `{d}` (drop the layer)"
            )),
            (Some(d), None) if !policy::layer_matches(d, layer) => r.fail(format!(
                "{at}: layer `{layer}`, its kind's default is `{d}` (set it in [crates], or list it in [layers.kinds] \
                 exceptions with why)"
            )),
            _ => {}
        }
    }
}

pub(super) fn check_classes(
    crates: &BTreeMap<String, Vec<String>>,
    members: &BTreeMap<String, Member>,
    r: &mut Report,
) {
    for (name, m) in members {
        let Some(class) = crates.get(name).and_then(|v| v.get(1)) else {
            continue;
        };
        let dir = m.manifest.parent().map(Path::to_path_buf).unwrap_or_default();
        match class.as_str() {
            "ns" => {
                let lib = dir.join("src/lib.rs");
                let text = std::fs::read_to_string(&lib).unwrap_or_default();
                // `no_std` always, or but for its `std` feature, or but for its `ts` feature (the TypeScript generator
                // ts-rs's derives need, which only xtask builds: `ngfxe-fw-proto`'s)
                if !text.lines().any(|l| {
                    let l = l.trim();
                    l == "#![no_std]"
                        || l.starts_with("#![cfg_attr(not(feature = \"std\"), no_std)]")
                        || l.starts_with("#![cfg_attr(not(feature = \"ts\"), no_std)]")
                }) {
                    r.fail(format!("{name}: class `ns` but src/lib.rs does not declare #![no_std]"));
                }
            }
            "pm" => {
                if !m.target_kinds.iter().any(|k| k == "proc-macro") {
                    r.fail(format!("{name}: class `pm` but the library is not a proc-macro"));
                }
            }
            // a program, or the library a program of another language loads
            "app" => {
                if !m.target_kinds.iter().any(|k| k == "bin" || k == "cdylib") {
                    r.fail(format!(
                        "{name}: class `app` but it has no binary target and no `cdylib`"
                    ));
                }
            }
            "std-h" | "host" | "dev" => {}
            other => r.fail(format!("{name}: unknown class `{other}`")),
        }
    }
}
