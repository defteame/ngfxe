// SPDX-License-Identifier: MPL-2.0

//! The laid dies: the Rust laying of every build and variant in `support/laid_dies.rs` against the key-free golden
//! recorded on the reference implementation (`golden/laid-dies-ref.tsv`), which cannot be recorded again. Loud skips
//! (`ngfxe_testkit::trial`) where an input is absent.
//!
//! Per laying: the inputs and the die's SHA-256 are the golden's; the lines have the laying's shape (the flash line
//! exactly for a whole die, a `pmm` line with `--pmm`, a `ppm` line with `--ppm`); the check after the attach holds;
//! the laid die's MCU span digests as the build's MCU image (a language pack or a PMM never moves it); a whole die
//! comes back as it went in; the factory's `--steps 0` PPM lay is its own `laid.nor`.
//!
//! On the golden alone (never skipped): every build and variant has its row; the factory's die re-laid is the fresh
//! laying on every build (the factory writes only in the PMM and the window); `final` is the die of the goldens'
//! `_dies` (their shards, `tests/golden/scenarios/`); 04.08 with PPM `g` and no PMM is the measured static die (sha16
//! `4cab66b04dd29b73`, made alike by the reference tools' die builder and an independent assembly), so the static die's
//! builder inherits it as a check.
//!
//! The builds are the six the reference implementation laid (the reference set). A later build has no reference laying,
//! so it has no row here; the factory's and the decrypt chain's tests cover it.

#![allow(
    clippy::disallowed_methods,
    reason = "a harness-less trial: it finds and reads the inputs"
)]

#[path = "support/laid_dies.rs"]
mod laid_dies;

use std::sync::Arc;

use laid_dies::{Part, VARIANTS, Variant};
use ngfxe_digest::sha256_hex;
use ngfxe_fw_write::lay::lay;
use ngfxe_testkit::golden::{self, LayingRow};
use ngfxe_testkit::trial::{self, Checks, Failed, Trial};

/// The goldens' shards (`tests/golden/scenarios/<family>/<menus>.json`), each with the `_dies` of its
/// builds.
fn shards() -> Vec<String> {
    let mut todo = vec![
        ngfxe_testkit::corpus::repo_root()
            .join("tests")
            .join("golden")
            .join("scenarios"),
    ];
    let mut out = Vec::new();
    while let Some(d) = todo.pop() {
        for e in std::fs::read_dir(&d).expect("the goldens' shards").flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if p.extension().is_some_and(|x| x == "json") {
                out.push(std::fs::read_to_string(&p).expect("a shard"));
            }
        }
    }
    out
}

/// `_dies`: build → SHA-256, every shard's.
fn dies() -> Vec<(String, String)> {
    let mut out = Vec::new();
    for text in shards() {
        let Some(at) = text.find("\"_dies\": {") else {
            continue;
        };
        let block = &text[at + "\"_dies\": {".len()..];
        let block = &block[..block.find('}').expect("_dies closes")];
        out.extend(block.split(',').filter_map(|kv| {
            let (k, v) = kv.split_once(':')?;
            Some((
                k.trim().trim_matches('"').to_owned(),
                v.trim().trim_matches('"').to_owned(),
            ))
        }));
    }
    out.sort();
    out
}

/// The golden's builds, in its order: the reference set.
fn builds(rows: &[LayingRow]) -> Vec<laid_dies::Build> {
    laid_dies::builds()
        .into_iter()
        .filter(|b| rows.iter().any(|r| r.build == b.name))
        .collect()
}

/// The golden alone: complete, and consistent with what else is known of these dies.
fn golden_trial(rows: &[LayingRow], c: &mut Checks) -> Result<(), Failed> {
    let builds = builds(rows);
    c.eq("builds", builds.len(), 6)?;
    c.eq("rows", rows.len(), builds.len() * VARIANTS.len())?;
    for b in &builds {
        let row = |v: &str| {
            golden::laying(rows, &b.name, v).ok_or_else(|| Failed::from(format!("no golden row {} {v}", b.name)))
        };
        for v in &VARIANTS {
            c.eq(
                &format!("{} {} flags", b.name, v.name),
                row(v.name)?.args.as_str(),
                v.args().as_str(),
            )?;
        }
        // the factory's die, re-laid, is the fresh laying: its writes stay in the PMM and the window
        c.eq(
            &format!("{}: final+ppm+pmm is mcu+ppm+pmm", b.name),
            &row("final+ppm+pmm")?.laid,
            &row("mcu+ppm+pmm")?.laid,
        )?;
        // a whole die comes back as it went in
        for v in ["final", "final-as-firmware"] {
            let r = row(v)?;
            c.ok(
                &format!("{} {v}: the die in is the die out", b.name),
                r.inputs == format!("final:{}", &r.laid[..16]),
            )?;
        }
    }
    // the shards' dies of the golden's builds (a build added since has its die there too, and no row here)
    let dies: Vec<(String, String)> = dies()
        .into_iter()
        .filter(|(build, _)| builds.iter().any(|b| &b.name == build))
        .collect();
    c.eq("_dies", dies.len(), 6)?;
    for (build, sha) in &dies {
        let r =
            golden::laying(rows, build, "final").ok_or_else(|| Failed::from(format!("no final row for {build}")))?;
        c.eq(&format!("{build}: final is _dies"), &r.laid, sha)?;
    }
    // the measured static die: 04.08 with PPM g and no PMM
    let measured =
        golden::laying(rows, "rh20-0408", "mcu+ppm").ok_or_else(|| Failed::from("no rh20-0408 mcu+ppm row"))?;
    c.eq("the measured static die", &measured.laid[..16], "4cab66b04dd29b73")
}

