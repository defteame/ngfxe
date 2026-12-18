// SPDX-License-Identifier: MPL-2.0

//! The domain mutants against the suites: each row of both fault tables (the core's `ngfxe_cpu_c55x::fault`, the
//! N-version reference's `ngfxe_c55x_ref::fault`), planted one at a time, must fail a suite that passes clean. The
//! suites are the worked examples (for the core's defects) and the differential drivers of `tests/n_version.rs` but
//! the decode differential, at the fast tier's seeds and sizes; a core defect runs against the clean reference, a
//! reference defect against the clean core. Each table's negative controls (the core's `fault::tests`, the
//! reference's `tests/fault_controls.rs`) show the site is live.
//!
//! Run with `cargo test -p ngfxe-cpu-c55x --features faults --test faults -- --nocapture`.

#![allow(clippy::disallowed_macros, clippy::print_stdout)]

mod worked;

use ngfxe_c55x_kit::CoreUnderTest;
use ngfxe_c55x_kit::smoke::Suite;
use ngfxe_c55x_ref::diff::drivers::both_models;
use ngfxe_c55x_ref::model::Config as RefConfig;
use ngfxe_cpu_c55x::fault::{FAULTS, Faults};

/// The suites of the differential that may kill a defect, in the report's columns.
const KILLERS: [Suite; 7] = [
    Suite::Rows,
    Suite::Programs,
    Suite::ProgramsInterrupts,
    Suite::ProgramsSoftDual,
    Suite::ProgramsXccAfter,
    Suite::Pairs,
    Suite::Modes,
];

/// Each of [`KILLERS`]' mismatches, `ut` against the reference configured by `cfgs`.
fn differential(mut ut: impl FnMut() -> CoreUnderTest, cfgs: &[RefConfig]) -> [u64; 7] {
    KILLERS.map(|s| s.run(&mut ut(), cfgs).mismatches)
}

/// One row of the report: the killers' counts and whether any suite killed it.
fn line(side: &str, name: &str, site: &str, b1: Option<usize>, d: [u64; 7]) -> bool {
    let killed = b1.is_some_and(|n| n > 0) || d.iter().any(|n| *n > 0);
    let b1 = b1.map_or_else(|| "—".to_owned(), |n| n.to_string());
    println!(
        "| {side} | {name} | {site} | {b1} | {} | {} | {} | {} | {} | {} | {} | {} |",
        d[0],
        d[1],
        d[2],
        d[3],
        d[4],
        d[5],
        d[6],
        if killed { "killed" } else { "**survived**" }
    );
    killed
}

#[test]
fn every_planted_defect_fails_a_suite() {
    // the clean baselines: the suites pass without a defect
    assert_eq!(
        differential(CoreUnderTest::new, &both_models()),
        [0; 7],
        "the clean differential"
    );
    let vectors = worked::all();
    let clean: Vec<bool> = vectors
        .iter()
        .map(|v| worked::run::run(v).verdict == worked::run::Verdict::Pass)
        .collect();
    println!(
        "| side | fault | site | worked examples | rows | programs | programs, interrupts everywhere | programs, soft-dual | programs, xcc after | pairs | modes | |"
    );
    println!("|---|---|---|---|---|---|---|---|---|---|---|---|");
    let mut survivors = Vec::new();
    for row in FAULTS {
        let set = Faults::NONE.with(row.fault);
        let worked_kills = vectors
            .iter()
            .zip(&clean)
            .filter(|(v, ok)| {
                **ok && matches!(
                    worked::run::run_faulted(v, set.0).verdict,
                    worked::run::Verdict::Fail(_)
                )
            })
            .count();
        let d = differential(
            || {
                let mut ut = CoreUnderTest::new();
                ut.on_load = Some(Box::new(move |c| c.set_faults(set)));
                ut
            },
            &both_models(),
        );
        if !line("core", &format!("{:?}", row.fault), row.site, Some(worked_kills), d) {
            survivors.push(format!("core {:?}", row.fault));
        }
    }
    for row in ngfxe_c55x_ref::fault::FAULTS {
        let mut cfgs = both_models();
        for c in &mut cfgs {
            c.faults = ngfxe_c55x_ref::fault::Faults::NONE.with(row.fault);
        }
        let d = differential(CoreUnderTest::new, &cfgs);
        if !line("reference", &format!("{:?}", row.fault), row.site, None, d) {
            survivors.push(format!("reference {:?}", row.fault));
        }
    }
    assert!(survivors.is_empty(), "planted defects no suite kills: {survivors:?}");
}
