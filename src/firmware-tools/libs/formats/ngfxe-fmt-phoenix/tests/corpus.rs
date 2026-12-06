// SPDX-License-Identifier: MPL-2.0

//! Every corpus file that carries a Phoenix header, walked by this crate, against `tests/golden/fls-walk.tsv`
//! (hash-only, keyed by input SHA-256; recorded beside the reference tools' container walker, which walked every corpus
//! container identically).
//!
//! The golden hashes the walk's canonical text: the header (`kind`, `L`, `N`, the tokens walked, where the walk ended,
//! the payload start), one line per token (id, offset, length, a SHA-256 prefix of its value), one line per record
//! (type, offset, payload length, address and end, the stored data sum and its verdict, the stored header sum and its
//! verdict), and the totals (records, bad header sums, bad data sums, trailing bytes). An input on which the reference
//! tools' walk differed is a documented defect: its golden verdict names a defect that the repository's
//! `tests/golden/python-defects.md` lists with the input's SHA-256; every other input agreed exactly.
//!
//! Also held: the set of distinct containers the corpus holds (a container that appears or vanishes fails), every
//! container's integrity (both sums on every record, the token walk, the record walk to EOF), and the 8-byte
//! `algerase.fia` markers recognised as `phoenix.a1`.

#![allow(clippy::disallowed_methods, clippy::disallowed_types)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::io::Read;
use std::path::Path;

use ngfxe_digest::sha256_hex;
use ngfxe_fmt_phoenix::header::{ALGERASE, Kind, sniff};
use ngfxe_fmt_phoenix::{Body, FlashContent, Phoenix};
use ngfxe_fw_core::{CheckKind, Limits, Outcome, Verdict};
use ngfxe_testkit::golden;
use ngfxe_testkit::sums::sha16;
use ngfxe_testkit::trial::{self, Checks, Failed};
use ngfxe_testkit::{Corpus, Root, files};

const GOLDEN: &str = include_str!("golden/fls-walk.tsv");
const DEFECTS: &str = include_str!("../../../../../../tests/golden/python-defects.md");
const RECORD: &str = "fls-walk.tsv";

fn fail(e: impl std::fmt::Display) -> Failed {
    Failed::from(e.to_string())
}

fn kind_name(k: Kind) -> String {
    format!("{:02X}", k.byte())
}

/// The canonical text of this crate's walk of `data`.
fn ours(data: &[u8]) -> Result<String, String> {
    let p = Phoenix::parse(data, &Limits::desktop()).map_err(|e| format!("error: {e}"))?;
    let mut t = String::new();
    let _ = writeln!(
        t,
        "kind={} L={} N={} walked={} walk_end={} data_start={}",
        kind_name(p.kind),
        p.header.l,
        p.header.n,
        p.tokens.tokens.len(),
        p.tokens.end,
        p.header.payload_at()
    );
    for tok in &p.tokens.tokens {
        let v = tok.bytes(&p.head);
        let _ = writeln!(t, "T {:02X} {} {} {}", tok.id, tok.at, v.len(), sha16(v));
    }
    let (mut bad_h, mut bad_d) = (0, 0);
    for r in p.records() {
        let (addr, end) = match r.body {
            Body::Flash { address } => (
                format!("{address:08X}"),
                format!("{:08X}", u64::from(address) + r.len()),
            ),
            _ => ("-".to_owned(), "-".to_owned()),
        };
        let (dsum, dok) = match r.dsum {
            ngfxe_fmt_phoenix::record::DataSum::Twos(s) => (format!("{:02X}", s.stored), u8::from(s.ok())),
            ngfxe_fmt_phoenix::record::DataSum::Xor16(s) => (format!("{:04X}", s.stored), u8::from(s.ok())),
            ngfxe_fmt_phoenix::record::DataSum::None => ("-".to_owned(), 1),
        };
        bad_h += u32::from(!r.hsum.ok());
        bad_d += u32::from(dok == 0);
        let _ = writeln!(
            t,
            "R {:02X} {} {} {addr} {end} {dsum} {dok} {:02X} {}",
            r.ty,
            r.at,
            r.len(),
            r.hsum.stored,
            u8::from(r.hsum.ok())
        );
    }
    let trailing = p.records.as_ref().map_or(0, |w| p.len - w.end);
    let _ = writeln!(
        t,
        "= records={} bad_h={bad_h} bad_d={bad_d} trailing={trailing}",
        p.records().len()
    );
    Ok(t)
}

