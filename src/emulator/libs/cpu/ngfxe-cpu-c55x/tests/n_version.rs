// SPDX-License-Identifier: MPL-2.0

//! The mutation tests' slice: the N-version differential in the core's package.
//!
//! The independent reference's drivers (`ngfxe-c55x-ref`: the decode, row, pair and program differentials and the
//! mode matrices) run against this core through the development adapter `ngfxe-c55x-kit`. The fast tier runs the same
//! suites in `ngfxe-tests` (`c55x_decode.rs`, `c55x_rows.rs`, `c55x_sequences.rs`, `c55x_modes.rs`); they live here
//! too so that a mutant of this crate rebuilds only this crate's tests, not the whole machine above the core. The
//! reference is a dev-dependency only: the library never reads it, and the adapter decodes and executes nothing
//! itself.
//!
//! Ignored in ordinary runs; the mutation configurations (`mutants.toml` here and in the reference:
//! `--include-ignored`) and `tests/faults.rs` run them. Each is the fast tier's suite by construction
//! (`ngfxe_c55x_kit::smoke::Suite::smoke`): its driver, seed, sizes, verdict (no mismatch) and floor (enough
//! boundaries run).

use ngfxe_c55x_kit::smoke::Suite;

#[test]
#[ignore = "the mutation tests' slice: the fast tier runs these drivers in ngfxe-tests; cargo mutants and tests/faults.rs run them here"]
fn decode_slice() {
    Suite::Decode.smoke();
}

#[test]
#[ignore = "the mutation tests' slice: the fast tier runs these drivers in ngfxe-tests; cargo mutants and tests/faults.rs run them here"]
fn rows_slice() {
    Suite::Rows.smoke();
}

#[test]
#[ignore = "the mutation tests' slice: the fast tier runs these drivers in ngfxe-tests; cargo mutants and tests/faults.rs run them here"]
fn programs_slice() {
    Suite::Programs.smoke();
}

#[test]
#[ignore = "the mutation tests' slice: the fast tier runs these drivers in ngfxe-tests; cargo mutants and tests/faults.rs run them here"]
fn programs_interrupts_everywhere_slice() {
    Suite::ProgramsInterrupts.smoke();
}

#[test]
#[ignore = "the mutation tests' slice: the fast tier runs these drivers in ngfxe-tests; cargo mutants and tests/faults.rs run them here"]
fn programs_soft_dual_slice() {
    Suite::ProgramsSoftDual.smoke();
}

#[test]
#[ignore = "the mutation tests' slice: the fast tier runs these drivers in ngfxe-tests; cargo mutants and tests/faults.rs run them here"]
fn programs_xcc_after_slice() {
    Suite::ProgramsXccAfter.smoke();
}

#[test]
#[ignore = "the mutation tests' slice: the fast tier runs these drivers in ngfxe-tests; cargo mutants and tests/faults.rs run them here"]
fn modes_slice() {
    Suite::Modes.smoke();
}

#[test]
#[ignore = "the mutation tests' slice: the fast tier runs these drivers in ngfxe-tests; cargo mutants and tests/faults.rs run them here"]
fn pairs_slice() {
    Suite::Pairs.smoke();
}
