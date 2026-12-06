// SPDX-License-Identifier: MPL-2.0

//! The corpus tests (loud skips, `ngfxe_testkit::trial`): the image facts of every input against the recorded values.
//!
//! The MCU facts, the emulator half: the golden's 37 inputs (the 32 corpus siblings with both ciphertext controls, the
//! two corpus images, a die, a PPM window, RM-37 04.40's MCU), with its one die widened to the six factory dies the
//! goldens were recorded on: 42 inputs. For each, the facts are held against `tests/golden/mcu-facts-ref.tsv`
//! (hash-only, recorded on the reference implementation: the Rust derivations' regression baseline).
//!
//! On the same inputs: the landmark acceptance (five landmarks and `delay_k` in 30/30 decrypted images and the six
//! dies, nothing in the two controls, the anchors known by hand), the identity's corpus leg, and the checksum's corpus
//! tier (the closed rule 30/30 with its three acceptance values, the half-open reading 8/30 on exactly its eight
//! images, the end pointer an image-length oracle, both controls rejected).
//!
//! The UEM driver's tables (`ngfxe_fw_mcu::uem`): on every input, what the locator finds against
//! `tests/golden/uem-ref.tsv`, whose reference row hashes the reference implementation's two constant tables; and on
//! the six dies, the tables against fixed offsets read out of the dies.
//!
//! The `dies:` inputs are read from ngfxe's cache (`NGFXE_CACHE`'s `dies/`: the dies `ngfxe factory build` makes, and
//! two of the files it keeps in a die's `work/`, RM-37 04.40's MCU and 06.34's PPM window); the golden pins each
//! input by its size and SHA-256 prefix.
//!
//! Host access (files, the environment) is this test's, not the library's (the host boundary).

#![allow(clippy::disallowed_methods)]

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;

use ngfxe_fw_mcu::checksum::{ChecksumError, ChecksumVerdict, mcu_checksum};
use ngfxe_fw_mcu::entry::EntryError;
use ngfxe_fw_mcu::ident::IdentError;
use ngfxe_fw_mcu::sig::{DCT4, DCT4_UEM, SigSet, Status};
use ngfxe_fw_mcu::span::SpanSource;
use ngfxe_fw_mcu::uem::{self, Layout, UemError, UemTables};
use ngfxe_fw_mcu::{DCT4_LINK_BASE, ImageFacts, image_facts, scatter};
use ngfxe_testkit::Root;
use ngfxe_testkit::corpus::{CacheError, dies_root};
use ngfxe_testkit::golden::{self, McuFactsRow};
use ngfxe_testkit::sums::sha16;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};

const GOLDEN: &str = include_str!("golden/mcu-facts-ref.tsv");

const GROUPS: [&str; 5] = ["ident", "entry", "ppm", "rw", "sig"];

/// The canonical texts of an input's facts (the golden's columns hash them):
///
/// - `ident`: `OK|0x<va>|<version>|<date>|<designator>`, or `FORMAT` (no block), or `MISMATCH` (two products);
/// - `entry`: `OK|0x<word>|0x<target>`, or `FORMAT|0x<word>` (the word 0 when the span does not hold it);
/// - `ppm`: header `+0x8C` as `0x<v>`, or `NONE` below `0x90` bytes;
/// - `rw`: `OK|0x<va>|0x<src>|0x<dst>|0x<size>|n=<count>`, or `FORMAT|n=<count>` (over the MCU span);
/// - `sig`: the `[sigdump]` line of the landmarks resolved over the MCU span, without a tag.
///
/// Hex is upper-case, eight digits.
struct FactsRow {
    span: u32,
    groups: [String; 5],
}

