// SPDX-License-Identifier: MPL-2.0

//! The BB5 corpus: every data package installer in `NGFXE_BB5_FIRMWARES` walked through the facade down to the package
//! files (`walk`). Every declared digest is checked, every file hashed, the VPLs' CRC-32s checked against the package's
//! files, each `B2` container's partitions checked against their certificates' digests, Symbian images listed, and the
//! installer identified. Each installer's row is held to `tests/golden/bb5-corpus.tsv`, which records the damaged
//! installers' failing digests; a failing VPL CRC-32 or partition digest always fails.
//!
//! The sample (one small installer per product, and the two kinds of broken member) runs whenever the root is present;
//! the archive tier (all 527 zip members, 42 GB) only with `NGFXE_BB5_FULL=1`, `NGFXE_REQUIRE_CORPUS` or
//! `--include-ignored`. `NGFXE_JOBS`: the most trials at a time. Walks spill into a temporary directory (`TMP`/`TEMP`).
//! `NGFXE_TRIAL_RECORD`: a directory for each trial's measurement lines (`bb5-*.jsonl`) and golden row.

#[path = "bb5_corpus/census.rs"]
mod census;
#[path = "bb5_corpus/walk.rs"]
mod walk;

use std::path::{Path, PathBuf};
use std::time::Instant;

use ngfxe_testkit::corpus::{Corpus, Root};
use ngfxe_testkit::files;
use ngfxe_testkit::golden::record_line;
use ngfxe_testkit::scratch::TempDir;
use ngfxe_testkit::trial::{self, Checks, Failed, Trial, archive_tier};
use ngfxe_tests::fail;

/// The archive tier's switch.
const FULL: &str = "NGFXE_BB5_FULL";

/// The sample: per product the smallest installer that carries its flash files, and the corpus's two kinds of broken
/// member (an HTML page saved as an installer, an interrupted download).
const SAMPLE: &[(&str, &str)] = &[
    ("5800 RM-356_part1.zip", "RM-356_EMEA_10.0.010_v1.07.exe"),
    ("N70 RM-84.zip", "N70 RM-84/RM-84_dp_v2.0_SW2.0537.1.7_EURO.exe"),
    ("non-Symbian/5030 RM-524.zip", "RM-524_dp_v_01_01_MCUSW03_75.exe"),
    ("non-Symbian/6303c RM-443.zip", "rm443_CareDP_9.13_OperatorDP.exe"),
    ("non-Symbian/6303c RM-443.zip", "rm443_CareDP_8.6_OperatorDP.exe"),
    ("non-Symbian/6303ic RM-638.zip", "rm638_CareDP_1.22_OperatorDP.exe"),
    ("non-Symbian/6303ic RM-638.zip", "rm638_CareDP_2.00_NDT_07.10.exe.part"),
];

/// The golden: one row per installer (`tests/golden/bb5-corpus.tsv`).
const GOLDEN: &str = include_str!("../golden/bb5-corpus.tsv");
/// The golden's record file under `NGFXE_TRIAL_RECORD`.
const RECORD: &str = "bb5-corpus.tsv";

/// The golden row of `zip | member`, when there is one.
fn golden_row(zip: &str, member: &str) -> Option<&'static str> {
    GOLDEN
        .lines()
        .filter(|l| !l.starts_with('#') && !l.starts_with("zip\t"))
        .find(|l| {
            let mut f = l.split('\t');
            f.next() == Some(zip) && f.next() == Some(member)
        })
}

/// `(pass, fail, unverifiable)` of the `B2` partitions' data hashes; the views whose bytes did not hash to their
/// certificate's digest; and the Symbian images listed with their files.
fn sha_counts(lines: &[serde_json::Value]) -> ((usize, usize, usize), usize, (usize, usize)) {
    let mut n = (0, 0, 0);
    let mut views = 0;
    let mut listed = (0, 0);
    for p in lines {
        let parts = p["partitions"].as_array().into_iter().flatten();
        let images = p["images"].as_array().into_iter().flatten();
        for x in parts.chain(images) {
            if let Some(f) = x["listing"]["files"].as_u64() {
                listed.0 += 1;
                listed.1 += f as usize;
            }
        }
        for q in p["partitions"].as_array().into_iter().flatten() {
            for s in q["sha1"].as_array().into_iter().flatten() {
                match s.as_str().and_then(|s| s.split(':').nth(1)) {
                    Some("Pass") => n.0 += 1,
                    Some("Fail") => n.1 += 1,
                    _ => n.2 += 1,
                }
            }
            if q["view_sha1"] == serde_json::Value::Bool(false) {
                views += 1;
            }
        }
    }
    (n, views, listed)
}

