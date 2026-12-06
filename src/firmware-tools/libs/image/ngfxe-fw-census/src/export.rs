// SPDX-License-Identifier: MPL-2.0

//! The census's exports for the product catalog (`src/product-catalog/data/`): beside the per-product table
//! ([`crate::rollup::products_tsv`]), a record per build of each product type, a row per package and a row per image of
//! a package. They are what the catalog's `builds.yaml` files and the `firmware` cells of its `facts.yaml` files are
//! written from; like the records they hold digests, sizes, addresses, ids and short identifiers, and no firmware.
//!
//! | Export | One | Holds |
//! |---|---|---|
//! | [`builds_jsonl`] | JSON line per (product type, build) | version and date as spelled and where they were read; the designator fields as spelled, the designators and models named; the containers that carry the build (role, name, size, SHA-256, decryption outcome, accepted ASIC ids); the silicon evidence in full (core class, control values, the block table's addresses, RAM, MMU rows, boot maps, flash parts); the DSP programs (slot, size, `CodeId`, how the end was found); the names (self-tests, tasks, drivers, parts); the packages that carry it, each with its other images by role, its auxiliary DSP images and its variants |
//! | [`packages_tsv`] | row per package file | where it lies, its digest, how it opened, what it holds by role and by image platform, the product types its manifest names and those it is attributed to (and on what basis), the builds it carries, its locked members by name and size |
//! | [`images_tsv`] | row per image of a package | the package, the image's digest, role, platform, name, size, decryption outcome, build and version |
//!
//! Evidence: a value is `[C:fw]` (read in an image or its container) except a build's core class and architecture level
//! (`[D]`); a TIKU or WD2 DSP program's size and `CodeId` (`[D]`: the end is found by rule); a version taken from a
//! package's variants (`[D]`, `version_source` says `variants`); a package attributed by its shelf (`[D]`, `basis` says
//! `shelf`). The build records carry these as `evidence`.
//!
//! Every build record says its `generation` (`dct4`, `bb5`, `dct3`: the folder of the catalog a product of that image
//! platform is filed under) and its `image_platform` (the tools' id), and carries a BB5 file's inventory (`bb5`) or a
//! DCT-3 flash file's layout (`dct3`) as its image record holds it. A package row says its `root`, its `depth` (`full`,
//! `sampled`, `listed`) and, for a package that was listed and not opened, what its own name spells (`named_…`, `[D]`).
//! New columns are appended, so the others keep their places.
//!
//! The decryption words are the catalog's: `plain` (the container holds the image in the clear), `supported`
//! (decrypted, a stored checksum closes), `partial` (decrypted, nothing stored to hold it to), `refused` (not
//! decrypted), and `not-attempted` for an image the census does not decrypt (everything but an MCU image or a core).

use std::collections::BTreeMap;
use std::fmt::Write as _;

use ngfxe_fw_kb::census::Plain;
use serde_json::{Value, json};

use crate::probe::{arch, cp15};
use crate::record::{Depth, ImageKind, ImageRecord, PackageRecord, Platform};
use crate::rollup::{Build, Library, Rollup, counts};

/// The schema of a build record.
pub const BUILD_SCHEMA: &str = "ngfxe.fw.census.build/1";

/// The catalog's word for a decryption outcome.
fn decrypt_word(r: &ImageRecord) -> &'static str {
    match r.decrypt.as_ref().map(|d| d.outcome) {
        Some(Plain::Supported) => "supported",
        Some(Plain::Partial) => "partial",
        Some(Plain::Plaintext) => "plain",
        Some(Plain::Failed) => "refused",
        None => "not-attempted",
    }
}

fn hex32(v: u32) -> String {
    format!("0x{v:08X}")
}

/// The shelf and the file of a package: the archive (or folder) it lies in, and its own name.
fn place(p: &PackageRecord) -> (String, String) {
    if p.locator.member.is_empty() {
        match p.locator.archive.rsplit_once(['/', '\\']) {
            Some((dir, file)) => (dir.to_owned(), file.to_owned()),
            None => (String::new(), p.locator.archive.clone()),
        }
    } else {
        (p.locator.archive.clone(), p.locator.member.clone())
    }
}

