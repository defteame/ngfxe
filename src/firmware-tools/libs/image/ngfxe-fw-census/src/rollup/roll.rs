// SPDX-License-Identifier: MPL-2.0

//! The roll-up itself ([`rollup`]): the cores' versions by their packages' variants' votes, the builds
//! grouped by plaintext, each package attributed (its own types, its images', its name's, its shelf's,
//! its model's) and the products' rows gathered; a shelf's designators.

use super::*;

/// The designators a package's shelf is named for: those the names of the folders and archives above it spell
/// (`non-Symbian/2610 RH-86.zip` → `RH-86`), the package's own file name left out.
fn shelf_designators(p: &PackageRecord) -> Vec<String> {
    let mut parts: Vec<&str> = p.locator.archive.split(['/', '\\']).collect();
    if p.locator.member.is_empty() {
        // the host file is the package: its own name is not a shelf
        parts.pop();
    }
    let mut out = Vec::new();
    for part in parts {
        let stem = part.strip_suffix(".zip").unwrap_or(part);
        for word in stem.split_whitespace() {
            for d in ngfxe_fw_kb::designators(word) {
                push_unique(&mut out, d.as_str().to_owned());
            }
        }
    }
    out
}

/// Rolls `lib` up.
#[must_use]
pub fn rollup(lib: &Library) -> Rollup {
    // what the variants of each core's packages state: (version, date) by votes, and the designators
    let mut stated: BTreeMap<&str, BTreeMap<(String, String), u32>> = BTreeMap::new();
    let mut served: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for p in &lib.packages {
        let cores: Vec<&str> = p
            .images
            .iter()
            .filter(|i| i.kind == ImageKind::Core)
            .map(|i| i.key.as_str())
            .collect();
        let Some(votes) = 12u32.checked_div(u32::try_from(cores.len()).unwrap_or(u32::MAX)) else {
            continue;
        };
        let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
        for v in p.images.iter().filter(|i| i.kind == ImageKind::Variant) {
            let Some(id) = lib.images.get(&v.key).and_then(|r| r.identity.as_ref()) else {
                continue;
            };
            let first = seen.insert((id.version.clone(), id.date.clone()));
            for c in &cores {
                if first {
                    let n = stated
                        .entry(c)
                        .or_default()
                        .entry((id.version.clone(), id.date.clone()))
                        .or_insert(0);
                    *n = n.saturating_add(votes.max(1));
                }
                // a core carried alone is served by every designator its variants name
                if cores.len() == 1 {
                    for d in &id.designators {
                        push_unique(served.entry(c).or_default(), d.clone());
                    }
                }
            }
        }
    }

    // builds: software images grouped by plaintext
    let mut by_key: BTreeMap<String, Build> = BTreeMap::new();
    let mut build_of_image: BTreeMap<&str, String> = BTreeMap::new();
    for r in lib.images.values().filter(|r| r.kind.is_software()) {
        let key = r.plain.as_ref().map_or_else(|| r.key.clone(), |p| p.sha256.clone());
        build_of_image.insert(&r.key, key.clone());
        let b = by_key.entry(key.clone()).or_insert_with(|| Build {
            key,
            images: Vec::new(),
            kind: r.kind,
            platform: r.platform,
            version: r.identity.as_ref().map(|i| i.version.clone()).unwrap_or_default(),
            date: r.identity.as_ref().map(|i| i.date.clone()).unwrap_or_default(),
            version_from_variants: false,
            version_from_package: false,
            depth: None,
            designators: Vec::new(),
            identity_fields: Vec::new(),
            asic_lists: Vec::new(),
            models: Vec::new(),
            decrypt: r.decrypt.as_ref().map(|d| d.outcome),
            programs: r
                .dsp
                .as_ref()
                .map(|d| {
                    d.programs
                        .iter()
                        .map(|p| ProgramRef {
                            slot: p.slot,
                            code_id: p.code_id.clone(),
                            len: p.len,
                        })
                        .collect()
                })
                .unwrap_or_default(),
            silicon: SiliconSet::of(r),
        });
        b.images.push(r.key.clone());
        // a BB5 file's ids are its token's eight-byte entries, not the container's 16-bit reading of them
        let mut accepted = match &r.bb5 {
            Some(b) => b.asic_ids.clone(),
            None => r.container.as_ref().map(|c| c.asic_ids.clone()).unwrap_or_default(),
        };
        accepted.sort();
        accepted.dedup();
        if !accepted.is_empty() {
            push_unique(&mut b.asic_lists, accepted);
        }
        if r.identity.is_none()
            && r.kind == ImageKind::Core
            && r.platform == Platform::Wd2
            && let Some(((version, date), _)) = stated
                .get(r.key.as_str())
                .and_then(|m| m.iter().max_by_key(|(k, n)| (**n, version_key(&k.0))))
        {
            b.version.clone_from(version);
            b.date.clone_from(date);
            b.version_from_variants = true;
            for d in served.get(r.key.as_str()).map(Vec::as_slice).unwrap_or_default() {
                push_unique(&mut b.designators, d.clone());
            }
        }
        if let Some(i) = &r.identity {
            if !i.product.is_empty() {
                push_unique(&mut b.identity_fields, i.product.clone());
            }
            for d in &i.designators {
                push_unique(&mut b.designators, d.clone());
            }
            for m in i.models.iter().filter(|[m, _]| is_model(m)) {
                push_unique(&mut b.models, m.clone());
            }
        }
    }
    // a BB5 core without a version file of its own: the version its packages' manifests state, when every package
    // that carries it states one version and the same; and how far each build's packages were read
    let mut stated_by_package: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut read_depth: BTreeMap<&str, Depth> = BTreeMap::new();
    for p in &lib.packages {
        let one: Option<&str> = match (&p.care, &p.manifest) {
            (Some(c), _) if c.sw_versions.len() == 1 => c.sw_versions.first().map(String::as_str),
            (None, Some(m)) if m.versions.len() == 1 => m.versions.first().map(String::as_str),
            _ => None,
        };
        for i in &p.images {
            let Some(k) = build_of_image.get(i.key.as_str()) else {
                continue;
            };
            let d = read_depth.entry(k.as_str()).or_insert(p.depth);
            *d = (*d).max(p.depth);
            // a package that states no single version leaves the build without one
            stated_by_package
                .entry(k.as_str())
                .or_default()
                .insert(one.unwrap_or(""));
        }
    }
    for b in by_key.values_mut() {
        b.depth = read_depth.get(b.key.as_str()).copied();
        if b.platform == Platform::Bb5
            && b.version.is_empty()
            && let Some(set) = stated_by_package.get(b.key.as_str())
            && let (Some(v), 1) = (set.iter().next(), set.len())
            && !v.is_empty()
        {
            b.version = (*v).to_owned();
            b.version_from_package = true;
        }
    }
    let builds: Vec<Build> = by_key.into_values().collect();
    let build_index: BTreeMap<&str, usize> = builds.iter().enumerate().map(|(i, b)| (b.key.as_str(), i)).collect();
    let programs: Vec<ProgramRef> = builds
        .iter()
        .flat_map(|b| b.programs.iter().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let silicon: Vec<SiliconSet> = builds
        .iter()
        .filter_map(|b| b.silicon.clone())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    // which builds and packages each designator has
    let mut product_builds: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    let mut product_packages: BTreeMap<String, Vec<&PackageRecord>> = BTreeMap::new();
    let mut shelf_packages: BTreeMap<String, BTreeMap<String, u32>> = BTreeMap::new();
    let mut shelf_records: BTreeMap<String, Vec<&PackageRecord>> = BTreeMap::new();
    let mut named_packages: BTreeMap<String, u32> = BTreeMap::new();
    let mut unattributed: BTreeMap<String, u32> = BTreeMap::new();
    // the files that were walked, by name and size: a listed package of the same name and size is the same file
    let walked: BTreeSet<(String, u64)> = lib
        .packages
        .iter()
        .filter(|p| p.depth != Depth::Listed)
        .map(|p| (file_name(p).to_ascii_lowercase(), p.locator.size))
        .collect();
    for (i, b) in builds.iter().enumerate() {
        for d in &b.designators {
            product_builds.entry(d.clone()).or_default().insert(i);
        }
    }
    let mut attributions: Vec<PackageAttribution> = Vec::with_capacity(lib.packages.len());
    for p in &lib.packages {
        let mut carried: Vec<usize> = Vec::new();
        for i in p
            .images
            .iter()
            .filter_map(|im| build_of_image.get(im.key.as_str()))
            .filter_map(|k| build_index.get(k.as_str()).copied())
        {
            push_unique(&mut carried, i);
        }
        let mut basis = "manifest";
        let mut types: Vec<String> = p.manifest.as_ref().map(|m| m.product_types.clone()).unwrap_or_default();
        if types.is_empty() {
            basis = "care";
            types = p.care.as_ref().map(|c| c.product_types.clone()).unwrap_or_default();
        }
        if types.is_empty() {
            basis = "images";
            for i in &carried {
                for d in builds.get(*i).map(|b| b.designators.as_slice()).unwrap_or_default() {
                    push_unique(&mut types, d.clone());
                }
            }
        }
        if types.is_empty() {
            // no software: what its other images' identities name (a variant's `sw.txt`)
            basis = "identities";
            for im in &p.images {
                let named = lib.images.get(&im.key).and_then(|r| r.identity.as_ref());
                for d in named.map(|i| i.designators.as_slice()).unwrap_or_default() {
                    push_unique(&mut types, d.clone());
                }
            }
        }
        if types.is_empty()
            && let Some(n) = &p.named
        {
            // a package that was not opened: the designators its own name spells
            basis = "name";
            types.clone_from(&n.designators);
        }
        // no designator of its own: its shelf's; and where no shelf names a type either, the product types of the model
        // its name carries (a designator before a model)
        let shelf = if types.is_empty() {
            shelf_designators(p)
        } else {
            Vec::new()
        };
        if types.is_empty()
            && shelf.is_empty()
            && let Some(n) = &p.named
        {
            basis = "model";
            for m in &n.models {
                for d in types_of_model(m) {
                    push_unique(&mut types, d);
                }
            }
        }
        if types.is_empty() {
            if shelf.is_empty() {
                let n = unattributed.entry(p.outcome.name().to_owned()).or_insert(0);
                *n = n.saturating_add(1);
            }
            for d in &shelf {
                let n = shelf_packages
                    .entry(d.clone())
                    .or_default()
                    .entry(p.outcome.name().to_owned())
                    .or_insert(0);
                *n = n.saturating_add(1);
                shelf_records.entry(d.clone()).or_default().push(p);
                // a build such a package carries names nothing either (an image left encrypted): it is the
                // shelf's product's, or nobody's
                product_builds
                    .entry(d.clone())
                    .or_default()
                    .extend(carried.iter().copied());
            }
            attributions.push(PackageAttribution {
                basis: if shelf.is_empty() { "" } else { "shelf" },
                types: shelf,
                builds: carried,
            });
            continue;
        }
        for t in &types {
            product_builds
                .entry(t.clone())
                .or_default()
                .extend(carried.iter().copied());
            product_packages.entry(t.clone()).or_default().push(p);
            if matches!(basis, "name" | "model") {
                let n = named_packages.entry(t.clone()).or_insert(0u32);
                *n = n.saturating_add(1);
            }
        }
        attributions.push(PackageAttribution {
            types,
            basis,
            builds: carried,
        });
    }

    let mut designators: BTreeSet<String> = product_builds.keys().cloned().collect();
    designators.extend(product_packages.keys().cloned());
    designators.extend(shelf_packages.keys().cloned());
    let gathered = Gathered {
        lib,
        builds: &builds,
        programs: &programs,
        silicon: &silicon,
        product_builds: &product_builds,
        product_packages: &product_packages,
        shelf_packages: &shelf_packages,
        shelf_records: &shelf_records,
        named_packages: &named_packages,
        walked: &walked,
    };
    let products: Vec<ProductRow> = designators.iter().map(|d| product_row(d, &gathered)).collect();
    Rollup {
        packages: attributions,
        builds,
        programs,
        silicon,
        products,
        unattributed,
    }
}
