// SPDX-License-Identifier: MPL-2.0

//! The `cpu` state section through `ngfxe-emu-core`'s [`Visitor`]: one visit saves and loads it byte for byte, in the
//! saved order (`docs/architecture/machine.md#sections`). Every field is live state as the binding keeps it, the
//! tripwire's included.
//!
//! Loading checks what the core would otherwise trust. An execution mode other than ARM (0) or Thumb (1) is refused
//! (FORMAT); the build facts (the CP15 no-op, `--swi-nop`, the tripwire's quiet) must equal the live core's (MISMATCH).
//! The fetch window is derived state: it follows the loaded pc at the next [`RunOn::run`] or [`Arm7tdmi::settle`],
//! keeping the latch and the sentinel count the section restored.
//!
//! [`RunOn::run`]: ngfxe_emu_core::RunOn::run

use alloc::format;

use ngfxe_emu_core::ResultCode;
use ngfxe_emu_state::{Skip, Visit, Visitor};

use crate::abort::CpuAbort;
use crate::mgba::MgbaBus;
use crate::mgba::cpu::{Arm7tdmi, InFlight};
use crate::mgba::processor::Pending;
use crate::mgba::records::SwiEvent;
use crate::variant::CoreVariant;

/// The core's section leaf, the instruction set `arm` in any product. A node composes the name under the agent the
/// core is (`mcu.arm`; `cmt.mcu.arm` under the node's id on a two-node board). The UPP node's format names it flat,
/// `cpu`.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("arm", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 4;

/// An `ARMCore` `int32_t` the core keeps as a `u32`, visited as [`Visitor::i32`] (the same four bytes).
fn i32_bits(v: &mut dyn Visitor, r: &mut u32) {
    let mut x = i32::from_ne_bytes(r.to_ne_bytes());
    v.i32(&mut x);
    *r = u32::from_ne_bytes(x.to_ne_bytes());
}

/// An SWI record's visit (`last_swi`).
fn visit_swi(v: &mut dyn Visitor, s: &mut SwiEvent) {
    v.field("c->last_swi.seq");
    v.u64(&mut s.seq);
    v.field("c->last_swi.pc");
    v.u32(&mut s.pc);
    v.field("c->last_swi.imm");
    v.u32(&mut s.imm);
    v.field("c->last_swi.r0");
    v.u32(&mut s.r0);
    v.field("c->last_swi.r1");
    v.u32(&mut s.r1);
    v.field("c->last_swi.ret");
    v.u32(&mut s.ret);
    v.field("c->last_swi.mode");
    v.u8(&mut s.mode);
    v.field("c->last_swi.thumb");
    v.bool(&mut s.thumb);
}

/// The visit of one abort record.
fn visit_abort(v: &mut dyn Visitor, a: &mut CpuAbort) {
    v.field("ab[i]->step");
    v.u64(&mut a.step);
    v.field("ab[i]->pc");
    v.u32(&mut a.pc);
    v.field("ab[i]->addr");
    v.u32(&mut a.addr);
    v.field("ab[i]->size");
    v.u8(&mut a.size);
    v.field("ab[i]->is_write");
    v.bool(&mut a.is_write);
    v.field("ab[i]->prefetch");
    v.bool(&mut a.prefetch);
    v.field("ab[i]->thumb");
    v.bool(&mut a.thumb);
    v.field("ab[i]->mode");
    v.u8(&mut a.mode);
    v.field("ab[i]->source");
    v.bytes(&mut a.source.0);
}

