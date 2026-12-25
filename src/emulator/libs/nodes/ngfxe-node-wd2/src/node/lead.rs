// SPDX-License-Identifier: MPL-2.0

//! The node's part of the MCU's lead ([`crate::lead`]): where one starts, the MCU's batch in it, the MCU's set-back.

use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_emu_core::{AgentId, Node, Plain, PowerMode, RunExit, RunOn, Time};

use super::Wd2Node;
use super::stretch::End;
use crate::dsp::DspAgent;
use crate::fabric::ticks;
use crate::lead::{LeadStats, Stage};

impl Wd2Node {
    /// The DSP's agent back from the lead, where it ended.
    #[inline]
    pub(super) fn lead_back(&mut self) {
        if let Some(d) = self.fab.lead_dsp() {
            self.dsp = d;
        }
    }

    /// Whether the MCU has steps to itself: the DSP's gate is closed, or the DSP comes after them.
    #[inline]
    pub(super) fn dsp_out(&self) -> bool {
        self.fab.lead.on || !self.agents[1].gate().is_open()
    }

    /// Starts a lead at this step's top: its steps, 0 where none may start.
    fn lead_start(&mut self, until_step: u64) -> u64 {
        let f = &*self.fab;
        let n = until_step.saturating_sub(f.cx.steps).min(f.lead_cap());
        let fx = &f.cx.fx;
        let still = n != 0
            && f.cx.now == f.cx.steps
            && !f.running
            && f.stop.is_none()
            && !f.reset_stop
            && !fx.touched()
            && !fx.has_diags()
            && !fx.has_trace()
            && !fx.tracing()
            && !fx.is_live()
            && fx.pending_abort().is_none()
            && !f.mem.stores.has_hits()
            && f.d.uem.power_state() == PowerMode::On
            && f.d.uem.power_mode() == ngfxe_pmic_uem::mode::PWR_ON
            && f.tap.as_deref().is_none_or(|t| t.file.is_none())
            && f.dsp
                .as_deref()
                .is_some_and(|d| d.steps.is_none() && d.reg_log.is_none())
            && self.dsp.lead3().is_some_and(|a| a.observer.is_none())
            && !self.cpu.waiting()
            && self.cpu.irq_lines() == f.lines()
            && ticks(f.cx.now + n + 2) != u64::MAX;
        if !still {
            self.fab.lead.stats.no += 1;
            return 0;
        }
        let dsp = core::mem::replace(&mut self.dsp, DspAgent::none());
        let save = self.cpu.save();
        self.fab.lead_begin(dsp, save, n);
        n
    }

    /// The steps from here with the MCU ahead of the DSP and the devices, lead after lead; beside an idle DSP by the quiet
    /// windows.
    pub(super) fn lead_batch(&mut self, a: AgentId, until_step: u64, events: &[u16]) -> Plain {
        let mut p = Plain::default();
        if a != AgentId(0) || !events.is_empty() {
            return p;
        }
        let from = self.fab.cx.steps;
        let starved = self.fab.d.uem.n_wd_starvations;
        while self.fab.cx.steps < until_step {
            if !self.agents[1].gate().is_open() {
                let q = self.plain_batch(a, until_step, events);
                (p.tail, p.halt) = (q.tail, q.halt);
                let f = &*self.fab;
                if q.steps == 0 || q.tail || q.halt.is_some() || f.cx.fx.has_diags() || f.mem.stores.has_hits() {
                    break;
                }
                continue;
            }
            let n = self.lead_start(until_step);
            if n == 0 {
                break;
            }
            let top = self.fab.cx.steps;
            let q = self.plain_batch(a, top + n, events);
            if self.fab.lead.on {
                // at a step's top: the DSP and the devices up to it
                self.fab.lead_settle(false);
                if !self.fab.lead.dead {
                    self.sync();
                    self.refresh_agents();
                }
            }
            p.halt = q.halt;
            if let Some(exit) = self.fab.lead.halt.take() {
                p.halt = Some((self.agents[1].id, exit));
            }
            let mut tail = q.tail;
            if self.fab.lead.dead {
                let halt = self.lead_set_back();
                p.halt = p.halt.or(halt);
                tail = false;
            }
            let f = &*self.fab;
            if tail
                || f.stop.is_some()
                || f.cx.fx.pending_abort().is_some()
                || f.d.uem.power_state() != PowerMode::On
                || f.d.uem.n_wd_starvations != starved
                || self.cpu.waiting()
            {
                p.tail = true;
                break;
            }
            if p.halt.is_some() || f.cx.steps == top || f.cx.fx.has_diags() || f.mem.stores.has_hits() {
                break;
            }
        }
        p.steps = self.fab.cx.steps - from;
        p
    }

    /// Sets the MCU back to the end of its part of the step in which the DSP and the devices stopped, and takes that step
    /// to its end by turns; how the DSP's run ended, where the machine has to know. What the stores noted on the way is taken
    /// in before the MCU runs again: a lead does not go on over it ([`Wd2Node::lead_batch`]).
    #[cold]
    fn lead_set_back(&mut self) -> Option<(AgentId, RunExit)> {
        self.fab.poll.clear();
        let s = self.fab.lead.at.0;
        let (stage, save) = self.fab.lead_undo();
        self.lead_back();
        if let Some(save) = save {
            self.cpu.restore(&save);
        }
        let to = self.fab.cx.now + u64::from(stage != Stage::Over);
        if to > s {
            let end = Time(ticks(to));
            let last = self.cpu.count_by(end);
            while self.cpu.count() < last && !self.cpu.waiting() {
                if matches!(self.mcu_code(last), End::Break | End::Waits) {
                    break;
                }
            }
            // the loop does not pass a breakpoint reported just before the lead: the core's own run does, to the same end. No
            // core waits here: a wait ends the lead in its step, and these are the steps before it
            let _ = RunOn::run(&mut *self.cpu, &mut *self.fab, end);
        }
        self.fab.lead_over();
        let mut halt = None;
        if stage == Stage::Dsp {
            let bracket = self.fab.lead_goes_on();
            let end = Time(ticks(to));
            let exit = self.dsp.go(&mut self.fab, end, end, bracket);
            self.fab.lead.live = false;
            self.refresh_agents();
            if !matches!(exit, RunExit::Limit | RunExit::Yield | RunExit::Gated) {
                halt = Some((self.agents[1].id, exit));
            }
        }
        if stage == Stage::Over {
            self.sync();
            self.refresh_agents();
        } else {
            self.device_phase(Time(ticks(to)));
        }
        halt
    }

    /// The leads' counts.
    #[must_use]
    pub fn lead_stats(&self) -> LeadStats {
        self.fab.lead.stats
    }

    /// The leads' counts as lines, once one was taken.
    #[must_use]
    pub fn lead_lines(&self) -> Vec<String> {
        self.fab.lead.lines()
    }
}
