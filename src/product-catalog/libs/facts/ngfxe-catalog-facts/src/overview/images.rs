// SPDX-License-Identifier: MPL-2.0

//! What the images say: the distinct builds, their decryption and DSP programs by family, the accepted
//! ASIC ids, and the flash parts the builds' drivers know.

use super::*;

/// What the images say: the accepted ASIC ids, the decryption outcomes, the DSP programs, the flash parts.
pub(super) fn firmware(products: &[Product], inv: &Inventory) -> String {
    let mut out = String::new();
    // a build is listed under every product type it serves: count each plaintext once
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut outcome: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    let mut programs: BTreeMap<(&str, &str), BTreeSet<&str>> = BTreeMap::new();
    let mut per_family: BTreeMap<&str, usize> = BTreeMap::new();
    for p in products {
        for b in p.build_list() {
            if !seen.insert(b.text("build")) {
                continue;
            }
            *outcome.entry((p.family(), b.text("decrypt"))).or_default() += 1;
            *per_family.entry(p.family()).or_default() += 1;
            for d in b.get("dsp_programs").map(Value::items).unwrap_or_default() {
                programs
                    .entry((p.family(), d.text("slot")))
                    .or_default()
                    .insert(d.text("code_id"));
            }
        }
    }
    out.push_str("\n### Builds and DSP programs\n\n");
    out.push_str(
        "| Family | Distinct builds | Decryption | DSP programs, distinct by `CodeId` |\n|---|---:|---|---|\n",
    );
    for f in inv.families() {
        let id = f.text("id");
        let Some(n) = per_family.get(id) else { continue };
        let dec: Vec<String> = outcome
            .iter()
            .filter(|((fam, _), _)| *fam == id)
            .map(|((_, o), n)| format!("{o} {n}"))
            .collect();
        let prog: Vec<String> = programs
            .iter()
            .filter(|((fam, _), _)| *fam == id)
            .map(|((_, slot), set)| format!("{} {}", code(slot), set.len()))
            .collect();
        let _ = writeln!(
            out,
            "| {} | {n} | {} | {} |",
            md(f.text("name")),
            dec.join(", "),
            prog.join(", ")
        );
    }
    let _ = writeln!(
        out,
        "| **all** | {} | | {} |",
        seen.len(),
        programs.values().map(BTreeSet::len).sum::<usize>()
    );
    // the accepted ASIC ids, with the dies the documents name for the types that accept each
    let mut ids: BTreeMap<&str, Vec<&Product>> = BTreeMap::new();
    for p in products {
        let mut mine: BTreeSet<&str> = BTreeSet::new();
        for b in p.build_list() {
            mine.extend(b.texts("asic_ids"));
        }
        for id in mine {
            ids.entry(id).or_default().push(p);
        }
    }
    out.push_str("\n### Accepted ASIC ids\n\n");
    out.push_str(
        "| ASIC id | Product types | Families | Main ASICs and application processors the documents name for those product types |\n|---|---:|---|---|\n",
    );
    for (id, of) in &ids {
        let fams: BTreeSet<&str> = of.iter().map(|p| p.family()).collect();
        let mut dies: BTreeMap<&str, usize> = BTreeMap::new();
        for p in of {
            for h in p.hardware() {
                if h.text("basis") != "firmware"
                    && let Some(item) = inv.item(h.text("item"))
                    && item.text("kind") == "soc"
                {
                    *dies.entry(item.text("name")).or_default() += 1;
                }
            }
        }
        let mut dies: Vec<(&str, usize)> = dies.into_iter().collect();
        dies.sort_by_key(|(name, n)| (usize::MAX - n, *name));
        let dies: Vec<String> = dies.iter().map(|(name, n)| format!("{} {n}", md(name))).collect();
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} |",
            code(id),
            of.len(),
            fams.into_iter().collect::<Vec<_>>().join(", "),
            if dies.is_empty() {
                "none named".to_owned()
            } else {
                dies.join(", ")
            }
        );
    }
    // the flash parts the drivers know, by JEDEC manufacturer
    let mut makers: BTreeMap<&str, Maker> = BTreeMap::new();
    for p in products {
        for id in p.builds.texts("flash_ids") {
            let (maker, device) = id.split_once(':').unwrap_or((id, ""));
            let e = makers.entry(maker).or_default();
            e.devices.insert(device);
            e.types.insert(p.designator());
            e.families.insert(p.family());
        }
    }
    out.push_str("\n### Flash parts the builds' drivers know\n\n");
    out.push_str("| JEDEC manufacturer id | Device ids | Product types | Families |\n|---|---:|---:|---|\n");
    for (
        maker,
        Maker {
            devices,
            types,
            families: fams,
        },
    ) in &makers
    {
        let _ = writeln!(
            out,
            "| {} | {} | {} | {} |",
            code(maker),
            devices.len(),
            types.len(),
            fams.iter().copied().collect::<Vec<_>>().join(", ")
        );
    }
    out.push('\n');
    out
}