fn facts_row(facts: &ImageFacts, stage: &[u8], set: &SigSet) -> FactsRow {
    let ident = match &facts.identity {
        Ok(id) => format!("OK|0x{:08X}|{}|{}|{}", id.va, id.version, id.date, id.product),
        Err(IdentError::NotFound) => "FORMAT".to_owned(),
        Err(IdentError::TwoProducts { .. }) => "MISMATCH".to_owned(),
    };
    let word = facts.entry_word.unwrap_or(0);
    let entry = match facts.entry {
        Ok(t) => format!("OK|0x{word:08X}|0x{t:08X}"),
        Err(EntryError::BelowBase) => format!("OTHER|0x{word:08X}"),
        Err(_) => format!("FORMAT|0x{word:08X}"),
    };
    let ppm = facts
        .ppm_base
        .map_or_else(|| "NONE".to_owned(), |v| format!("0x{v:08X}"));
    let mcu = facts.mcu(stage);
    let count = scatter::scan(mcu, DCT4_LINK_BASE).map_or(0, |s| s.count);
    let rw = match scatter::resolve(mcu, DCT4_LINK_BASE) {
        Ok(r) => format!(
            "OK|0x{:08X}|0x{:08X}|0x{:08X}|0x{:08X}|n={count}",
            r.va, r.src, r.dst, r.size
        ),
        Err(_) => format!("FORMAT|n={count}"),
    };
    let sig = set.sigdump(&set.resolve_all(mcu), None);
    FactsRow {
        span: facts.span.bytes,
        groups: [ident, entry, ppm, rw, sig],
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The UEM driver's tables

const UEM_GOLDEN: &str = include_str!("golden/uem-ref.tsv");

/// The golden row of the reference implementation's two constant tables (keyed by the tag they were recorded at).
const REFERENCE_ROW: &str = "reference";

/// The factory's six dies (the scenario goldens' `_dies`, `tests/golden/scenarios/`): a copy of `ngfxe-tests`' build
/// table, which the firmware tools may not reach.
const SIX_DIES: [&str; 6] = [
    "rh20-0408",
    "rh20-0634",
    "rm37-0310",
    "rm37-0410",
    "rm37-0420",
    "rm37-0440",
];

/// The UEM golden's columns after the input.
const UEM_COLUMNS: [&str; 8] = [
    "status", "layout", "bound", "rows", "boot", "rows37", "boot_h16", "full",
];

type UemColumns = [String; 8];

fn uem_golden() -> BTreeMap<String, UemColumns> {
    UEM_GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("input\t") && !l.is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            (
                f[0].to_owned(),
                [f[1], f[2], f[3], f[4], f[5], f[6], f[7], f[8]].map(str::to_owned),
            )
        })
        .collect()
}

fn layout_name(l: Layout) -> &'static str {
    match l {
        Layout::Word => "word",
        Layout::Byte => "byte",
    }
}

/// The canonical texts of located tables: the first 37 rows in the word form, the power-on table, and everything.
fn uem_texts(t: &UemTables) -> (String, String, String) {
    let rows: Vec<String> = t.bits.iter().map(|w| format!("{w:08X}")).collect();
    let rows37 = rows.iter().take(37).cloned().collect::<Vec<_>>().join("|");
    let boot = t
        .boot
        .iter()
        .map(|e| format!("{:08X}={:04X}", e.descriptor, e.value))
        .collect::<Vec<_>>()
        .join("|");
    let bound = t.bound.map_or_else(|| "-".to_owned(), |b| b.to_string());
    let full = format!(
        "{}|{bound}|0x{:08X}|0x{:08X}|0x{:08X}|0x{:08X}|{}|{boot}",
        layout_name(t.layout),
        t.bits_ldr,
        t.bits_va,
        t.boot_ldr,
        t.boot_va,
        rows.join("|")
    );
    (rows37, boot, full)
}

fn uem_status(e: &UemError) -> &'static str {
    match e {
        UemError::NoLandmark { .. } => "NoLandmark",
        UemError::NoBitsLoad { .. } => "NoBitsLoad",
        UemError::BothLayouts => "BothLayouts",
        UemError::NoBootLoad { .. } => "NoBootLoad",
        UemError::NotLiteralLoad { .. } => "NotLiteralLoad",
        UemError::Outside { .. } => "Outside",
        UemError::Unterminated { .. } => "Unterminated",
        UemError::RowRange { .. } => "RowRange",
        UemError::IndexPastBound { .. } => "IndexPastBound",
    }
}

