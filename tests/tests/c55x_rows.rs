// SPDX-License-Identifier: MPL-2.0

//! The differential by row: the core (`ngfxe-cpu-c55x`, through [`CoreUnderTest`]) against the independent reference
//! (`ngfxe-c55x-ref`) one boundary at a time, on every row of Table 6-1 and every delta row. Revision 2 runs the
//! manuals' table; the Lead3's MDP model runs the same rows (those the Lead3 decodes otherwise, or not at all, must
//! stop alike) and its delta rows. Each case is a random, edge-biased state and memory and the row with random fields
//! at a random address. Outcome, state field by field and every written word must agree; counts are printed by the
//! reference's semantic class (`ctl`, `mov`, `arith`, `logic`, `mac`).
//!
//! The pair differential pairs every row with a parallel-enable bit as a pair's second member (with itself, with a row
//! of its opcode family, with any) and runs each pair again from the state it left and from a state between, so its
//! writes repeat values: the one-write rule counts writes, not changes (SPRU375G §2.2).
//!
//! Seeded: the same cases on every host. The heavy runs are the long tier's (`--ignored`, sized by
//! [`ngfxe_c55x_kit::scale`]).

use ngfxe_c55x_kit::smoke::{self, Suite};
use ngfxe_c55x_kit::{CoreUnderTest, scale};
use ngfxe_c55x_ref::diff::drivers::{both_models, pair_differential, row_differential};

#[test]
fn rows_smoke() {
    Suite::Rows.smoke();
}

#[test]
#[ignore = "the long tier's (cargo xtask validate --tier long)"]
fn rows_heavy() {
    let rep = row_differential(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::ROWS_SEED ^ smoke::HEAVY,
        16_384 * scale(),
    );
    Suite::Rows.verdict("rows heavy", &rep);
}

#[test]
fn pairs_smoke() {
    Suite::Pairs.smoke();
}

#[test]
#[ignore = "the long tier's (cargo xtask validate --tier long)"]
fn pairs_heavy() {
    let rep = pair_differential(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::PAIRS_SEED ^ smoke::HEAVY,
        4_096 * scale(),
    );
    Suite::Pairs.verdict("pairs heavy", &rep);
}