/// The images of a package by kind: `mcu:1 ppm:112`.
fn kinds(p: &PackageRecord) -> BTreeMap<String, u32> {
    let mut m = BTreeMap::new();
    for i in &p.images {
        let n = m.entry(i.kind.name().to_owned()).or_insert(0u32);
        *n = n.saturating_add(1);
    }
    m
}

/// The silicon evidence of a software image, in full.
fn silicon(r: &ImageRecord, b: &Build) -> Value {
    let Some(s) = &r.silicon else {
        return Value::Null;
    };
    let set = b.silicon.as_ref();
    // a BB5 build's class is the set's (`cp15::core_class_bb5`); the others' as the first census wrote them
    let core = if r.platform == Platform::Bb5 {
        set.map(|x| x.core.as_str())
    } else {
        s.cp15.as_ref().map(|c| cp15::core_class(c).name())
    };
    json!({
        "core": core,
        "tcm": (r.platform == Platform::Bb5).then(|| s.cp15.as_ref().is_some_and(cp15::uses_tcm)),
        "c15_remap": (r.platform == Platform::Bb5).then(|| s.cp15.as_ref().is_some_and(cp15::uses_remap)),
        "level": s.arch.as_ref().map(|a| arch::level(a).name()),
        "cp15_sites": s.cp15.as_ref().map(|c| c.sites),
        "cp15_operations": s.cp15.as_ref().map(|c| c.ops.len()),
        "control_values": s.cp15.as_ref().map(|c| c.control_values.iter().map(|v| hex32(*v)).collect::<Vec<_>>()),
        "midr_part_tests": s.cp15.as_ref().map(|c| c.midr_part_tests),
        "midr_parts": s.cp15.as_ref().map(|c| c.midr_parts.iter().map(|v| format!("0x{v:03X}")).collect::<Vec<_>>()),
        "block_table": set.filter(|x| !x.blocks.is_empty()).map(|x| json!({
            "rows": x.blocks.len(),
            "sha256": x.blocks_digest(),
            "addresses": x.blocks.iter().map(|a| hex32(*a)).collect::<Vec<_>>(),
        })),
        "ram_marks": set.map(|x| x.ram_marks.iter().map(|a| hex32(*a)).collect::<Vec<_>>()),
        "ram_mib": set.map(|x| x.ram.iter().map(|v| v >> 20).collect::<Vec<_>>()),
        "mmu": s.mmu.iter().map(|m| json!([m.start_mb, m.end_mb, format!("0x{:03X}", m.desc)])).collect::<Vec<_>>(),
        "boot_maps": s.boot_maps.iter().map(|m| {
            m.rows.iter().map(|row| json!([hex32(row[0]), hex32(row[1]), hex32(row[2])])).collect::<Vec<_>>()
        }).collect::<Vec<_>>(),
        "flash_parts": s.flash.as_ref().map(|f| {
            f.ids.iter().map(|[m, d]| format!("{m:04X}:{d:04X}")).collect::<Vec<_>>()
        }),
        "dsp_pll": s.flash.as_ref().and_then(|f| f.pll),
        "mmio_buckets": s.mmio.len(),
        "header": s.header,
        "ape": set.map(|x| x.ape.as_slice()),
        "devices": set.map(|x| x.devices.as_slice()),
        "soc_names": set.map(|x| x.soc_names.as_slice()),
    })
}

/// One package as a build's record lists it.
fn package_of_build(lib: &Library, r: &Rollup, j: usize, p: &PackageRecord) -> Value {
    let (shelf, file) = place(p);
    let attribution = r.packages.get(j);
    let mut aux = Vec::new();
    let mut variants = Vec::new();
    for i in &p.images {
        match i.kind {
            ImageKind::AuxDsp => aux.push(json!({"name": i.name, "size": i.size, "sha256": i.key})),
            ImageKind::Variant => {
                let id = lib.images.get(&i.key).and_then(|x| x.identity.as_ref());
                variants.push(json!({
                    "name": i.name,
                    "size": i.size,
                    "sha256": i.key,
                    "version": id.map(|x| x.version.as_str()),
                    "date": id.map(|x| x.date.as_str()),
                    "designators": id.map(|x| x.designators.as_slice()),
                }));
            }
            _ => {}
        }
    }
    json!({
        "sha256": p.key,
        "shelf": shelf,
        "file": file,
        "size": p.locator.size,
        "outcome": p.outcome.name(),
        "product_types": attribution.map(|a| a.types.as_slice()),
        "basis": attribution.map(|a| a.basis),
        "manifest": p.manifest,
        "images": kinds(p),
        "aux_dsp": aux,
        "variants": variants,
        "root": p.locator.root,
        "depth": p.depth.name(),
        "care": p.care,
    })
}