impl<V: CoreVariant, B: MgbaBus> Visit for Arm7tdmi<V, B> {
    /// The `cpu` section, field for field.
    fn visit(&mut self, v: &mut dyn Visitor) {
        let k = &mut self.core;
        // struct ARMCore: the int32 registers, kept as their bits, visited as int32s
        for g in &mut k.gprs {
            v.field("k->gprs[i]");
            i32_bits(v, g);
        }
        v.field("k->cpsr.packed");
        i32_bits(v, &mut k.cpsr);
        v.field("k->spsr.packed");
        i32_bits(v, &mut k.spsr);
        v.field("k->cycles");
        v.i32(&mut k.cycles);
        v.field("k->nextEvent");
        v.i32(&mut k.next_event);
        v.field("k->halted");
        v.int(&mut k.halted);
        for bank in &mut k.banked_registers {
            for r in bank {
                v.field("k->bankedRegisters[m][i]");
                i32_bits(v, r);
            }
        }
        for s in &mut k.banked_spsrs {
            v.field("k->bankedSPSRs[m]");
            i32_bits(v, s);
        }
        v.field("k->shifterOperand");
        i32_bits(v, &mut k.shifter_operand);
        v.field("k->shifterCarryOut");
        v.i32(&mut k.shifter_carry_out);
        v.field("k->prefetch[0]");
        v.u32(&mut k.prefetch[0]);
        v.field("k->prefetch[1]");
        v.u32(&mut k.prefetch[1]);
        let mut exec_mode = u32::from(k.thumb);
        v.field("k->executionMode");
        v.enum_bits(&mut exec_mode, 4);
        if v.ok() && v.loading() {
            if exec_mode > 1 {
                let why = format!(
                    "section {}: executionMode reads {exec_mode}, neither ARM (0) nor Thumb (1)",
                    v.section()
                );
                v.fail(ResultCode::ErrFormat, why);
                return;
            }
            k.thumb = exec_mode == 1;
        }
        v.field("k->privilegeMode");
        v.enum_bits(&mut k.privilege_mode, 4);
        // the fetch window (its region, mask and cached wait states, re-derived below) and the wiring: named, not saved
        for _ in 0..7 {
            v.skip(Skip::Derived);
        }
        for _ in 0..19 {
            v.skip(Skip::Wiring);
        }
        // the binding
        let b = &mut self.bind;
        v.field("c->pending_pabt");
        v.bool(&mut b.pending_pabt);
        v.field("c->pabt_addr");
        v.u32(&mut b.pabt_addr);
        v.field("c->cp15_noop");
        v.fact(u64::from(b.cp15_noop), "the CP15 no-op mode");
        v.field("c->n_cp15_hits");
        v.u64(&mut b.n_cp15_hits);
        v.field("c->n_undef");
        v.u64(&mut b.n_undef);
        v.field("c->n_swi");
        v.u64(&mut b.n_swi);
        v.field("c->n_fetch_sentinel");
        v.u64(&mut b.n_fetch_sentinel);
        v.field("c->swi_nop");
        v.fact(u64::from(b.swi_nop), "the SWI no-op debug mode (--swi-nop)");
        visit_swi(v, &mut b.last_swi);
        v.field("c->swi_imm");
        v.u32s(&mut b.swi_imm);
        v.field("c->swi_imm_n");
        v.u64s(&mut b.swi_imm_n);
        v.field("c->n_swi_other");
        v.u64(&mut b.n_swi_other);
        b.trip.visit(v);
        v.skip(Skip::Wiring); // tap
        v.skip(Skip::Wiring); // tap_user
        v.field("c->n_dabt");
        v.u64(&mut b.n_dabt);
        v.field("c->n_pabt");
        v.u64(&mut b.n_pabt);
        visit_abort(v, &mut b.first_abort);
        visit_abort(v, &mut b.last_abort);
        for _ in 0..9 {
            v.skip(Skip::Transient); // in_step … dabt_regs
        }
        v.skip(Skip::Input); // inject_dabt_at
        v.skip(Skip::Input); // inject_pabt_at
        v.field("c->pabt_injected");
        v.bool(&mut b.pabt_injected);

        if v.loading() && v.ok() {
            // the fetch window follows the restored pc before the next instruction (Arm7tdmi::settle)
            self.fly = InFlight::default();
            self.win.region = None;
            self.run.window_stale = true;
            self.run.pending = Pending::None;
            self.run.bps.clear_resume();
            // the code pages (not state) drop whole over the loaded memory (`crate::mgba::code`)
            self.drop_code();
        }
    }
}
