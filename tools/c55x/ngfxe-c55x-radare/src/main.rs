// SPDX-License-Identifier: MPL-2.0

//! The Lead3 decoder against a stock radare2 run out of process, every instruction start put in a category.
//! `cargo xtask dsp r2-compare` runs it; the decoder is `ngfxe-isa-c55x`'s. The comparison covers each tested build's
//! reached code (the descent from the vectors and through the switch and function tables, `ngfxe-fw-analyze::c55x`) and
//! its linear sweep (the region decoded linearly from the vector table). At every instruction start of either set, both
//! decoders read the same bytes at the same address, and the comparison layer ([`compare`](mod@compare)) puts the pair
//! in a [`Category`]: agreement by its exact canonical rules, a documented category (radare2's gaps; the bytes the
//! manual gives no instruction), or one of the classes to triage (`r2-invalid`, `length`, `mnemonic`, `operands`).
//!
//! **A separate crate, never a binary of the N-version reference**: the comparison is built on the product's
//! decoder, which `ngfxe-c55x-ref` must never reach (`repo-policy.toml` `[layers.forbidden]`), and a package's
//! binaries share its dependencies. Nor is it a module of xtask, which links no decoder.
//!
//! **radare2's known gaps are categories of this layer, never patches to radare2**, each shown on
//! synthetic bytes by `--synthetic N` (N seeded samples of every row, encoded by the crate's own encoder:
//! [`synthetic`]). Where an instruction sets bits its row reserves (`x`), radare2 also reads it with them cleared, and
//! a disagreement that goes with the bits is radare2's (`r2-reserved-bits`).
//!
//! radare2 is found and run by [`r2`](mod@r2): stock, with the settings its docs give, its own map list checked.
//! It is never vendored: it is LGPL-3.0 and a facts-only tool
//! (`CONTRIBUTING.md#data-and-the-clean-room`). Without it, the verb and the long tier's step skip loudly and say how
//! to install it. What radare2 prints is tool output over firmware bytes. The report prints counts and the first
//! examples of each category to the terminal and writes nothing into the tree. The region bytes go to a temporary
//! directory, which the verb removes afterwards; `--keep DIR` (a directory outside every git tree) keeps them, the
//! scripts and a TSV of every start's reading for triage.
//!
//! **The builds and their dies are the trials'**: the builds the trials run on, from the catalogue
//! (`ngfxe_trial_builds::builds`), each on the die the test kit's resolver gives (`ngfxe_testkit::corpus::die`: the newest
//! factory revision's in `NGFXE_CACHE`).
//!
//! ```text
//! ngfxe-c55x-radare r2-compare [--build B]... [--examples N] [--keep DIR] [--synthetic N]
//! ngfxe-c55x-radare r2-compare --gate      the long tier's step: both comparisons, failing on any start outside
//!                                          agreement and the documented categories
//! ```
//!
//! Exit 0: the comparison holds, or was skipped (the report's closing line says which); 1: a finding; 2: usage, or what
//! stopped it.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "a program: it prints its report and its usage"
)]

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::{Display, Write as _};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use anyhow::{Context, Result, bail};
use ngfxe_bytes::hex::HexUpper;
use ngfxe_fw_analyze::c55x::{Options, coverage, descend_with_tables};
use ngfxe_fw_mcu::dsp::{Flash, Program, dsp_image};
use ngfxe_isa_c55x::decode::{Form, Insn, Unknown};
use ngfxe_isa_c55x::table::ROWS;
use ngfxe_testkit::report::Report;

mod compare;
mod r2;
mod synthetic;

use compare::{Category, classify, ours};
use r2::INSTALL;

/// One comparison's tally: the counts per category and the first examples of each.
#[derive(Default)]
struct Tally {
    counts: BTreeMap<Category, u64>,
    examples: BTreeMap<Category, Vec<String>>,
}

impl Tally {
    fn add(&mut self, c: Category, example: impl FnOnce() -> String, keep: usize) {
        *self.counts.entry(c).or_default() += 1;
        let ex = self.examples.entry(c).or_default();
        if !c.known() && ex.len() < keep || c.known() && c != Category::Agree && ex.len() < keep.min(2) {
            ex.push(example());
        }
    }

    fn total(&self) -> u64 {
        self.counts.values().sum()
    }

    fn line(&self) -> String {
        let mut s = format!("{} starts:", self.total());
        for c in Category::ALL {
            if let Some(n) = self.counts.get(&c) {
                let _ = write!(s, " {} {n}", c.name());
            }
        }
        s
    }

