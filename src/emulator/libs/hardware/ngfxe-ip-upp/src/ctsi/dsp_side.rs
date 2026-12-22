// SPDX-License-Identifier: MPL-2.0

//! The DSP's side: its calls into the block (HLE mode's sleep-port back door), and LLE mode's DSP half with its
//! register table, requests and report.

use super::*;

impl Ctsi {
    // --- the DSP's side (the sleep-port back door in HLE mode)--------------------------------------------------------

    /// Syncs the block to `now` (raising through `fx`, outside any access) and returns SCC with the arrivals the sync
    /// found, which the calling DSP takes ([`RegEvents`]).
    pub fn dsp_read_scc(&mut self, now: u64, fx: &mut Effects) -> (u32, RegEvents) {
        let mut found = RegEvents::default();
        self.sync_to(now, fx, &mut found);
        (self.scc, found)
    }

    /// Syncs first (an arrival due under the old RET is taken), then sets RET to `ret` (20 bits), counted. Returns the
    /// arrivals the sync found.
    pub fn dsp_write_ret(&mut self, now: u64, fx: &mut Effects, ret: u32) -> RegEvents {
        let mut found = RegEvents::default();
        self.sync_to(now, fx, &mut found);
        self.ret = ret & SCC_MASK;
        self.n_ret_dsp_writes = self.n_ret_dsp_writes.wrapping_add(1);
        found
    }

    /// CTSIDSPGPTR := `v` (not counted).
    pub fn dsp_write_gptr(&mut self, v: u16) {
        self.dspgptr = v;
    }

    // --- LLE mode: the DSP half (the module `dsp`) ----------------------------------

    /// Puts the block in LLE mode: the DSP half and [`dsp::REGS_LLE`] from here on, for both masters, with bus master
    /// `dsp` (the node's DSP agent) as the DSP's side. Its state is [`dsp::SECTION`], which the node registers in LLE
    /// mode only. A second attach keeps the half.
    pub fn attach_dsp_half(&mut self, dsp: ngfxe_emu_core::MasterId) {
        if self.lle.is_none() {
            self.lle = ngfxe_emu_core::lle::part(dsp::DspHalf::new(dsp));
        }
    }

    /// [`Ctsi::attach_dsp_half`] on a die that keeps its DSPs' masks elsewhere (TIKU's are in
    /// [`tiku::TikuPart`]): the half serves for its timing engine, and a DSP's write to an IIDR clears every bit it
    /// names ([`dsp::DspHalf::holds_masks`]).
    pub fn attach_timing_half(&mut self, dsp: ngfxe_emu_core::MasterId) {
        if self.lle.is_none() {
            self.lle = ngfxe_emu_core::lle::part(dsp::DspHalf {
                holds_masks: false,
                ..dsp::DspHalf::new(dsp)
            });
        }
    }

    /// The DSP half, in LLE mode.
    #[must_use]
    pub fn dsp_half(&self) -> Option<&dsp::DspHalf> {
        self.lle.as_deref()
    }

    /// The DSP half, mutably (its section's visit). The timing engine finds its due again after it.
    pub fn dsp_half_mut(&mut self) -> Option<&mut dsp::DspHalf> {
        let h = self.lle.as_deref_mut()?;
        h.tdma.forget_due();
        Some(h)
    }

    /// The register table this block dispatches through: [`REGS`] in HLE mode, LLE mode's with the DSP half.
    #[inline]
    pub(super) fn table(&self) -> RegTable<Ctsi> {
        if self.lle.is_some() { dsp::REGS_LLE } else { REGS }
    }

    /// The DSP's interrupt requests: per group, the sources pending ([`Ctsi::pending_of`], the word an IIDR read
    /// returns) and unmasked in the DSP's masks. These are the CTSI's output nets towards the Lead3, which the node
    /// routes to its interrupt lines; all zero in HLE mode, which has no DSP masks.
    #[must_use]
    pub fn dsp_requests(&self) -> [u16; GROUPS] {
        match self.lle.as_deref() {
            None => [0; GROUPS],
            Some(h) => core::array::from_fn(|g| self.pending_of(g) & !h.mask[g]),
        }
    }

    /// The system select, `CTSISSSR`'s latch, as an output of the block: a query, with no access and no sync. The HLE
    /// samples this net in place of a pointer into the latch (the SSSR-latch back door).
    #[must_use]
    pub const fn system_select(&self) -> u16 {
        self.sssr
    }

    /// The DSP half's report lines ([`dsp::DspHalf::report`]); nothing in HLE mode.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn report_lle(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        match self.lle.as_deref() {
            None => Ok(()),
            Some(h) => h.report(&self.dsp_requests(), f),
        }
    }
}
