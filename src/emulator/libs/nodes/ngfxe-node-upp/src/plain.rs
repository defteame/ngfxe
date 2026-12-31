// SPDX-License-Identifier: MPL-2.0

//! The plain batch (item 5; `docs/architecture/machine.md#the-fast-variants`), built from the general step's pieces
//! (`crate::node`) and the fabric's ([`Fab::device_phase`](crate::fabric::Fab)).
//!
//! A step is plain when the MCU clock runs, the pc is on no panic landmark, no prefetch abort is due, no instrument
//! that looks at every step is armed ([`Fab::plain_ok`](crate::fabric::Fab::plain_ok)) and, after the batch's first
//! step, no `--snapshot-at` event point already reached holds. Its items 6–16 reduce to the poll detector's block, the
//! NOR tripwire (only while the die is out of its array; such steps stay plain, as they are most of the 3220's boot),
//! the CPU tripwire, the instruction, the I-bit observer, the count and the delivery. The horizon (item 19) keeps item
//! 17 out of the batch.
//!
//! The batch stops before a step that is not plain, and after one whose end needs the tail (item 20, [`Plain::tail`])
//! or that sent on a link.
//! The node does not know the rewind ring, so it stops on any watchdog starvation; a tail with nothing to do is a
//! no-op, so the state is the same.
//!
//! With the decoded block cache on (`UppNode::set_mcu_blocks`), a plain step's tripwire look and instruction come from
//! blocks decoded once (`ngfxe_cpu_arm::mgba::blocks`), with the same state. Every write that can reach the MCU's code
//! drops the cache through the core's code pages (`ngfxe_cpu_arm::mgba::code`, `Fab::hand_code_writes`).
//!
//! In LLE mode with the interleave on (`StepNode::plain_interleaves`), the batch runs while agent 1 runs too: each step
//! runs its item 16b whenever its gate is open, with its inputs sampled first if the step touched a model and again
//! after a device phase that moved one. A stop from it ends the batch after that step ([`Plain::halt`]). With the
//! interleave off (`UppNode::set_interleave`), the batch runs only while agent 1 is gated and ends at the step whose
//! instruction or device phase opens its gate.

use ngfxe_cpu_arm::StepResult;
use ngfxe_emu_core::{AgentId, Plain, RunExit, StepNode};

use crate::fabric::Moved;
use crate::mcu_lead::Lead;
use crate::mcu_wait::Virt;
use crate::node::{UppNode, nor_tripwire, report_cpu_abort, step_deliver, step_ibit};

impl UppNode {
    /// The plain batch: whole steps while the count is below `until_step`. Only inside it may the repeated-NOP wait's
    /// gate idle agent 1 (`crate::lle`).
    pub(crate) fn plain_batch(&mut self, until_step: u64, events: &[u16]) -> Plain {
        if let Some(a) = self.lle.as_deref_mut() {
            a.parking = true;
        }
        let p = self.plain_batch_steps(until_step, events);
        if let Some(a) = self.lle.as_deref_mut() {
            a.parking = false;
        }
        self.unpark_nops();
        p
    }

    /// [`UppNode::plain_batch`]'s steps.
    fn plain_batch_steps(&mut self, until_step: u64, events: &[u16]) -> Plain {
        // an instrument that looks at every step keeps every step general
        if !self.fab.plain_ok() {
            return Plain::default();
        }
        {
            let (cpu, f) = (&mut self.cpu, &mut *self.fab);
            cpu.settle(f);
        }
        // only the interleaved batch passes over waiting loops (`crate::mcu_wait`) and runs the MCU ahead
        // (`crate::mcu_lead`)
        let lle = self.interleave && self.lle.is_some();
        let lead = lle && self.mcu_lead_on;
        if lle && self.mcu_wait_on && self.mcu_wait.batch() {
            // resume a loop parked at the last batch's end, else recognise afresh
            if !self.mcu_wait_resume(events) {
                self.mcu_wait.reset(&mut self.fab);
            }
            let p = if lead {
                self.plain_steps::<true, true, true>(until_step, events)
            } else {
                self.plain_steps::<true, false, true>(until_step, events)
            };
            // set the MCU where its virtual steps leave it before anything reads it
            self.mcu_wait_park();
            self.mcu_wait.batch_done();
            if p.steps != 0 {
                self.refresh_agents();
            }
            p
        } else {
            if self.mcu_wait.is_parked() {
                self.mcu_wait_end();
            }
            let p = if lead {
                self.plain_steps::<false, true, true>(until_step, events)
            } else if self.lle.is_some() {
                self.plain_steps::<false, false, true>(until_step, events)
            } else {
                self.plain_steps::<false, false, false>(until_step, events)
            };
            if p.steps != 0 {
                self.refresh_agents();
            }
            p
        }
    }

