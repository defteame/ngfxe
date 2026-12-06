// SPDX-License-Identifier: MPL-2.0

//! The decode differential: the core's decoder (`ngfxe-isa-c55x`, through [`CoreUnderTest`]) against the reference's
//! (`ngfxe-c55x-ref`, which shares no decoder with it) on every row of SPRU375G Table 6-1 and every delta row, in both
//! page models, each row encoded with random fields and followed by random bytes, then on random byte strings. Every
//! decode must agree: the row, the length and the raw fields, or the same kind of refusal.
//!
//! Seeded: the same cases on every host. The heavy run is the long tier's (`--ignored`, sized by
//! [`ngfxe_c55x_kit::scale`]). The decode over each build's firmware is in `dsp_image.rs`.

#![allow(clippy::print_stdout)]

use ngfxe_c55x_kit::smoke::{self, Suite};
use ngfxe_c55x_kit::{CoreUnderTest, check, scale};
use ngfxe_c55x_ref::diff::drivers::{both_models, decode_differential};

#[test]
fn decode_smoke() {
    Suite::Decode.smoke();
}

#[test]
#[ignore = "the long tier's (cargo xtask validate --tier long)"]
fn decode_heavy() {
    let s = scale();
    let rep = decode_differential(
        &mut CoreUnderTest::new(),
        &both_models(),
        smoke::DECODE_SEED ^ smoke::HEAVY,
        4_096 * s,
        2_000_000 * s,
    );
    check("decode heavy", &rep);
}