    fn untriaged(&self) -> u64 {
        self.counts.iter().filter(|(c, _)| !c.known()).map(|(_, n)| n).sum()
    }
}

/// The builds compared: the ones the trials run on, in the catalogue's order (`ngfxe_trial_builds::builds`), `only` if
/// given.
fn builds(only: &[String]) -> Vec<&'static str> {
    ngfxe_trial_builds::builds()
        .trialled()
        .ids()
        .into_iter()
        .filter(|id| only.is_empty() || only.iter().any(|o| o == id))
        .collect()
}

/// The directory the region bytes go to: a temporary one, removed when dropped, or `--keep`'s, kept.
struct Scratch {
    dir: PathBuf,
    keep: bool,
}

impl Scratch {
    /// `--keep`'s directory (`kept`), kept, else a temporary `ngfxe-<tag>-<pid>`; made either way (`what` names it
    /// when it cannot be).
    fn new(kept: Option<&Path>, tag: &str, what: &'static str) -> Result<Scratch> {
        let dir = match kept {
            Some(d) => Scratch {
                dir: d.to_path_buf(),
                keep: true,
            },
            None => Scratch {
                dir: std::env::temp_dir().join(format!("ngfxe-{tag}-{}", std::process::id())),
                keep: false,
            },
        };
        std::fs::create_dir_all(&dir.dir).context(what)?;
        Ok(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        if !self.keep {
            let _ = std::fs::remove_dir_all(&self.dir);
        }
    }
}

/// radare2's readings of `variants` (an address and bytes each: an instruction with its reserved bits cleared), each
/// laid out in a region of its own at [`synthetic::STRIDE`] bytes from the last, keyed by the address it stands for.
fn cleared_readings(
    r2: &Path,
    dir: &Path,
    tag: &str,
    variants: &[(u32, Vec<u8>)],
) -> Result<BTreeMap<u32, (u32, String)>> {
    if variants.is_empty() {
        return Ok(BTreeMap::new());
    }
    let bytes = synthetic::region(variants.iter().map(|(_, b)| b.as_slice()));
    let addrs = synthetic::addresses(variants.len());
    let read = r2::read(r2, dir, tag, synthetic::BASE, &bytes, &addrs)?;
    Ok(variants
        .iter()
        .zip(&addrs)
        .filter_map(|((a, _), r)| read.get(r).map(|v| (*a, v.clone())))
        .collect())
}

/// One start's row of the readings' TSV, with its newline: the set, the address, the bytes (`hex`), the category, the
/// row, our length, ours, radare2's size and text.
fn tsv_row(set: &str, a: u32, hex: &str, c: Category, row: impl Display, insn: &Insn, theirs: (u32, &str)) -> String {
    let (size, text) = theirs;
    format!(
        "{set}\t{a:06X}\t{hex}\t{}\t{row}\t{}\t{}\t{size}\t{text}\n",
        c.name(),
        insn.len,
        ours(insn, a)
    )
}

/// The comparison of one build: (reached, swept) tallies; with `dump`, every start's reading goes to
/// `<dir>/<build>.tsv` (set, address, bytes, category, row, our length, ours, radare2's size, radare2's text).
fn compare_build(r2: &Path, dir: &Path, build: &str, image: &[u8], keep: usize, dump: bool) -> Result<(Tally, Tally)> {
    let d = dsp_image(image).with_context(|| format!("{build}: the DSP image"))?;
    let flash = Flash::of(image).with_context(|| format!("{build}: the DSP region"))?;
    let program = Program::new(flash, &d.boot.sections);
    let seeds: Vec<u32> = d.vectors.iter().map(|v| v.target).collect();
    let (reach, _) = descend_with_tables(&program, &seeds, &Options::LEAD3, d.boot.cinit.as_ref());
    let sweep = coverage::linear(&flash);
    // the regions radare2 reads: the flash window, then each copied section at its run-time address
    let (lo, hi) = flash.region().program();
    let mut regions: Vec<(u32, u32)> = vec![(lo, hi)];
    regions.extend(program.sections().iter().map(|s| (s.dst, s.dst.wrapping_add(s.len))));
    let region_of = |a: u32| regions.iter().rposition(|&(l, h)| a >= l && a < h);
    let mut wanted: Vec<BTreeSet<u32>> = vec![BTreeSet::new(); regions.len()];
    let insns: Vec<(u32, Insn, bool)> = reach
        .sites
        .iter()
        .map(|(a, s)| (*a, s.insn, true))
        .chain(sweep.iter().map(|(a, i)| (*a, *i, false)))
        .collect();
    for (a, _, _) in &insns {
        if let Some(r) = region_of(*a) {
            wanted[r].insert(*a);
        }
    }
    let mut read: BTreeMap<u32, (u32, String)> = BTreeMap::new();
    for (k, &(l, h)) in regions.iter().enumerate() {
        if wanted[k].is_empty() {
            continue;
        }
        let bytes = program.code(l).unwrap_or(&[]);
        let bytes = bytes.get(..(h - l) as usize).unwrap_or(bytes);
        let addrs: Vec<u32> = wanted[k].iter().copied().collect();
        read.append(&mut r2::read(r2, dir, &format!("{build}-{k}"), l, bytes, &addrs)?);
    }
    // the instructions with reserved bits set, read again with them cleared
    let mut seen = BTreeSet::new();
    let variants: Vec<(u32, Vec<u8>)> = insns
        .iter()
        .filter(|(a, _, _)| seen.insert(*a))
        .filter_map(|(a, i, _)| compare::cleared(i, program.code(*a).unwrap_or(&[])).map(|b| (*a, b)))
        .collect();
    let clear = cleared_readings(r2, dir, &format!("{build}-x"), &variants)?;
    let (mut reached, mut swept) = (Tally::default(), Tally::default());
    let mut tsv = String::new();
    for (a, insn, in_reach) in &insns {
        if matches!(insn.form, Form::Unknown(Unknown::Truncated(_))) {
            continue;
        }
        let Some((size, text)) = read.get(a) else { continue };
        let code = program.code(*a).unwrap_or(&[]);
        let x = clear.get(a).map(|(s, t)| (*s, t.as_str()));
        let c = classify(insn, code, *a, *size, text, x);
        let shown = u32::from(insn.len).max(*size) as usize;
        let bytes = HexUpper(code.get(..shown).unwrap_or(code)).to_string();
        let ex = || {
            format!(
                "{:<22} {a:06X} {bytes:<16} ours: {} | r2 ({size}): {text}",
                c.name(),
                ours(insn, *a)
            )
        };
        if dump {
            let set = if *in_reach { "reached" } else { "swept" };
            let row = insn.known().map_or(-1, |k| i32::from(k.row));
            tsv.push_str(&tsv_row(set, *a, &bytes, c, row, insn, (*size, text)));
        }
        if *in_reach {
            reached.add(c, ex, keep);
        } else {
            swept.add(c, ex, keep);
        }
    }
    if dump {
        std::fs::write(dir.join(format!("{build}.tsv")), tsv).context("the readings' TSV")?;
    }
    Ok((reached, swept))
}

/// The comparison over the builds with a die; `None` when radare2 is not found. `kept`: `--keep`'s directory.
fn compare(only: &[String], keep: usize, kept: Option<&Path>, report: &mut Report) -> Result<Option<(u64, u64)>> {
    let Some(r2) = r2::find() else {
        return Ok(None);
    };
    report.note(format!("radare2: {} ({})", r2.display(), r2::version(&r2)));
    let dir = Scratch::new(kept, "a2r", "the region bytes' directory")?;
    let (mut total, mut untriaged) = (0, 0);
    for build in builds(only) {
        let Some(die) = ngfxe_testkit::corpus::die(build) else {
            report.note(format!("{build}: no die in NGFXE_CACHE (skipped)"));
            continue;
        };
        let image = std::fs::read(&die).with_context(|| format!("{}", die.display()))?;
        let (reached, swept) = compare_build(&r2, &dir.dir, build, &image, keep, kept.is_some())?;
        for (set, t) in [("reached", &reached), ("swept", &swept)] {
            report.note(format!("{build} {set}: {}", t.line()));
            for c in Category::ALL {
                for e in t.examples.get(&c).into_iter().flatten() {
                    report.note(format!("  {e}"));
                }
            }
            total += t.total();
            untriaged += t.untriaged();
        }
    }
    Ok(Some((total, untriaged)))
}

/// The seed of the synthetic samples.
const SYNTHETIC_SEED: u64 = 0x0A20_D113;

/// `--synthetic`: radare2 over `per_row` seeded samples of every row ([`synthetic`]), each category's rows and first
/// examples; `None` when radare2 is not found.
fn synthetic_run(per_row: usize, keep: usize, kept: Option<&Path>, report: &mut Report) -> Result<Option<(u64, u64)>> {
    let Some(r2) = r2::find() else {
        return Ok(None);
    };
    let dir = Scratch::new(kept, "a2r-synthetic", "the synthetic bytes' directory")?;
    let samples = synthetic::samples(per_row, SYNTHETIC_SEED, true);
    let bytes = synthetic::region(samples.iter().map(|s| s.bytes.as_slice()));
    let addrs = synthetic::addresses(samples.len());
    let read = r2::read(&r2, &dir.dir, "synthetic", synthetic::BASE, &bytes, &addrs)?;
    let variants: Vec<(u32, Vec<u8>)> = addrs
        .iter()
        .enumerate()
        .filter_map(|(i, &a)| {
            let at = i * synthetic::STRIDE;
            let insn = ngfxe_isa_c55x::decode(&bytes[at..]);
            compare::cleared(&insn, &bytes[at..]).map(|b| (a, b))
        })
        .collect();
    let clear = cleared_readings(&r2, &dir.dir, "synthetic-x", &variants)?;
    let mut by: BTreeMap<(Category, usize), (u64, Vec<String>)> = BTreeMap::new();
    let mut tally = Tally::default();
    let mut tsv = String::new();
    for (i, s) in samples.iter().enumerate() {
        let a = addrs[i];
        let at = i * synthetic::STRIDE;
        let insn = ngfxe_isa_c55x::decode(&bytes[at..]);
        let Some((size, text)) = read.get(&a) else { continue };
        let x = clear.get(&a).map(|(s, t)| (*s, t.as_str()));
        let c = classify(&insn, &bytes[at..], a, *size, text, x);
        let hex =
            HexUpper(&bytes[at..at + usize::from(insn.len).max(*size as usize).min(synthetic::STRIDE)]).to_string();
        let line = format!(
            "{:<22} row {:<3} {hex:<16} ours: {} | r2 ({size}): {text}",
            c.name(),
            s.row,
            ours(&insn, a)
        );
        if kept.is_some() {
            tsv.push_str(&tsv_row("synthetic", a, &hex, c, s.row, &insn, (*size, text)));
        }
        let e = by.entry((c, s.row)).or_default();
        e.0 += 1;
        if e.1.len() < keep {
            e.1.push(line.clone());
        }
        tally.add(c, || line, 0);
    }
    if kept.is_some() {
        std::fs::write(dir.dir.join("synthetic.tsv"), tsv).context("the synthetic TSV")?;
    }
    report.note(format!("synthetic: {} samples: {}", samples.len(), tally.line()));
    for ((c, row), (n, ex)) in &by {
        // each documented category's rows only when examples are asked for; the untriaged ones always
        if *c == Category::Agree || (c.known() && keep == 0) {
            continue;
        }
        report.note(format!("  {} row {row} ({}): {n}", c.name(), ROWS[*row].syntax));
        for e in ex {
            report.note(format!("    {e}"));
        }
    }
    Ok(Some((tally.total(), tally.untriaged())))
}

/// `--keep`'s directory, refused inside a git tree, this checkout or any other (checked before anything is created):
/// what it holds is firmware bytes and tool output over them.
fn keep_dir(dir: &str) -> Result<PathBuf> {
    let d = std::path::absolute(dir).with_context(|| format!("--keep {dir}"))?;
    // the nearest existing ancestor, resolved, and the rest of the path after it
    let mut base = d.as_path();
    let mut rest = Vec::new();
    while !base.exists() {
        let (Some(parent), Some(name)) = (base.parent(), base.file_name()) else {
            bail!("--keep {dir}: no existing ancestor");
        };
        rest.push(name.to_owned());
        base = parent;
    }
    let mut resolved = base.canonicalize()?;
    resolved.extend(rest.iter().rev());
    if ngfxe_testkit::scratch::inside_git_tree(&resolved) {
        bail!("--keep {dir}: inside a git work tree; firmware bytes stay out of it");
    }
    std::fs::create_dir_all(&resolved).with_context(|| format!("--keep {dir}"))?;
    Ok(resolved)
}

/// The command line (the module's docs), as `cargo xtask dsp` hands it over: the report, or what stopped it.
const USAGE: &str =
    "usage: cargo xtask dsp r2-compare [--build B]... [--examples N] [--keep DIR] [--synthetic N] | --gate";

/// `r2-compare [--build B]... [--examples N] [--keep DIR] [--synthetic N]`, or `--gate` alone: the long tier's step
/// ([`gate`]).
fn run(rest: &[String]) -> Result<Report> {
    let Some(("r2-compare", args)) = rest.split_first().map(|(c, r)| (c.as_str(), r)) else {
        bail!(USAGE);
    };
    let (mut only, mut keep, mut kept, mut synth) = (Vec::new(), 5, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--gate" if args.len() == 1 => return gate(),
            "--build" => only.push(it.next().cloned().context(USAGE)?),
            "--examples" => keep = it.next().and_then(|n| n.parse().ok()).context(USAGE)?,
            "--keep" => kept = Some(keep_dir(it.next().context(USAGE)?)?),
            "--synthetic" => synth = Some(it.next().and_then(|n| n.parse().ok()).context(USAGE)?),
            _ => bail!(USAGE),
        }
    }
    let mut report = Report::new("dsp r2-compare");
    if let Some(per_row) = synth {
        match synthetic_run(per_row, keep, kept.as_deref(), &mut report)? {
            None => report.skipped = Some(format!("SKIPPED: radare2 not found; {INSTALL}")),
            Some(counts) => judge(&mut report, "synthetic samples", counts),
        }
        return Ok(report);
    }
    match compare(&only, keep, kept.as_deref(), &mut report)? {
        None => {
            report.skipped = Some(format!(
                "SKIPPED (the radare2 comparison did not run): radare2 not found; {INSTALL}"
            ))
        }
        Some(counts) => judge(&mut report, "instruction starts", counts),
    }
    Ok(report)
}