fn uem_columns(found: &Result<UemTables, UemError>) -> UemColumns {
    match found {
        Ok(t) => {
            let (rows37, boot, full) = uem_texts(t);
            [
                "OK".to_owned(),
                layout_name(t.layout).to_owned(),
                t.bound.map_or_else(|| "-".to_owned(), |b| b.to_string()),
                t.bits.len().to_string(),
                t.boot.len().to_string(),
                sha16(&rows37),
                sha16(&boot),
                sha16(&full),
            ]
        }
        Err(e) => {
            let mut cols: UemColumns = Default::default();
            cols[0] = uem_status(e).to_owned();
            for col in &mut cols[1..] {
                *col = "-".to_owned();
            }
            cols
        }
    }
}

/// The UEM set and golden, shared by every trial.
struct UemCtx {
    set: SigSet,
    golden: BTreeMap<String, UemColumns>,
}

fn check_uem(input: &str, class: Class, mcu: &[u8], u: &UemCtx, c: &mut Checks) -> Result<(), Failed> {
    let found = uem::locate(mcu, &u.set);
    let got = uem_columns(&found);
    let want = u
        .golden
        .get(input)
        .ok_or_else(|| Failed::from(format!("{input}: not in the UEM golden")))?;
    for ((name, g), w) in UEM_COLUMNS.iter().zip(&got).zip(want) {
        c.eq(&format!("uem {name}"), g, w)?;
    }
    let cr = &u.golden[REFERENCE_ROW];
    match (class, &found) {
        // every table located carries the reference's 37 descriptor rows first, whatever its layout
        (Class::Mcu | Class::Die, Ok(_)) => c.eq("uem: the first 37 rows are the reference's", &got[5], &cr[5])?,
        (Class::Mcu | Class::Die, Err(e)) => {
            c.eq(
                "uem: only 7250-03.12 is not located",
                file_name(input),
                "7250-03.12.bin",
            )?;
            c.ok(
                "uem: 7250-03.12 fails for want of a load",
                matches!(e, UemError::NoBitsLoad { .. }),
            )?;
        }
        (Class::Cipher | Class::Window, _) => c.ok("uem: nothing located in a control", found.is_err())?,
    }
    Ok(())
}

