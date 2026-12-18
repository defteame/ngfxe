// SPDX-License-Identifier: MPL-2.0

//! The mutation tests' second slice, for the mutants the first (`mutants.toml`) left alive: the N-version differential
//! at sizes between the fast and long tiers' (the program differential's three shapes and the pair differential
//! included), and each build's DSP boot on the bare harness from the reset vector to `main`'s first idle, its LSD1
//! trace hashed and held to the bare boot golden (`tests/golden/lle/bare-boot.tsv`, `bare trace`). Any change to a
//! register or an access on the boot's path fails. The dies are read at test time; without them the boot test skips
//! loudly.
//!
//! Ignored in every tier; the second mutation stage (`mutants-heavy.toml`) runs it over the first stage's survivors,
//! with the `trace` feature.

#![allow(
    clippy::disallowed_methods,
    clippy::disallowed_macros,
    clippy::print_stdout,
    clippy::print_stderr
)]

mod support;

use ngfxe_c55x_kit::dct4::BARE_PERIPHERALS;
use ngfxe_c55x_kit::{CoreUnderTest, check, smoke};
use ngfxe_c55x_ref::diff::drivers::{
    Sequences, both_models, mode_matrices, pair_differential, program_differential, program_differential_with,
    row_differential,
};
use ngfxe_cpu_c55x::trace::{TraceBus, Tracer};
use ngfxe_cpu_c55x::{BareBus, Config, Lead3, Step};
use ngfxe_testkit::sums::sha16;
use support::{BUILDS, die};

/// How far a boot may run (the bare boot runner's budget).
const BOOT_BUDGET: u64 = 3_000_000;

#[test]
#[ignore = "the mutation tests' second slice: the second mutation stage runs it"]
fn heavy_rows() {
    let rep = row_differential(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::ROWS_SEED ^ smoke::HEAVY,
        512,
    );
    check("rows heavy slice", &rep);
}

#[test]
#[ignore = "the mutation tests' second slice: the second mutation stage runs it"]
fn heavy_pairs() {
    let rep = pair_differential(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::PAIRS_SEED ^ smoke::HEAVY,
        512,
    );
    check("pairs heavy slice", &rep);
}

#[test]
#[ignore = "the mutation tests' second slice: the second mutation stage runs it"]
fn heavy_sequences() {
    let rep = program_differential(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::PROGRAMS_SEED ^ smoke::HEAVY,
        1_000,
        8,
        200,
    );
    check("programs heavy slice", &rep);
}

#[test]
#[ignore = "the mutation tests' second slice: the second mutation stage runs it"]
fn heavy_sequences_shaped() {
    let rep = program_differential_with(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::PROGRAMS_IRQ_SEED ^ smoke::HEAVY,
        500,
        8,
        200,
        &Sequences::INTERRUPTS,
    );
    check("programs interrupts everywhere heavy slice", &rep);
    let rep = program_differential_with(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::PROGRAMS_SOFT_DUAL_SEED ^ smoke::HEAVY,
        250,
        8,
        200,
        &Sequences::SOFT_DUAL,
    );
    check("programs soft-dual heavy slice", &rep);
    let rep = program_differential_with(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::PROGRAMS_XCC_AFTER_SEED ^ smoke::HEAVY,
        250,
        8,
        200,
        &Sequences::XCC_AFTER,
    );
    check("programs xcc after heavy slice", &rep);
}

#[test]
#[ignore = "the mutation tests' second slice: the second mutation stage runs it"]
fn heavy_modes() {
    let rep = mode_matrices(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::MODES_SEED ^ smoke::HEAVY,
        2,
        1,
    );
    check("modes heavy slice", &rep);
}

/// The golden's `bare trace` row of `build`: (records, bytes, the SHA-256 prefix).
fn golden_trace(build: &str) -> (u64, u64, String) {
    let text = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../../../tests/golden/lle/bare-boot.tsv"
    ))
    .unwrap();
    let line = text
        .lines()
        .find(|l| l.starts_with(&format!("{build}\tbare trace\t")))
        .unwrap_or_else(|| panic!("{build}: no bare trace row"));
    let f: Vec<&str> = line.split('\t').nth(2).unwrap().split(' ').collect();
    (f[1].parse().unwrap(), f[3].parse().unwrap(), f[5].to_owned())
}

#[test]
#[ignore = "the mutation tests' second slice: the second mutation stage runs it"]
fn firmware_boots_trace_as_their_golden() {
    let mut read = 0;
    for (build, _) in BUILDS {
        let Some(path) = die(build) else {
            eprintln!(
                "mutation_heavy: SKIP {build}: no die in NGFXE_CACHE/dies (the firmware's check proves nothing here)"
            );
            continue;
        };
        read += 1;
        let nor = std::fs::read(path).unwrap();
        // the bare boot runner's boot (tests/tests/lead3): the same bus, core, label and stop, so the same trace
        let mut bus = TraceBus::new(ngfxe_c55x_kit::dct4::die(&nor).with_peripherals(&BARE_PERIPHERALS));
        let mut core: Lead3<TraceBus<BareBus>> = Lead3::new(Config::lead3());
        let mut t = Tracer::new(&format!("{build} boot"), &core);
        while core.instret() < BOOT_BUDGET {
            match t.step(&mut core, &mut bus) {
                Step::Ran => {}
                Step::Idle | Step::Stopped => break,
            }
        }
        let trace = t.finish();
        let (records, bytes, sha) = golden_trace(build);
        assert_eq!(
            (trace.len() as u64, sha16(&trace)),
            (bytes, sha),
            "{build}: the boot's trace ({records} records in the golden)"
        );
    }
    println!("mutation_heavy: {read} builds' boots traced as their goldens");
}
