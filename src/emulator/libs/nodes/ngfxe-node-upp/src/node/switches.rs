// SPDX-License-Identifier: MPL-2.0

//! The run-time switches (not state; see [`UppNode`]), the LST1 window's events and the context's view.

use super::*;

impl UppNode {
    /// Writes a node event to the open LST1 window (`Q`: the CPU reset, with the banked registers).
    pub(super) fn lst1_event(&mut self, tag: u8) {
        if let Some(w) = self.fab.lst1_writer() {
            w.event(tag, &self.cpu);
        }
    }

    /// The audit's negative control: reports the CTSI's due `late` steps late, so the quiet window and the sleep skip
    /// pass the timer's edges. The sampled audit must then name `upp.ctsi` at its first forced tick past a missed edge.
    /// 0 (the default) is honest.
    pub fn audit_control_ctsi_due_late(&mut self, late: u64) {
        self.fab.ctsi_due_late = late;
    }

    /// Turns LLE mode's DSP-only batch on (the default) or off (`crate::dsp_batch`). Off, the machine runs each step
    /// itself: the tests' reference (`tests/tests/lle_batch.rs`).
    pub fn set_dsp_batch(&mut self, on: bool) {
        self.dsp_batch = on;
    }

    /// Turns LLE mode's interleaved batch on (the default) or off (`crate::plain`). Off, the machine takes the general
    /// step whenever agent 1 runs beside the MCU: the tests' reference.
    pub fn set_interleave(&mut self, on: bool) {
        self.interleave = on;
    }

    /// Turns LLE mode's run-ahead on (the default) or off (`docs/architecture/machine.md#run-ahead`). Off, the DSP-only
    /// batch runs agent 1 only to each step's boundary: the tests' reference.
    pub fn set_run_ahead(&mut self, on: bool) {
        self.run_ahead = on;
    }

    /// Turns LLE mode's wait-loop skip on (the default) or off (`ngfxe_cpu_c55x::spin`). Off, run-ahead interprets
    /// every iteration of a waiting loop.
    pub fn set_spin_skip(&mut self, on: bool) {
        self.spin_skip = on;
    }

    /// A test knob for LLE mode's repeated-NOP wait (`ngfxe_cpu_c55x::nopwait`), which is always on as built. `pass`
    /// off interprets every iteration of a repeated NOP; `gate` off never idles agent 1 inside one. Not state.
    pub fn nop_wait_knob(&mut self, pass: bool, gate: bool) {
        self.unpark_nops();
        if let Some(d) = self.fab.dsp.as_deref_mut() {
            d.nop_wait = one_fabric::NopKnob { pass, gate };
        }
    }

    /// Turns LLE mode's quiet ports on (the default) or off (`crate::quiet`). Off, every DSP I/O access is an event and
    /// touches its step: the A/B's reference.
    pub fn set_quiet_ports(&mut self, on: bool) {
        self.fab.quiet_ports = on;
    }

    /// Turns the MCU's further quiet accesses on (the default) or off (`crate::quiet`): its trace window and its side of
    /// the CTSI. Off, each touches its step: the A/B's reference. They need the quiet ports.
    pub fn set_mcu_quiet(&mut self, on: bool) {
        self.fab.mcu_quiet = on;
    }

    /// Turns the MCU's plain loads and stores in the banks it holds on (the default) or off (`crate::fabric`'s
    /// `held`). Off, each goes through the banks' window as a device's: the A/B's reference. LLE mode only.
    pub fn set_held_banks(&mut self, on: bool) {
        self.fab.held_plain = on;
    }

    /// The DSP's I/O accesses found quiet since the node was built. Not state.
    #[must_use]
    pub fn quiet_accesses(&self) -> u64 {
        self.fab.quiet_accesses
    }

    /// The MCU's reads found quiet since the node was built. Not state.
    #[must_use]
    pub fn mcu_quiet_reads(&self) -> u64 {
        self.fab.mcu_quiet_reads
    }

    /// The MCU's writes found quiet since the node was built. Not state.
    #[must_use]
    pub fn mcu_quiet_writes(&self) -> u64 {
        self.fab.mcu_quiet_writes
    }

    /// Looks by LLE mode's MDI state machine (`MdiSm::n_looks`), one per device phase; 0 in HLE mode. Not state, not in
    /// the run report.
    #[must_use]
    pub fn mdi_looks(&self) -> u64 {
        self.fab.d.lle.as_deref().map_or(0, |l| l.sm.n_looks)
    }

    /// Turns quiet device phases inside the run on (the default) or off (`crate::phases`). Off, the DSP-only batch's
    /// run ends at every due device phase, the CTSI-only ones included.
    pub fn set_quiet_phases(&mut self, on: bool) {
        self.fab.qp.on = on;
    }

    /// Whether quiet device phases are on.
    #[must_use]
    pub fn quiet_phases_on(&self) -> bool {
        self.fab.qp.on
    }

    /// What the quiet device phases did since the node was built. Not state.
    #[must_use]
    pub fn quiet_phases(&self) -> crate::phases::PhaseStats {
        self.fab.qp.stats
    }

    /// Turns the full run census on or off (`crate::census`, a diagnostic). On, each full device phase looks its due
    /// model up again, so the census of chain starts names it. Why each run began is noted either way.
    pub fn set_run_census(&mut self, on: bool) {
        self.fab.runs.on = on;
    }

    /// Device phases that did work since the node was built (the deterministic proxy). Not state.
    #[must_use]
    pub fn device_phases(&self) -> u64 {
        self.fab.device_phases
    }

    /// The machine context.
    #[must_use]
    pub fn ctx(&self) -> &Ctx {
        &self.fab.cx
    }
}
