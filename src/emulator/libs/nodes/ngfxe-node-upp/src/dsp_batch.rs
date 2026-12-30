// SPDX-License-Identifier: MPL-2.0

//! The DSP-only batch: LLE mode's steps with the MCU gated and the Lead3 running, many in one node call. It is
//! `StepNode::run_plain` for agent 1, called in the machine's sleeping loop and bounded by item 19's horizon.
//!
//! A DSP-only step is the general step (`UppNode::step`; `docs/architecture/machine.md#the-step`) with the MCU gated:
//!
//! | The general step | In the batch | Why |
//! |---|---|---|
//! | the MCU clock gate and its wake | checked at the start and after each step that moved a model; the batch ends before a step with the clock running or an IRQ or FIQ up | the CTSI's lines move only when a model moves |
//! | the LST1 window; the probes (`--pc-hist`, `--watch`), the NOR tripwire, the instruction, `--swi-log`, `--watch-pc` | nothing | none armed (`Fab::plain_ok`); the rest needs the MCU's clock |
//! | the poll detector's `sleep` | the same | a no-op after the first |
//! | the boot guard's fold | nothing | the horizon ends the batch before a fold's step (`next_general_step`) |
//! | the panic check at the landmarks | once, at the start | the gated MCU's pc does not move |
//! | 16: the I-bit observer, the count, the delivery | the same | with no line up, nothing is delivered |
//! | 16b: agent 1 to the step's boundary, its inputs sampled again | the same run (`UppNode::run_lle_bracketed`), run ahead (below); inputs sampled again only after it touched a device or shared store (else `UppNode::follow_lle`) | its inputs move only when a model moves |
//! | 17: the runner's cadences | once a batch (the machine's) | no cadence falls before the horizon |
//! | 18: `now + 1`, the device phase | `now + 1`; the device phase and the sampling only when due or touched (`Fab::device_phase`) | a quiet phase changes nothing |
//! | 20: the tail | the batch's last step when the tail may hold (`Fab::tail_due`, [`Plain::tail`]) | each part is a no-op when its condition is false; the boot ROM is checked with the landmarks |
//! | 21: the sleep skip | follows the step that closes agent 1's gate, the batch's last | it never runs while agent 1 runs |
//!
//! The batch ends before a step it cannot take (the MCU's clock running or a line up, agent 1 gated, a reached event
//! point holding), which the machine then runs itself. It also ends after a step that needs the tail, printed (the
//! lines belong to that step's count), closed agent 1's gate or raised a stop in item 16b ([`Plain::halt`], reported
//! at the next top).
//!
//! Run-ahead (`docs/architecture/machine.md#run-ahead`): item 16b's run goes on across the ends of pure steps, which
//! change only the count and the clock (the fabric's `cross_step`), up to `UppNode::ahead_horizon`. The step it ends in
//! is taken as above; the steps it crossed are the batch's.
//!
//! Exact by construction: each step is the general step's work minus its no-ops. The machine's full audit compares
//! every batch with as many general steps (quiet device phases forced), and the `lle_batch` test compares whole
//! machines with and without the batch.

use ngfxe_emu_core::{AgentId, Plain, RunExit, StepNode, Time};

use crate::census::RunWhy;
use crate::fabric::in_rom;
use crate::lle::agent1_stop;
use crate::node::{UppNode, step_deliver, step_ibit, ticks};

impl UppNode {
    /// Agent 1 runs: its gate open.
    pub(crate) fn lle_runs(&self) -> bool {
        // on a core of its own ([`crate::beside`]) it does not run here
        !self.fab.away
            && self
                .lle
                .as_deref()
                .is_some_and(|a| a.agent.gate().is_open() && a.park.is_none())
    }

    /// Run-ahead's horizon (`docs/architecture/machine.md#the-rule`) at item 16b of the step whose boundary is `b`: `b`
    /// plus the `J` pure steps agent 1 may run through. `J` keeps the next top below `until_step`
    /// (`J ≤ until_step − steps`), no device phase due at a crossed step's end (`J ≤ quiet_until − (now + 1)`), no
    /// reached event point holding, and the die steady ([`UppNode::die_steady`]). With run-ahead off
    /// ([`UppNode::set_run_ahead`]), `b` itself.
    ///
    /// Where only the CTSI is due next, the following phases are predicted on a copy of the CTSI (`crate::phases`), and
    /// the horizon is the first due not predicted quiet; the run takes the quiet ones as it crosses their steps.
    fn ahead_horizon(&mut self, b: Time, until_step: u64, events: &[u16]) -> Time {
        if !self.run_ahead || events.iter().any(|&e| StepNode::event_now(self, e)) {
            self.fab.qp.disarm();
            return b;
        }
        let steady = self.die_steady();
        let f = &mut *self.fab;
        let next = f.cx.now.saturating_add(1);
        let bound = until_step.saturating_sub(f.cx.steps).min(steady);
        // dues within `bound` crossed steps after this one
        let due = f.arm_phases(next.saturating_add(bound));
        let j = bound.min(due.saturating_sub(next));
        Time(b.0.saturating_add(ticks(j)))
    }

