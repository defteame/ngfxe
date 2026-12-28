// SPDX-License-Identifier: MPL-2.0

//! The architecture core's state section: one [`Visitor`] visit saves and loads it.
//!
//! Its leaf is `arm` (`tiku.mcu.arm` on a node). In order: the current mode's registers, CPSR, SPSR and bank mode,
//! every bank and banked SPSR, the wait, the counts and last abort, the clock's origin and the eighths of a cycle since
//! it (version 2; version 1 counted instructions), then the MMU's and the coprocessor's visits ([`SectionMmu`] and
//! [`PageMmu`] alike: table base, domains, fault registers, control bits, FCSE id; [`Ti925tCp15`]: its registers, the
//! same whatever the die, then the TLB lockdown on a die that keeps it ([`TiIds::TLB_LOCKDOWN`]: the TI915T's); nothing
//! for [`NoMmu`] and [`NoCoprocessor`]), then, for a variant with a regime lag ([`CoreVariant::REGIME_LAG`]: the
//! TI915T's, [`Ti915tLe`]), what it keeps: the count, the next address, and each of the lag's fetches as a kind (the
//! word, an MMU fault, the bus's refusal) and a value (the word, the fault's status). A variant with caches
//! ([`CoreVariant::Caches`]) has, before the lag's, when the memory is done, in the clock's eighths, and the caches' own
//! visit (which lines they hold). A variant with none of these saves what version 2 saved before them.
//!
//! Not saved: the fetch window, the MMU's TLB (a load empties it), the clock's rate (the node's), the breakpoints and
//! the census (a load starts it again).
//!
//! Loading refuses a bank mode that is no mode's, more instructions kept than the lag, and a kind no fetch's (FORMAT).
//!
//! [`SectionMmu`]: crate::mmu::SectionMmu
//! [`PageMmu`]: crate::mmu::PageMmu
//! [`Ti925tCp15`]: crate::cp::Ti925tCp15
//! [`TiIds::TLB_LOCKDOWN`]: crate::cp::TiIds::TLB_LOCKDOWN
//! [`Ti915tLe`]: crate::variant::Ti915tLe
//! [`NoMmu`]: crate::mmu::NoMmu
//! [`NoCoprocessor`]: crate::cp::NoCoprocessor

use alloc::format;

use ngfxe_emu_core::{ResultCode, Time};
use ngfxe_emu_state::{Visit, Visitor};

use crate::abort::CpuAbort;
use crate::arch::{Arm, Prefetched};
use crate::bus::ArmBus;
use crate::cache::Caches;
use crate::cp::{NoCoprocessor, Ti925tCp15, TiIds};
use crate::mmu::{Fault, NoMmu, PageMmu, SectionMmu};
use crate::regs::mode;
use crate::variant::CoreVariant;

/// The core's section leaf.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("arm", STATE_VERSION);
/// The section's version.
pub const STATE_VERSION: u32 = 2;

/// A kept fetch's kind: the word.
const KEPT_WORD: u8 = 0;
/// ... an MMU fault, its status register's value beside.
const KEPT_FAULT: u8 = 1;
/// ... the bus's refusal.
const KEPT_REFUSED: u8 = 2;

/// The visit of what a regime lag of `lag` keeps.
fn visit_prefetched(v: &mut dyn Visitor, p: &mut Prefetched, lag: u8) {
    v.field("prefetched.count");
    v.u8(&mut p.count);
    v.field("prefetched.pc");
    v.u32(&mut p.pc);
    for slot in p.slots.iter_mut().take(usize::from(lag)) {
        let (mut kind, mut value) = match *slot {
            Ok(word) => (KEPT_WORD, word),
            Err(Some(f)) => (KEPT_FAULT, f.fsr()),
            Err(None) => (KEPT_REFUSED, 0),
        };
        v.field("prefetched.kind[i]");
        v.u8(&mut kind);
        v.field("prefetched.value[i]");
        v.u32(&mut value);
        if v.ok() && v.loading() {
            *slot = match kind {
                KEPT_WORD => Ok(value),
                KEPT_FAULT => Err(Some(Fault {
                    status: (value & 0xF) as u8,
                    domain: ((value >> 4) & 0xF) as u8,
                })),
                KEPT_REFUSED => Err(None),
                _ => {
                    let why = format!("section {}: a kept fetch's kind reads {kind}, no fetch's", v.section());
                    v.fail(ResultCode::ErrFormat, why);
                    return;
                }
            };
        }
    }
    if v.ok() && v.loading() && p.count > lag {
        let why = format!(
            "section {}: {} instructions kept, past the regime lag of {lag}",
            v.section(),
            p.count
        );
        v.fail(ResultCode::ErrFormat, why);
    }
}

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
        if V::Caches::PRESENT {
            v.field("clock.outside");
            v.u64(&mut self.run.outside);
            self.caches.visit(v);
        }
        if V::REGIME_LAG > 0 {
            visit_prefetched(v, &mut self.prefetched, V::REGIME_LAG);
        }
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

impl Visit for PageMmu {
    /// The MMU's registers, as the section MMU's; a load empties the TLB.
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

impl<I: TiIds> Visit for Ti925tCp15<I> {
    /// The coprocessor's registers, then the TLB lockdown on a die that keeps it; the MMU visits its registers itself.
    /// The identity is the type's, so not saved.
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
        if I::TLB_LOCKDOWN {
            let mut lockdown = self.tlb_lockdown();
            let [data, code] = &mut lockdown;
            for (name, x) in [("cp15.tlb_lockdown_d", data), ("cp15.tlb_lockdown_i", code)] {
                v.field(name);
                v.u32(x);
            }
            if v.ok() && v.loading() {
                self.set_tlb_lockdown(lockdown);
            }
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
