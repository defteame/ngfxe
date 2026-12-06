// SPDX-License-Identifier: MPL-2.0

//! The export for the catalog ([`products_tsv`]): one tab-separated row per product type, every cell
//! with its evidence tag; a cell, a span.

use super::*;

fn cell(value: &str, tag: &str) -> String {
    if value.is_empty() {
        "[U]".to_owned()
    } else {
        format!("{value} [{tag}]")
    }
}

fn span(r: Option<(u32, u32)>) -> String {
    match r {
        Some((lo, hi)) if lo == hi => lo.to_string(),
        Some((lo, hi)) => format!("{lo}-{hi}"),
        None => String::new(),
    }
}

/// The rows of `r` as the export for the catalog: tab-separated, a header line, one row per product type, every
/// cell with its evidence tag (`[C:fw]` read from firmware, `[D]` derived from what was read, `[U]` not read).
/// Digests are cut to 16 hexadecimal digits; the full ones are in the records and in `ngfxe_fw_kb::census`.
#[must_use]
pub fn products_tsv(r: &Rollup) -> String {
    let mut out = TSV_COLUMNS.join("\t");
    out.push('\n');
    let short = |d: &str| d.get(..16).unwrap_or(d).to_owned();
    for p in &r.products {
        let builds: Vec<&Build> = p.builds.iter().filter_map(|i| r.builds.get(*i)).collect();
        let sets: Vec<&SiliconSet> = p.silicon.iter().filter_map(|i| r.silicon.get(*i)).collect();
        let union = |f: &dyn Fn(&SiliconSet) -> Vec<String>| {
            let mut v: Vec<String> = Vec::new();
            for s in &sets {
                // a set without the value (a BB5 file whose cellular software was not probed) adds nothing
                for x in f(s).into_iter().filter(|x| !x.is_empty()) {
                    push_unique(&mut v, x);
                }
            }
            v.join(" ")
        };
        let first_last = |f: &dyn Fn(&Build) -> &str| {
            let named: Vec<&str> = builds.iter().map(|b| f(b)).filter(|s| !s.is_empty()).collect();
            match (named.first(), named.last()) {
                (Some(a), Some(z)) if a == z => (*a).to_owned(),
                (Some(a), Some(z)) => format!("{a}..{z}"),
                _ => String::new(),
            }
        };
        let block_counts = {
            let mut v: Vec<String> = sets
                .iter()
                .map(|s| s.blocks.len().to_string())
                .filter(|n| n != "0")
                .collect();
            v.dedup();
            v.join(" ")
        };
        let block_tables = {
            let mut v: Vec<String> = Vec::new();
            for s in &sets {
                if let Some(d) = s.blocks_digest() {
                    push_unique(&mut v, short(&d));
                }
            }
            v.join(" ")
        };
        let programs = |f: &dyn Fn(&str, &[&ProgramRef]) -> String| {
            p.programs
                .iter()
                .map(|(slot, idx)| {
                    let list: Vec<&ProgramRef> = idx.iter().filter_map(|i| r.programs.get(*i)).collect();
                    f(slot, &list)
                })
                .collect::<Vec<_>>()
                .join(" ")
        };
        // a TIKU or WD2 program's end is derived (`probe::dsp`): its length and its identity are too
        let program_tag = if p.platforms.iter().any(|x| x == "tiku" || x == "wd2" || x == "dct3") {
            "D"
        } else {
            "C:fw"
        };
        // a WD2 core without a version file takes its packages' variants': read from firmware, joined by a vote; a
        // BB5 core without one takes its packages' manifests'
        let version_tag = if builds.iter().any(|b| b.version_from_variants || b.version_from_package) {
            "D"
        } else {
            "C:fw"
        };
        let mut cells = vec![
            p.designator.clone(),
            cell(&p.models.join("; "), "C:fw"),
            cell(&p.platforms.join(" "), "C:fw"),
            cell(&counts(&p.packages), "C:fw"),
            cell(&counts(&p.shelf_packages), "D"),
            cell(&counts(&p.image_kinds), "C:fw"),
            cell(
                &if builds.is_empty() {
                    String::new()
                } else {
                    builds.len().to_string()
                },
                "C:fw",
            ),
            cell(&p.versions.join(" "), version_tag),
            cell(&first_last(&|b| b.version.as_str()), version_tag),
            cell(&first_last(&|b| b.date.as_str()), version_tag),
            cell(&counts(&p.decrypt), "C:fw"),
            cell(&union(&|s| s.asic_ids.clone()), "C:fw"),
            cell(
                &{
                    let mut lists: Vec<String> = Vec::new();
                    for b in &builds {
                        for l in &b.asic_lists {
                            push_unique(&mut lists, l.join(" "));
                        }
                    }
                    lists.join(" | ")
                },
                "C:fw",
            ),
            cell(
                &{
                    let mut fields: Vec<String> = Vec::new();
                    for b in &builds {
                        for f in &b.identity_fields {
                            push_unique(&mut fields, f.clone());
                        }
                    }
                    fields.join(" | ")
                },
                "C:fw",
            ),
            cell(&union(&|s| vec![s.core.clone()]), "D"),
            cell(&union(&|s| vec![s.arch.clone()]), "D"),
            cell(
                &union(&|s| s.control_values.iter().map(|v| format!("{v:#010X}")).collect()),
                "C:fw",
            ),
            cell(&block_counts, "C:fw"),
            cell(&block_tables, "C:fw"),
            cell(
                &union(&|s| s.ram_marks.iter().map(|a| format!("{a:08X}")).collect()),
                "C:fw",
            ),
            cell(
                &union(&|s| s.ram.iter().map(|b| format!("{}MiB", b >> 20)).collect()),
                "C:fw",
            ),
            cell(
                &union(&|s| s.flash.iter().map(|[m, d]| format!("{m:04X}:{d:04X}")).collect()),
                "C:fw",
            ),
            cell(
                &union(&|s| s.pll.map(|[m, d]| format!("x{m}/{d}")).into_iter().collect()),
                "C:fw",
            ),
            cell(&p.dsp_interfaces.join(" "), "C:fw"),
            cell(&programs(&|slot, list| format!("{slot}:{}", list.len())), program_tag),
            cell(
                &programs(&|slot, list| {
                    let lo = list.iter().map(|x| x.len).min().unwrap_or(0);
                    let hi = list.iter().map(|x| x.len).max().unwrap_or(0);
                    if lo == hi {
                        format!("{slot}:{lo}")
                    } else {
                        format!("{slot}:{lo}-{hi}")
                    }
                }),
                program_tag,
            ),
            cell(
                &programs(&|slot, list| {
                    format!(
                        "{slot}:{}",
                        list.iter().map(|x| short(&x.code_id)).collect::<Vec<_>>().join(",")
                    )
                }),
                program_tag,
            ),
            cell(&p.dsp_heads.join(" "), "C:fw"),
            cell(&span(p.selftest_counts), "C:fw"),
            cell(&p.selftests.join(" "), "C:fw"),
            cell(&span(p.task_counts), "C:fw"),
            cell(&span(p.driver_counts), "C:fw"),
            cell(
                &p.parts
                    .iter()
                    .map(|(k, v)| format!("{k}:{}", v.join(",")))
                    .collect::<Vec<_>>()
                    .join(" "),
                "C:fw",
            ),
            cell(&p.makers.join(" "), "C:fw"),
            cell(&p.midp.join(" "), "C:fw"),
            cell(&p.cldc.join(" "), "C:fw"),
            cell(&p.ua.join(" "), "C:fw"),
            cell(&p.core_blocks.join(" "), "C:fw"),
            cell(&p.rom_drivers.join(" "), "C:fw"),
            cell(
                &if p.product_codes == 0 {
                    String::new()
                } else {
                    p.product_codes.to_string()
                },
                "C:fw",
            ),
            cell(&p.adsp_files.join(" "), "C:fw"),
            format!(
                "packages {}; builds {}",
                p.package_keys.iter().map(|k| short(k)).collect::<Vec<_>>().join(","),
                builds.iter().map(|b| short(&b.key)).collect::<Vec<_>>().join(",")
            ),
        ];
        let count = |n: u32| if n == 0 { String::new() } else { n.to_string() };
        cells.extend([
            cell(
                &p.generations.join(" "),
                if p.generation_derived { "D" } else { "C:fw" },
            ),
            cell(p.depth.map_or("", Depth::name), "C:run"),
            cell(&count(p.listed), "C:run"),
            cell(&count(p.listed_scanned), "C:run"),
            cell(&p.sampled.join(" | "), "C:run"),
            cell(&p.listed_versions.join(" "), "D"),
            cell(&p.listed_groups.join(" "), "D"),
        ]);
        cells.extend(p.cells.cells().iter().map(|(value, tag)| cell(value, tag)));
        cells.push(cell(&count(p.by_name), "D"));
        cells.push(cell(&p.shelves.join(" | "), "D"));
        out.push_str(&cells.join("\t"));
        out.push('\n');
    }
    out
}
