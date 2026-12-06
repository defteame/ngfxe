// SPDX-License-Identifier: MPL-2.0

//! The mode matrices: the core (through [`CoreUnderTest`]) against the independent reference with the modes forced,
//! one boundary per case, in both page models. Every combination of M40, SXMD, SATD, FRCT, RDM, SMUL, C16 and C54CM
//! the page model's status layout places runs over the D-unit rows (`arith`, `logic`, `mac`); ARMS × CPL × linear or
//! circular pointers run over the rows with a memory operand.
//!
//! Seeded: the same cases on every host. The smoke run takes every eighth row; the heavy run, every row, is the long
//! tier's (`--ignored`, sized by [`ngfxe_c55x_kit::scale`]).

use ngfxe_c55x_kit::smoke::{self, Suite};
use ngfxe_c55x_kit::{CoreUnderTest, scale};
use ngfxe_c55x_ref::diff::drivers::{both_models, mode_matrices};

#[test]
fn modes_smoke() {
    Suite::Modes.smoke();
}

#[test]
#[ignore = "the long tier's (cargo xtask validate --tier long)"]
fn modes_heavy() {
    let rep = mode_matrices(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::MODES_SEED ^ smoke::HEAVY,
        64 * scale(),
        1,
    );
    Suite::Modes.verdict("modes heavy", &rep);
}
