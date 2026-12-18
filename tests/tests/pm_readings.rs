// SPDX-License-Identifier: MPL-2.0

//! The permanent memory, the FileManager and the language packs against hash-only goldens in `tests/golden/`, recorded
//! with the reference tools (`pm_import`/`fs_read` parity). The reader and the writer share no code, so their meeting
//! points are tested here. Each leg is skipped where an input is absent. A row's last column is the reference tool's
//! verdict; a re-recording writes `?` there.
//!
//! - `pm-files.tsv`: every `.pm` in the corpus (`4-pm-files/`), read by `ngfxe-fmt-pm`.
//! - `pm-import.tsv`: every `.pm` laid by `ngfxe-fw-write` into the images of `TARGETS`, and each corpus image with its
//!   model's `.pm`; every written image reads back record for record.
//! - `pmm-geometry.tsv`: on every corpus image, the reader's locator (anchored on the page table) against the writer's
//!   (`pmdir::PmmGeometry`), both against `pmm-directory-census.tsv`.
//! - `pmm-read.tsv`: the stores of `pmm_read_inputs`, rendered as the reference reader's JSON.
//! - `fm-dies.tsv`: the FileManager of the factory's twelve dies (each build's stage A and final), and stage A against
//!   its UCP's content list.
//! - `ppm-windows.tsv`: every PPM and UCP container in the corpus (`@flash:cpu`) and the loose SDK packs, walked by
//!   `ngfxe-fmt-ppm` with every chunk sum and content CRC checked.
//!
//! The factory's dies are read from ngfxe's cache (`NGFXE_CACHE`). `.pm` values and PMM records are unit data: kept
//! only as hashes, never printed.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ngfxe_bytes::Memory;
use ngfxe_digest::sha256_hex;
use ngfxe_fmt_phoenix::{FlashContent, Phoenix};
use ngfxe_fmt_pm::store::page_state_name;
use ngfxe_fmt_pm::{FileManager, Geometry, PmFile, Scan, Space, scan};
use ngfxe_fmt_ppm::{Ppm, fman};
use ngfxe_fw_core::{Endian, Limits};
use ngfxe_fw_facade::fm;
use ngfxe_fw_mcu::pmdir::PmmGeometry;
use ngfxe_fw_write::pmm::{self, Options, Written};
use ngfxe_testkit::corpus::{CacheError, dies_root};
use ngfxe_testkit::golden;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_testkit::{Corpus, Root, files};
use ngfxe_tests::fail;
use ngfxe_tests::sha16;

const PM_FILES: &str = include_str!("../golden/pm-files.tsv");
const PM_IMPORT: &str = include_str!("../golden/pm-import.tsv");
const PMM_GEOMETRY: &str = include_str!("../golden/pmm-geometry.tsv");
const PMM_READ: &str = include_str!("../golden/pmm-read.tsv");
const FM_DIES: &str = include_str!("../golden/fm-dies.tsv");
const PPM_WINDOWS: &str = include_str!("../golden/ppm-windows.tsv");
const CENSUS: &str = include_str!("../golden/pmm-directory-census.tsv");
const DEFECTS: &str = include_str!("../golden/python-defects.md");

const PM_DIR: &str = "4-pm-files";
const SIBLINGS: &str = "2-firmware/decrypted-siblings";
const IMAGES: &str = "2-firmware/decrypted";
/// The images every `.pm` is laid into: one, two and three flash devices.
const TARGETS: [&str; 3] = [
    "2-firmware/decrypted/dec_0408.bin",
    "2-firmware/decrypted/dec_0634.bin",
    "2-firmware/decrypted-siblings/6610i-RM37-03.10.bin",
];
/// Each corpus image with its model's `.pm` (the model of the corpus's `INDEX.tsv`; `ngfxe-fw-mcu`'s join trial).
const PAIRS: [(&str, &str); 28] = [
    ("3100-RH19-03.10.bin", "3100.PM"),
    ("3100-RH19-03.51.bin", "3100.PM"),
    ("6200-03.11.bin", "6200.pm"),
    ("6200-04.22.bin", "6200.pm"),
    ("6610-04.74.bin", "6610.pm"),
    ("6610-05.52.bin", "6610.pm"),
    ("6610i-RM37-03.10.bin", "6610i.pm"),
    ("6820-NHL9-03.70.bin", "6820.pm"),
    ("7210-04.74.bin", "7210.pm"),
    ("7210-05.52.bin", "7210.pm"),
    ("7250-03.12.bin", "7250.pm"),
    ("7250-03.62.bin", "7250.pm"),
    ("7250i-04.22.bin", "7250I.PM"),
    ("7250i-05.30.bin", "7250I.PM"),
    ("rh20-04.07.bin", "6220.pm"),
    ("rh20-04.08.bin", "6220.pm"),
    ("rh20-05.15.bin", "6220.pm"),
    ("rh20-06.29.bin", "6220.pm"),
    ("rh20-06.34.bin", "6220.pm"),
    ("rh30-03.08.bin", "3200.pm"),
    ("rh30-03.12.bin", "3200.pm"),
    ("rh30-03.13.bin", "3200.pm"),
    ("rh30-04.16.bin", "3200.pm"),
    ("rh30-04.17.bin", "3200.pm"),
    ("rh30-04.18.bin", "3200.pm"),
    ("rh30-05.29.bin", "3200.pm"),
    ("rh30-05.31.bin", "3200.pm"),
    ("rh30-05.34.bin", "3200.pm"),
];

