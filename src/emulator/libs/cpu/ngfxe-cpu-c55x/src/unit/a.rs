// SPDX-License-Identifier: MPL-2.0

//! The A unit: the pointer, page, buffer and repeat-count registers, the data moves, the stack, the bit manipulations
//! of registers and memory and the A-unit ALU, each row as its SPRU374G page says \[C:doc\].
//!
//! | Module | Family |
//! |---|---|
//! | `alu` | the A-unit ALU (`AADD`, `ASUB`, `AMOV`, `AMAR`) and `BAND`'s bit-field comparison |
//! | `regs` | the CPU registers' loads and stores, with the Lead3's MDP05/MDP67 forms |
//! | `xregs` | revision 2's extended registers, which only the revision-2 reading decodes |
//! | `moves` | data moves, `DELAY` and the swaps |
//! | `stack` | `PSH`/`POP` |
//! | `bits` | bit manipulations of registers and memory |
//!
//! Rows with an accumulator operand field (`ACx`, `dbl(ACx)`, `HI(ACx)`, …; this crate's `s`/`d`/`a`/`b` letters) are
//! the D unit's (`unit.rs`), except the stack's `PSH`/`POP dbl(ACx)` and the swaps, kept here by choice. The D unit
//! also takes the compares: `CMP`/`CMPAND`/`CMPOR src RELOP dst`, and `CMP Smem == K16, TCx`, which SPRU374G runs in
//! the A-unit ALU. A generic register operand (`FSSS`/`FDDD`) that is an accumulator takes the D unit's helpers
//! ([`d`](super::d)): a load through the dedicated path, extended by SXMD.
//!
//! Order inside an instruction: a stored register is read after its operand's address is formed
//! (`moves::mov_src_smem`); a loaded register is written after it, so a pointer loaded through itself keeps the loaded
//! value \[S\]. An `Smem` operand's `*SP(k)` uses SP before the instruction's own push or pop \[S\]. Every register
//! load is zero-extended or cut to the destination's width (p. 5-265); a load of BRC1 loads BRS1 too.

use crate::bus::C55xBus;
use crate::exec::{Exec, Page, Seen, field};
use crate::regs::{PDP_MASK, Reg};
use crate::stop::Stop;
use crate::unit::Table;

mod alu;
mod bits;
mod moves;
mod regs;
mod stack;
mod xregs;

pub(crate) use moves::swaps;

/// A CPU register the load and store families name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Cpu {
    Dp,
    Cdp,
    Bsa(u8),
    Sp,
    Ssp,
    Bk(u8),
    Dph,
    Mdp05,
    Mdp67,
    Pdp,
    Csr,
    Brc(u8),
    Trn(u8),
    Rptc,
}

fn cpu_get<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, c: Cpu) -> u16 {
    let r = x.r();
    match c {
        Cpu::Dp => r.dp(),
        Cpu::Cdp => r.cdp(),
        Cpu::Bsa(n) => r.bsa(n),
        Cpu::Sp => r.sp(),
        Cpu::Ssp => r.ssp(),
        Cpu::Bk(n) => r.bk(n),
        Cpu::Dph => u16::from(r.dph()),
        Cpu::Mdp05 => u16::from(r.mdp05()),
        Cpu::Mdp67 => u16::from(r.mdp67()),
        Cpu::Pdp => r.pdp(),
        Cpu::Csr => r.csr(),
        Cpu::Brc(n) => r.brc(n),
        Cpu::Trn(n) => r.trn(n),
        Cpu::Rptc => r.rptc(),
    }
}

fn cpu_set<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, c: Cpu, v: u16) {
    let noted = match c {
        Cpu::Dp => Some(field::DP),
        Cpu::Cdp => Some(field::CDP),
        Cpu::Bsa(n) => Some(field::bsa(n)),
        Cpu::Bk(n) => Some(field::bk(n)),
        Cpu::Pdp => Some(field::PDP),
        Cpu::Csr => Some(field::CSR),
        Cpu::Brc(0) => None,
        Cpu::Brc(_) => Some(field::BRS1),
        Cpu::Trn(n) => Some(field::trn(n)),
        Cpu::Rptc => Some(field::RPTC),
        // their writers note them
        Cpu::Sp | Cpu::Ssp | Cpu::Dph | Cpu::Mdp05 | Cpu::Mdp67 => None,
    };
    if let Some(f) = noted {
        x.wrote(f);
    }
    match c {
        Cpu::Dp => x.put_dp(v),
        Cpu::Cdp => x.put_cdp(v),
        Cpu::Bsa(n) => x.put_bsa(n, v),
        Cpu::Sp => x.set_sp(v),
        Cpu::Ssp => x.set_ssp(v),
        Cpu::Bk(n) => x.put_bk(n, v),
        Cpu::Dph => x.set_page(Page::Dph, v),
        Cpu::Mdp05 => x.set_page(Page::Mdp05, v),
        Cpu::Mdp67 => x.set_page(Page::Mdp67, v),
        Cpu::Pdp => x.put_pdp(v & PDP_MASK),
        Cpu::Csr => x.put_csr(v),
        Cpu::Brc(0) => x.set_brc(0, v),
        Cpu::Brc(_) => {
            x.set_brc(1, v);
            x.put_brs1(v);
        }
        Cpu::Trn(n) => x.put_trn(n, v),
        Cpu::Rptc => x.put_rptc(v),
    }
}

/// An auxiliary or temporary register (`TAx`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Ta {
    T(u8),
    Ar(u8),
}

/// The `TAx` a four-bit register field names; an accumulator code is not one.
fn ta(code: u32) -> Result<Ta, Stop> {
    match Reg::of(code) {
        Reg::T(n) => Ok(Ta::T(n)),
        Reg::Ar(n) => Ok(Ta::Ar(n)),
        Reg::Ac(_) => Err(Stop::Invalid(
            "an accumulator where the row takes an auxiliary or temporary register",
        )),
    }
}

fn ta_get(r: Seen<'_>, t: Ta) -> u16 {
    match t {
        Ta::T(n) => r.t(n),
        Ta::Ar(n) => r.ar(n),
    }
}

fn ta_set<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, t: Ta, v: u16) {
    match t {
        Ta::T(n) => x.set_t(n, v),
        Ta::Ar(n) => set_ar(x, n, v),
    }
}

/// Writes ARn, noted for a parallel pair's one-write rule ([`Exec::wrote`]).
pub(crate) fn set_ar<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, n: u8, v: u16) {
    x.write_ar(n, v);
}

/// Registers the A unit's rows by their `ngfxe-isa-c55x` patterns; each family's module registers its own.
pub(crate) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    alu::register(t);
    regs::register(t);
    xregs::register(t);
    moves::register(t);
    stack::register(t);
    bits::register(t);
}
