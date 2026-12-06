// SPDX-License-Identifier: MPL-2.0

//! The UPP's machine-reset path: two blocks saved as one section, `upp.resetpath`. They are the reset latch behind the
//! CTSI's CTSIARR ([`crate::reset_latch`]) and the STI window the reset routine polls on its way there
//! ([`crate::sti`]).
//!
//! The section's rows keep a fixed order ([`ResetPath`]'s visit): the window's store and bit 8, the latch's request and
//! reason, the window's counters, then the latch's. The STI's DSP side (LLE mode) saves its own,
//! [`crate::sti::LLE_SECTION`].

use ngfxe_emu_core::MasterId;
use ngfxe_emu_core::visit::{Skip, visit_fact};
use ngfxe_emu_state::{Visit, Visitor};

use crate::reset_latch::ResetLatch;
use crate::sti::Sti;

/// The reset latch and the STI window.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct ResetPath {
    /// The CTSIARR decode: the CTSI's reset path port ([`crate::ctsi::ResetPathPort`]).
    pub latch: ResetLatch,
    /// The STI window: the device at STI's base.
    pub sti: Sti,
}

/// The `upp.resetpath` section's version.
pub const STATE_VERSION: u32 = 1;
/// The section leaf (`upp.resetpath` on the UPP node).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("resetpath", STATE_VERSION);

impl ResetPath {
    /// The two blocks at power-on: no request, the window empty, bit 8 set.
    #[must_use]
    pub const fn new() -> ResetPath {
        ResetPath {
            latch: ResetLatch::new(),
            sti: Sti::new(),
        }
    }

    /// The two as LLE mode builds them: the STI window with its DSP side for a node whose DSP agent is bus master
    /// `dsp` ([`Sti::with_lle`]).
    #[must_use]
    pub fn with_lle(dsp: MasterId) -> ResetPath {
        ResetPath {
            latch: ResetLatch::new(),
            sti: Sti::with_lle(dsp),
        }
    }

    /// The UPP's reset: the window and its counts to zero, an untaken request void; bit 8 and the reset history kept
    /// (the path is reset by the resets it requests).
    pub fn reset_state(&mut self) {
        self.sti.reset_state();
        self.latch.reset_state();
    }
}

/// The section: the two blocks' rows in their fixed order, under the path's names (`p->`).
impl Visit for ResetPath {
    fn visit(&mut self, v: &mut dyn Visitor) {
        let (s, l) = (&mut self.sti, &mut self.latch);
        v.field("p->store");
        s.store.visit(v);
        v.field("p->bit8");
        visit_fact(v, &s.bit8, "what STI bit 8 reads");
        v.field("p->pending");
        l.pending.visit(v);
        v.field("p->last");
        l.last.visit(v);
        v.field("p->noted_reason");
        l.noted_reason.visit(v);
        v.field("p->noted_valid");
        l.noted_valid.visit(v);
        v.field("p->n_sti_reads");
        s.n_sti_reads.visit(v);
        v.field("p->n_sti_reads_other");
        s.n_sti_reads_other.visit(v);
        v.field("p->n_sti_writes");
        s.n_sti_writes.visit(v);
        v.field("p->n_reset");
        l.n_reset.visit(v);
        v.field("p->n_arr_other");
        l.n_arr_other.visit(v);
        v.field("p->n_reason_notes");
        l.n_reason_notes.visit(v);
        v.field("p->n_reset_without_reason");
        l.n_reset_without_reason.visit(v);
        v.field("p->n_reason_mismatch");
        l.n_reason_mismatch.visit(v);
        v.field("p->n_taken");
        l.n_taken.visit(v);
        // the STI's DSP side: wiring here, its state its own section
        v.field("p->lle");
        v.skip(Skip::Wiring);
    }
}
