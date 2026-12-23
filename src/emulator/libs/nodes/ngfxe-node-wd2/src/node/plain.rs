// SPDX-License-Identifier: MPL-2.0

//! Whole MCU steps inside the machine's plain horizon (item 5). The horizon already excludes the runner's
//! cadences, inputs, snapshots and rewind points. Each step runs the same MCU and device phase as the general
//! step. If the MCU releases the DSP, that DSP runs to the same boundary before the device phase (item 16b).
//! A release by the device phase takes effect at the next step. Either release ends the batch.

use ngfxe_emu_core::{AgentId, Effects, IrqInputs, Node, Plain, PowerMode, RunExit, Time};

use super::Wd2Node;
use super::stretch::Leave;
use crate::fabric::{TPS, ticks};

const MCU: AgentId = AgentId(0);

/// A step ending at the horizon is allowed. Leave a pending event point to the machine.
#[inline]
fn budget(a: AgentId, step: u64, until_step: u64, events: &[u16]) -> u64 {
    if a == MCU && events.is_empty() {
        until_step.saturating_sub(step)
    } else {
        0
    }
}

/// The device phase would return at its first test. In particular an input ending the quiet window, a model
/// touched since the previous phase and a device due at the new time each require the full phase.
#[inline]
fn unchanged(now: u64, due: u64, fx: &Effects, lines: IrqInputs) -> bool {
    now.saturating_add(1) < due
        && !fx.touched()
        && !fx.is_live()
        && fx.pending_abort().is_none()
        && !fx.has_diags()
        && lines == IrqInputs::NONE
}

impl Wd2Node {
    /// Run the whole steps available while the DSP remains gated.
    pub(super) fn plain_batch(&mut self, a: AgentId, until_step: u64, events: &[u16]) -> Plain {
        let mut p = Plain::default();
        if !self.fab.levers.mcu_batch {
            return p;
        }
        self.fab.note_code();
        let f = &self.fab;
        let limit = budget(a, f.cx.steps, until_step, events);
        if limit == 0
            || !self.dsp_out()
            || self.cpu.waiting()
            || f.stop.is_some()
            || f.cx.fx.pending_abort().is_some()
            || f.cx.fx.has_diags()
            || f.cx.fx.tracing()
            || f.cx.fx.has_trace()
            || f.tap.as_deref().is_some_and(|tap| tap.file.is_some())
            || f.mem.stores.has_hits()
        {
            return p;
        }
        let starvations = f.d.uem.n_wd_starvations;
        let led = f.lead.on;
        let poll = f.levers.mcu_wait && f.levers.dsp_sample && f.levers.quiet_source;
        while p.steps < limit {
            // whole steps, from the batch's second, as its first samples the DSP; ahead of the DSP from its first
            let mut leave = Leave::No;
            let whole = p.steps != 0 && (self.fab.levers.mcu_stretch || self.mcu_xlat.is_some());
            if (whole || self.fab.lead.on)
                && !self.fab.poll.recording()
                && let Some(ran) = self.mcu_stretch(limit - p.steps)
            {
                p.steps += ran.whole;
                leave = ran.leave;
                if p.steps == limit {
                    break;
                }
            }
            // the MCU is set back to a step before ([`crate::lead`])
            if self.fab.lead.dead {
                break;
            }
            let end = Time(ticks(self.fab.cx.now).saturating_add(TPS));
            let writes = self.fab.view.counters().n_writes;
            if poll && leave != Leave::Poll {
                self.fab.poll.before();
            }
            let mcu = self.run_agent(MCU, end);
            if self.fab.lead.dead {
                break;
            }
            p.steps += 1;
            let released = !self.dsp_out();
            if released {
                let dsp = self.agents[1].id;
                match self.run_agent(dsp, end) {
                    RunExit::Limit | RunExit::Yield | RunExit::Gated => {}
                    exit => p.halt = Some((dsp, exit)),
                }
            }
            self.fab.note_code();
            // The MCU run just sampled the DSP. An unchanged phase cannot open its gate. The DSP's sample only
            // takes the time on a transition from gated to running, so the only change here is to the node's time
            // and both records' local times \[D: Agent::sample and Lead3Agent::follow\].
            let f = &self.fab;
            if f.levers.dsp_sample
                && !released
                && mcu == RunExit::Limit
                && !self.cpu.waiting()
                && f.stop.is_none()
                && f.view.counters().n_writes == writes
                && unchanged(f.cx.now, f.quiet_until, &f.cx.fx, self.cpu.irq_lines())
                && f.lines() == IrqInputs::NONE
                && end != Time::NEVER
            {
                self.fab.cx.now = end.0 / TPS;
                self.agents[0].local = end;
                self.agents[1].local = end;
                if poll {
                    p.steps += self.after_poll(limit - p.steps);
                }
            } else {
                if poll {
                    self.fab.poll.clear();
                }
                self.device_phase(end);
                self.fab.note_code();
            }
            let f = &self.fab;
            if f.stop.is_some()
                || f.cx.fx.pending_abort().is_some()
                || f.d.uem.power_state() != PowerMode::On
                || f.d.uem.n_wd_starvations != starvations
                || self.cpu.waiting()
                || mcu != RunExit::Limit
            {
                p.tail = true;
                break;
            }
            if released || !self.dsp_out() || f.cx.fx.has_diags() || f.mem.stores.has_hits() {
                break;
            }
            // a lead ended at the MCU's access: the next is [`Wd2Node::lead_batch`]'s
            if led && !f.lead.on {
                break;
            }
        }
        if poll {
            self.fab.poll.clear();
        }
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_whole_step_can_end_at_the_horizon() {
        assert_eq!(budget(MCU, 50, 49, &[]), 0);
        assert_eq!(budget(MCU, 50, 50, &[]), 0);
        assert_eq!(budget(MCU, 50, 51, &[]), 1);
        assert_eq!(budget(MCU, 50, 63, &[]), 13);
        assert_eq!(budget(MCU, u64::MAX - 1, u64::MAX, &[]), 1);
    }

    #[test]
    fn no_dsp_batch_or_step_at_an_event_point() {
        assert_eq!(budget(AgentId(1), 50, 63, &[]), 0);
        assert_eq!(budget(MCU, 50, 63, &[1]), 0);
    }

    #[test]
    fn the_due_tick_an_input_or_any_interrupt_keeps_the_second_sampling() {
        let mut fx = Effects::default();
        let low = IrqInputs::NONE;
        assert!(unchanged(17, 19, &fx, low));
        assert!(!unchanged(17, 18, &fx, low));
        assert!(!unchanged(17, 0, &fx, low));
        assert!(!unchanged(u64::MAX, u64::MAX, &fx, low));
        for line in [ngfxe_cpu_arm::IRQ_LINE, ngfxe_cpu_arm::FIQ_LINE] {
            assert!(!unchanged(17, 19, &fx, IrqInputs(line.0)));
        }
        fx.touch();
        assert!(!unchanged(17, 19, &fx, low));
        let _ = fx.take_touched();
        fx.raise(ngfxe_emu_core::NetId(0));
        assert!(!unchanged(17, 19, &fx, low));
    }
}