/// The six dies against fixed offsets: 04.08's `uem_bits[]` (37 words at die offset `0x6BB428`) and power-on table
/// (from `0x6E0DAC` to the zero descriptor), and 03.10's `uem_bits[]` (37 words at `0x5C2CC4`), which the reference
/// implementation's constant tables equal.
fn six_dies(dies: &[(&str, Vec<u8>)], u: &UemCtx, c: &mut Checks) -> Result<(), Failed> {
    let be32 = |b: &[u8], off: usize| u32::from_be_bytes(b[off..off + 4].try_into().unwrap());
    let mut found: BTreeMap<&str, UemTables> = BTreeMap::new();
    for (name, bytes) in dies {
        let span = image_facts(bytes).span.bytes as usize;
        let t = uem::locate(&bytes[..span], &u.set).map_err(|e| Failed::from(format!("{name}: {e}")))?;
        found.insert(name, t);
    }
    let die = |n: &str| {
        dies.iter()
            .find(|(d, _)| *d == n)
            .map(|(_, b)| b.as_slice())
            .ok_or_else(|| Failed::from(format!("{n} is not among the dies")))
    };

    // 04.08: what the fixed offsets hold, bit for bit
    let d0408 = die("rh20-0408")?;
    let t0408 = &found["rh20-0408"];
    let trial_rows: Vec<u32> = (0..37).map(|i| be32(d0408, 0x006B_B428 + 4 * i)).collect();
    let mut trial_boot = Vec::new();
    let mut at = 0x006E_0DAC;
    while be32(d0408, at) != 0 {
        trial_boot.push((be32(d0408, at), u16::from_be_bytes([d0408[at + 4], d0408[at + 5]])));
        at += 8;
    }
    c.eq("rh20-0408: uem_bits[] at its offset", t0408.bits_va, 0x016B_B428)?;
    c.eq(
        "rh20-0408: the power-on table at its offset",
        t0408.boot_va,
        0x016E_0DAC,
    )?;
    c.eq("rh20-0408: the rows at the offset", &t0408.bits, &trial_rows)?;
    let boot0408: Vec<(u32, u16)> = t0408.boot.iter().map(|e| (e.descriptor, e.value)).collect();
    c.eq("rh20-0408: the power-on table at the offset", &boot0408, &trial_boot)?;
    c.eq("rh20-0408: 15 entries", boot0408.len(), 15)?;
    c.eq("rh20-0408: cbus[0x1F]", t0408.bits[0x1F], 0x7903_E000)?;

    // 03.10: the second table
    let d0310 = die("rm37-0310")?;
    let rm: Vec<u32> = (0..37).map(|i| be32(d0310, 0x005C_2CC4 + 4 * i)).collect();
    c.eq(
        "rm37-0310: uem_bits[] at its offset",
        found["rm37-0310"].bits_va,
        0x015C_2CC4,
    )?;
    c.eq("rm37-0310: the rows at the offset", &found["rm37-0310"].bits, &rm)?;

    // all six against the reference's constant tables (the golden's reference row); 06.34's power-on table is its own
    let cr = &u.golden[REFERENCE_ROW];
    for (name, t) in &found {
        let (rows37, boot, _) = uem_texts(t);
        c.eq(
            &format!("{name}: the first 37 rows are the reference's"),
            sha16(&rows37),
            cr[5].clone(),
        )?;
        c.eq(
            &format!("{name}: the first 37 rows are 04.08's"),
            &t.bits[..37],
            &t0408.bits[..],
        )?;
        if *name == "rh20-0634" {
            c.eq("rh20-0634: byte rows", t.layout, Layout::Byte)?;
            c.eq("rh20-0634: its bound", t.bound, Some(66))?;
            c.ok(
                "rh20-0634: its power-on table is not the reference's",
                sha16(&boot) != cr[6],
            )?;
            // the same writes: the same indexes and values, two masks widened to 0xFFFF
            c.eq("rh20-0634: power-on entries", t.boot.len(), t0408.boot.len())?;
            let mut widened = Vec::new();
            for (a, b) in t.boot.iter().zip(&t0408.boot) {
                c.eq("rh20-0634: index", a.descriptor >> 16, b.descriptor >> 16)?;
                c.eq("rh20-0634: value", a.value, b.value)?;
                if a.descriptor != b.descriptor {
                    c.eq(
                        "rh20-0634: a widened mask",
                        (a.descriptor & 0xFFFF, b.descriptor & 0xFFFF),
                        (0xFFFF, 0x00FF),
                    )?;
                    widened.push(a.descriptor >> 16);
                }
            }
            c.eq("rh20-0634: the indexes whose masks widen", widened, vec![0x0F, 0x24])?;
        } else {
            c.eq(&format!("{name}: word rows"), t.layout, Layout::Word)?;
            c.eq(&format!("{name}: its bound"), t.bound, Some(37))?;
            c.eq(
                &format!("{name}: the power-on table is the reference's"),
                sha16(&boot),
                cr[6].clone(),
            )?;
        }
    }
    Ok(())
}

// ---------------------------------------------------------------------------------------------------------------
// Where things are

// ---------------------------------------------------------------------------------------------------------------
// What each input must also satisfy