    /// The plain batch's steps. `WAIT`: pass over waiting loops; `LEAD`: run the MCU ahead; `LLE`: agent 1 may run.
    /// A read skipped ([`Once`], [`Seen`]) would find what the last one found. Each form is a function by itself:
    /// compiled in one, HLE mode's took up to a tenth more instructions a step.
    #[inline(never)]
    fn plain_steps<const WAIT: bool, const LEAD: bool, const LLE: bool>(
        &mut self,
        until_step: u64,
        events: &[u16],
    ) -> Plain {
        let wd0 = self.fab.d.uem.n_wd_starvations;
        let mut n = 0u64;
        let mut tail = false;
        let mut halt: Option<(AgentId, RunExit)> = None;
        let once = Once {
            lle: LLE && self.lle.is_some(),
            interleave: self.interleave,
            traced: self.fab.dr4t.is_some(),
            events: !events.is_empty(),
            assert_va: self.fab.panic.assert_va,
            reset_va: self.fab.panic.reset_va,
            blocks: self.cpu.blocks_on(),
        };
        let mut seen = Seen::STALE;
        // `seq`: where a straight-line step leads (no head); `xlat_after`: steps after a translated run still offered
        // as heads, held above 0 with `heads` off (`McuXlatSetup::heads`)
        let heads = self.mcu_xlat.as_deref().is_none_or(|x| x.heads());
        let tick = u8::from(heads);
        let mut seq = u32::MAX;
        let mut xlat_after = u8::from(!heads);
        while self.fab.cx.steps < until_step {
            if self.xlat_pending() {
                self.xlat_verify();
            }
            // after the first step, an event point already reached that holds now goes to the general step
            if n != 0 && once.events && events.iter().any(|&e| StepNode::event_now(&*self, e)) {
                break;
            }
            if WAIT && self.mcu_wait.is_virtual() {
                seen = Seen::STALE;
                seq = u32::MAX;
                match self.mcu_virtual_step(until_step, wd0, &mut n, &mut halt) {
                    Virt::Continue | Virt::Woken => continue,
                    Virt::End(t) => {
                        tail = t;
                        break;
                    }
                }
            }
            if !seen.known {
                seen.read(self);
            }
            // a step that is not plain goes to the general step
            if !seen.clock_on {
                break;
            }
            let s = self.fab.cx.steps;
            let pc = self.cpu.exec_pc();
            if once.landmark(pc) || self.cpu.pabt_due(s) {
                break;
            }
            // no loop is recorded where a lead holds the whole wait for the busy die (`crate::mcu_lead`)
            let held = LEAD && seen.nor_busy && seen.gate_open && self.lead_holds_the_wait();
            if WAIT && !held && self.mcu_wait.top(&self.cpu, &mut self.fab, pc) && self.mcu_wait_enter(events) {
                seen = Seen::STALE;
                continue;
            }
            if LEAD && seen.gate_open && self.lead_may() {
                match self.mcu_lead_step::<WAIT>(until_step, wd0, events, &mut n, &mut halt) {
                    Lead::No => {}
                    Lead::Continue => {
                        seen = Seen::STALE;
                        seq = u32::MAX;
                        continue;
                    }
                    Lead::End(t) => {
                        tail = t;
                        break;
                    }
                }
            }
            // a translated run (`crate::mcu_xlat`), offered only at a head (`McuXlatSetup::heads`; the two steps after
            // a run are a side exit's instruction, then the rest of its block from a resume point): asked at every
            // step, the heat count and the declines were most of the translator's cost in interpreted code. Never while
            // the die is out of its array: the translator refuses then, and the code waiting for the die must count
            // toward no block. What the batch read is read again after a run (`Seen::STALE`). The width comes from the
            // CPU state: testing the last pc alone (2 to 4 on) would take a Thumb branch over one instruction for
            // straight
            let head = pc != seq || xlat_after != 0;
            xlat_after = xlat_after.saturating_sub(tick);
            if head
                && self.mcu_xlat.as_deref().is_some_and(|x| x.live_at(s))
                && !seen.nor_busy
                && self.mcu_xlat_step::<WAIT>(until_step, &mut n)
            {
                seen = Seen::STALE;
                seq = u32::MAX;
                xlat_after = 2;
                continue;
            }
            seq = pc.wrapping_add(if self.cpu.is_thumb() { 2 } else { 4 });
            let released = self.mcu_and_16b::<WAIT>(s, pc, &once, &mut seen, &mut halt);
            let f = &mut *self.fab;
            f.cx.now = f.cx.now.wrapping_add(1);
            // the device phase's own test, asked here so a quiet step skips the call
            let moved = f.cx.fx.touched() || f.cx.now >= f.st.quiet_until;
            let mut by = Moved::Any;
            if moved {
                by = self.step_phase();
                // the world outside the MCU moved: a waiting loop's recording starts again
                if WAIT {
                    self.mcu_wait.external();
                }
                // the device phase may have moved the lines, whose cache another reader (the lead's calm check) may
                // refresh before the next delivery: the next step must look, or an interrupt comes late
                seen = Seen::STALE;
            }
            let (cpu, f) = (&self.cpu, &*self.fab);
            n += 1;
            if f.tail_due(moved, wd0, true) || f.rom_due(cpu.exec_pc()) {
                tail = true;
                break;
            }
            // a step that printed ends the batch, so the machine takes its lines at this step's count
            // (`DiagEvent::step`)
            if f.cx.fx.has_diags() || !f.d.lines.is_empty() {
                break;
            }
            if once.lle {
                if once.interleave {
                    // agent 1's inputs sampled as after item 18; a stop from item 16b is reported at the next top
                    if moved {
                        self.refresh_after(by);
                    }
                    if halt.is_some() {
                        break;
                    }
                } else if released || (moved && self.plain_lle_after_phase()) {
                    // agent 1 runs from here (released by this step, or by its device phase)
                    break;
                }
            }
        }
        if self.xlat_pending() {
            self.xlat_verify();
        }
        Plain { steps: n, tail, halt }
    }

