// SPDX-License-Identifier: MPL-2.0

//! The PM record-type directory on the corpus (loud skips, `ngfxe_testkit::trial`), against the values recorded on the
//! reference tools (`ngfxe-fw-mcu` replaces the tool).
//!
//! - `dump`, on the MCU facts' 42 inputs (the corpus's 32 siblings with both ciphertext controls, the two corpus
//!   images, the six factory dies, a PPM window, RM-37 04.40's MCU): where [`pmdir::find`] finds a directory, its
//!   rendering in the reference's `dump` format (the header line with both offsets and the count, one line per entry)
//!   hashed against `tests/golden/pmdir-ref.tsv`; where it finds none, the golden says `no`.
//! - `join`, on each corpus image with its model's `.pm` (`4-pm-files/`): the reference's join (`support/pmjoin.rs`)
//!   over the areas the reference's `.pm` rule reads (below, test-only: `[n]` opens area `n`, `i = hex` gives index `i`
//!   the hex's byte length; the `.pm` text is `ngfxe-fmt-pm`'s to read), rendered as the reference's `join` printed it
//!   (one line per area, the violations and the exact matches as Python lists) and hashed against
//!   `tests/golden/pmdir-join-ref.tsv`.
//!
//! The goldens are hash-only: offsets, counts and SHA-256 prefixes, never a table. They move only by a golden move;
//! `NGFXE_TRIAL_RECORD` writes the rows the Rust measures.

#![allow(clippy::disallowed_methods)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

use ngfxe_fw_mcu::pmdir::{self, PmDirectory};
use ngfxe_testkit::corpus::{CacheError, dies_root};
use ngfxe_testkit::golden;
use ngfxe_testkit::sums::sha16;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};
use ngfxe_testkit::{Corpus, Root};

#[path = "support/pmjoin.rs"]
mod pmjoin;

use pmjoin::{PmAreaSizes, Violation, join};

const MCU_FACTS: &str = include_str!("golden/mcu-facts-ref.tsv");
const DUMP_GOLDEN: &str = include_str!("golden/pmdir-ref.tsv");
const JOIN_GOLDEN: &str = include_str!("golden/pmdir-join-ref.tsv");
/// `dump`'s column header: `"%-8s %-8s %-10s %-8s %-8s %s"` of the six names.
const DUMP_HEADER: &str = "idx      rec_id   quota      count_a  count_b  cat\n";
const SIBLINGS: &str = "corpus:2-firmware/decrypted-siblings/";
const PM_FILES: &str = "corpus:4-pm-files/";

/// Each plaintext corpus sibling with its model's `.pm` (the model of the corpus's `INDEX.tsv`, the `.pm` of
/// `4-pm-files/` named after it); 3100b (RH-50) and 6020 (RM-30) have none there, and the two corpus images repeat
/// `rh20-04.08.bin` and `rh20-06.34.bin`.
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

fn fail(e: impl std::fmt::Display) -> Failed {
    Failed::from(e.to_string())
}

// ---------------------------------------------------------------------------------------------------------------
// The reference's two renderings

/// `dump`'s text for a found directory.
fn dump_text(d: &PmDirectory) -> String {
    let mut s = format!(
        "ids @ file 0x{:08X}   descriptors @ file 0x{:08X}   {} entries\n",
        d.ids_at,
        d.descriptors_at,
        d.len()
    );
    s.push_str(DUMP_HEADER);
    for (k, e) in d.entries.iter().enumerate() {
        let _ = writeln!(
            s,
            "{:<8} {:<8} {:<10} {:<8} {:<8} {}",
            k, e.id, e.quota, e.count_a, e.count_b, e.category
        );
    }
    s
}

fn violation_repr(v: &Violation) -> String {
    match *v {
        Violation::NoSuchId { area } => format!("({area}, 'no PM record id {area} in this image')"),
        Violation::Capacity { area, capacity, need } => {
            format!("({area}, 'count {capacity} < highest .pm index+1 {need}')")
        }
        Violation::Quota { area, quota, bytes } => format!("({area}, 'quota {quota} < .pm bytes {bytes}')"),
    }
}