/// The decrypted corpus images on which the half-open checksum reading accidentally agrees (their final halfword is
/// zero), as measured.
const HALF_OPEN_AGREES: [&str; 8] = [
    "3100-RH19-03.10.bin",
    "3100-RH19-03.51.bin",
    "3100b-RH50-03.03.bin",
    "6020-RM30-03.52.bin",
    "6610i-RM37-03.10.bin",
    "6820-NHL9-03.70.bin",
    "7250i-04.22.bin",
    "7250i-05.30.bin",
];

/// The acceptance checksums: three builds' stored sums, which the closed rule computes.
const ACCEPTANCE: [(&str, u16); 3] = [
    ("rh20-04.08.bin", 0x4FBB),
    ("rh20-04.07.bin", 0x60E4),
    ("rh20-06.34.bin", 0x094B),
];

/// The anchors known by hand, which the resolver reproduces.
const ANCHORS: [(&str, &str, u32); 6] = [
    ("rh20-04.08.bin", "assert_fail", 0x0135_C00E),
    ("rh20-04.08.bin", "hw_reset_generate", 0x0134_CF3C),
    ("rh20-04.08.bin", "hw_cbus_ready", 0x0134_B37C),
    ("rh20-04.08.bin", "delay_k", 0x0003_5078),
    ("rh20-06.34.bin", "assert_fail", 0x012A_8CB2),
    ("rh20-06.34.bin", "delay_k", 0x0005_F644),
];

/// The identity's corpus leg: the addresses measured.
const IDENTITY: [(&str, u32, &str, &str); 3] = [
    ("dec_0408.bin", 0x016E_08AC, "a4.08", "RH-20"),
    ("dec_0634.bin", 0x0171_8130, "6.34", "RH-20"),
    ("6610i-RM37-03.10.bin", 0x015E_3B68, "3.10", "RM-37"),
];

const REQUIRED: [&str; 6] = [
    "assert_fail",
    "hw_reset_generate",
    "hw_cbus_ready",
    "delay",
    "delay_k",
    "cp15_veneer",
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    /// A decrypted MCU image of the corpus.
    Mcu,
    /// A ciphertext control.
    Cipher,
    /// A factory die.
    Die,
    /// A PPM window.
    Window,
}

fn class_of(input: &str) -> Class {
    if input.contains("ENCRYPTED") {
        Class::Cipher
    } else if input.ends_with("final.nor") {
        Class::Die
    } else if input.ends_with(".win") {
        Class::Window
    } else {
        Class::Mcu
    }
}

fn file_name(input: &str) -> &str {
    input.rsplit('/').next().unwrap_or(input)
}

// ---------------------------------------------------------------------------------------------------------------
// The checks

/// The signature sets every input's trial shares: the built-in set, and the UEM set with its golden.
#[derive(Clone)]
struct Sets {
    v2: Arc<SigSet>,
    uem: Arc<UemCtx>,
}

