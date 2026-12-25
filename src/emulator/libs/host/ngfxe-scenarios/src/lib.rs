// SPDX-License-Identifier: MPL-2.0

//! The scenario tiers: a build, a scripted user and checkpoints, each run judged against its golden screen hashes.
//!
//! [`main`] runs `ngfxe scenario` ([`Cmd`]). The crate sits below the program
//! (`docs/architecture/overview.md#leaves-rule`), so tools that plan or judge runs without it (the A/B, the tests) use
//! its definitions ([`defs`]), golden ([`golden`], [`shards`]), jobs ([`job`]), starts ([`start`]) and report rules
//! ([`report`]). The program supplies the dies ([`dies::DieSource`]).
//!
//! The scripted user is the `--scenario` engine: it presses a key once its screen is at rest, and a checkpoint waits
//! for a screen, so a model change that moves the boot does not break a scenario. A checkpoint expects a hash of the
//! screen, or of a region of it, from the golden; never a stored image.
//!
//! - `run`: each run gives PASS, FAIL, XFAIL (a failing scenario that fails) or XPASS (one that passes: an error until
//!   its status is flipped), and is also checked for what no screen shows ([`report`]). Runs that begin at the same
//!   screen on the same machine start from one boot's snapshot ([`start`], [`same`]).
//! - `record` and `accept DIR`: the runs without expectations, a page to review them, and the reviewed proposal taken
//!   into the golden ([`review`]).
//! - `list` and `compare`: what exists, and two recordings or goldens compared.
//!
//! Each phase runs as a new `ngfxe run` process of the same program, `--jobs` at once. The dies come from that
//! program's factory and cache (`NGFXE_CACHE/dies/`, built on first use). Exit codes: 0 when every passing scenario
//! passes and no failing one does, 1 otherwise, 2 usage, 77 skipped (no die could be had).

mod cli;
mod compare;
pub mod defs;
pub mod dies;
pub mod golden;
pub mod job;
pub mod midlets;
mod pool;
mod record;
pub mod report;
pub mod review;
pub mod same;
mod setup;
pub mod shards;
pub mod start;
mod verify;

pub use cli::{Cmd, Common, Files, Select};
pub use pool::load_durations;
pub use setup::select;

use std::path::{Path, PathBuf};

use ngfxe_desc::PmSource;
use ngfxe_host::console::{Console, To};
use ngfxe_host::exit;

use defs::Status;
use dies::DieSource;
use report::Rules;
use setup::DiesFrom;

/// `n` with thousands separators (`1,234,567`).
#[must_use]
pub fn commas(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn say(con: &mut Console, l: &str) {
    con.line(To::Out, l);
    con.flush();
}

/// Runs `ngfxe scenario`; the exit code.
pub fn main(cmd: &Cmd, con: &mut Console, dies: &dyn DieSource) -> u8 {
    match cmd {
        Cmd::Accept { dir, files } => {
            let mut lines = Vec::new();
            // a scenario with `goldens-from` gets no row for what its source holds
            let r = files.load().and_then(|d| {
                review::accept(dir, &files.golden_place()?, &d.golden_sources(), &mut |l| {
                    lines.push(l.to_owned());
                })
            });
            for l in &lines {
                say(con, l);
            }
            match r {
                Ok(()) => exit::OK,
                Err(e) => {
                    con.line(To::Err, &format!("ngfxe scenario: {e}"));
                    exit::USAGE
                }
            }
        }
        Cmd::List { files } => list(files, con),
        Cmd::Compare { a, b } => compare::compare(a, b, con),
        Cmd::Run {
            sel,
            no_snapshot,
            snapshot_check,
            no_product_file,
            common,
        } => {
            let from = if *no_product_file {
                PmSource::Bare
            } else {
                PmSource::ProductFile
            };
            run(sel, *no_snapshot, *snapshot_check, None, common, con, (dies, from))
        }
        // record on the reference dies: the proposal carries their digests into the golden
        Cmd::Record {
            sel,
            once,
            out,
            no_snapshot,
            common,
        } => run(
            sel,
            *no_snapshot,
            false,
            Some((*once, out.clone())),
            common,
            con,
            (dies, PmSource::ProductFile),
        ),
    }
}

fn list(files: &Files, con: &mut Console) -> u8 {
    let (d, g) = match files.load().and_then(|d| files.golden().map(|g| (d, g))) {
        Ok(x) => x,
        Err(e) => {
            con.line(To::Err, &format!("ngfxe scenario: {e}"));
            return exit::USAGE;
        }
    };
    for s in &d.scenarios {
        say(
            con,
            &format!(
                "{:<18} {:<8}{}{}  {}",
                s.name,
                s.status.as_str(),
                if s.long { " long" } else { "" },
                s.row.as_ref().map_or_else(String::new, |r| format!(" row {r}")),
                s.title
            ),
        );
        for b in &s.builds {
            let (st, why) = s.status_for(b);
            let n = g.for_run(s, b).len();
            let mut l = format!("    {b:<10} {:<8} {n:>3} golden(s)", st.as_str());
            if st != Status::Passing {
                l.push_str(&format!("  -- {why}"));
            }
            say(con, &l);
        }
    }
    exit::OK
}

fn complain(con: &mut Console, e: &str, code: u8) -> u8 {
    con.line(To::Err, &format!("ngfxe scenario: {e}"));
    code
}

/// `run` and `record`: the selection, the dies, the starts, the pool, the verdicts.
fn run(
    sel: &Select,
    no_snapshot: bool,
    snapshot_check: bool,
    record: Option<(bool, Option<PathBuf>)>,
    common: &Common,
    con: &mut Console,
    source: DiesFrom<'_>,
) -> u8 {
    let s = match setup::setup(sel, no_snapshot, record.is_some(), common, con, source) {
        Ok(s) => s,
        Err(code) => return code,
    };
    let n_from = s.starts.len();
    let n_snaps = {
        let mut ks: Vec<&String> = s.starts.values().collect();
        ks.sort();
        ks.dedup();
        ks.len()
    };
    say(con, &format!("ngfxe    {}", s.exe.display()));
    say(con, &format!("work     {}", s.work.display()));
    let mut head = format!("jobs     {} on {} worker(s); ", s.todo.len(), s.jobs_n);
    if no_snapshot {
        head.push_str("every run boots (--no-snapshot)");
    } else {
        head.push_str(&format!(
            "{n_from} start from {n_snaps} snapshot(s) of the booted phone, {} boot",
            s.todo.len() - n_from
        ));
    }
    if snapshot_check {
        head.push_str(
            "; --snapshot-check: those also boot, the booted run is the verdict and the restored one must print the same \
             (its run statistics aside) and end in the same machine",
        );
    }
    say(con, &head);
    let rules = Box::new(Rules::new());
    match record {
        Some((once, out)) => record::record_mode(&s, &rules, once, out, common.keep, con),
        None => verify::verify_mode(&s, &rules, snapshot_check, common.keep, con),
    }
}

/// Removes the empty directories under and including `d` (a run's work root).
fn prune(d: &Path) {
    fn walk(p: &Path) -> bool {
        let Ok(rd) = std::fs::read_dir(p) else { return false };
        let mut empty = true;
        for e in rd.flatten() {
            let q = e.path();
            if q.is_dir() {
                if !walk(&q) {
                    empty = false;
                }
            } else {
                empty = false;
            }
        }
        empty && std::fs::remove_dir(p).is_ok()
    }
    let _ = walk(d);
}
