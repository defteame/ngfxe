// SPDX-License-Identifier: MPL-2.0

//! The DSP batch: the steps in which the MCU waits for an interrupt (`crate::idle`) and the DSP runs, many in one node
//! call, the DSP's run across their ends (`docs/architecture/machine.md#run-ahead`). It is `StepNode::run_plain` for the
//! DSP, which the machine calls in its sleeping loop, bounded by its horizon.
//!
//! A step of it is the general step with the MCU in its wait:
//!
//! | The general step | In the batch | Why |
//! |---|---|---|
//! | the MCU's run: its count to the step's end | the count once, at the batch's end; no wait or a line up ends the batch before the step | a waiting core with no line up runs nothing, and nobody reads its count |
//! | the DSP, its gate open, to the step's end | the same, or on past it (below) | |
//! | the device phase | only where the quiet window ended or something was touched | it returns at its first test otherwise |
//! | the MCU's lines | the same, after each run of the DSP's | a port of the DSP's can raise one |
//! | the tail | the batch's last step, where a part of it may hold ([`Plain::tail`]) | |
//!
//! The DSP's run goes on across the ends of pure steps, which change only the count and the clock
//! ([`crate::dsp::DspAgent::run_to`]), up to the step whose end the quiet window or the batch's bound falls in, or the
//! last in which the flash answers it as now. The MCU waits and devices reach memory in device phases alone, so nothing
//! the run reads can change under it. An event ends the run in its step, taken as any: an access to a port, a write to
//! memory the MCU sees, a fault. Where the DSP idles too, the steps up to the next due pass as the machine's sleep skip
//! has them.
//!
//! The switch [`crate::levers::DSP_BATCH`]; not state.

use ngfxe_emu_core::{Node, Plain, PowerMode, RunExit, Time};

use super::Wd2Node;
use crate::fabric::{Fab, ticks};

impl Fab {
    /// The last step, by the node time it starts at, that a run begun in the step in progress may reach into, `room`
    /// steps being left after this one: its end may be due, no end before it is, and the flash answers a DSP that `runs`
    /// as it does now.
    pub(crate) fn last_quiet(&self, room: u64, runs: bool) -> u64 {
        let t = self.cx.now;
        if self.cx.fx.touched() {
            return t;
        }
        let steady = self
            .d
            .nor
            .first()
            .filter(|_| runs)
            .and_then(|a| a.nor.next_edge(t))
            .filter(|&e| e > t)
            .unwrap_or(u64::MAX);
        t.saturating_add(room)
            .min(self.quiet_until.saturating_sub(1))
            .min(steady.saturating_sub(1))
            .max(t)
    }
}

impl Wd2Node {
    /// Whether nothing looks at every step, and the phone is on with nothing to report.
    fn dsp_batch_ok(&self) -> bool {
        let f = &*self.fab;
        f.levers.dsp_batch
            && f.stop.is_none()
            && f.cx.fx.pending_abort().is_none()
            && !f.cx.fx.has_diags()
            && !f.cx.fx.tracing()
            && !f.cx.fx.has_trace()
            && !f.mem.stores.has_hits()
            && f.d.uem.power_state() == PowerMode::On
            && f.tap.as_deref().is_none_or(|t| t.file.is_none())
            && f.dsp
                .as_deref()
                .is_some_and(|d| d.steps.is_none() && d.reg_log.is_none())
            && self.dsp.lead3().is_some_and(|a| a.observer.is_none())
    }

    /// The steps while the count is below `until_step` and the MCU waits.
    pub(super) fn dsp_batch(&mut self, until_step: u64, events: &[u16]) -> Plain {
        let mut p = Plain::default();
        self.fab.note_code();
        if !events.is_empty() || !self.dsp_batch_ok() {
            return p;
        }
        let from = self.fab.cx.steps;
        let starvations = self.fab.d.uem.n_wd_starvations;
        while self.fab.cx.steps < until_step && self.cpu.waiting() && self.cpu.irq_lines().0 == 0 {
            let runs = self.agents[1].gate().is_open();
            let t = self.fab.cx.now;
            self.fab.cx.steps += 1;
            let last = self.fab.last_quiet(until_step - self.fab.cx.steps, runs);
            if runs {
                let exit = self
                    .dsp
                    .run_to(&mut self.fab, Time(ticks(t + 1)), Time(ticks(last + 1)));
                self.refresh_agents();
                if !matches!(exit, RunExit::Limit | RunExit::Yield | RunExit::Gated) {
                    p.halt = Some((self.agents[1].id, exit));
                }
            } else {
                self.fab.cx.steps += last - t;
                self.fab.cx.now = last;
            }
            // the end of the step the run ended in: its device phase looks at the time and what was touched
            let end = self.fab.cx.now + 1;
            if end >= self.fab.quiet_until || self.fab.cx.fx.touched() {
                self.device_phase(Time(ticks(end)));
            } else {
                self.fab.cx.now = end;
                self.sync();
            }
            self.fab.note_code();
            let f = &*self.fab;
            if f.stop.is_some()
                || f.cx.fx.pending_abort().is_some()
                || f.d.uem.power_state() != PowerMode::On
                || f.d.uem.n_wd_starvations != starvations
            {
                p.tail = true;
                break;
            }
            if p.halt.is_some() || f.cx.fx.has_diags() || f.mem.stores.has_hits() {
                break;
            }
        }
        p.steps = self.fab.cx.steps - from;
        if p.steps != 0 {
            self.cpu.wait_to(Time(ticks(self.fab.cx.now)));
            self.refresh_agents();
        }
        p
    }
}
