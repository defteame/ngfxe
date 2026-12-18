// SPDX-License-Identifier: MPL-2.0

//! The architecture core's state section: one [`Visitor`] visit saves and loads it.
//!
//! Its leaf is `arm` (`tiku.mcu.arm` on a node). In order: the current mode's registers, CPSR, SPSR and bank mode,
//! every bank and banked SPSR, the wait, the counts and last abort, the clock's origin and the eighths of a cycle since
//! it (version 2; version 1 counted instructions), then the MMU's and the coprocessor's visits ([`SectionMmu`]: table
//! base, domains, fault registers, control bits, FCSE id; [`Ti925tCp15`]: its registers; nothing for [`NoMmu`] and
//! [`NoCoprocessor`]).
//!
//! Not saved: the fetch window, the MMU's TLB (a load empties it), the clock's rate (the node's), the breakpoints and
//! the census (a load starts it again).
//!
//! Loading refuses a bank mode that is no mode's (FORMAT).
//!
//! [`SectionMmu`]: crate::mmu::SectionMmu
//! [`Ti925tCp15`]: crate::cp::Ti925tCp15
//! [`NoMmu`]: crate::mmu::NoMmu
//! [`NoCoprocessor`]: crate::cp::NoCoprocessor

use alloc::format;

use ngfxe_emu_core::{ResultCode, Time};
use ngfxe_emu_state::{Visit, Visitor};

use crate::abort::CpuAbort;
use crate::arch::Arm;
use crate::bus::ArmBus;
use crate::cp::{NoCoprocessor, Ti925tCp15};
use crate::mmu::{NoMmu, SectionMmu};
use crate::regs::mode;
use crate::variant::CoreVariant;

/// The core's section leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("arm", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 2;

/// The visit of one abort record.
fn visit_abort(v: &mut dyn Visitor, a: &mut CpuAbort) {
    v.field("last_abort.step");
    v.u64(&mut a.step);
    v.field("last_abort.pc");
    v.u32(&mut a.pc);
    v.field("last_abort.addr");
    v.u32(&mut a.addr);
    v.field("last_abort.size");
    v.u8(&mut a.size);
    v.field("last_abort.is_write");
    v.bool(&mut a.is_write);
    v.field("last_abort.prefetch");
    v.bool(&mut a.prefetch);
    v.field("last_abort.thumb");
    v.bool(&mut a.thumb);
    v.field("last_abort.mode");
    v.u8(&mut a.mode);
    v.field("last_abort.source");
    v.bytes(&mut a.source.0);
}

impl<V: CoreVariant, B: ArmBus> Visit for Arm<V, B>
where
    V::Mmu: Visit,
    V::Cp15: Visit,
{
    fn visit(&mut self, v: &mut dyn Visitor) {
        let r = &mut self.regs;
        for g in &mut r.r {
            v.field("r[i]");
            v.u32(g);
        }
        v.field("cpsr");
        v.u32(&mut r.cpsr);
        v.field("spsr");
        v.u32(&mut r.spsr);
        v.field("bank_mode");
        v.u32(&mut r.bank_mode);
        if v.ok() && v.loading() && !mode::is_valid(r.bank_mode) {
            let why = format!("section {}: bank_mode reads {:#x}, no mode's", v.section(), r.bank_mode);
            v.fail(ResultCode::ErrFormat, why);
            return;
        }
        for bank in &mut r.banked {
            for x in bank {
                v.field("banked[m][i]");
                v.u32(x);
            }
        }
        for s in &mut r.banked_spsr {
            v.field("banked_spsr[m]");
            v.u32(s);
        }
        v.field("waiting");
        v.bool(&mut self.waiting);
        let c = &mut self.counts;
        for (name, x) in [
            ("counts.steps", &mut c.steps),
            ("counts.undef", &mut c.undef),
            ("counts.swi", &mut c.swi),
            ("counts.pabt", &mut c.pabt),
            ("counts.dabt", &mut c.dabt),
            ("counts.irq", &mut c.irq),
            ("counts.fiq", &mut c.fiq),
        ] {
            v.field(name);
            v.u64(x);
        }
        visit_abort(v, &mut c.last_abort);
        let mut t0 = self.run.t0.0;
        v.field("clock.t0");
        v.u64(&mut t0);
        v.field("clock.since");
        v.u64(&mut self.run.since);
        self.mmu.visit(v);
        self.cp15.visit(v);
        if v.ok() && v.loading() {
            self.run.t0 = Time(t0);
            self.dabt = None;
            self.census = crate::arch::Census::default();
            self.drop_window();
        }
    }
}

impl Visit for SectionMmu {
    /// The MMU's registers; a load empties the TLB.
    fn visit(&mut self, v: &mut dyn Visitor) {
        let (mut control, mut ttb, mut dacr, mut fsr, mut far, mut fcse) = (
            self.control(),
            self.ttb(),
            self.dacr(),
            self.fsr(),
            self.far(),
            self.fcse(),
        );
        for (name, x) in [
            ("mmu.control", &mut control),
            ("mmu.ttb", &mut ttb),
            ("mmu.dacr", &mut dacr),
            ("mmu.fsr", &mut fsr),
            ("mmu.far", &mut far),
            ("mmu.fcse", &mut fcse),
        ] {
            v.field(name);
            v.u32(x);
        }
        if v.ok() && v.loading() {
            self.load(control, ttb, dacr, fsr, far, fcse);
        }
    }
}

impl Visit for Ti925tCp15 {
    /// The coprocessor's registers; the MMU visits its registers itself.
    fn visit(&mut self, v: &mut dyn Visitor) {
        let mut r = self.regs();
        for (name, x) in [
            ("cp15.control", &mut r.control),
            ("cp15.ifar", &mut r.ifar),
            ("cp15.context", &mut r.context),
            ("cp15.ticonfig", &mut r.ticonfig),
            ("cp15.i_max", &mut r.i_max),
            ("cp15.i_min", &mut r.i_min),
            ("cp15.thread", &mut r.thread),
        ] {
            v.field(name);
            v.u32(x);
        }
        if v.ok() && v.loading() {
            self.set_regs(r);
        }
    }
}

impl Visit for NoMmu {
    /// Nothing.
    fn visit(&mut self, v: &mut dyn Visitor) {
        let _ = v;
    }
}

impl Visit for NoCoprocessor {
    /// Nothing.
    fn visit(&mut self, v: &mut dyn Visitor) {
        let _ = v;
    }
}
