// SPDX-License-Identifier: MPL-2.0

//! The D unit: the accumulators' arithmetic, MACs, loads and stores, and the generic-register computations that run
//! in the D unit ([`crate::unit`]'s ownership table), from SPRU374G's per-instruction pages \[C:doc\].
//!
//! | Module | Rows |
//! |---|---|
//! | `dp` | none: the datapath every row shares |
//! | `alu` | arithmetic, bitwise operations and compares on generic registers and memory; `MAX`, `MIN`, `ABS`, `NEG` |
//! | `shift` | the shifts and rotates; the ALU operations with a shifted accumulator or constant |
//! | `mac` | the multiplies and MACs, the dual MACs, MACs with a parallel load or store, the GSM rows with a MAC half |
//! | `mem` | the accumulator arithmetic with a memory operand; the dual 16-bit and conditional rows |
//! | `acc` | the accumulator loads, stores and moves; `ADD::MOV`, `SUB::MOV`, `MOV::MOV` |
//! | `special` | `ROUND`, `SAT`, `EXP`, `MANT::NEXP`, `BCNT`, `BFXTR`, `BFXPA`, the extremum searches |
//! | `dual` | none: the `Xmem`/`Ymem`/`Cmem` operands |
//!
//! The other units own the generic-register moves, loads and stores, `PSH`/`POP`, the register-bit rows, `SWAP` and the
//! flow (`B ACx`, `CALL ACx`, `BCC … src RELOP K8`); their accumulator cases call [`acc_set`], [`acc_merge`],
//! [`extend16`] and [`acc_move`].

use crate::bus::C55xBus;
use crate::exec::Exec;
use crate::regs::AC_MASK;
use crate::status::Mode;
use crate::unit::Table;

mod acc;
mod alu;
pub(crate) mod dp;
mod dual;
mod mac;
mod mem;
mod shift;
mod special;
#[cfg(test)]
mod tests;

/// The D unit's rows.
pub(crate) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    acc::register(t);
    alu::register(t);
    shift::register(t);
    mac::register(t);
    mem::register(t);
    special::register(t);
}

/// Sets accumulator `n` to the 40-bit pattern `v`, as the dedicated load path does (no overflow detection).
pub fn acc_set<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, n: u8, v: u64) {
    x.write_ac(n, v & AC_MASK, AC_MASK);
}

/// Sets the bits `mask` of accumulator `n` to `v`'s and keeps the others: a pop's load of bits 15–0 or 31–0 (the
/// guard bits kept, SPRU374G pp. 5-356, 5-359, 5-362), or a register-bit instruction's one bit (p. 5-100). In a
/// parallel pair, the other instruction's write of the other bits stands.
pub fn acc_merge<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, n: u8, v: u64, mask: u64) {
    let mask = mask & AC_MASK;
    let a = x.live().ac(n);
    x.write_ac(n, (a & !mask) | (v & mask), mask);
}

/// A word extended to 40 bits by SXMD: sign-extended when SXMD = 1, zero-extended when 0 (SPRU374G p. 5-255)
/// \[C:doc\].
#[must_use]
pub fn extend16<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, v: u16) -> u64 {
    dp::pat(i128::from(dp::sx16(x, v, x.mode(Mode::Sxmd))))
}

/// A long word extended to 40 bits by SXMD (SPRU374G p. 5-246) \[C:doc\].
#[must_use]
pub fn extend32<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, v: u32) -> u64 {
    dp::pat(i128::from(dp::sx32(x, v, x.mode(Mode::Sxmd))))
}

/// Moves the 40-bit value `v` into accumulator `n` through the D-unit ALU (SPRU374G p. 5-273) \[C:doc\]: with `m40`
/// false an overflow at bit 31 sets ACOVn and, when SATD = 1, saturates by the sign (SPRU371F §2.10.2.9); with `m40`
/// true a 40-bit value cannot overflow.
pub fn acc_move<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, n: u8, v: u64, m40: bool) {
    let satd = x.mode(Mode::Satd);
    dp::finish(x, n, dp::val(v & AC_MASK), m40, satd);
}
