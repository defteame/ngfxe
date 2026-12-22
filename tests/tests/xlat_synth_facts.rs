// SPDX-License-Identifier: MPL-2.0

//! The DSP translator against the interpreter on a core whose facts (`ngfxe_cpu_c55x::facts`) are the 6230's, not the
//! reference's: every test of `xlat_synth.rs` over again on that core.

#![allow(clippy::print_stdout)]

#[path = "xlat_synth.rs"]
mod synth;

use ngfxe_cpu_c55x::{CoreFacts, LineFall, MmapHigh, MmrPages, St2High, VectorReturn, VectorSlot};

/// The facts of TIKU's two DSPs (`ngfxe-node-tiku`'s bus states them, with the evidence).
pub(crate) const FACTS: CoreFacts = CoreFacts {
    vector_return: VectorReturn::Fast,
    vector_slot: VectorSlot::Executed,
    mmap_high: MmapHigh::ReachesPage0,
    st2_high: St2High::Zero,
    mmr_pages: MmrPages::Below(0x60),
    line_fall: LineFall::AtOnce,
};

/// The suite's core is the one this binary is for.
#[test]
fn the_core_has_these_facts_and_not_the_reference_s() {
    assert_eq!(synth::core_facts(), FACTS);
    assert!(!synth::core_facts().is_reference());
}
