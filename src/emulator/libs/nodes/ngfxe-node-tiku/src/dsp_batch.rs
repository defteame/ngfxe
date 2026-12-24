// SPDX-License-Identifier: MPL-2.0

//! The DSP batch: the steps in which the MCU waits and a DSP runs, many in one node call, and one DSP's run across their
//! ends while the other is gated (`docs/architecture/machine.md#run-ahead`). It is `StepNode::run_plain` for a DSP, which
//! the machine calls in its sleeping loop, bounded by its horizon.
//!
//! A step of it is the general step with the MCU in its wait (`crate::idle`):
//!
//! | The general step | In the batch | Why |
//! |---|---|---|
//! | the MCU's run: its lines where stale, the stop it took, its count to the step's end | the lines at the step's top; a line that would come up, or no wait, ends the batch before the step with nothing of it done; the count once, at the batch's end | a waiting core with no line up runs nothing, and nobody reads its count |
//! | each DSP whose gate is open, by index, to the step's end | the same, or past it (below) | |
//! | the device phase | only where the quiet window ended or something was touched | it returns at its first test otherwise |
//! | the DSPs' inputs sampled | where one can have moved (`crate::levers`) | |
//! | the tail | the batch's last step, where a part of it may hold ([`Plain::tail`]) | |
//!
//! Run-ahead: while one DSP runs alone, its run goes on across the ends of pure steps, which change only the count and
//! the clock ([`ngfxe_emu_core::StepCrossing::cross_step`]), up to the step whose end the quiet window, the batch's
//! bound or the NOR's next edge falls in. The MCU waits, the other DSP is gated and devices reach memory in device phases
//! alone, so nothing the run reads can change under it. An event ends the run in its step, taken as any: an access to a
//! port, a write to memory another master sees (the API RAM, the RAM the DSPs share with both mailboxes' cursors, a
//! bank the MCU has a window on, the SDRAM), a fault. While both DSPs run, each stops at every step's end, by index,
//! unless the switch [`crate::levers::DSPS_APART`] runs them apart over a window of steps (`crate::dsps_apart`).
//!
//! The batch ends before a step that is the machine's: the MCU woken, both DSPs gated, a reached event point holding. It
//! ends after one that needs the tail, printed, or raised a stop ([`Plain::halt`]).
//!
//! The MCU at rest ([`Rest`]) is waiting, or virtual in a held waiting loop (`crate::mcu_wait`), beside an awake DSP:
//! then a line the loop leaves unmasked is what wakes it, its world is checked after each step, and at the batch's end
//! it is set where its passed steps leave it.
//!
//! The switch [`crate::levers::DSP_BATCH`]; not state.

use ngfxe_emu_core::{AgentId, Plain, PowerMode, RunExit, StepNode, Time};

use crate::fabric::ticks;
use crate::node::TikuNode;

/// What the MCU does while the batch runs the DSPs' steps.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub(crate) enum Rest {
    /// It waits for an interrupt (`crate::idle`): any line up wakes it, and its count moves at the batch's end.
    Waiting,
    /// It runs a held waiting loop, virtual (`crate::mcu_wait`): a line the loop leaves unmasked wakes it, as does its
    /// world moved, and it is set at the batch's end.
    Virtual,
}

impl TikuNode {
    /// Whether DSP `k` runs: its gate open, as its record has it.
    fn dsp_runs(&self, k: usize) -> bool {
        self.agents[1 + k].gate().is_open()
    }

    /// How far a DSP running alone may go from the step in progress, whose end is `b`: past the ends of the steps that
    /// nothing falls due in, the last below the batch's bound `until_step`.
    fn dsp_horizon(&self, b: Time, until_step: u64) -> Time {
        let f = &*self.fab;
        let next = f.cx.now.saturating_add(1);
        // the die answers a DSP's reads as it does now up to its next edge
        let steady =
            f.d.nor
                .nor
                .next_edge(f.cx.now)
                .map_or(u64::MAX, |e| e.saturating_sub(next));
        let j = until_step
            .saturating_sub(f.cx.steps)
            .min(steady)
            .min(f.quiet_until.saturating_sub(next));
        Time(b.0.saturating_add(ticks(j)))
    }