/// `join`'s text after `dump`'s header line.
fn join_text(d: &PmDirectory, areas: &PmAreaSizes) -> String {
    let j = join(d, areas);
    let mut s = String::new();
    for (area, recs) in areas {
        let max = recs.keys().next_back().copied().unwrap_or(0);
        let bytes: usize = recs.values().sum();
        let what = u16::try_from(*area).ok().and_then(|id| d.get(id)).map_or_else(
            || "NO SUCH RECORD ID".to_owned(),
            |e| {
                format!(
                    "record id {area}: quota {}, count {}/{}, cat {}",
                    e.quota, e.count_a, e.count_b, e.category
                )
            },
        );
        let _ = writeln!(
            s,
            "[{area}] {:2} records, max index {max:2}, {bytes:5} B  ->  {what}",
            recs.len()
        );
    }
    let bad: Vec<String> = j.violations.iter().map(violation_repr).collect();
    let exact: Vec<String> = j.exact.iter().map(|(a, c)| format!("({a}, {c})")).collect();
    let _ = writeln!(s, "\nidentity-map violations: {} [{}]", bad.len(), bad.join(", "));
    let _ = writeln!(s, "exact count matches:     {} [{}]", exact.len(), exact.join(", "));
    s
}

/// A `.pm` restore template's areas as the reference's `.pm` rule reads them: universal newlines, each line stripped,
/// `[n]` opens area `n`, `i = hex` (hex digits only, maybe none) gives index `i` of the open area the hex's length in
/// bytes (halved, rounded down); everything else is ignored.
fn read_pm(bytes: &[u8]) -> PmAreaSizes {
    let text = String::from_utf8_lossy(bytes).replace("\r\n", "\n").replace('\r', "\n");
    let mut areas = PmAreaSizes::new();
    let mut cur: Option<u32> = None;
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    for line in text.split('\n') {
        let line = line.trim();
        if let Some(n) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']'))
            && digits(n)
        {
            cur = n.parse().ok();
            if let Some(c) = cur {
                areas.entry(c).or_default();
            }
            continue;
        }
        let Some((idx, hex)) = line.split_once('=') else {
            continue;
        };
        let (idx, hex) = (idx.trim_end(), hex.trim_start());
        if digits(idx)
            && hex.bytes().all(|b| b.is_ascii_hexdigit())
            && let (Some(c), Ok(i)) = (cur, idx.parse::<u32>())
        {
            areas.entry(c).or_default().insert(i, hex.len() / 2);
        }
    }
    areas
}

// ---------------------------------------------------------------------------------------------------------------
// Where things are

/// An MCU facts input's bytes: `corpus:` inputs verified against the corpus's `SHA256SUMS`.
fn load(input: &str) -> Result<Vec<u8>, Failed> {
    if let Some(rel) = input.strip_prefix("corpus:") {
        let corpus = Corpus::open(Root::Corpus)
            .map_err(fail)?
            .ok_or_else(|| fail("the corpus vanished"))?;
        let sums = corpus.sums().map_err(fail)?;
        corpus.read_verified(rel, &sums).map_err(fail)
    } else if let Some(rel) = input.strip_prefix("dies:") {
        let p = rel.split('/').fold(dies_root().map_err(fail)?, |p, s| p.join(s));
        std::fs::read(&p).map_err(|e| fail(format!("{}: {e}", p.display())))
    } else {
        Err(fail(format!("{input}: an unknown root")))
    }
}

/// Whether `input` is there, or why not: a reason for a loud skip, or a broken cache root, which fails the test
/// (`trial::no_die`).
fn present(input: &str) -> Result<(), CacheError> {
    if let Some(rel) = input.strip_prefix("corpus:") {
        match Corpus::open(Root::Corpus) {
            Ok(Some(c)) if c.has(rel) => Ok(()),
            Ok(Some(_)) => Err(CacheError::Unavailable(format!("NGFXE_CORPUS lacks {rel}"))),
            _ => Err(CacheError::Unavailable("NGFXE_CORPUS".to_owned())),
        }
    } else if let Some(rel) = input.strip_prefix("dies:") {
        match dies_root() {
            Err(e @ CacheError::Usage(_)) => Err(e),
            Ok(d) if rel.split('/').fold(d.clone(), |p, s| p.join(s)).is_file() => Ok(()),
            _ => Err(CacheError::Unavailable(
                "ngfxe's dies (NGFXE_CACHE's dies/, `ngfxe factory build`)".to_owned(),
            )),
        }
    } else {
        Err(CacheError::Unavailable(format!("{input}: an unknown root")))
    }
}

// ---------------------------------------------------------------------------------------------------------------
// The checks

