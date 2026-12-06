// SPDX-License-Identifier: MPL-2.0

//! The row of one product type, gathered from the roll-up's builds, programs, silicon sets and packages
//! (`product_row`), with the ranges it widens.

use super::*;

fn widen(range: &mut Option<(u32, u32)>, n: usize) {
    let n = u32::try_from(n).unwrap_or(u32::MAX);
    *range = Some(range.map_or((n, n), |(lo, hi)| (lo.min(n), hi.max(n))));
}

/// The row of the product type `d`.
pub(super) fn product_row(d: &str, g: &Gathered<'_>) -> ProductRow {
    let mut row = ProductRow {
        designator: d.to_owned(),
        shelf_packages: g.shelf_packages.get(d).cloned().unwrap_or_default(),
        ..ProductRow::default()
    };
    let mut seen_images: BTreeSet<&str> = BTreeSet::new();
    for p in g.product_packages.get(d).map(Vec::as_slice).unwrap_or_default() {
        let n = row.packages.entry(p.outcome.name().to_owned()).or_insert(0);
        *n = n.saturating_add(1);
        row.package_keys.push(p.key.clone());
        for im in &p.images {
            if seen_images.insert(im.key.as_str()) {
                let n = row.image_kinds.entry(im.kind.name().to_owned()).or_insert(0);
                *n = n.saturating_add(1);
            }
        }
        if let Some(m) = &p.manifest {
            row.product_codes = row.product_codes.max(m.product_codes);
            for a in &m.adsp_files {
                push_unique(&mut row.adsp_files, a.clone());
            }
        }
    }
    row.package_keys.retain(|k| !k.is_empty());
    row.package_keys.sort();
    row.package_keys.dedup();
    // depth, the listed packages, and what the packages themselves add to the cells
    let attributed = g.product_packages.get(d).map(Vec::as_slice).unwrap_or_default();
    let on_shelf = g.shelf_records.get(d).map(Vec::as_slice).unwrap_or_default();
    let mut generations: BTreeSet<&'static str> = BTreeSet::new();
    let mut forms: BTreeSet<&'static str> = BTreeSet::new();
    for p in attributed.iter().chain(on_shelf) {
        let shelf = if p.locator.member.is_empty() {
            p.locator.archive.rsplit_once(['/', '\\']).map_or("", |(dir, _)| dir)
        } else {
            p.locator.archive.as_str()
        };
        let shelf = shelf.rsplit(['/', '\\']).next().unwrap_or(shelf);
        if !shelf.is_empty() {
            push_unique(&mut row.shelves, shelf.trim_end_matches(".zip").to_owned());
        }
        row.depth = row.depth.max(Some(p.depth));
        row.cells.add_package(p);
        match p.depth {
            Depth::Listed => {
                row.listed = row.listed.saturating_add(1);
                if g.walked.contains(&(file_name(p).to_ascii_lowercase(), p.locator.size)) {
                    row.listed_scanned = row.listed_scanned.saturating_add(1);
                }
                if let Some(n) = &p.named {
                    for v in &n.versions {
                        push_unique(&mut row.listed_versions, v.clone());
                    }
                    for g in &n.groups {
                        push_unique(&mut row.listed_groups, g.clone());
                    }
                }
            }
            Depth::Sampled => push_unique(&mut row.sampled, file_name(p).to_owned()),
            Depth::Full => {}
        }
        if p.form.as_deref() == Some("diego-nfp") {
            forms.insert("dct4");
        }
        for im in &p.images {
            if let Some(r) = g.lib.images.get(&im.key) {
                row.cells.add_image(r);
                let g = r.platform.generation();
                if !g.is_empty() {
                    generations.insert(g);
                }
            }
        }
    }
    row.by_name = g.named_packages.get(d).copied().unwrap_or(0);
    row.shelves.sort();
    row.listed_versions.sort_by_key(|v| version_key(v));
    row.listed_groups.sort();
    row.sampled.sort();
    let mut idx: Vec<usize> = g
        .product_builds
        .get(d)
        .map(|s| s.iter().copied().collect())
        .unwrap_or_default();
    idx.sort_by_key(|i| {
        let b = g.builds.get(*i);
        (
            b.map(|b| date_key(&b.date)),
            b.map(|b| version_key(&b.version)),
            b.map(|b| b.key.clone()),
        )
    });
    let mut build_generations: BTreeSet<&'static str> = BTreeSet::new();
    for i in &idx {
        let Some(b) = g.builds.get(*i) else { continue };
        row.depth = row.depth.max(b.depth);
        if !b.platform.generation().is_empty() {
            build_generations.insert(b.platform.generation());
        }
        for key in &b.images {
            if let Some(r) = g.lib.images.get(key) {
                row.cells.add_image(r);
            }
        }
        push_unique(&mut row.platforms, b.platform.name().to_owned());
        if !b.version.is_empty() {
            push_unique(&mut row.versions, b.version.clone());
        }
        let outcome = b.decrypt.map_or("plain", Plain::name);
        let n = row.decrypt.entry(outcome.to_owned()).or_insert(0);
        *n = n.saturating_add(1);
        if let Some(s) = &b.silicon
            && let Ok(k) = g.silicon.binary_search(s)
        {
            push_unique(&mut row.silicon, k);
        }
        for p in &b.programs {
            if let Ok(k) = g.programs.binary_search(p) {
                push_unique(row.programs.entry(p.slot.name().to_owned()).or_default(), k);
            }
        }
        for key in &b.images {
            let Some(r) = g.lib.images.get(key) else { continue };
            if let Some(dsp) = &r.dsp {
                for x in &dsp.interfaces {
                    push_unique(&mut row.dsp_interfaces, x.clone());
                }
                for p in &dsp.programs {
                    if let Some(v) = &p.vec {
                        push_unique(
                            &mut row.dsp_heads,
                            format!("{}:{:04X}/{:02X}/{}", p.slot.name(), v.count, v.first, v.filler),
                        );
                    }
                }
            }
            if let Some(n) = &r.names {
                for t in &n.selftests {
                    push_unique(&mut row.selftests, t.clone());
                }
                if !n.selftests.is_empty() {
                    widen(&mut row.selftest_counts, n.selftests.len());
                }
                if !n.tasks.is_empty() {
                    widen(&mut row.task_counts, n.tasks.len());
                }
                if !n.hw.is_empty() {
                    widen(&mut row.driver_counts, n.hw.len());
                }
                for (kind, names) in &n.parts {
                    let list = row.parts.entry(kind.clone()).or_default();
                    for x in names {
                        push_unique(list, x.clone());
                    }
                }
                for m in &n.makers {
                    push_unique(&mut row.makers, m.clone());
                }
                for x in &n.rom_drivers {
                    push_unique(&mut row.rom_drivers, x.clone());
                }
            }
            if let Some(s) = &r.software {
                for x in &s.midp {
                    push_unique(&mut row.midp, x.clone());
                }
                for x in &s.cldc {
                    push_unique(&mut row.cldc, x.clone());
                }
                for x in &s.ua {
                    push_unique(&mut row.ua, x.clone());
                }
                if let Some(c) = &s.core_block {
                    push_unique(&mut row.core_blocks, c.version.clone());
                }
            }
            // a shared build spells each product's model beside that product's designator
            if let Some(id) = &r.identity {
                for [model, designator] in &id.models {
                    if designator == d && is_model(model) {
                        push_unique(&mut row.models, model.clone());
                    }
                }
            }
        }
    }
    row.builds = idx;
    // the generation: its builds' platforms'; where it has none, its other images'; where no image was read,
    // its packages' own form's
    let (chosen, derived) = if !build_generations.is_empty() {
        (build_generations, false)
    } else if !generations.is_empty() {
        (generations, false)
    } else {
        (forms, true)
    };
    row.generation_derived = derived && !chosen.is_empty();
    row.generations = chosen.into_iter().map(str::to_owned).collect();
    row.cells.finish();
    for list in [
        &mut row.selftests,
        &mut row.makers,
        &mut row.midp,
        &mut row.cldc,
        &mut row.ua,
        &mut row.rom_drivers,
        &mut row.dsp_interfaces,
        &mut row.dsp_heads,
        &mut row.models,
    ] {
        list.sort();
    }
    for list in row.parts.values_mut() {
        list.sort();
    }
    row
}
