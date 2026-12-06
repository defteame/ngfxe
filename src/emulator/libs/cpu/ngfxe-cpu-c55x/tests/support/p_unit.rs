// SPDX-License-Identifier: MPL-2.0

//! The P unit's test support: status bits set through the layout, never by bit number; a core whose interrupts can be
//! taken (stack pointers written, a vector table in RAM pointing at the test's handlers); the interrupt lines.

#![allow(dead_code, unused_imports, unreachable_pub)]

use ngfxe_cpu_c55x::status::place;
use ngfxe_cpu_c55x::{BareBus, Config, Lead3, Mode, Place, StatusLayout, Step, int_line};
use ngfxe_emu_core::{IrqInputs, Processor};

use super::Asm;

/// The C54x-compatible mode's configuration: the Lead3's page model with revision 2's status layout, where C54CM has
/// a place (the Lead3's `ST1_55` bit 5 is not C54CM, and the compiled code runs as C54CM = 0).
pub fn c54_config() -> Config {
    Config {
        status: StatusLayout::Rev2,
        ..Config::lead3()
    }
}

/// What mode `m` reads in a fresh core of `cfg` when the layout gives it no place, or `None` when it has one.
pub fn fixed(cfg: Config, m: Mode) -> Option<bool> {
    match place(cfg.status, m) {
        Place::At { .. } => None,
        Place::Fixed(v) => Some(v),
    }
}

/// The page the test vector table lives in (program bytes `0x010000`–`0x0100FF`): IVPD = IVPH = this.
pub const VEC_PAGE: u16 = 0x0100;
/// Where the handlers go: vector `n`'s at `HANDLERS + n × 0x40`.
pub const HANDLERS: u32 = 0x01_1000;
/// The data stack's top and the system stack's.
pub const SP0: u16 = 0x3000;
pub const SSP0: u16 = 0x3800;

/// Sets or clears mode `m` with [`Lead3::set_mode`]; a mode with no place is left alone.
pub fn set(c: &mut Lead3<BareBus>, m: Mode, v: bool) {
    let _placed = c.set_mode(m, v);
}

/// Mode `m`'s place in the core's layout: (register, bit).
pub fn at(c: &Lead3<BareBus>, m: Mode) -> (u8, u8) {
    match place(c.config().status, m) {
        Place::At { reg, bit } => (reg, bit),
        Place::Fixed(_) => panic!("{m:?} has no place in this layout"),
    }
}

/// A vector record at vector `n` pointing to `target` (byte 0 `0x6A`, then the address, then four `NOP`s).
pub fn vector(bus: &mut BareBus, page: u16, n: u8, target: u32) {
    let at = (u32::from(page) << 8) | (u32::from(n) << 3);
    let rec = [
        0x6A,
        (target >> 16) as u8,
        (target >> 8) as u8,
        target as u8,
        0x20,
        0x20,
        0x20,
        0x20,
    ];
    bus.load(at, &rec);
}

/// The handler address of vector `n` in the test layout.
pub const fn handler(n: u8) -> u32 {
    HANDLERS + (n as u32) * 0x40
}

/// Makes interrupts takeable: both stack pointers written, IVPD = IVPH = [`VEC_PAGE`] with every vector's record
/// pointing at [`handler`], each handler `RETI` unless the test loads its own; INTM cleared and every maskable
/// vector enabled.
pub fn ready(c: &mut Lead3<BareBus>, bus: &mut BareBus) {
    let mut reti = Asm::default();
    reti.ins("0100100E xxxxx101", &[], None, &[]);
    for n in 0..32u8 {
        vector(bus, VEC_PAGE, n, handler(n));
        bus.load(handler(n), &reti.bytes);
    }
    let r = c.regs_mut();
    r.sp = SP0;
    r.ssp = SSP0;
    r.sp_init = true;
    r.ssp_init = true;
    r.ivpd = VEC_PAGE;
    r.ivph = VEC_PAGE;
    r.ier = [0xFFFC, 0x07FF];
    set(c, Mode::Intm, false);
}

/// Drives interrupt line `n` (1 NMI, 2–26) high, the others low.
pub fn raise(c: &mut Lead3<BareBus>, n: u8) {
    c.set_irq_inputs(int_line(n).unwrap());
}

/// All lines low.
pub fn lower(c: &mut Lead3<BareBus>) {
    c.set_irq_inputs(IrqInputs::NONE);
}

/// Steps until the pc is `pc` (at most `max` steps), each step running.
pub fn until(c: &mut Lead3<BareBus>, bus: &mut BareBus, pc: u32, max: usize) {
    for i in 0..max {
        if c.regs().pc == pc {
            return;
        }
        let s = c.step(bus);
        assert_eq!(s, Step::Ran, "step {i}: {:?}", c.stopped());
    }
    assert_eq!(c.regs().pc, pc, "not reached in {max} steps");
}

/// The stop a run of at most `max` steps ends in.
pub fn stop_of(c: &mut Lead3<BareBus>, bus: &mut BareBus, max: usize) -> ngfxe_cpu_c55x::Stop {
    for _ in 0..max {
        match c.step(bus) {
            Step::Ran => {}
            Step::Stopped => return c.take_stop().unwrap().stop,
            Step::Idle => panic!("idle"),
        }
    }
    panic!("no stop in {max} steps");
}

/// The operand byte of an AR-indirect mode: register `n`, Table 6-2's modifier `code` (the ISA's encoder).
pub use ngfxe_isa_c55x::operand::ar_indirect as ar;

/// The `bits`-wide label field that makes a relative branch whose bundle ends at `end` land on `to`.
pub fn rel(end: u32, to: u32, bits: u32) -> u32 {
    (to.wrapping_sub(end)) & ((1 << bits) - 1)
}