/// One laying held against its row.
fn laying_trial(
    build: &str,
    v: &Variant,
    inputs: &laid_dies::Inputs,
    rows: &[LayingRow],
    c: &mut Checks,
) -> Result<(), Failed> {
    let what = format!("{build} {}", v.name);
    let row = golden::laying(rows, build, v.name).ok_or_else(|| Failed::from(format!("{what}: no golden row")))?;
    let paths = inputs.paths(&v.parts()).map_err(Failed::from)?;
    let files = laid_dies::Files::read(&paths).map_err(Failed::from)?;
    c.eq(
        "the inputs are the golden's",
        files.fingerprint(&v.parts()),
        row.inputs.clone(),
    )?;
    let laid =
        lay(&laid_dies::board(build), &v.spec(&files)).map_err(|r| Failed::from(format!("{what}: refused: {r}")))?;
    c.eq("the laid die", sha256_hex(&laid.die).to_string(), row.laid.clone())?;
    // the lines' shape
    let whole = v.image != Part::Mcu;
    let prefixes: Vec<&str> = laid.lines.iter().map(|l| &l[..10]).collect();
    let mut want = Vec::new();
    if whole {
        want.push("flash     ");
    }
    if v.pmm {
        want.push("pmm       ");
    }
    if v.ppm.is_some() {
        want.push("ppm       ");
    }
    c.eq("the lines", prefixes, want)?;
    let on_die = laid.pmm_on_die(&laid.die).map_err(|r| Failed::from(r.to_string()))?;
    c.eq("the check after the attach", on_die.is_some(), v.pmm)?;
    // the laid die's MCU span (what the machine's C2 hashes) is the MCU image's digest, whatever else was laid
    let mcu = golden::laying(rows, build, "mcu").ok_or_else(|| Failed::from("no mcu row"))?;
    let span = sha256_hex(laid.mcu()).to_string();
    c.eq(
        "the MCU span's digest is the MCU image's",
        format!("mcu:{}", span.get(..16).unwrap_or_default()),
        mcu.inputs.clone(),
    )?;
    // a whole die, in and out; the factory's own PPM lay
    if v.ppm.is_none() && !v.pmm && whole {
        c.ok("the die in is the die out", laid.die == files.bytes(v.image))?;
    }
    if v.name == "stagea+ppm"
        && let Some(p) = &inputs.factory_laid
    {
        let factory = std::fs::read(p).map_err(|e| Failed::from(format!("{}: {e}", p.display())))?;
        c.ok("the factory's laid.nor", laid.die == factory)?;
    }
    Ok(())
}

fn main() {
    let rows = Arc::new(golden::layings(laid_dies::GOLDEN));
    let mut trials = Vec::new();
    {
        let rows = rows.clone();
        trials.push(Trial::test("laid_dies::golden", move || {
            let mut c = Checks::new("laid_dies::golden");
            golden_trial(&rows, &mut c)?;
            c.finish()
        }));
    }
    for b in builds(&rows) {
        let inputs = match laid_dies::inputs(&b) {
            Ok(i) => Arc::new(i),
            Err(e) => {
                trials.push(Trial::test(format!("laid_dies::{}", b.name), move || {
                    Err(Failed::from(e))
                }));
                continue;
            }
        };
        for v in VARIANTS {
            let name = format!("laid_dies::{}::{}", b.name, v.name);
            if let Err(why) = inputs.paths(&v.parts()) {
                trials.push(trial::absent(&name, &why));
                continue;
            }
            let (rows, inputs, build) = (rows.clone(), inputs.clone(), b.name.clone());
            trials.push(Trial::test(name.clone(), move || {
                let mut c = Checks::new(&name);
                laying_trial(&build, &v, &inputs, &rows, &mut c)?;
                c.finish()
            }));
        }
    }
    trial::run(trials)
}
