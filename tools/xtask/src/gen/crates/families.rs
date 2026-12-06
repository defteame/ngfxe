// SPDX-License-Identifier: MPL-2.0

//! The family index: every family of the catalog's hardware inventory, built or not, with its products
//! crate, features, node crates, the crates and web modules those reach, and its documentation; a
//! feature's bundle followed through, and what a crate reaches.

use super::*;

/// What the feature `name` of a crate turns on, its own features followed through (`upp` → `node-upp` →
/// `dep:ngfxe-node-upp`): every entry met, the features' names among them.
fn bundle(features: &BTreeMap<String, Vec<String>>, name: &str) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut queue = vec![name.to_owned()];
    while let Some(f) = queue.pop() {
        for on in features.get(&f).into_iter().flatten() {
            if seen.insert(on.clone()) && features.contains_key(on) {
                queue.push(on.clone());
            }
        }
    }
    seen
}

/// The crates `from` reaches through normal dependencies (optional ones counted), itself included.
fn closure<'a>(by_name: &BTreeMap<&'a str, &'a Krate>, from: &'a str) -> BTreeSet<&'a str> {
    let mut seen = BTreeSet::from([from]);
    let mut queue = vec![from];
    while let Some(c) = queue.pop() {
        for d in by_name.get(c).map(|k| &k.deps).into_iter().flatten() {
            if let Some((name, _)) = by_name.get_key_value(d.as_str())
                && seen.insert(name)
            {
                queue.push(name);
            }
        }
    }
    seen
}