/// The build records: one JSON line per (product type, build), the products by designator, a product's builds by date
/// then version.
#[must_use]
pub fn builds_jsonl(lib: &Library, r: &Rollup) -> String {
    let mut out = String::new();
    for p in &r.products {
        for i in &p.builds {
            let Some(b) = r.builds.get(*i) else {
                continue;
            };
            let records: Vec<&ImageRecord> = b.images.iter().filter_map(|k| lib.images.get(k)).collect();
            let Some(first) = records.first() else {
                continue;
            };
            let version_source = if b.version_from_variants {
                "variants"
            } else if b.version_from_package {
                "package"
            } else {
                first.identity.as_ref().map_or("", |x| x.source.as_str())
            };
            // a C54x run's bounds are a density's (DCT-3); a BB5 DSP partition's are its table of contents'
            let derived_dsp = matches!(b.platform, Platform::Tiku | Platform::Wd2 | Platform::Dct3);
            let images: Vec<Value> = records
                .iter()
                .map(|x| {
                    let c = x.container.as_ref();
                    json!({
                        "role": x.kind.name(),
                        "name": x.name,
                        "size": x.size,
                        "sha256": x.key,
                        "decrypt": decrypt_word(x),
                        "profile": x.decrypt.as_ref().map(|d| d.profile.as_str()),
                        "asic_ids": match &x.bb5 {
                            Some(b5) => Some(b5.asic_ids.as_slice()),
                            None => c.map(|c| c.asic_ids.as_slice()),
                        },
                        "c2": c.and_then(|c| c.c2.as_deref()),
                        "c3": c.map(|c| c.c3.as_slice()),
                    })
                })
                .collect();
            let programs: Vec<Value> = first
                .dsp
                .as_ref()
                .map(|d| {
                    d.programs
                        .iter()
                        .map(|x| {
                            json!({
                                "slot": x.slot.name(),
                                "size": x.len,
                                "code_id": x.code_id,
                                "at": hex32(x.at),
                                "rule": x.rule,
                                "head": x.vec.as_ref().map(|v| json!({
                                    "prefix": v.prefix,
                                    "count": format!("0x{:04X}", v.count),
                                    "first": format!("0x{:02X}", v.first),
                                    "handlers": v.targets,
                                })),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default();
            let packages: Vec<Value> = lib
                .packages
                .iter()
                .enumerate()
                .filter(|(j, _)| r.packages.get(*j).is_some_and(|a| a.builds.contains(i)))
                .map(|(j, pk)| package_of_build(lib, r, j, pk))
                .collect();
            let names = first.names.as_ref();
            let software = first.software.as_ref();
            let line = json!({
                "schema": BUILD_SCHEMA,
                "product_type": p.designator,
                "build": b.key,
                "kind": b.kind.name(),
                "platform": b.platform.name(),
                "version": b.version,
                "date": b.date,
                "version_source": version_source,
                "identity_fields": b.identity_fields,
                "designators": b.designators,
                "models": b.models,
                "decrypt": decrypt_word(first),
                "images": images,
                "asic_id_lists": b.asic_lists,
                "silicon": silicon(first, b),
                "dsp_programs": programs,
                "dsp_interfaces": first.dsp.as_ref().map(|d| d.interfaces.as_slice()),
                "selftests": names.map(|n| n.selftests.as_slice()),
                "tasks": names.map(|n| n.tasks.as_slice()),
                "drivers": names.map(|n| n.hw.as_slice()),
                "parts": names.map(|n| &n.parts),
                "makers": names.map(|n| n.makers.as_slice()),
                "rom_drivers": names.map(|n| n.rom_drivers.as_slice()),
                "midp": software.map(|s| s.midp.as_slice()),
                "cldc": software.map(|s| s.cldc.as_slice()),
                "symbian": software.and_then(|s| s.symbian.as_ref()).map(|s| json!({
                    "kind": s.kind, "files": s.files, "dirs": s.dirs,
                })),
                "core_block": software.and_then(|s| s.core_block.as_ref()).map(|c| json!({
                    "version": c.version, "date": c.date, "field": c.product,
                })),
                "packages": packages,
                "generation": b.platform.generation(),
                "image_platform": b.platform.image_platform().map(ngfxe_fw_core::ImagePlatform::id),
                "depth": b.depth.map_or("", Depth::name),
                "bb5": first.bb5,
                "dct3": first.dct3,
                "evidence": {
                    "version": if b.version_from_variants || b.version_from_package { "D" } else { "C:fw" },
                    "core": "D",
                    "level": "D",
                    "dsp_programs": if derived_dsp { "D" } else { "C:fw" },
                },
            });
            out.push_str(&line.to_string());
            out.push('\n');
        }
    }
    out
}

/// One cell of a tab-separated row: tabs and line ends become spaces.
fn cell(s: &str) -> String {
    s.replace(['\t', '\r', '\n'], " ")
}

/// The header of [`packages_tsv`].
pub const PACKAGE_COLUMNS: &[&str] = &[
    "shelf",
    "file",
    "sha256",
    "size",
    "format",
    "outcome",
    "error",
    "files",
    "images",
    "image_roles",
    "image_platforms",
    "manifest_types",
    "attributed_types",
    "basis",
    "builds",
    "software_images",
    "locked",
    "locked_members",
    "unopened",
    // Appended
    "root",
    "depth",
    "crc32",
    "form",
    "generations",
    "care_types",
    "care_versions",
    "care_groups",
    "named_designators",
    "named_versions",
    "named_package_version",
    "named_groups",
    "named_models",
];

/// The package table: a header line, then a row per package file in the records' order made stable (by shelf, then
/// file). `image_platforms` counts the package's images by image platform; `builds` lists the versions of the
/// builds it carries; `locked_members` names the members a key would open, each with its size.
#[must_use]
pub fn packages_tsv(lib: &Library, r: &Rollup) -> String {
    let mut rows: Vec<(String, String, String, String)> = Vec::new();
    for (j, p) in lib.packages.iter().enumerate() {
        let (shelf, file) = place(p);
        let attribution = r.packages.get(j);
        let mut platforms: BTreeMap<String, u32> = BTreeMap::new();
        let mut generations: BTreeMap<String, u32> = BTreeMap::new();
        let mut software: Vec<String> = Vec::new();
        for i in &p.images {
            if let Some(x) = lib.images.get(&i.key) {
                let n = platforms.entry(x.platform.name().to_owned()).or_insert(0);
                *n = n.saturating_add(1);
                if !x.platform.generation().is_empty() {
                    let n = generations.entry(x.platform.generation().to_owned()).or_insert(0);
                    *n = n.saturating_add(1);
                }
                if x.kind.is_software() {
                    software.push(format!("{}={}", i.name, decrypt_word(x)));
                }
            }
        }
        let versions: Vec<String> = attribution
            .map(|a| {
                a.builds
                    .iter()
                    .filter_map(|i| r.builds.get(*i))
                    .map(|b| {
                        if b.version.is_empty() {
                            "?".to_owned()
                        } else {
                            b.version.clone()
                        }
                    })
                    .collect()
            })
            .unwrap_or_default();
        let locked: Vec<String> = p
            .locked_members
            .iter()
            .map(|m| format!("{}:{}", m.name, m.size))
            .collect();
        let unopened = match p.unopened.first() {
            Some(u) => format!("{} ({})", p.unopened.len(), u.why),
            None => String::new(),
        };
        let cells = [
            cell(&shelf),
            cell(&file),
            p.key.clone(),
            p.locator.size.to_string(),
            p.format.clone().unwrap_or_default(),
            p.outcome.name().to_owned(),
            cell(p.error.as_deref().unwrap_or_default()),
            p.files.to_string(),
            p.images.len().to_string(),
            counts(&kinds(p)),
            counts(&platforms),
            p.manifest
                .as_ref()
                .map(|m| m.product_types.join(" "))
                .unwrap_or_default(),
            attribution.map(|a| a.types.join(" ")).unwrap_or_default(),
            attribution.map_or("", |a| a.basis).to_owned(),
            versions.join(" "),
            cell(&software.join(" ")),
            p.locked.to_string(),
            cell(&locked.join("; ")),
            cell(&unopened),
            cell(&p.locator.root),
            p.depth.name().to_owned(),
            p.crc32.clone().unwrap_or_default(),
            p.form.clone().unwrap_or_default(),
            counts(&generations),
            p.care.as_ref().map(|c| c.product_types.join(" ")).unwrap_or_default(),
            cell(&p.care.as_ref().map(|c| c.sw_versions.join(" ")).unwrap_or_default()),
            cell(&p.care.as_ref().map(|c| c.groups.join(" ")).unwrap_or_default()),
            p.named.as_ref().map(|n| n.designators.join(" ")).unwrap_or_default(),
            cell(&p.named.as_ref().map(|n| n.versions.join(" ")).unwrap_or_default()),
            cell(&p.named.as_ref().map(|n| n.package_version.clone()).unwrap_or_default()),
            cell(&p.named.as_ref().map(|n| n.groups.join(" ")).unwrap_or_default()),
            cell(&p.named.as_ref().map(|n| n.models.join(" ")).unwrap_or_default()),
        ];
        rows.push((shelf, file, p.locator.root.clone(), cells.join("\t")));
    }
    rows.sort();
    let mut out = PACKAGE_COLUMNS.join("\t");
    out.push('\n');
    for (_, _, _, line) in rows {
        out.push_str(&line);
        out.push('\n');
    }
    out
}

/// The header of [`images_tsv`].
pub const IMAGE_COLUMNS: &[&str] = &[
    "package_sha256",
    "shelf",
    "file",
    "image_sha256",
    "role",
    "platform",
    "name",
    "size",
    "decrypt",
    "build",
    "version",
    "designators",
    // Appended
    "generation",
    "image_platform",
    "root",
    "depth",
];

/// The image table: a header line, then a row per image of each package (an image that several packages carry has a
/// row under each), by shelf, file, then the image's name. `build` is the plaintext's SHA-256 of a software image.
#[must_use]
pub fn images_tsv(lib: &Library, r: &Rollup) -> String {
    let build_of: BTreeMap<&str, &Build> = r
        .builds
        .iter()
        .flat_map(|b| b.images.iter().map(move |k| (k.as_str(), b)))
        .collect();
    let mut packages: Vec<(String, String, &PackageRecord)> = lib
        .packages
        .iter()
        .map(|p| {
            let (shelf, file) = place(p);
            (shelf, file, p)
        })
        .collect();
    packages.sort_by(|a, b| (&a.0, &a.1).cmp(&(&b.0, &b.1)));
    let mut out = IMAGE_COLUMNS.join("\t");
    out.push('\n');
    for (shelf, file, p) in packages {
        let mut images: Vec<_> = p.images.iter().collect();
        images.sort_by(|a, b| (&a.name, &a.key).cmp(&(&b.name, &b.key)));
        for i in images {
            let x = lib.images.get(&i.key);
            let b = build_of.get(i.key.as_str());
            let named = x
                .and_then(|x| x.identity.as_ref())
                .map(|id| id.designators.join(" "))
                .unwrap_or_default();
            let _ = writeln!(
                out,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                p.key,
                cell(&shelf),
                cell(&file),
                i.key,
                i.kind.name(),
                x.map_or("", |x| x.platform.name()),
                cell(&i.name),
                i.size,
                x.map_or("", decrypt_word),
                b.map_or("", |b| b.key.as_str()),
                b.map(|b| b.version.as_str())
                    .or_else(|| x.and_then(|x| x.identity.as_ref()).map(|id| id.version.as_str()))
                    .unwrap_or_default(),
                named,
                x.map_or("", |x| x.platform.generation()),
                x.and_then(|x| x.platform.image_platform())
                    .map_or("", ngfxe_fw_core::ImagePlatform::id),
                cell(&p.locator.root),
                p.depth.name(),
            );
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use ngfxe_fw_kb::census::{Plain, Slot};

    use super::{BUILD_SCHEMA, IMAGE_COLUMNS, PACKAGE_COLUMNS, builds_jsonl, images_tsv, packages_tsv};
    use crate::jsonl::to_line;
    use crate::record::{
        ContainerFacts, DecryptFacts, Dsp, DspProgram, Identity, ImageKind, ImageRecord, ImageRef, Locator,
        LockedMember, PackageManifest, PackageOutcome, PackageRecord, PlainFacts, Platform,
    };
    use crate::rollup::{Library, rollup};

    fn digest(c: char) -> String {
        std::iter::repeat_n(c, 64).collect()
    }

    fn package(key: char, archive: &str, member: &str, types: &[&str], images: &[&ImageRecord]) -> PackageRecord {
        let locator = Locator {
            archive: archive.to_owned(),
            member: member.to_owned(),
            size: 100,
            root: String::new(),
        };
        let mut p = PackageRecord::new(digest(key), locator, PackageOutcome::Ok);
        p.format = Some("installer.pe".to_owned());
        p.files = 3;
        p.manifest = (!types.is_empty()).then(|| PackageManifest {
            product_types: types.iter().map(|t| (*t).to_owned()).collect(),
            ..PackageManifest::default()
        });
        p.images = images
            .iter()
            .map(|i| ImageRef {
                key: i.key.clone(),
                name: i.name.clone(),
                kind: i.kind,
                size: i.size,
            })
            .collect();
        p
    }

    fn library() -> Library {
        let mut mcu = ImageRecord::new(
            digest('a'),
            9,
            "rh900_05.500".to_owned(),
            ImageKind::Mcu,
            Platform::Tiku,
        );
        mcu.container = Some(ContainerFacts {
            asic_ids: vec!["1052".to_owned(), "1051".to_owned()],
            c3: vec!["TIKU ALGORITHM".to_owned()],
            ..ContainerFacts::default()
        });
        mcu.decrypt = Some(DecryptFacts {
            profile: "tiku.mcu".to_owned(),
            outcome: Plain::Supported,
            ladder: Vec::new(),
            error: None,
        });
        mcu.plain = Some(PlainFacts {
            base: 0,
            len: 9,
            sha256: digest('b'),
        });
        mcu.identity = Some(Identity {
            source: "identity-block".to_owned(),
            version: "05.50".to_owned(),
            date: "11-07-05".to_owned(),
            product: "RH900_901_-".to_owned(),
            designators: vec!["RH-900".to_owned(), "RH-901".to_owned()],
            models: Vec::new(),
        });
        mcu.dsp = Some(Dsp {
            interfaces: vec!["MDI".to_owned()],
            programs: vec![DspProgram {
                slot: Slot::Adsp,
                at: 0x80_0000,
                len: 655_360,
                code_id: digest('c'),
                rule: "tiku-heads".to_owned(),
                vec: None,
                walk: None,
            }],
        });
        let ppm = ImageRecord::new(digest('e'), 5, "rh900.ppm".to_owned(), ImageKind::Ppm, Platform::Tiku);
        let aux = ImageRecord::new(
            digest('f'),
            7,
            "aux.bin".to_owned(),
            ImageKind::AuxDsp,
            Platform::Unknown,
        );
        let mut locked = package('x', "9992.zip", "cdma.exe", &[], &[]);
        locked.outcome = PackageOutcome::Locked;
        locked.locked = 2;
        locked.locked_members = vec![
            LockedMember {
                name: "J1.nep".to_owned(),
                size: 7_000_000,
            },
            LockedMember {
                name: "Header.txt".to_owned(),
                size: 462,
            },
        ];
        let packages = [
            package('p', "9990 RH-900.zip", "dp172.exe", &["RH-900"], &[&mcu, &ppm, &aux]),
            package('q', "9990 RH-900.zip", "lang.exe", &[], &[&ppm]),
            locked,
        ];
        let images: String = [&mcu, &ppm, &aux].iter().map(|r| to_line(*r).unwrap() + "\n").collect();
        let packages: String = packages.iter().map(|r| to_line(r).unwrap() + "\n").collect();
        Library::read(&images, &packages).unwrap()
    }

    #[test]
    fn a_build_record_names_its_images_programs_and_packages() {
        let lib = library();
        let text = builds_jsonl(&lib, &rollup(&lib));
        let lines: Vec<serde_json::Value> = text.lines().map(|l| serde_json::from_str(l).unwrap()).collect();
        // the build is listed under both designators its identity names
        assert_eq!(
            lines
                .iter()
                .map(|l| l["product_type"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["RH-900", "RH-901"]
        );
        let b = &lines[0];
        assert_eq!(b["schema"], BUILD_SCHEMA);
        assert_eq!(
            (b["version"].as_str(), b["date"].as_str()),
            (Some("05.50"), Some("11-07-05"))
        );
        assert_eq!(b["identity_fields"][0], "RH900_901_-");
        assert_eq!(b["decrypt"], "supported");
        assert_eq!(b["images"][0]["sha256"], digest('a'));
        assert_eq!(b["images"][0]["role"], "mcu");
        // the accepted ids are the container's own, sorted in the build's lists
        assert_eq!(b["asic_id_lists"][0], serde_json::json!(["1051", "1052"]));
        assert_eq!(b["dsp_programs"][0]["code_id"], digest('c'));
        assert_eq!(b["dsp_programs"][0]["size"], 655_360);
        // a TIKU program's end is derived, and the record says so
        assert_eq!(b["evidence"]["dsp_programs"], "D");
        // only the package that carries the build, with its other images counted and its auxiliary DSP image named
        assert_eq!(b["packages"].as_array().unwrap().len(), 1);
        let p = &b["packages"][0];
        assert_eq!(
            (p["file"].as_str(), p["basis"].as_str()),
            (Some("dp172.exe"), Some("manifest"))
        );
        assert_eq!(p["images"]["ppm"], 1);
        assert_eq!(p["aux_dsp"][0]["sha256"], digest('f'));
        assert!(b["silicon"].is_null(), "no silicon evidence in this record");
    }

    #[test]
    fn the_package_and_image_tables_have_a_row_each() {
        let lib = library();
        let r = rollup(&lib);
        let packages = packages_tsv(&lib, &r);
        let rows: Vec<Vec<&str>> = packages.lines().map(|l| l.split('\t').collect()).collect();
        assert_eq!(rows.len(), 4);
        assert!(rows.iter().all(|x| x.len() == PACKAGE_COLUMNS.len()));
        let col = |row: &[&str], name: &str| row[PACKAGE_COLUMNS.iter().position(|c| *c == name).unwrap()].to_owned();
        // by shelf, then file
        assert_eq!(col(&rows[1], "file"), "dp172.exe");
        assert_eq!(col(&rows[1], "image_roles"), "aux-dsp:1 mcu:1 ppm:1");
        assert_eq!(col(&rows[1], "image_platforms"), "tiku:2 unknown:1");
        assert_eq!(col(&rows[1], "builds"), "05.50");
        assert_eq!(col(&rows[1], "software_images"), "rh900_05.500=supported");
        assert_eq!(
            (col(&rows[2], "attributed_types"), col(&rows[2], "basis")),
            ("RH-900".to_owned(), "shelf".to_owned())
        );
        assert_eq!(col(&rows[3], "outcome"), "locked");
        assert_eq!(col(&rows[3], "locked_members"), "J1.nep:7000000; Header.txt:462");

        let images = images_tsv(&lib, &r);
        let rows: Vec<Vec<&str>> = images.lines().map(|l| l.split('\t').collect()).collect();
        assert_eq!(rows.len(), 5, "three images of one package, one of another");
        assert!(rows.iter().all(|x| x.len() == IMAGE_COLUMNS.len()));
        let mcu = rows.iter().find(|x| x[4] == "mcu").unwrap();
        assert_eq!(
            (mcu[8], mcu[9], mcu[10], mcu[11]),
            ("supported", digest('b').as_str(), "05.50", "RH-900 RH-901")
        );
        let ppm = rows.iter().find(|x| x[4] == "ppm").unwrap();
        assert_eq!((ppm[5], ppm[8], ppm[9]), ("tiku", "not-attempted", ""));
    }
}