    /// A plain step's MCU instruction and item 16 at step `s`, then, in LLE mode, item 16b. `true` when, with the
    /// interleave off, the instruction opened agent 1's gate: the batch ends with this step.
    #[inline(always)]
    fn mcu_and_16b<const WAIT: bool>(
        &mut self,
        s: u64,
        pc: u32,
        once: &Once,
        seen: &mut Seen,
        halt: &mut Option<(AgentId, RunExit)>,
    ) -> bool {
        let (cpu, f) = (&mut self.cpu, &mut *self.fab);
        f.obs.poll.block(pc);
        if seen.nor_busy {
            nor_tripwire(cpu, f, pc, s, f.cx.now);
        }
        let r = if once.blocks {
            cpu.trip_step(f, s)
        } else {
            cpu.trip_insn(f, s);
            cpu.step(f, s)
        };
        if r != StepResult::Ran {
            report_cpu_abort(cpu, f);
        }
        if WAIT {
            // the MCU's own access of a model fouls a waiting loop's recording
            if f.cx.fx.touched() {
                self.mcu_wait.touched(f);
            }
            self.mcu_wait.after(pc, cpu.exec_pc());
        }
        let masks = cpu.cpsr() & MASKS;
        f.cx.steps = s.wrapping_add(1);
        if seen.look != u64::from(masks) || !f.st.lines_fresh || f.cx.fx.touched() {
            step_ibit(cpu, f, s);
            cpu.set_steps(f.cx.steps);
            step_deliver(cpu, f);
            // a look that delivered set a mask (an entry): the next step looks again
            seen.look = if cpu.cpsr() & MASKS == masks {
                u64::from(masks)
            } else {
                NO_LOOK
            };
        } else {
            cpu.set_steps(f.cx.steps);
        }
        if once.traced {
            f.take_trace();
        }
        if !once.lle {
            return false;
        }
        if once.interleave {
            if let Some(stop) = self.interleaved_16b(&mut seen.gate_open) {
                *halt = halt.or(Some(stop));
            }
            false
        } else {
            let b = self.step_boundary();
            self.plain_lle_after_step(b).map(|stop| *halt = halt.or(stop)).is_some()
        }
    }
}