fn check_input(g: &McuFactsRow, bytes: &[u8], sets: &Sets, c: &mut Checks) -> Result<(), Failed> {
    let (v2, uem) = (&*sets.v2, &*sets.uem);
    c.eq("size", bytes.len(), g.size)?;
    c.eq("input sha256 (the golden's input)", sha16(bytes), g.sha16.clone())?;
    let facts = image_facts(bytes);
    let row = facts_row(&facts, bytes, v2);
    c.eq("span", row.span, g.span)?;
    for ((name, text), want) in GROUPS.iter().zip(&row.groups).zip(&g.groups) {
        if sha16(text) != *want {
            return Err(Failed::from(format!(
                "{}: {name} differs from the recorded value: the Rust derives `{text}`",
                g.input
            )));
        }
        c.ok(name, true)?;
    }
    let name = file_name(&g.input);
    let class = class_of(&g.input);
    let mcu = facts.mcu(bytes);
    let res = v2.resolve_all(mcu);

    // the landmark acceptance
    match class {
        Class::Mcu | Class::Die => {
            for lm in REQUIRED {
                let r = v2.index(lm).map(|i| res[i]);
                c.ok(
                    &format!("{lm} resolves"),
                    r.is_some_and(|r| r.status == Status::Resolved),
                )?;
            }
        }
        Class::Cipher | Class::Window => {
            c.eq(
                "landmarks resolved in a control",
                res.iter().filter(|r| r.status == Status::Resolved).count(),
                0,
            )?;
        }
    }
    for (img, lm, want) in ANCHORS {
        if name == img {
            c.eq(&format!("{lm} (known by hand)"), v2.value(&res, lm), Some(want))?;
        }
    }
    for (img, va, ver, product) in IDENTITY {
        if name == img {
            let id = facts
                .identity
                .as_ref()
                .map_err(|e| Failed::from(format!("{name}: {e}")))?;
            c.eq("identity va", id.va, va)?;
            c.eq("identity version", id.version.as_str(), ver)?;
            c.eq("identity product", id.product.as_str(), product)?;
        }
    }

    // the checksum's corpus tier
    let ck = mcu_checksum(bytes, DCT4_LINK_BASE);
    match class {
        Class::Mcu | Class::Die => {
            let ck = ck.map_err(|e| Failed::from(format!("{name}: checksum refused: {e}")))?;
            c.eq("checksum: the closed rule", ck.verdict, ChecksumVerdict::Match)?;
            c.eq("end pointer", ck.span.source, SpanSource::EndPointer)?;
            if class == Class::Mcu {
                c.eq(
                    "the end pointer is an image-length oracle",
                    ck.span.bytes as usize,
                    bytes.len(),
                )?;
                let last = u16::from_be_bytes([bytes[bytes.len() - 2], bytes[bytes.len() - 1]]);
                let open = ngfxe_digest::sum::be16_sum(&bytes[0x100..bytes.len() - 2]);
                c.eq("half-open + the dropped halfword", open.wrapping_add(last), ck.computed)?;
                let agrees = open == ck.stored;
                c.eq(
                    "the half-open reading agrees exactly where the last halfword is zero",
                    agrees,
                    last == 0,
                )?;
                if g.input.contains("decrypted-siblings") {
                    c.eq("half-open agreement set", agrees, HALF_OPEN_AGREES.contains(&name))?;
                }
            }
            for (img, want) in ACCEPTANCE {
                if name == img {
                    c.eq("the acceptance value", (ck.computed, ck.stored), (want, want))?;
                }
            }
        }
        Class::Cipher => {
            c.ok(
                "ciphertext yields no checksum",
                matches!(ck, Err(ChecksumError::NotDecrypted { .. })),
            )?;
        }
        Class::Window => {}
    }

    // the UEM driver's tables
    check_uem(&g.input, class, mcu, uem, c)?;
    Ok(())
}