// ---------------------------------------------------------------------------------------------------------------
// The golden and the defect list

#[derive(Clone, Debug)]
struct Row {
    sha256: String,
    size: u64,
    kind: String,
    instances: usize,
    walk: String,
    verdict: String,
    path: String,
}

fn golden() -> Vec<Row> {
    GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("sha256\t") && !l.trim().is_empty())
        .map(|l| {
            let f: Vec<&str> = l.split('\t').collect();
            Row {
                sha256: f[0].to_owned(),
                size: f[1].parse().unwrap(),
                kind: f[2].to_owned(),
                instances: f[3].parse().unwrap(),
                walk: f[4].to_owned(),
                verdict: f[5].to_owned(),
                path: f[6].to_owned(),
            }
        })
        .collect()
}

/// `(sha256, defect id)` rows of `python-defects.md`'s inputs table of the reference container walker.
fn listed_defects() -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut in_fls = false;
    for l in DEFECTS.lines() {
        if l.starts_with('`') && l.contains("--json --records") && l.trim_end().ends_with(':') {
            in_fls = true;
            continue;
        }
        if in_fls && l.starts_with('`') && l.trim_end().ends_with(':') {
            in_fls = false;
        }
        if !in_fls || !l.starts_with("| `") {
            continue;
        }
        let cells: Vec<&str> = l.split('|').map(str::trim).collect();
        if let (Some(sha), Some(id)) = (cells.get(1), cells.get(3)) {
            out.insert(sha.trim_matches('`').to_owned(), (*id).to_owned());
        }
    }
    out
}

// ---------------------------------------------------------------------------------------------------------------
// The corpus

/// A distinct container of the corpus: its bytes' SHA-256, size, every path it lives at.
struct Input {
    sha256: String,
    size: u64,
    paths: Vec<String>,
}

fn head9(p: &Path) -> Option<[u8; 9]> {
    let mut f = std::fs::File::open(p).ok()?;
    let mut b = [0u8; 9];
    f.read_exact(&mut b).ok()?;
    Some(b)
}

/// Every file of the corpus with a Phoenix header (and every `algerase.fia` marker), grouped by content.
fn inventory(corpus: &Corpus) -> Result<(Vec<Input>, Vec<String>), Failed> {
    let sums = corpus.sums().map_err(fail)?;
    let mut by_sha: BTreeMap<String, Input> = BTreeMap::new();
    let mut algerase = Vec::new();
    for (rel, path) in files::walk(corpus.dir()).map_err(fail)? {
        let size = std::fs::metadata(&path).map_err(fail)?.len();
        if size == ALGERASE.len() as u64 {
            if std::fs::read(&path).map_err(fail)? == ALGERASE {
                algerase.push(rel);
            }
            continue;
        }
        let Some(h) = head9(&path) else { continue };
        if sniff(&h, size).is_none() {
            continue;
        }
        let bytes = corpus.read_verified(&rel, &sums).map_err(fail)?;
        let sha = sha256_hex(&bytes).to_string();
        by_sha
            .entry(sha.clone())
            .or_insert_with(|| Input {
                sha256: sha,
                size,
                paths: Vec::new(),
            })
            .paths
            .push(rel);
    }
    Ok((by_sha.into_values().collect(), algerase))
}