/// One installer's trial body.
fn body(zip: &Path, zip_rel: &str, member: &str, c: &mut Checks) -> Result<(), Failed> {
    let spill = TempDir::new("bb5-spill").map_err(fail)?;
    let t0 = Instant::now();
    let mut phoenix = Vec::new();
    let mut ev = census::Evidence::default();
    let mut heads = std::collections::BTreeMap::new();
    let w = walk::walk_installer(zip, member, spill.path(), |f| {
        let head = f.bytes.first().copied().unwrap_or(0);
        if matches!(head, 0xB0..=0xB3) || f.leaf.format.is_some_and(|x| x.starts_with("phoenix.")) {
            phoenix.push(census::phoenix_line(zip_rel, member, f, &mut ev));
        }
        ev.manifest(f);
        if f.leaf.format.is_none() {
            heads.insert(f.leaf.path.clone(), f.bytes[..f.bytes.len().min(16)].to_vec());
        }
    })
    .map_err(fail)?;
    let secs = t0.elapsed().as_secs_f64();
    let id = census::identify(member, &ev);
    let (crcs, odd) = census::vpl_crcs(&w, &ev);
    let (sha, views, listed) = sha_counts(&phoenix);
    let counts = census::Counts {
        crcs,
        sha,
        b2: ev.b2,
        listed,
    };
    let row = census::golden_row(zip_rel, member, &w, &id, &counts);
    record_line(
        "bb5-installers.jsonl",
        &census::installer_line(zip_rel, member, &w, secs).to_string(),
    )
    .map_err(fail)?;
    record_line(
        "bb5-identity.jsonl",
        &census::identity_line(zip_rel, member, &id, &ev, crcs, &odd).to_string(),
    )
    .map_err(fail)?;
    record_line(RECORD, &row).map_err(fail)?;
    for l in &w.leaves {
        let head = heads.get(&l.path).map(Vec::as_slice);
        record_line(
            "bb5-files.jsonl",
            &census::file_line(zip_rel, member, l, head).to_string(),
        )
        .map_err(fail)?;
    }
    for p in &phoenix {
        record_line("bb5-phoenix.jsonl", &p.to_string()).map_err(fail)?;
    }
    c.ok("the installer was read", w.size > 0)?;
    // the declared digests' failures are the golden's: a damaged installer fails them by design
    c.eq("VPL CRC-32 failures", crcs.1, 0)?;
    c.eq("BB5 data SHA-1 failures", sha.1, 0)?;
    c.eq("partition views whose bytes miss their certificate's digest", views, 0)?;
    c.eq(
        "against the golden (tests/golden/bb5-corpus.tsv)",
        Some(row.as_str()),
        golden_row(zip_rel, member),
    )?;
    Ok(())
}

fn main() {
    let mut trials = Vec::new();
    match Corpus::open(Root::Bb5Firmwares) {
        Err(e) => {
            let msg = e.to_string();
            trials.push(Trial::test("bb5 corpus: the root", move || Err(Failed::from(msg))));
        }
        Ok(None) => trials.push(trial::absent("bb5 corpus", Root::Bb5Firmwares.canonical())),
        Ok(Some(corpus)) => {
            let full = archive_tier(FULL);
            let zips: Vec<(String, PathBuf)> = match files::walk(corpus.dir()) {
                Ok(v) => v
                    .into_iter()
                    .filter(|(r, _)| r.to_ascii_lowercase().ends_with(".zip"))
                    .collect(),
                Err(e) => {
                    trials.push(Trial::test("bb5 corpus: the zips", move || Err(Failed::from(e))));
                    Vec::new()
                }
            };
            for (rel, path) in zips {
                let listing = match files::zip_listing(&path) {
                    Ok(l) => l,
                    Err(e) => {
                        trials.push(Trial::test(format!("bb5 {rel}: listing"), move || Err(Failed::from(e))));
                        continue;
                    }
                };
                for (member, _, _) in listing {
                    if member.ends_with('/') {
                        continue;
                    }
                    let sample = SAMPLE.iter().any(|(z, m)| *z == rel && *m == member);
                    let heavy = !sample && !full;
                    let name = if heavy {
                        format!("bb5 {rel} | {member} [archive tier: {FULL}=1 or --include-ignored]")
                    } else {
                        format!("bb5 {rel} | {member}")
                    };
                    let (zip, zip_rel, m) = (path.clone(), rel.clone(), member.clone());
                    let label = name.clone();
                    trials.push(
                        Trial::test(name, move || {
                            let mut c = Checks::new(&label);
                            body(&zip, &zip_rel, &m, &mut c)?;
                            c.finish()
                        })
                        .with_kind(if sample { "sample" } else { "archive" })
                        .with_ignored_flag(heavy),
                    );
                }
            }
        }
    }
    trial::run_within_jobs(trials)
}