    /// How many steps after this one the die answers as now: those before its next edge
    /// (`ngfxe_part_mem::nor::Nor::next_edge`: an operation's end, a suspend taking effect), or all with no edge. Only
    /// the MCU's commands move the die, and the MCU is asleep here or virtual, so through these steps the DSP's reads
    /// and fetches (`crate::lle::one_fabric`) see the die as stepped ones would.
    pub(crate) fn die_steady(&self) -> u64 {
        let f = &*self.fab;
        let now = f.cx.now;
        f.d.nor
            .nor
            .next_edge(now)
            .map_or(u64::MAX, |e| e.saturating_sub(now.saturating_add(1)))
    }

    /// The DSP-only batch: whole steps while the count is below `until_step`.
    pub(crate) fn dsp_batch(&mut self, until_step: u64, events: &[u16]) -> Plain {
        // LLE mode only, with no per-step observer armed
        if self.lle.is_none() || !self.fab.plain_ok() {
            return Plain::default();
        }
        {
            let (cpu, f) = (&mut self.cpu, &mut *self.fab);
            cpu.settle(f);
        }
        // the gated MCU's pc does not move: on a panic landmark or in the boot ROM (item 20d), leave every step to the
        // general step
        let pc = self.cpu.exec_pc();
        if self.fab.panic.at(pc) || in_rom(pc) {
            return Plain::default();
        }
        let wd0 = self.fab.d.uem.n_wd_starvations;
        let mut n = 0u64;
        let mut tail = false;
        let mut halt: Option<(AgentId, RunExit)> = None;
        // the clock gate is checked again only after a step that moved a model
        let mut look = true;
        while self.fab.cx.steps < until_step {
            // from the second step on, a reached event point holding is the machine's to take
            if n != 0 && !events.is_empty() && events.iter().any(|&e| StepNode::event_now(&*self, e)) {
                break;
            }
            // the clock gate: the MCU gated and not woken here; agent 1 running
            if look {
                let c = &self.fab.d.ctsi;
                if c.mcu_clock_on() || c.irq_active() || c.fiq_active() || !self.lle_runs() {
                    break;
                }
                look = false;
            }
            // the poll detector's sleep, then item 16 for the gated MCU
            {
                let (cpu, f) = (&mut self.cpu, &mut *self.fab);
                let s = f.cx.steps;
                f.obs.poll.sleep();
                step_ibit(cpu, f, s);
                f.cx.steps = s.wrapping_add(1);
                cpu.set_steps(f.cx.steps);
                step_deliver(cpu, f);
                if f.dr4t.is_some() {
                    f.take_trace();
                }
            }
            // item 16b: agent 1 to the step's boundary, or run ahead up to the horizon (crossed steps counted, the node
            // left at the step it ended in)
            let b = self.step_boundary();
            let h = self.ahead_horizon(b, until_step, events);
            let s1 = self.fab.cx.steps;
            let exit = self.run_lle_bracketed(b, h);
            self.fab.qp.disarm();
            if let Some(stop) = exit.and_then(agent1_stop) {
                halt = Some(stop);
            }
            let touched = self.fab.cx.fx.touched();
            let crossed = self.fab.cx.steps.wrapping_sub(s1);
            if crossed != 0 {
                n += crossed;
                self.cpu.set_steps(self.fab.cx.steps);
            }
            if self.fab.cx.fx.touched() {
                self.refresh_agents();
            } else {
                self.follow_lle();
            }
            // item 18: the device phase only when due or touched
            let f = &mut *self.fab;
            f.cx.now = f.cx.now.wrapping_add(1);
            let moved = f.cx.fx.touched() || f.cx.now >= f.st.quiet_until;
            if moved {
                let by = self.step_phase();
                self.refresh_after(by);
                look = true;
            }
            // the run census: why the next run will begin
            let f = &mut *self.fab;
            f.runs.next = if touched {
                RunWhy::Cut
            } else if matches!(exit, Some(RunExit::Gated)) {
                if self.lle.as_deref().is_some_and(|a| a.agent.stalled()) {
                    RunWhy::Stall
                } else {
                    RunWhy::Idle
                }
            } else if moved {
                f.runs.phase
            } else if h == b {
                RunWhy::NoAhead
            } else if f.cx.steps >= until_step {
                RunWhy::Bound
            } else {
                RunWhy::Short
            };
            n += 1;
            // item 20 ends the batch when any part of it can hold
            let f = &*self.fab;
            if f.tail_due(moved, wd0, false) {
                tail = true;
                break;
            }
            // a stop, a line, agent 1 gated: the batch's last step
            if halt.is_some() || f.cx.fx.has_diags() || !f.d.lines.is_empty() || !self.lle_runs() {
                break;
            }
        }
        if n != 0 {
            self.refresh_agents();
        }
        Plain { steps: n, tail, halt }
    }
}