/// What a plain batch reads once: no plain step changes it.
struct Once {
    /// LLE mode.
    lle: bool,
    /// The interleaved batch (`UppNode::set_interleave`).
    interleave: bool,
    /// The DR4T trace is armed.
    traced: bool,
    /// The batch has event points to look at.
    events: bool,
    /// The panic landmarks (0: unbound), as [`ngfxe_emu_instruments::panic::Panic::at`] reads them.
    assert_va: u32,
    reset_va: u32,
    /// The MCU's decoded block cache is on.
    blocks: bool,
}

impl Once {
    /// Whether `pc` is on a panic landmark (`Panic::at`).
    #[inline(always)]
    const fn landmark(&self, pc: u32) -> bool {
        (self.assert_va != 0 && pc == self.assert_va) || (self.reset_va != 0 && pc == self.reset_va)
    }
}

/// [`Seen::look`] when the next step must look.
const NO_LOOK: u64 = u64::MAX;

/// The CPSR bits the I-bit observer (I) and the delivery (I and F) read.
const MASKS: u32 = ngfxe_cpu_arm::psr::I | ngfxe_cpu_arm::psr::F;

/// What a plain batch last read of what only a model's move changes: read again after a device phase that moved one
/// and after the waiting loop's, the lead's or the translator's turn, the gate also after each run of agent 1. Locals
/// of the batch, never state.
#[derive(Copy, Clone)]
struct Seen {
    /// The three below were read since the last move.
    known: bool,
    /// The MCU's clock runs (CC1 bit 4).
    clock_on: bool,
    /// The die is out of its array (`Fab::nor_busy`): the NOR tripwire looks at each fetch.
    nor_busy: bool,
    /// Agent 1's gate is open (the node table's record of it).
    gate_open: bool,
    /// The CPSR's I and F ([`MASKS`]) as the I-bit observer and the delivery last saw them, if that look delivered
    /// nothing and no model moved since; else [`NO_LOOK`]. While they stay so, the lines' cache is fresh and nothing is
    /// touched, a look would find the same.
    look: u64,
}

impl Seen {
    /// Nothing known: the next step reads it all, and looks.
    const STALE: Seen = Seen {
        known: false,
        clock_on: false,
        nor_busy: false,
        gate_open: false,
        look: NO_LOOK,
    };

    /// Reads what only a model's move changes, first handing the MCU's code pages what the fabric wrote
    /// (`Fab::hand_code_writes`) before any user of the pages looks.
    #[inline(always)]
    fn read(&mut self, node: &mut UppNode) {
        node.fab.hand_code_writes(&mut node.cpu);
        self.clock_on = node.fab.d.ctsi.mcu_clock_on();
        self.nor_busy = node.fab.nor_busy();
        self.gate_open = node.agents[1].domain.gate.is_open();
        self.known = true;
    }
}