/// Holds `got` against the golden's `want`; when re-recording (`golden::recording`) nothing is held.
fn hold<T: PartialEq + std::fmt::Debug>(ck: &mut Checks, what: &str, got: T, want: Option<T>) -> Result<(), Failed> {
    // recording: the line is kept and counts as the trial's check
    if golden::recording() {
        return ck.ok(&format!("{what}: recorded"), true);
    }
    match want {
        Some(w) => ck.eq(what, got, w),
        None => Err(fail(format!("{what}: no golden row"))),
    }
}

fn last(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// A golden's rows: `key column(s) → the rest`, comments and the header skipped.
fn golden(text: &str, keys: usize) -> BTreeMap<Vec<String>, Vec<String>> {
    text.lines()
        .filter(|l| !l.starts_with('#') && !l.trim().is_empty())
        .skip(1)
        .map(|l| {
            let f: Vec<String> = l.split('\t').map(str::to_owned).collect();
            (f[..keys].to_vec(), f[keys..].to_vec())
        })
        .collect()
}

/// The defect ids in the `python-defects.md` table whose heading holds `heading`: `input SHA-256 → id`.
fn listed_defects(heading: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut inside = false;
    for l in DEFECTS.lines() {
        if l.starts_with('`') && l.trim_end().ends_with(':') {
            inside = l.contains(heading);
            continue;
        }
        if !inside || !l.starts_with("| `") {
            continue;
        }
        let cells: Vec<&str> = l.split('|').map(str::trim).collect();
        if let (Some(sha), Some(id)) = (cells.get(1), cells.get(3)) {
            out.insert(sha.trim_matches('`').to_owned(), (*id).to_owned());
        }
    }
    out
}

/// The `.pm` files of the corpus, by name.
fn pm_names(c: &Corpus) -> Result<Vec<String>, Failed> {
    Ok(files::list_dir(&c.path(PM_DIR))
        .map_err(fail)?
        .into_iter()
        .filter(|(n, d)| !d && n.to_ascii_lowercase().ends_with(".pm"))
        .map(|(n, _)| n)
        .collect())
}

// ---------------------------------------------------------------------------------------------------------------
// .pm files

fn pm_files(c: &Corpus, ck: &mut Checks) -> Result<(), Failed> {
    let rows = golden(PM_FILES, 1);
    let names = pm_names(c)?;
    hold(
        ck,
        "the golden lists every .pm",
        names.iter().cloned().collect::<BTreeSet<_>>(),
        Some(rows.keys().map(|k| k[0].clone()).collect()),
    )?;
    for n in &names {
        let bytes = c.read(&format!("{PM_DIR}/{n}")).map_err(fail)?;
        let pm = PmFile::parse(&bytes);
        let line = format!(
            "{n}\t{}\t{}\t{}\t{}\t{:?}\t{}",
            sha16(&bytes),
            pm.area_order().len(),
            pm.record_count(),
            pm.payload_bytes(),
            pm.class(),
            pm.malformed.len()
        );
        golden::record_line("pm-files.tsv", &line).map_err(fail)?;
        ck.ok(&format!("{n}: read"), pm.record_count() > 0 || !pm.is_well_formed())?;
        hold(
            ck,
            n,
            line.split('\t').skip(1).map(str::to_owned).collect::<Vec<_>>(),
            rows.get(&vec![n.clone()]).cloned(),
        )?;
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// the .pm import

/// What laying a `.pm` into an image gives: the verdict (`flat <base> <len> <sha16>` or `refused <message>`) and the
/// summary's digest (`-` when refused).
fn import_verdict(pm_name: &str, pm: &PmFile, img: &[u8]) -> (String, Option<Written>) {
    if let Some(m) = pm.malformed_message() {
        return (format!("refused {pm_name}{m}"), None);
    }
    let areas = ngfxe_fw_facade::pm::areas(pm).expect("the consent reveals every value");
    match pmm::import_pm(img, &areas, &Options::default()) {
        Ok(w) => (
            format!("flat 0x{:08X} {} {}", w.base, w.flat.len(), sha16(&w.flat)),
            Some(w),
        ),
        Err(e) => (format!("refused {e}"), None),
    }
}

fn summary_digest(w: Option<&Written>) -> String {
    w.map_or_else(|| "-".to_owned(), |w| sha16(w.summary().join("\n").as_bytes()))
}

fn import_pairs(c: &Corpus) -> Result<Vec<(String, String)>, Failed> {
    let mut pairs = Vec::new();
    for t in TARGETS {
        for n in pm_names(c)? {
            pairs.push((n, t.to_owned()));
        }
    }
    for (img, pm) in PAIRS {
        pairs.push((pm.to_owned(), format!("{SIBLINGS}/{img}")));
    }
    Ok(pairs)
}

fn pm_import(c: &Corpus, image: &str, pms: &[String], ck: &mut Checks) -> Result<(), Failed> {
    let rows = golden(PM_IMPORT, 2);
    let img = c.read(image).map_err(fail)?;
    for n in pms {
        let pm_path = c.path(&format!("{PM_DIR}/{n}"));
        let text = std::fs::read(&pm_path).map_err(fail)?;
        let pm = PmFile::parse(&text);
        let (verdict, w) = import_verdict(n, &pm, &img);
        let digest = summary_digest(w.as_ref());
        let key = vec![n.clone(), last(image).to_owned()];
        let line = format!("{n}\t{}\t{verdict}\t{digest}\t?", last(image));
        golden::record_line("pm-import.tsv", &line).map_err(fail)?;
        let row = rows.get(&key);
        let what = format!("{n} into {}", last(image));
        hold(ck, &format!("{what}: the verdict"), &verdict, row.map(|r| &r[0]))?;
        hold(ck, &format!("{what}: the summary"), &digest, row.map(|r| &r[1]))?;
        if let Some(w) = &w {
            round_trip(&img, w, &format!("{n} into {}", last(image)), ck)?;
        }
    }
    Ok(())
}

/// The reader reads a written image back: device 0's pages, each record at the writer's address, no error.
fn round_trip(img: &[u8], w: &Written, what: &str, ck: &mut Checks) -> Result<(), Failed> {
    let g = Geometry::locate(img).map_err(|e| fail(format!("{what}: the reader's geometry: {e}")))?;
    let space = Space::flat(w.base, &w.flat);
    let s = scan(&space, &g, 0);
    let got: Vec<(u16, u16, u32, u32, u32)> = s
        .records
        .iter()
        .map(|r| (r.id, r.sub, r.len, r.total, r.addr))
        .collect();
    let mut want: Vec<(u16, u16, u32, u32, u32)> = w
        .records
        .iter()
        .map(|r| (r.id, r.sub, r.len, r.total, r.addr))
        .collect();
    want.sort_by_key(|r| r.4);
    let mut got_sorted = got.clone();
    got_sorted.sort_by_key(|r| r.4);
    ck.eq(
        &format!("{what}: the reader finds the writer's records"),
        got_sorted,
        want,
    )?;
    ck.eq(
        &format!("{what}: the reader's findings"),
        s.problems
            .iter()
            .filter(|p| p.code.is_error())
            .map(|p| p.message.clone())
            .collect::<Vec<_>>(),
        Vec::<String>::new(),
    )?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// the geometry: reader, writer, census

fn geometry_text(g: &Geometry) -> String {
    let mut t = String::new();
    let d0 = &g.devices[0];
    let _ = writeln!(
        t,
        "types={} max={} terminated={} pages={} devices={} d0={:?}",
        g.n_types(),
        g.max_id(),
        g.id_list_terminated,
        g.pages.len(),
        g.devices.len(),
        d0.categories
    );
    for (c, lo, hi) in g.category_ranges(0) {
        let _ = writeln!(t, "cat{c} 0x{lo:08X}..0x{:08X}", hi - 1);
    }
    for ty in &g.types {
        let _ = writeln!(
            t,
            "{} {} {} {} {}",
            ty.id, ty.quota, ty.count_a, ty.count_b, ty.category
        );
    }
    t
}

fn census_rows() -> BTreeMap<String, Vec<String>> {
    CENSUS
        .lines()
        .skip(1)
        .filter(|l| !l.trim().is_empty())
        .map(|l| {
            let f: Vec<String> = l.split('\t').map(str::to_owned).collect();
            (f[0].clone(), f)
        })
        .collect()
}

fn geometry(c: &Corpus, ck: &mut Checks) -> Result<(), Failed> {
    let rows = golden(PMM_GEOMETRY, 1);
    let census = census_rows();
    let mut images = Vec::new();
    for dir in [IMAGES, SIBLINGS] {
        for (n, d) in files::list_dir(&c.path(dir)).map_err(fail)? {
            if !d && n.ends_with(".bin") {
                images.push(format!("{dir}/{n}"));
            }
        }
    }
    hold(
        ck,
        "the golden lists every image",
        images.iter().map(|i| last(i).to_owned()).collect::<BTreeSet<_>>(),
        Some(rows.keys().map(|k| k[0].clone()).collect()),
    )?;
    let mut resolved = 0;
    for rel in &images {
        let name = last(rel);
        let img = c.read(rel).map_err(fail)?;
        let reader = Geometry::locate(&img);
        let writer = PmmGeometry::from_image(&img);
        let reader_text = reader.as_ref().map_or_else(|e| format!("none: {e}"), geometry_text);
        let writer_text = writer
            .as_ref()
            .map_or_else(|e| format!("none: {e}"), |_| "found".to_owned());
        // the two readings agree wherever both resolve
        let agree = match (&reader, &writer) {
            (Ok(r), Ok(w)) => {
                let d0 = r.devices[0].pages();
                let same = r.pages == w.pages
                    && r.devices[0].categories == w.categories()
                    && r.devices.len() == w.devices.len()
                    && r.page_class == w.page_class
                    && r.types.len() == w.directory.len()
                    && r.types.iter().zip(&w.directory.entries).all(|(a, b)| {
                        (a.id, a.quota, a.count_a, a.count_b, a.category)
                            == (b.id, b.quota, b.count_a, b.count_b, b.category)
                    })
                    && r.max_id() == w.rec_id_max
                    && d0 == w.devices[0].n_pages;
                if same { "same" } else { "DIFFER" }
            }
            (Ok(_), Err(_)) => "reader-only",
            (Err(_), Ok(_)) => "writer-only",
            (Err(_), Err(_)) => "neither",
        };
        // against the directory census
        let census_verdict = match (census.get(name), &reader) {
            (Some(row), Ok(g)) if row.get(7).is_some_and(|d| !d.is_empty()) => {
                let cats = format!(
                    "{:?}",
                    g.devices[0].categories.iter().map(|&(a, b)| [a, b]).collect::<Vec<_>>()
                )
                .replace(' ', "");
                let want_cats = row[8].replace(' ', "");
                let ids = |cat: u8| -> String {
                    g.ids_in_category(cat)
                        .iter()
                        .map(|id| format!("{id}({})", g.record_type(*id).map_or(0, |t| t.quota)))
                        .collect::<Vec<_>>()
                        .join(" ")
                };
                let same = row[3] == g.n_types().to_string()
                    && row[4] == g.max_id().to_string()
                    && row[5] == (if g.id_list_terminated { "True" } else { "False" })
                    && row[6] == g.pages.len().to_string()
                    && row[7] == g.devices.len().to_string()
                    && want_cats == cats
                    && row[12] == ids(0)
                    && row[13] == ids(1);
                if same { "census-same" } else { "census-DIFFERS" }
            }
            (Some(row), Ok(g)) if row[2] == "True" => {
                if row[3] == g.n_types().to_string() && row[6] == g.pages.len().to_string() {
                    "census-directory-same"
                } else {
                    "census-DIFFERS"
                }
            }
            (Some(row), Err(_)) if row[2] == "False" => "census-none",
            // a fourth category the first directory search does not read (the 6020's and 6820's stores)
            (Some(row), Ok(g)) if row[2] == "False" && g.devices.iter().any(|d| d.categories.len() > 3) => {
                "census-none-fourth-category"
            }
            (Some(row), Err(_)) if row[7].is_empty() => "census-no-geometry",
            (Some(_), _) => "census-DIFFERS",
            (None, _) => "census-absent",
        };
        if reader.is_ok() {
            resolved += 1;
        }
        let line = format!(
            "{name}\t{}\t{}\t{agree}\t{census_verdict}",
            sha16(reader_text.as_bytes()),
            writer_text.split(':').next().unwrap_or("")
        );
        golden::record_line("pmm-geometry.tsv", &line).map_err(fail)?;
        hold(
            ck,
            name,
            line.split('\t').skip(1).map(str::to_owned).collect::<Vec<_>>(),
            rows.get(&vec![name.to_owned()]).cloned(),
        )?;
        ck.ok(
            &format!("{name}: no disagreement ({agree}, {census_verdict})"),
            !agree.contains("DIFFER") && !census_verdict.contains("DIFFER"),
        )?;
        if agree == "reader-only" {
            // an image only the reader resolves: the writer's refusal must be a listed defect of that image
            ck.eq(
                &format!("{name}: the writer's refusal is listed"),
                listed_defects("--pm ")
                    .get(&sha256_hex(&img).to_string())
                    .map(String::as_str),
                Some("pm-directory-terminator"),
            )?;
        }
    }
    ck.eq("images the reader resolves", resolved, 25)?;
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// the PMM reading

/// Python's `round(x, 3)` as the reference reader printed it: the shortest repr of the rounded value, `.0` when whole.
fn py_round3(x: f64) -> String {
    let r: f64 = format!("{x:.3}").parse().unwrap_or(0.0);
    let s = format!("{r}");
    if s.contains('.') || s.contains('e') {
        s
    } else {
        format!("{s}.0")
    }
}

/// The reference reader's Shannon entropy: counts in first-occurrence order, summed left to right, `-0.0` as `0.0`.
#[allow(
    clippy::disallowed_methods,
    reason = "a buffer's entropy: a test's analysis in floating point, never the machine's"
)]
fn entropy(buf: &[u8]) -> f64 {
    if buf.is_empty() {
        return 0.0;
    }
    let mut order: Vec<u8> = Vec::new();
    let mut counts = [0u64; 256];
    for b in buf {
        if counts[usize::from(*b)] == 0 {
            order.push(*b);
        }
        counts[usize::from(*b)] += 1;
    }
    let n = buf.len() as f64;
    let mut s = 0.0f64;
    for b in order {
        let p = counts[usize::from(b)] as f64 / n;
        s += p * p.log2();
    }
    let e = -s;
    if e == 0.0 { 0.0 } else { e }
}

/// The reader's scan rendered as the reference reader's JSON reported it, one line per item.
fn scan_text(g: &Geometry, s: &Scan, space: &Space<'_>) -> String {
    let mut t = String::new();
    let cats: Vec<String> = g.devices[0]
        .categories
        .iter()
        .map(|(a, b)| format!("[{a}, {b}]"))
        .collect();
    let _ = writeln!(
        t,
        "geometry pages={} types={} categories=[{}]",
        g.pages.len(),
        g.n_types(),
        cats.join(", ")
    );
    for p in &s.pages {
        let _ = writeln!(
            t,
            "P {} {} 0x{:08X} {} {} 0x{:04X} 0x{:04X} {} {} {} {}",
            p.page,
            p.cat.map_or("None".into(), |c| c.to_string()),
            p.addr,
            p.sector,
            p.usable,
            p.status_word,
            p.state,
            page_state_name(p.state),
            p.generation,
            p.records,
            p.free
        );
    }
    for r in &s.records {
        let payload = r.payload(space).unwrap_or_default();
        let _ = writeln!(
            t,
            "R {} {} {} {} {} {} 0x{:08X} {} {} {} {}",
            r.id,
            r.sub,
            r.len,
            r.total,
            r.cat.map_or("None".into(), |c| c.to_string()),
            r.page,
            r.addr,
            r.fraglink,
            r.reserved,
            py_round3(entropy(payload)),
            sha16(payload)
        );
    }
    for p in s.errors() {
        let _ = writeln!(t, "E {} {}", p.code.as_str(), p.message);
    }
    for p in s.warnings() {
        let _ = writeln!(t, "W {} {}", p.code.as_str(), p.message);
    }
    t
}

/// One input of the PMM reading; `image` gives its geometry.
struct ReadInput {
    name: String,
    bytes: Vec<u8>,
    base: u32,
    image: &'static str,
}

/// The inputs: the writer's RH-20 04.08 images of every `.pm` that fits, and the factory's 04.08 flat PMM and dies;
/// then the multi-device 06.34 and RM-37 03.10 images of their own `.pm` and those builds' factory dies, where the
/// reference reader failed (`pmm-multi-device`).
fn pmm_read_inputs(c: &Corpus) -> Result<Vec<ReadInput>, Failed> {
    let mut out = Vec::new();
    let img = c.read(TARGETS[0]).map_err(fail)?;
    for n in pm_names(c)? {
        let pm = PmFile::parse(&c.read(&format!("{PM_DIR}/{n}")).map_err(fail)?);
        if let (_, Some(w)) = import_verdict(&n, &pm, &img) {
            out.push(ReadInput {
                name: format!("{n} into dec_0408.bin"),
                bytes: w.flat,
                base: w.base,
                image: TARGETS[0],
            });
        }
    }
    for (pm_name, image) in [("6220.pm", TARGETS[1]), ("6610i.pm", TARGETS[2])] {
        let img = c.read(image).map_err(fail)?;
        let pm = PmFile::parse(&c.read(&format!("{PM_DIR}/{pm_name}")).map_err(fail)?);
        if let (_, Some(w)) = import_verdict(pm_name, &pm, &img) {
            out.push(ReadInput {
                name: format!("{pm_name} into {}", last(image)),
                bytes: w.flat,
                base: w.base,
                image,
            });
        }
    }
    if let Ok(dies) = dies_root() {
        for (build, image, rels) in [
            (
                "rh20-0408",
                TARGETS[0],
                &[
                    ("r3/work/pmm.flat", 0x01A0_0000),
                    ("r3/work/stageA.nor", 0x0100_0000),
                    ("r3/final.nor", 0x0100_0000),
                ][..],
            ),
            (
                "rh20-0634",
                TARGETS[1],
                &[("r3/work/stageA.nor", 0x0100_0000), ("r3/final.nor", 0x0100_0000)][..],
            ),
            (
                "rm37-0310",
                TARGETS[2],
                &[("r3/work/stageA.nor", 0x0100_0000), ("r3/final.nor", 0x0100_0000)][..],
            ),
        ] {
            for (rel, base) in rels {
                let p = dies.join(build).join(rel);
                if p.is_file() {
                    out.push(ReadInput {
                        name: format!("dies:{build}/{rel}"),
                        bytes: std::fs::read(&p).map_err(fail)?,
                        base: *base,
                        image,
                    });
                }
            }
        }
    }
    Ok(out)
}

fn pmm_read(c: &Corpus, ck: &mut Checks) -> Result<(), Failed> {
    let rows = golden(PMM_READ, 1);
    let mut geoms: BTreeMap<&str, Geometry> = BTreeMap::new();
    for t in TARGETS {
        let img = c.read(t).map_err(fail)?;
        geoms.insert(t, Geometry::locate(&img).map_err(fail)?);
    }
    for ReadInput {
        name,
        bytes,
        base,
        image,
    } in pmm_read_inputs(c)?
    {
        let g = &geoms[image];
        let space = Space::flat(base, &bytes);
        let s = scan(&space, g, 0);
        let ours = scan_text(g, &s, &space);
        let line = format!(
            "{name}\t{}\t{}\t{}\t{}\t{}\t?",
            s.pages.len(),
            s.records.len(),
            s.errors().count(),
            s.warnings().count(),
            sha16(ours.as_bytes()),
        );
        golden::record_line("pmm-read.tsv", &line).map_err(fail)?;
        hold(
            ck,
            &name,
            line.split('\t').skip(1).take(5).map(str::to_owned).collect::<Vec<_>>(),
            rows.get(&vec![name.clone()]).map(|r| r[..5].to_vec()),
        )?;
        if g.devices.len() > 1 {
            ck.eq(
                &format!("{name}: the reader's errors"),
                s.errors()
                    .filter(|p| p.code == ngfxe_fmt_pm::store::Code::EMagic)
                    .count(),
                0,
            )?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// the FileManager

/// The tested builds, in the catalogue's order.
fn build_names() -> Vec<String> {
    ngfxe_tests::builds()
        .trialled()
        .ids()
        .into_iter()
        .map(str::to_owned)
        .collect()
}

/// The sorted `path \t size \t SHA-256` listing of an extraction.
fn listing<'a>(files: impl Iterator<Item = (String, &'a [u8])>) -> String {
    let mut rows: Vec<String> = files
        .map(|(p, b)| format!("{p}\t{}\t{}\n", b.len(), sha256_hex(b)))
        .collect();
    rows.sort();
    rows.concat()
}

/// A die's files, its extraction listing, its FileManager's objects rendered as the reference tool's JSON listing, and its
/// bad files.
fn filemanager(die: &[u8]) -> Result<(usize, String, String, usize), Failed> {
    let files = fm::media(die).map_err(fail)?;
    let (good, bad) = fm::extraction(&files);
    let list = listing(
        good.iter()
            .map(|f| (f.path.trim_start_matches('/').to_owned(), &*f.data)),
    );
    let end = u32::from_be_bytes(die[0xFC..0x100].try_into().unwrap());
    let img = if (0x0100_0000..0x0100_0000 + die.len() as u32).contains(&end) {
        &die[..(end - 0x0100_0000 + 1) as usize]
    } else {
        die
    };
    let g = Geometry::locate(img).map_err(fail)?;
    let space = Space::flat(0x0100_0000, die);
    let records = FileManager::read(&space, &scan(&space, &g, 0));
    let mut objects = String::new();
    for row in fm::listing(&files) {
        let o = u16::try_from(row.id).ok().and_then(|id| records.objects.get(&id));
        let o = o.ok_or_else(|| fail(format!("{}: not an object", row.path)))?;
        let _ = writeln!(
            objects,
            "{} {} {} {} {} {} {} {} {} {:?} {}",
            o.id,
            o.name,
            o.size,
            o.data_sub,
            o.data_rec,
            o.typ,
            o.parent,
            o.attrs.iter().map(|b| format!("{b:02x}")).collect::<String>(),
            o.time.map_or_else(|| "-".into(), |t| t.to_string()),
            o.children,
            row.path
        );
    }
    Ok((files.entries().len(), list, objects, bad.len()))
}

const FM_DIE_MEDIA: [&str; 3] = ["r3/work/ucp.win", "r3/work/stageA.nor", "r3/final.nor"];

fn fm_dies(ck: &mut Checks) -> Result<(), Failed> {
    let rows = golden(FM_DIES, 2);
    let cache = dies_root().map_err(fail)?;
    // the reference set's dies always; another build's only where its die was made
    let reference: Vec<&str> = ngfxe_catalogue::CATALOGUE
        .reference()
        .builds()
        .map(|(_, b)| b.id)
        .collect();
    for b in build_names() {
        if !reference.contains(&b.as_str()) && !cache.join(&b).join(FM_DIE_MEDIA[0]).is_file() {
            continue;
        }
        let ucp = std::fs::read(cache.join(&b).join(FM_DIE_MEDIA[0])).map_err(fail)?;
        for &die_rel in &FM_DIE_MEDIA[1..] {
            let path = cache.join(&b).join(die_rel);
            let die = std::fs::read(&path).map_err(fail)?;
            let (files, list, objects, bad) = filemanager(&die)?;
            let cmp = fm::compare(&die, &ucp).map_err(fail)?;
            let what = format!("{b} {die_rel}");
            let line = format!(
                "{b}\t{die_rel}\t{files}\t{bad}\t{}\t{}\t{}\t?",
                sha16(list.as_bytes()),
                sha16(objects.as_bytes()),
                cmp.summary(),
            );
            golden::record_line("fm-dies.tsv", &line).map_err(fail)?;
            hold(
                ck,
                &what,
                line.split('\t').skip(2).take(5).map(str::to_owned).collect::<Vec<_>>(),
                rows.get(&vec![b.clone(), die_rel.to_owned()]).map(|r| r[..5].to_vec()),
            )?;
            if die_rel.contains("stageA") {
                ck.ok(&format!("{what}: every UCP file byte-identical"), cmp.ok())?;
            }
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// the language packs of the corpus

fn window_text(p: &Ppm, w: &[u8]) -> String {
    // the byte order as the golden spells it
    let order = match p.header.order {
        Endian::Big => "Be",
        Endian::Little => "Le",
    };
    let mut t = String::new();
    let _ = writeln!(
        t,
        "v{} {order} {:?} len={:?} trailing={} banner={:?} letter={}",
        p.header.version(),
        p.header.magic,
        p.len(),
        p.trailing,
        p.header.banner_fields(),
        p.header.letter_text()
    );
    for c in &p.chunks {
        let _ = writeln!(
            t,
            "C {} {} {} {:?} {:?} {}",
            c.tag_text(),
            c.id_text(),
            c.len,
            c.sum.verdict(),
            c.list,
            c.subs
                .iter()
                .map(|s| format!("{}:{}", s.name_text(), s.len))
                .collect::<Vec<_>>()
                .join(",")
        );
    }
    for e in fman::entries(p, w) {
        let _ = writeln!(
            t,
            "F {} {} {} {:?} {}",
            e.full_path(),
            e.typ,
            e.data.len(),
            e.crc_ok(w),
            sha16(w.get(e.data.clone()).unwrap_or_default())
        );
    }
    t
}

fn ppm_corpus(c: &Corpus, ck: &mut Checks) -> Result<(), Failed> {
    let rows = golden(PPM_WINDOWS, 1);
    let mut seen = BTreeSet::new();
    let mut measured = 0usize;
    for (rel, path) in files::walk(c.dir()).map_err(fail)? {
        let size = std::fs::metadata(&path).map_err(fail)?.len();
        if !(0x30..=64 << 20).contains(&size) {
            continue;
        }
        let head = {
            let mut f = std::fs::File::open(&path).map_err(fail)?;
            let mut b = [0u8; 9];
            use std::io::Read as _;
            if f.read_exact(&mut b).is_err() {
                continue;
            }
            b
        };
        let phoenix = ngfxe_fmt_phoenix::sniff(&head, size).is_some();
        let loose = ngfxe_fmt_ppm::model::magic(&head).is_some();
        if !phoenix && !loose {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(fail)?;
        let sha = sha256_hex(&bytes).to_string();
        if !seen.insert(sha.clone()) {
            continue;
        }
        let window: Vec<u8> = if loose {
            bytes.clone()
        } else {
            let Ok(model) = Phoenix::parse(&bytes, &Limits::desktop()) else {
                continue;
            };
            if !matches!(
                model.role,
                FlashContent::Ppm | FlashContent::PpmLe | FlashContent::UcpLe
            ) {
                continue;
            }
            let Some(v) = model.cpu() else { continue };
            let src = v.source(&Memory::source(bytes.clone())).map_err(fail)?;
            let mut w = vec![0u8; usize::try_from(src.len()).map_err(fail)?];
            src.read_exact_at(0, &mut w).map_err(fail)?;
            w
        };
        let p = Ppm::parse(&window).map_err(|e| fail(format!("{rel}: {e}")))?;
        let text = window_text(&p, &window);
        let fm = fman::entries(&p, &window);
        let bad_crc = fm.iter().filter(|e| e.crc_ok(&window) == Some(false)).count();
        let line = format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
            &sha[..16],
            window.len(),
            p.complete(),
            p.chunks.len(),
            p.bad_sums(),
            fm.len(),
            bad_crc,
            sha16(text.as_bytes())
        );
        golden::record_line("ppm-windows.tsv", &format!("{line}\t{rel}")).map_err(fail)?;
        hold(
            ck,
            &rel,
            line.split('\t').skip(1).map(str::to_owned).collect::<Vec<_>>(),
            rows.get(&vec![sha[..16].to_owned()]).map(|r| r[..7].to_vec()),
        )?;
        ck.ok(&format!("{rel}: walks to DUMFILE"), p.complete())?;
        measured += 1;
    }
    hold(ck, "windows measured", measured, Some(rows.len()))?;
    Ok(())
}

fn main() {
    let mut trials = Vec::new();
    trials.push(trial::root_trial(
        "pm readings: every .pm of the corpus read",
        Root::Corpus,
        &[PM_DIR],
        pm_files,
    ));
    // the .pm import: one trial per image
    let mut by_image: BTreeMap<String, Vec<String>> = BTreeMap::new();
    if let Ok(Some(c)) = Corpus::open(Root::Corpus)
        && let Ok(pairs) = import_pairs(&c)
    {
        for (pm, img) in pairs {
            by_image.entry(img).or_default().push(pm);
        }
    }
    if by_image.is_empty() {
        trials.push(trial::absent("pm readings: the .pm import", "NGFXE_CORPUS"));
    }
    for (img, pms) in by_image {
        let name = format!("pm readings: the .pm import into {}", last(&img));
        let need = img.clone();
        trials.push(trial::root_trial(
            &name,
            Root::Corpus,
            &[need.as_str()],
            move |c, ck| pm_import(c, &img, &pms, ck),
        ));
    }
    trials.push(trial::root_trial(
        "pm readings: the reader's geometry, the writer's and the directory census on every image",
        Root::Corpus,
        &[SIBLINGS, IMAGES],
        geometry,
    ));
    trials.push(trial::root_trial(
        "pm readings: the PMM reading on RH-20 04.08",
        Root::Corpus,
        &[TARGETS[0]],
        pmm_read,
    ));
    let name = "pm readings: the FileManager of the six builds' dies";
    match dies_root() {
        Ok(cache) => {
            let missing = ngfxe_catalogue::CATALOGUE
                .reference()
                .builds()
                .flat_map(|(_, b)| FM_DIE_MEDIA.map(|rel| cache.join(b.id).join(rel)))
                .find(|path| !path.is_file());
            if let Some(path) = missing {
                trials.push(trial::absent(name, &format!("factory media {}", path.display())));
            } else {
                trials.push(Trial::test(name, || {
                    let mut ck = Checks::new("fm dies");
                    fm_dies(&mut ck)?;
                    ck.finish()
                }));
            }
        }
        Err(e @ CacheError::Usage(_)) => trials.push(trial::no_die(name, &e)),
        Err(_) => trials.push(trial::absent(
            name,
            "ngfxe's dies (NGFXE_CACHE's dies/, `ngfxe factory build`)",
        )),
    }
    trials.push(trial::root_trial(
        "pm readings: every PPM and UCP of the corpus walked",
        Root::Corpus,
        &["2-firmware"],
        ppm_corpus,
    ));
    trial::run(trials);
}
