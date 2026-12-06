// SPDX-License-Identifier: MPL-2.0

//! The stack: `PSH`/`POP` of registers, memory and long words (SPRU374G pp. 5-355 to 5-371), an accumulator's
//! included (`PSH`/`POP dbl(ACx)`, 5-369, 5-359) \[C:doc\].

use crate::bus::C55xBus;
use crate::exec::{Ea, Exec};
use crate::predecode::Op;
use crate::regs::Reg;
use crate::stop::Stop;
use crate::unit::{Table, d, ea};

use super::set_ar;

/// The stack's rows.
pub(super) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    // ---- the stack
    t.on("0101000E SSSSx110", psh_src);
    t.on("0101000E DDDDx010", pop_dst);
    t.on("0011100E SSSSDDDD", psh_src2);
    t.on("0011101E SSSSDDDD", pop_dst2);
    t.on("10110101 MMMMMMMM", psh_smem);
    t.on("10111011 MMMMMMMM", pop_smem);
    t.on("10110111 MMMMMMMM", psh_dbl);
    t.on("10111000 MMMMMMMM", pop_dbl);
    t.on("0101000E xxssx111", psh_dbl_acc);
    t.on("0101000E xxddx011", pop_dbl_acc);
    t.on("11100100 MMMMMMMM SSSSx0xx", psh_src_smem);
    t.on("11100100 MMMMMMMM DDDDx1xx", pop_dst_smem);
}

/// `PSH src` (p. 5-367): an accumulator's bits 15–0.
fn psh_src<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let v = x.r().reg16(Reg::of(o.f(b'S')));
    x.push(v)
}

/// Writes a popped word to a generic register: an accumulator's bits 15–0 only, bits 39–16 kept (p. 5-356).
fn pop_to<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, r: Reg, v: u16) {
    match r {
        Reg::Ac(n) => d::acc_merge(x, n, u64::from(v), 0xFFFF),
        Reg::T(n) => x.set_t(n, v),
        Reg::Ar(n) => set_ar(x, n, v),
    }
}

/// `POP dst` (p. 5-357).
fn pop_dst<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let v = x.pop()?;
    pop_to(x, Reg::of(o.f(b'D')), v);
    Ok(())
}

/// `PSH src1, src2` (p. 5-366): SP down by 2, src1 at SP, src2 at SP + 1.
fn psh_src2<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let v1 = x.r().reg16(Reg::of(o.f(b'S')));
    let v2 = x.r().reg16(Reg::of(o.f(b'D')));
    x.push(v2)?;
    x.push(v1)
}

/// `POP dst1, dst2` (p. 5-356): dst1 from SP, dst2 from SP + 1, SP up by 2. The page gives no result for one register
/// twice \[U\]: a stop.
fn pop_dst2<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    if o.f(b'S') == o.f(b'D') {
        return Err(Stop::Invalid("POP dst1, dst2 with one register twice [U]"));
    }
    let v1 = x.pop()?;
    let v2 = x.pop()?;
    pop_to(x, Reg::of(o.f(b'S')), v1);
    pop_to(x, Reg::of(o.f(b'D')), v2);
    Ok(())
}

/// `PSH Smem` (p. 5-370).
fn psh_smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let v = read_after_move(x, ea, 1)?;
    x.push(v)
}

/// A push's memory operand, read after the address phase has moved SP (and SSP) down by `n` (SPRU371F Figure 1-7: "SP
/// during pushes and pops" is modified in the address phase, the operand read in the read phase after it) \[C:doc\].
/// Only an operand at the MMR of SP or SSP can tell.
fn read_after_move<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, ea: Ea, n: i16) -> Result<u16, Stop> {
    x.move_sp(-n);
    let v = x.read16(ea);
    x.move_sp(n);
    v
}

/// `POP Smem` (p. 5-360): the operand's address formed before the pop moves SP \[S\].
fn pop_smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let v = x.pop()?;
    x.write16(ea, v)
}

/// `PSH dbl(Lmem)` (p. 5-371): SP down by 2, the high word at SP, the low at SP + 1.
fn psh_dbl<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let ea = ea::lmem(x, o)?;
    // read after the address phase's move, as [`read_after_move`]
    x.move_sp(-2);
    let v = x.read32(ea);
    x.move_sp(2);
    let v = v?;
    x.push(v as u16)?;
    x.push((v >> 16) as u16)
}

/// `POP dbl(Lmem)` (p. 5-361): the high word from SP, the low from SP + 1, SP up by 2.
fn pop_dbl<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let ea = ea::lmem(x, o)?;
    let hi = x.pop()?;
    let lo = x.pop()?;
    x.write32(ea, u32::from(hi) << 16 | u32::from(lo))
}

/// `PSH dbl(ACx)` (p. 5-369): SP down by 2, ACx(31–16) at SP, ACx(15–0) at SP + 1; the guard bits are not pushed.
fn psh_dbl_acc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let v = x.r().ac(o.f(b's') as u8 & 3) as u32;
    x.push(v as u16)?;
    x.push((v >> 16) as u16)
}

/// `POP dbl(ACx)` (p. 5-359): ACx(31–16) from SP, ACx(15–0) from SP + 1, the guard bits ACx(39–32) kept; SP up by
/// 2.
fn pop_dbl_acc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let n = o.f(b'd') as u8 & 3;
    let hi = x.pop()?;
    let lo = x.pop()?;
    d::acc_merge(x, n, u64::from(hi) << 16 | u64::from(lo), 0xFFFF_FFFF);
    Ok(())
}

/// `PSH src, Smem` (p. 5-368): SP down by 2, src at SP, the word at SP + 1.
fn psh_src_smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let v = x.r().reg16(Reg::of(o.f(b'S')));
    let w = read_after_move(x, ea, 2)?;
    x.push(w)?;
    x.push(v)
}

/// `POP dst, Smem` (p. 5-358): dst from SP, the word at SP + 1 to Smem, SP up by 2.
fn pop_dst_smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let v1 = x.pop()?;
    let v2 = x.pop()?;
    pop_to(x, Reg::of(o.f(b'D')), v1);
    x.write16(ea, v2)
}