fn check_all(corpus: &Corpus, c: &mut Checks) -> Result<(), Failed> {
    let rows = golden();
    let defects = listed_defects();
    let (inputs, algerase) = inventory(corpus)?;
    c.ok("the algerase.fia markers", !algerase.is_empty())?;
    for rel in &algerase {
        let p = Phoenix::parse(&ALGERASE, &Limits::desktop()).map_err(fail)?;
        c.eq(
            &format!("{rel}: the erase marker"),
            p.role,
            FlashContent::EraseAlgorithm,
        )?;
    }

    // measure every container first (and record its golden line), then hold each against the golden
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    let mut measured = Vec::new();
    for inp in &inputs {
        let bytes = std::fs::read(corpus.path(&inp.paths[0])).map_err(fail)?;
        let walk = ours(&bytes).map_err(fail)?;
        let p = Phoenix::parse(&bytes, &Limits::desktop()).map_err(fail)?;
        let kind = kind_name(p.kind);
        *kinds.entry(kind.clone()).or_default() += inp.paths.len();
        // the verdict column, the reference walker's, was recorded with the row and cannot be made again: a
        // re-recording keeps each row's, and writes `?` for a container the golden does not list (its check below then
        // fails)
        let verdict = rows
            .iter()
            .find(|r| r.sha256 == inp.sha256)
            .map_or("?", |r| r.verdict.as_str());
        golden::record_line(RECORD, &golden_line(inp, &kind, &walk, verdict)).map_err(fail)?;
        measured.push((inp, kind, walk, p));
    }
    for (inp, kind, walk, p) in &measured {
        let g = rows
            .iter()
            .find(|r| r.sha256 == inp.sha256)
            .ok_or_else(|| fail(format!("{}: a container the golden does not list", inp.paths[0])))?;
        c.eq(&format!("{}: size", g.path), inp.size, g.size)?;
        c.eq(&format!("{}: kind", g.path), kind, &g.kind)?;
        c.eq(&format!("{}: instances", g.path), inp.paths.len(), g.instances)?;
        c.eq(&format!("{}: our walk", g.path), sha16(walk), g.walk.clone())?;
        if g.verdict != "same" {
            c.eq(
                &format!("{}: the defect is listed", g.path),
                defects.get(&inp.sha256),
                Some(&g.verdict),
            )?;
        }
        // integrity: every container of the corpus is intact
        c.eq(&format!("{}: outcome", g.path), p.outcome(), Outcome::Supported)?;
        for ck in &p.checks {
            if matches!(
                ck.kind,
                CheckKind::FlsTokenCount | CheckKind::FlsHeaderSum | CheckKind::FlsDataSum | CheckKind::ChainToEof
            ) {
                c.eq(&format!("{}: {:?}", g.path, ck.kind), ck.verdict, Verdict::Pass)?;
            }
        }
    }
    let found: BTreeSet<&str> = inputs.iter().map(|i| i.sha256.as_str()).collect();
    let listed: BTreeSet<&str> = rows.iter().map(|r| r.sha256.as_str()).collect();
    c.eq("the golden lists exactly the corpus's containers", found, listed)?;
    golden::record_line(
        "fls-walk.summary",
        &format!(
            "{} distinct containers ({} files: {kinds:?})",
            inputs.len(),
            inputs.iter().map(|i| i.paths.len()).sum::<usize>(),
        ),
    )
    .map_err(fail)
}

fn golden_line(inp: &Input, kind: &str, walk: &str, verdict: &str) -> String {
    format!(
        "{}\t{}\t{kind}\t{}\t{}\t{verdict}\t{}",
        inp.sha256,
        inp.size,
        inp.paths.len(),
        sha16(walk),
        inp.paths[0]
    )
}

fn main() {
    let label = "fls walk: every corpus container walked as recorded, or a listed defect";
    let trials = vec![trial::root_trial(label, Root::Corpus, &[], check_all)];
    trial::run(trials);
}