    /// The DSP batch while the MCU waits: whole steps while the count is below `until_step`.
    pub(crate) fn dsp_batch(&mut self, until_step: u64, events: &[u16]) -> Plain {
        self.dsp_batch_with(Rest::Waiting, until_step, events)
    }

    /// The DSP batch with the MCU at `rest`.
    pub(crate) fn dsp_batch_with(&mut self, rest: Rest, until_step: u64, events: &[u16]) -> Plain {
        let f = &*self.fab;
        if !f.levers.dsp_batch || self.dsps.is_none() || f.run.per_insn || f.run.guard.armed() {
            self.wait_set();
            return Plain::default();
        }
        let wd0 = f.d.uem.n_wd_starvations;
        let mut p = Plain::default();
        while self.fab.cx.steps < until_step {
            if p.steps != 0 && events.iter().any(|&e| StepNode::event_now(&*self, e)) {
                break;
            }
            // a step that is not the batch's is left whole: the lines that would wake the MCU are not worked into the
            // controllers here, or a snapshot at this step's top would have them a step early
            let stale = self.fab.lines_stale;
            let rests = match rest {
                Rest::Waiting => {
                    self.cpu.waiting()
                        && !((stale && self.fab.lines_would_wake()) || (!stale && self.cpu.irq_lines().0 != 0))
                }
                Rest::Virtual => self.wait_lines_ok(),
            };
            if !rests || self.fab.stop.is_some() || !(self.dsp_runs(0) || self.dsp_runs(1)) {
                break;
            }
            // the MCU's part: its lines where a device moved
            if stale {
                self.sync();
                self.take_idle_stop();
            }
            // both DSPs through a window apart (`crate::dsps_apart`), the step it leaves open as any after it
            if self.fab.levers.dsps_apart && rest == Rest::Waiting && self.dsp_runs(0) && self.dsp_runs(1) {
                p.steps += self.dsps_apart(until_step);
                if !(self.dsp_runs(0) || self.dsp_runs(1)) {
                    break;
                }
            }
            self.fab.cx.steps = self.fab.cx.steps.wrapping_add(1);
            if self.fab.levers.dsp_stale {
                self.refresh_agents();
            }
            // each DSP whose gate is open, by index: one may open the next one's
            for k in 0..2 {
                if !self.dsp_runs(k) {
                    continue;
                }
                let b = Time(ticks(self.fab.cx.now.saturating_add(1)));
                let h = if self.dsp_runs(1 - k) {
                    b
                } else {
                    self.dsp_horizon(b, until_step)
                };
                let s = self.fab.cx.steps;
                self.note_bound(self.dsp_runs(1 - k), until_step);
                match self.run_dsp_to(k, b, h) {
                    RunExit::Limit | RunExit::Yield | RunExit::Gated => {}
                    exit => {
                        p.halt.get_or_insert((AgentId(1 + k as u8), exit));
                    }
                }
                p.steps += self.fab.cx.steps.wrapping_sub(s);
            }
            p.steps += 1;
            // the device phase, where it has something to do
            let f = &mut *self.fab;
            f.cx.now = f.cx.now.wrapping_add(1);
            if f.cx.fx.touched() || f.cx.now >= f.quiet_until {
                self.beside_phase(false);
            }
            let f = &mut *self.fab;
            if f.levers.dsp_stale || !f.levers.dsp_sample {
                self.refresh_agents();
            }
            let f = &*self.fab;
            if f.cx.fx.pending_abort().is_some()
                || f.stop.is_some()
                || f.d.latch.pending
                || f.d.uem.power_state() != PowerMode::On
                || f.d.uem.n_wd_starvations != wd0
            {
                p.tail = true;
                break;
            }
            if p.halt.is_some() || f.cx.fx.has_diags() || !f.d.lines.is_empty() {
                break;
            }
            // the held loop's world after the step: a DSP's write, a device phase
            if rest == Rest::Virtual && !self.wait_world_holds() {
                break;
            }
        }
        match rest {
            Rest::Waiting if p.steps != 0 => self.cpu.wait_to(Time(ticks(self.fab.cx.now))),
            Rest::Waiting => {}
            Rest::Virtual => self.wait_set(),
        }
        if p.steps != 0 {
            self.refresh_agents();
        }
        p
    }
}