fn main() {
    let v2 = Arc::new(SigSet::from_def(&DCT4).expect("the built-in set loads"));
    let uem_ctx = Arc::new(UemCtx {
        set: SigSet::from_def(&DCT4_UEM).expect("the built-in UEM set loads"),
        golden: uem_golden(),
    });
    let sets = Sets {
        v2,
        uem: uem_ctx.clone(),
    };
    let rows = golden::mcu_facts(GOLDEN);
    let mut trials = Vec::new();

    // the golden covers every image of the corpus's sibling folder and nothing else
    let listed: BTreeSet<String> = rows
        .iter()
        .filter_map(|g| g.input.strip_prefix("corpus:2-firmware/decrypted-siblings/"))
        .map(str::to_owned)
        .collect();
    trials.push(trial::root_trial(
        "mcu facts: the golden lists every corpus sibling",
        Root::Corpus,
        &["2-firmware/decrypted-siblings"],
        move |corpus, c| {
            let on_disk: BTreeSet<String> = std::fs::read_dir(corpus.path("2-firmware/decrypted-siblings"))
                .map_err(|e| Failed::from(e.to_string()))?
                .filter_map(|e| e.ok()?.file_name().into_string().ok())
                .filter(|n| n.ends_with(".bin"))
                .collect();
            c.eq("sibling images", on_disk.len(), 32)?;
            c.eq("the golden's siblings", listed, on_disk)
        },
    ));

    // the UEM golden lists the MCU facts' inputs and the reference row, nothing else
    {
        let facts: BTreeSet<String> = rows.iter().map(|g| g.input.clone()).collect();
        let u: BTreeSet<String> = uem_ctx.golden.keys().filter(|k| *k != REFERENCE_ROW).cloned().collect();
        let has_reference = uem_ctx.golden.contains_key(REFERENCE_ROW);
        trials.push(Trial::test(
            "uem: the golden lists the MCU facts' inputs and the reference's constants",
            move || {
                let mut c = Checks::new("uem golden");
                c.ok("the reference row", has_reference)?;
                c.eq("the inputs", u, facts)?;
                c.finish()
            },
        ));
    }

    for g in rows {
        let name = format!("mcu facts: {}", g.input);
        let sets = sets.clone();
        if let Some(rel) = g.input.strip_prefix("corpus:") {
            let rel = rel.to_owned();
            let needs = rel.clone();
            trials.push(trial::root_trial(
                &name,
                Root::Corpus,
                &[needs.as_str()],
                move |corpus, c| {
                    let sums = corpus.sums().map_err(|e| Failed::from(e.to_string()))?;
                    let bytes = corpus
                        .read_verified(&rel, &sums)
                        .map_err(|e| Failed::from(e.to_string()))?;
                    check_input(&g, &bytes, &sets, c)
                },
            ));
        } else if let Some(rel) = g.input.strip_prefix("dies:") {
            let path = match dies_root() {
                Err(e @ CacheError::Usage(_)) => {
                    trials.push(trial::no_die(&name, &e));
                    continue;
                }
                d => d.ok().map(|d| rel.split('/').fold(d, |p, s| p.join(s))),
            };
            match path.filter(|p| p.is_file()) {
                None => trials.push(trial::absent(
                    &name,
                    "ngfxe's dies (NGFXE_CACHE's dies/, `ngfxe factory build`)",
                )),
                Some(p) => trials.push(Trial::test(name.clone(), move || {
                    let mut c = Checks::new(&name);
                    let bytes = std::fs::read(&p).map_err(|e| Failed::from(format!("{}: {e}", p.display())))?;
                    check_input(&g, &bytes, &sets, &mut c)?;
                    c.finish()
                })),
            }
        }
    }

    // the six dies against the fixed offsets
    let die_paths: Result<Option<Vec<(&'static str, PathBuf)>>, CacheError> = match dies_root() {
        Err(e @ CacheError::Usage(_)) => Err(e),
        d => Ok(d.ok().and_then(|d| {
            SIX_DIES
                .iter()
                .map(|b| {
                    let p = d.join(b).join("r3").join("final.nor");
                    p.is_file().then_some((*b, p))
                })
                .collect()
        })),
    };
    match die_paths {
        Err(e) => trials.push(trial::no_die(
            "uem: the six dies against the fixed offsets and the reference's constants",
            &e,
        )),
        Ok(None) => trials.push(trial::absent(
            "uem: the six dies against the fixed offsets and the reference's constants",
            "ngfxe's six dies (NGFXE_CACHE's dies/, `ngfxe factory build`)",
        )),
        Ok(Some(paths)) => {
            let u = uem_ctx.clone();
            trials.push(Trial::test(
                "uem: the six dies against the fixed offsets and the reference's constants",
                move || {
                    let mut c = Checks::new("uem six dies");
                    let dies = paths
                        .iter()
                        .map(|(b, p)| {
                            std::fs::read(p)
                                .map(|bytes| (*b, bytes))
                                .map_err(|e| Failed::from(format!("{}: {e}", p.display())))
                        })
                        .collect::<Result<Vec<_>, _>>()?;
                    six_dies(&dies, &u, &mut c)?;
                    c.finish()
                },
            ));
        }
    }

    trial::run(trials);
}