/// The program: the report printed, its verdict the exit code (the module's docs).
fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(report) => {
            print!("{report}");
            ExitCode::from(u8::from(!report.ok()))
        }
        Err(e) => {
            eprintln!("xtask: error: {e:#}");
            ExitCode::from(2)
        }
    }
}

/// The verdict on `(total, untriaged)` compared `what`: a finding when any lies outside agreement and the documented
/// categories — a class to triage against the manual (`r2-invalid`, `length`, `mnemonic`, `operands`).
fn judge(report: &mut Report, what: &str, (total, untriaged): (u64, u64)) {
    report.note(format!(
        "{total} {what} compared, {untriaged} outside agreement and the documented categories"
    ));
    if untriaged > 0 {
        report.fail(format!(
            "{untriaged} {what} outside agreement and the documented categories: a class to triage against the \
             manual (`cargo xtask dsp r2-compare --examples 20`)"
        ));
    }
}

/// The samples a row the long tier's step reads (`--synthetic`'s evidence, kept short).
const GATE_SAMPLES: usize = 16;

/// The long tier's step: the firmware comparison and the synthetic samples, each failing on a start outside agreement
/// and the documented categories; a loud skip without radare2 or without any die.
fn gate() -> Result<Report> {
    let mut report = Report::new("dsp r2-compare");
    match compare(&[], 0, None, &mut report)? {
        None => {
            report.skipped = Some(format!("radare2 not found; {INSTALL}"));
            return Ok(report);
        }
        Some((0, _)) => {
            report.skipped = Some("no build's die in NGFXE_CACHE".to_owned());
            return Ok(report);
        }
        Some(counts) => judge(&mut report, "instruction starts", counts),
    }
    if let Some(counts) = synthetic_run(GATE_SAMPLES, 0, None, &mut report)? {
        judge(&mut report, "synthetic samples", counts);
    }
    Ok(report)
}

#[cfg(test)]
mod tests {
    use ngfxe_testkit::corpus::repo_root;
    use ngfxe_testkit::scratch::TempDir;

    use super::keep_dir;

    /// `--keep` refuses a folder in any git work tree, a clone beside this checkout as much as the checkout, and takes
    /// one outside every tree.
    #[test]
    fn keep_refuses_a_folder_inside_any_git_tree() {
        let tmp = TempDir::new("radare-keep").unwrap();
        std::fs::create_dir_all(tmp.path().join("clone/.git")).unwrap();
        for inside in [tmp.path().join("clone/kept"), repo_root().join("kept")] {
            let why = keep_dir(&inside.display().to_string()).unwrap_err().to_string();
            assert!(
                why.ends_with(": inside a git work tree; firmware bytes stay out of it"),
                "{why}"
            );
            assert!(!inside.exists(), "{}", inside.display());
        }
        let outside = tmp.path().join("kept");
        let made = keep_dir(&outside.display().to_string()).unwrap();
        assert_eq!(made, outside.canonicalize().unwrap());
    }
}