/// The family index: every family of the catalog's hardware inventory, in its order, with its generation, its count of
/// product types and its status. For a built family: its products, features, node crates (linked by the assembly
/// directly or through `node-<slug>`), the IP, PMIC, part and DSP crates they link, and the factory crates and web
/// modules that link them; for one not built, the crates the inventory designs for it. Last, its documentation in the
/// catalog ([`family_docs`]). A products crate no family answers for is listed after them.
pub(super) fn block_families(
    ks: &[Krate],
    paths: &[String],
    families: &[FamilyRow],
    repos: &Repos,
    web: &[WebModule],
) -> String {
    let by_name: BTreeMap<&str, &Krate> = ks.iter().map(|k| (k.name.as_str(), k)).collect();
    let in_layer = |layer: &'static str| ks.iter().filter(move |k| k.layer == layer);
    let list = |v: &[String]| {
        if v.is_empty() {
            String::from("—")
        } else {
            v.join(", ")
        }
    };
    let mut s = String::from(
        "| Family | Generation | Product types · in scope | Status | Products crate · products | Feature | Node crates | \
         IP · PMIC · part crates | DSP crates | Factory | Web modules | Docs |\n\
         |---|---|---|---|---|---|---|---|---|---|---|---|\n",
    );
    let docs_of = |slug: &str| -> String {
        // the generation of a family the catalog's index holds a product type of
        let generation = families
            .iter()
            .find(|f| f.id == slug && f.products > 0)
            .map(|f| f.generation.as_str());
        let docs: Vec<String> = family_docs(slug, paths, generation)
            .iter()
            .map(|(text, target)| match repos.url_of(target, target.ends_with('/')) {
                // a page of a submodule: its own repository's address (GitHub serves it from there)
                Some(url) if repos.of_path(target).is_some_and(|r| !r.at.is_empty()) => format!("[`{text}`]({url})"),
                _ => format!("[`{text}`](../../{target})"),
            })
            .collect();
        list(&docs)
    };
    // the columns of a family whose products crate `p` is in the workspace
    let built = |slug: &str, p: &Krate| -> String {
        // its products by count, never by name (a phone added edits no map): a product is a folder
        // `src/products/<slug>/` with its `mod.rs`, or a file `src/products/<slug>.rs` (`gen products`)
        let prefix = format!("{}/src/products/", p.dir);
        let products = paths
            .iter()
            .filter_map(|f| f.strip_prefix(&prefix))
            .filter(|rest| match rest.split_once('/') {
                Some((_, inner)) => inner == "mod.rs",
                None => rest.ends_with(".rs") && *rest != "mod.rs",
            })
            .count();
        let products = match products {
            0 => String::from("no product"),
            1 => String::from("1 product"),
            n => format!("{n} products"),
        };
        let turns_on = |on: &[String]| {
            on.iter()
                .any(|o| o == &p.name || o == &format!("dep:{}", p.name) || o.starts_with(&format!("{}/", p.name)))
        };
        let mut features: Vec<String> = in_layer(family_layers::CATALOGUE)
            .flat_map(|c| {
                c.features
                    .iter()
                    .filter(|(_, on)| turns_on(on))
                    .map(move |(f, _)| format!("`{}/{f}`", short(&c.name)))
            })
            .collect();
        // the assembly's feature named as the family: the bundle of its node crates
        features.extend(
            in_layer(family_layers::ASSEMBLY)
                .filter(|a| a.features.contains_key(slug))
                .map(|a| format!("`{}/{slug}`", short(&a.name))),
        );
        // the node crates: the assembly's, unconditionally or behind a feature named as the family (its node-crate
        // features followed through)
        let mut nodes: BTreeSet<&str> = BTreeSet::new();
        for a in in_layer(family_layers::ASSEMBLY) {
            let bundle = bundle(&a.features, slug);
            for d in &a.deps {
                let is_node = by_name.get(d.as_str()).is_some_and(|k| k.layer == family_layers::NODES);
                let on = !a.optional.contains(d) || bundle.iter().any(|o| o == &format!("dep:{d}") || o == d);
                if is_node && on {
                    nodes.insert(d.as_str());
                }
            }
        }
        let linked = |layers: &[&str]| -> Vec<String> {
            let mut v: BTreeMap<&str, bool> = BTreeMap::new();
            for n in &nodes {
                let Some(nk) = by_name.get(n) else { continue };
                for d in &nk.deps {
                    if by_name
                        .get(d.as_str())
                        .is_some_and(|k| layers.contains(&k.layer.as_str()))
                    {
                        *v.entry(d.as_str()).or_insert(true) &= nk.optional.contains(d);
                    }
                }
            }
            v.into_iter()
                .map(|(d, opt)| format!("`{}`{}", short(d), if opt { " (opt.)" } else { "" }))
                .collect()
        };
        let reaches_nodes = |from: &str| closure(&by_name, from).iter().any(|c| nodes.contains(c));
        let factory: Vec<String> = in_layer(family_layers::RUNTIME)
            .filter(|k| k.name.contains("factory") && reaches_nodes(&k.name))
            .map(|k| format!("`{}`", short(&k.name)))
            .collect();
        let web: Vec<String> = web
            .iter()
            .filter(|m| by_name.contains_key(m.package) && reaches_nodes(m.package))
            .map(|m| {
                let features: Vec<&str> = m.features.iter().copied().filter(|f| !f.starts_with("--")).collect();
                if features.is_empty() {
                    format!("`{}`", m.out_name)
                } else {
                    format!("`{}` (`{}`)", m.out_name, features.join(","))
                }
            })
            .collect();
        let nodes: Vec<String> = nodes.iter().map(|n| format!("`{}`", short(n))).collect();
        format!(
            "`{}` · {} | {} | {} | {} | {} | {} | {}",
            short(&p.name),
            products,
            list(&features),
            list(&nodes),
            list(&linked(&family_layers::MODELS)),
            list(&linked(&[family_layers::DSP])),
            list(&factory),
            list(&web),
        )
    };
    // the columns of a family that is not built: the crates the inventory says it lands in, by their kind
    let designed = |f: &FamilyRow| -> String {
        let of = |prefixes: &[&str]| -> String {
            let v: Vec<String> = f
                .crates
                .iter()
                .filter(|c| prefixes.iter().any(|p| short(c).starts_with(p)))
                .map(|c| format!("`{}` (designed)", short(c)))
                .collect();
            list(&v)
        };
        format!(
            "{} | — | {} | {} | — | — | —",
            of(&["products-"]),
            of(&["node-"]),
            of(&["ip-", "pmic-", "part-"])
        )
    };
    let products_crate =
        |slug: &str| in_layer(family_layers::PRODUCTS).find(|k| k.name == format!("ngfxe-products-{slug}"));
    for f in families {
        let (status, columns) = match products_crate(&f.id) {
            Some(p) => ("built", built(&f.id, p)),
            None if f.crates.is_empty() => ("listed: no crate", designed(f)),
            None => ("designed", designed(f)),
        };
        writeln!(
            s,
            "| `{}` | `{}` | {} · {} | {status} | {columns} | {} |",
            f.id,
            f.generation,
            f.products,
            f.in_scope,
            docs_of(&f.id)
        )
        .ok();
    }
    for p in in_layer(family_layers::PRODUCTS) {
        let slug = short(&p.name).split_once('-').map_or(short(&p.name), |(_, s)| s);
        if families.iter().any(|f| f.id == slug) {
            continue;
        }
        writeln!(
            s,
            "| `{slug}` | — | — | not a family of the catalog | {} | {} |",
            built(slug, p),
            docs_of(slug)
        )
        .ok();
    }
    s
}