fn check_dump(input: &str, golden: Option<&str>, c: &mut Checks) -> Result<(), Failed> {
    let bytes = load(input)?;
    let found = pmdir::find(&bytes);
    let measured = match &found {
        Some(d) => format!(
            "{input}\tyes\t0x{:08X}\t0x{:08X}\t{}\t{}",
            d.ids_at,
            d.descriptors_at,
            d.len(),
            sha16(dump_text(d))
        ),
        None => format!("{input}\tno\t-\t-\t-\t-"),
    };
    golden::record_line("pmdir-ref.tsv", &measured).map_err(fail)?;
    c.eq(&format!("{input}: against the golden"), Some(measured.as_str()), golden)
}

fn check_join(image: &str, pm: &str, golden: Option<&str>, c: &mut Checks) -> Result<(), Failed> {
    let bytes = load(image)?;
    let pm_bytes = load(pm)?;
    let Some(d) = pmdir::find(&bytes) else {
        // the older builds carry no directory the rule finds: nothing to join, as the reference said
        let measured = format!("{image}\t{pm}\t-\t-\t-\tno directory");
        golden::record_line("pmdir-join-ref.tsv", &measured).map_err(fail)?;
        return c.eq(
            &format!("{image} + {pm}: against the golden"),
            Some(measured.as_str()),
            golden,
        );
    };
    let areas = read_pm(&pm_bytes);
    let j = join(&d, &areas);
    let text = join_text(&d, &areas);
    let measured = format!(
        "{image}\t{pm}\t{}\t{}\t{}\t{}",
        areas.len(),
        j.violations.len(),
        j.exact.len(),
        sha16(&text)
    );
    golden::record_line("pmdir-join-ref.tsv", &measured).map_err(fail)?;
    c.eq(
        &format!("{image} + {pm}: against the golden"),
        Some(measured.as_str()),
        golden,
    )
}

fn main() {
    let dumps: BTreeMap<String, String> = golden::table(DUMP_GOLDEN, "input")
        .map(|r| (r[0].to_owned(), r.join("\t")))
        .collect();
    let joins: BTreeMap<(String, String), String> = golden::table(JOIN_GOLDEN, "image")
        .map(|r| ((r[0].to_owned(), r[1].to_owned()), r.join("\t")))
        .collect();
    let inputs: Vec<String> = golden::mcu_facts(MCU_FACTS).into_iter().map(|r| r.input).collect();
    let mut trials = Vec::new();

    // the goldens list exactly the MCU facts' inputs and the pairs
    {
        let facts: BTreeSet<String> = inputs.iter().cloned().collect();
        let listed: BTreeSet<String> = dumps.keys().cloned().collect();
        let pairs: BTreeSet<(String, String)> = PAIRS
            .iter()
            .map(|(i, p)| (format!("{SIBLINGS}{i}"), format!("{PM_FILES}{p}")))
            .collect();
        let joined: BTreeSet<(String, String)> = joins.keys().cloned().collect();
        trials.push(Trial::test(
            "pmdir: the goldens list the MCU facts' inputs and the pairs",
            move || {
                let mut c = Checks::new("pmdir goldens");
                c.eq("dump inputs", listed, facts)?;
                c.eq("join pairs", joined, pairs)?;
                c.finish()
            },
        ));
    }

    for input in inputs {
        let name = format!("pmdir dump: {input}");
        match present(&input) {
            Err(why) => trials.push(trial::no_die(&name, &why)),
            Ok(()) => {
                let golden = dumps.get(&input).cloned();
                trials.push(Trial::test(name.clone(), move || {
                    let mut c = Checks::new(&name);
                    check_dump(&input, golden.as_deref(), &mut c)?;
                    c.finish()
                }));
            }
        }
    }

    for (image, pm) in PAIRS {
        let (image, pm) = (format!("{SIBLINGS}{image}"), format!("{PM_FILES}{pm}"));
        let name = format!("pmdir join: {image} + {pm}");
        match present(&image).and_then(|()| present(&pm)) {
            Err(why) => trials.push(trial::no_die(&name, &why)),
            Ok(()) => {
                let golden = joins.get(&(image.clone(), pm.clone())).cloned();
                trials.push(Trial::test(name.clone(), move || {
                    let mut c = Checks::new(&name);
                    check_join(&image, &pm, golden.as_deref(), &mut c)?;
                    c.finish()
                }));
            }
        }
    }

    trial::run(trials);
}
