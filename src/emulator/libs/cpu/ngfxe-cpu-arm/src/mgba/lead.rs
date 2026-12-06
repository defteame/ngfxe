// SPDX-License-Identifier: MPL-2.0

//! The MCU lead's marks (`ngfxe-node-upp`'s `mcu_lead`): the node runs the core alone ahead of the DSP over a stretch
//! of steps, and may have to set it back to where any of them left it. A [`LeadMark`] taken after each instruction
//! holds what a kept instruction can change; the binding, taken once at the lead's start, holds the rest.
//!
//! A kept instruction changes \[D: the handlers, the binding's hooks\] the core's architectural state ([`MgbaCore`]),
//! the fetch window (when a branch leaves the region) and the tripwire's counts, with a form's first pc, opcode and
//! step. The rest of the binding moves only with an exception, a quirk or a refused fetch
//! ([`Arm7tdmi::lead_events`]). The in-flight record is the step's scratch; the run state is the node's.
//!
//! A mark has two parts (a whole mark is ~500 bytes, too much to copy after every instruction). What most instructions
//! change is taken every time. The rest (the other banks' registers and SPSRs, `halted`, the tripwire's form counts)
//! moves only when the core switches banks ([`Arm7tdmi::set_privilege_mode`]) or the tripwire's checks leave their
//! inline path; each of those moves a generation the core keeps (not state), and a mark takes the rest only when a
//! generation moved since the previous mark, or for the lead's first. The rest of mark `i` is that of the last mark at
//! or before `i` that took it.
//!
//! [`Arm7tdmi::lead_set`] takes the core and window from the mark (its rest from the mark holding it), the binding from
//! the lead's start with the mark's tripwire counts, and a form's first execution when it fell at or before the mark's
//! step.

use crate::mgba::MgbaBus;
use crate::mgba::cpu::{Arm7tdmi, Binding, MgbaCore, Window};
use crate::mgba::tripwire::TRIP_N;
use crate::variant::CoreVariant;

/// The core after one instruction of a lead; its rest only when it may have moved since the previous mark.
#[derive(Clone, Debug, Default)]
pub struct LeadMark {
    gprs: [u32; 16],
    cpsr: u32,
    spsr: u32,
    prefetch: [u32; 2],
    thumb: bool,
    privilege_mode: u32,
    cycles: i32,
    next_event: i32,
    shifter_carry_out: i32,
    shifter_operand: u32,
    n_arm: u64,
    n_thumb: u64,
    n_thumb_mul: u64,
    c_taint: bool,
    c_taint_pc: u32,
    win: Window,
    /// The core's generations when the mark was taken.
    gens: (u32, u32),
    /// The mark that holds this one's rest (itself when it took it).
    rest_at: usize,
    /// The rest, valid when `rest_at` is this mark's own index.
    banked_registers: [[u32; 7]; 6],
    banked_spsrs: [u32; 6],
    halted: i32,
    n: [u64; TRIP_N],
}

impl<V: CoreVariant, B: MgbaBus> Arm7tdmi<V, B> {
    /// The sum of the binding's counts an exception, a quirk or a refused fetch moves: an instruction that leaves it
    /// and [`Binding::pending_pabt`] as they were changed nothing in the binding but the tripwire.
    #[must_use]
    #[inline(always)]
    pub fn lead_events(&self) -> u64 {
        let b = &self.bind;
        b.n_undef
            .wrapping_add(b.n_swi)
            .wrapping_add(b.n_dabt)
            .wrapping_add(b.n_pabt)
            .wrapping_add(b.n_cp15_hits)
            .wrapping_add(b.n_fetch_sentinel)
    }

    /// Takes the core's mark into `marks[j]` (no allocation), with the rest when `j` is 0 or a generation moved since
    /// `marks[j - 1]`.
    #[inline(always)]
    pub fn lead_mark(&self, marks: &mut [LeadMark], j: usize) {
        let gens = (self.bank_gen, self.trip_gen);
        let rest_at = if j == 0 || marks[j - 1].gens != gens {
            j
        } else {
            marks[j - 1].rest_at
        };
        let m = &mut marks[j];
        // every field of the core by name: a field added to the core must be added to the mark
        let MgbaCore {
            gprs,
            cpsr,
            spsr,
            halted,
            banked_registers,
            banked_spsrs,
            shifter_carry_out,
            prefetch,
            thumb,
            privilege_mode,
            cycles,
            next_event,
            shifter_operand,
        } = &self.core;
        m.gprs = *gprs;
        m.cpsr = *cpsr;
        m.spsr = *spsr;
        m.prefetch = *prefetch;
        m.thumb = *thumb;
        m.privilege_mode = *privilege_mode;
        m.cycles = *cycles;
        m.next_event = *next_event;
        m.shifter_carry_out = *shifter_carry_out;
        m.shifter_operand = *shifter_operand;
        let t = &self.bind.trip;
        m.n_arm = t.n_arm;
        m.n_thumb = t.n_thumb;
        m.n_thumb_mul = t.n_thumb_mul;
        m.c_taint = t.c_taint;
        m.c_taint_pc = t.c_taint_pc;
        m.win = self.win;
        m.gens = gens;
        m.rest_at = rest_at;
        if rest_at == j {
            m.banked_registers = *banked_registers;
            m.banked_spsrs = *banked_spsrs;
            m.halted = *halted;
            m.n = t.n;
        }
    }

    /// Sets the core to where `marks[i]` was taken. `start` is the binding at the lead's start (every instruction since
    /// kept, none moving [`Arm7tdmi::lead_events`] or the latch); `step` is the mark's machine step. The in-flight
    /// record is cleared.
    pub fn lead_set(&mut self, start: &Binding, marks: &[LeadMark], i: usize, step: u64) {
        let m = &marks[i];
        let r = &marks[m.rest_at];
        let c = &mut self.core;
        c.gprs = m.gprs;
        c.cpsr = m.cpsr;
        c.spsr = m.spsr;
        c.prefetch = m.prefetch;
        c.thumb = m.thumb;
        c.privilege_mode = m.privilege_mode;
        c.cycles = m.cycles;
        c.next_event = m.next_event;
        c.shifter_carry_out = m.shifter_carry_out;
        c.shifter_operand = m.shifter_operand;
        c.banked_registers = r.banked_registers;
        c.banked_spsrs = r.banked_spsrs;
        c.halted = r.halted;
        // the tripwire's first executions that fell at or before the mark's step stay (a quiet tripwire announces
        // none; an announced one ends a lead before its instruction is kept)
        let live = &self.bind.trip;
        let mut firsts = [None; TRIP_N];
        for (k, f) in firsts.iter_mut().enumerate() {
            if start.trip.n[k] == 0 && r.n[k] != 0 && live.first_step[k] <= step {
                *f = Some((live.first_pc[k], live.first_op[k], live.first_step[k]));
            }
        }
        self.bind.clone_from(start);
        let t = &mut self.bind.trip;
        for (k, f) in firsts.into_iter().enumerate() {
            if let Some((pc, op, s)) = f {
                t.first_pc[k] = pc;
                t.first_op[k] = op;
                t.first_step[k] = s;
            }
        }
        t.n = r.n;
        t.n_arm = m.n_arm;
        t.n_thumb = m.n_thumb;
        t.n_thumb_mul = m.n_thumb_mul;
        t.c_taint = m.c_taint;
        t.c_taint_pc = m.c_taint_pc;
        self.win = m.win;
        self.fly = crate::mgba::cpu::InFlight::default();
    }
}
