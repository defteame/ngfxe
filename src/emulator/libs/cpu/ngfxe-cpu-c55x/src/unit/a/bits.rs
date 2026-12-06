// SPDX-License-Identifier: MPL-2.0

//! The bits: `BSET`/`BCLR`/`BNOT`/`BTST`/`BTSTP Baddr, src` (SPRU374G pp. 5-100 to 5-122), `BSET`/`BCLR`/`BNOT`/`BTST
//! src, Smem`, `BTST k4, Smem`, `BTSTSET`/`BTSTCLR`/`BTSTNOT k4, Smem` \[C:doc\].

use crate::bus::C55xBus;
use crate::exec::{Exec, Seen};
use crate::predecode::Op;
use crate::regs::Reg;
use crate::status::Mode;
use crate::stop::Stop;
use crate::unit::ea::{self, Size};
use crate::unit::{Table, d};

use super::set_ar;

/// The bits' rows.
pub(super) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    // ---- register bits (Baddr)
    t.on("11101100 MMMMMMMM SSSS000x", |x, o| bit_reg(x, o, BitOp::Set));
    t.on("11101100 MMMMMMMM SSSS001x", |x, o| bit_reg(x, o, BitOp::Clear));
    t.on("11101100 MMMMMMMM SSSS011x", |x, o| bit_reg(x, o, BitOp::Not));
    t.on("11101100 MMMMMMMM SSSS100q", btst_reg);
    t.on("11101100 MMMMMMMM SSSS010x", btstp);
    // ---- memory bits
    t.on("11100011 MMMMMMMM SSSS1100", |x, o| bit_mem_src(x, o, BitOp::Set)); // not-a-model-name: an opcode bit pattern
    t.on("11100011 MMMMMMMM SSSS1101", |x, o| bit_mem_src(x, o, BitOp::Clear)); // not-a-model-name: an opcode bit pattern
    t.on("11100011 MMMMMMMM SSSS111x", |x, o| bit_mem_src(x, o, BitOp::Not));
    t.on("11100000 MMMMMMMM SSSSxxxq", btst_src_smem);
    t.on("11011100 MMMMMMMM kkkkxx00", |x, o| btst_k4(x, o, Mode::Tc1, None));
    t.on("11011100 MMMMMMMM kkkkxx01", |x, o| btst_k4(x, o, Mode::Tc2, None));
    t.on("11100011 MMMMMMMM kkkk000x", |x, o| {
        btst_k4(x, o, Mode::Tc1, Some(BitOp::Set))
    });
    t.on("11100011 MMMMMMMM kkkk001x", |x, o| {
        btst_k4(x, o, Mode::Tc2, Some(BitOp::Set))
    });
    t.on("11100011 MMMMMMMM kkkk010x", |x, o| {
        btst_k4(x, o, Mode::Tc1, Some(BitOp::Clear))
    });
    t.on("11100011 MMMMMMMM kkkk011x", |x, o| {
        btst_k4(x, o, Mode::Tc2, Some(BitOp::Clear))
    });
    t.on("11100011 MMMMMMMM kkkk100x", |x, o| {
        btst_k4(x, o, Mode::Tc1, Some(BitOp::Not))
    });
    t.on("11100011 MMMMMMMM kkkk101x", |x, o| {
        btst_k4(x, o, Mode::Tc2, Some(BitOp::Not))
    });
}

/// What a bit manipulation does to its bit.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum BitOp {
    Set,
    Clear,
    Not,
}

impl BitOp {
    const fn apply(self, v: u64, bit: u32) -> u64 {
        match self {
            BitOp::Set => v | 1 << bit,
            BitOp::Clear => v & !(1 << bit),
            BitOp::Not => v ^ 1 << bit,
        }
    }
}

/// The bit of register `r` that bit address `addr` names (SPRU374G pp. 5-100 to 5-122): an accumulator takes the six
/// LSBs and bits 0–39 only (`None` outside: no bit), a T or AR register the four LSBs.
const fn reg_bit(r: Reg, addr: u16) -> Option<u32> {
    match r {
        Reg::Ac(_) => {
            let b = (addr & 0x3F) as u32;
            if b <= 39 { Some(b) } else { None }
        }
        _ => Some((addr & 15) as u32),
    }
}

fn reg_value(r: Seen<'_>, reg: Reg) -> u64 {
    match reg {
        Reg::Ac(n) => r.ac(n),
        other => u64::from(r.reg16(other)),
    }
}

/// Writes bit `bit` of a register: only that bit of an accumulator, a T or AR register whole.
fn reg_store<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, reg: Reg, v: u64, bit: u32) {
    match reg {
        Reg::Ac(n) => d::acc_merge(x, n, v, 1 << bit),
        Reg::T(n) => x.set_t(n, v as u16),
        Reg::Ar(n) => set_ar(x, n, v as u16),
    }
}

/// `BSET`/`BCLR`/`BNOT Baddr, src` (pp. 5-100, 5-108, 5-110): an accumulator bit outside 0–39 does not change.
fn bit_reg<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, op: BitOp) -> Result<(), Stop> {
    let reg = Reg::of(o.f(b'S'));
    let addr = ea::baddr(x, o, Size::Word)?;
    if let Some(bit) = reg_bit(reg, addr) {
        let v = reg_value(x.r(), reg);
        reg_store(x, reg, op.apply(v, bit), bit);
    }
    Ok(())
}

/// `BTST Baddr, src, TCx` (p. 5-115): the bit to TCx, 0 for an accumulator bit outside 0–39.
fn btst_reg<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let reg = Reg::of(o.f(b'S'));
    let addr = ea::baddr(x, o, Size::Word)?;
    let v = reg_bit(reg, addr).is_some_and(|b| reg_value(x.r(), reg) >> b & 1 != 0);
    x.set_mode(if o.f(b'q') == 0 { Mode::Tc1 } else { Mode::Tc2 }, v);
    Ok(())
}

/// `BTSTP Baddr, src` (p. 5-122): bits Baddr and Baddr + 1 to TC1 and TC2 (a bit-pair operation: the pointer steps
/// by 2); the register's top bit alone to TC1 at its own address; 0 and 0 past it.
fn btstp<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let reg = Reg::of(o.f(b'S'));
    let addr = ea::baddr(x, o, Size::Long)?;
    let v = reg_value(x.r(), reg);
    let (bit, top) = match reg {
        Reg::Ac(_) => (u32::from(addr & 0x3F), 39),
        _ => (u32::from(addr & 15), 15),
    };
    let at = |b: u32| b <= top && v >> b & 1 != 0;
    let (tc1, tc2) = if bit <= top {
        (at(bit), at(bit + 1))
    } else {
        (false, false)
    };
    x.set_mode(Mode::Tc1, tc1);
    x.set_mode(Mode::Tc2, tc2);
    Ok(())
}

/// `BSET`/`BCLR`/`BNOT src, Smem` (pp. 5-101, 5-109, 5-111): the bit src(3–0) names.
fn bit_mem_src<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, op: BitOp) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let bit = u32::from(x.r().reg16(Reg::of(o.f(b'S'))) & 15);
    let v = x.read16(ea)?;
    x.write16(ea, op.apply(u64::from(v), bit) as u16)
}

/// `BTST src, Smem, TCx` (p. 5-118): the bit src(3–0) names, to TCx.
fn btst_src_smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let ea = ea::smem(x, o)?;
    let bit = x.r().reg16(Reg::of(o.f(b'S'))) & 15;
    let v = x.read16(ea)?;
    x.set_mode(if o.f(b'q') == 0 { Mode::Tc1 } else { Mode::Tc2 }, v >> bit & 1 != 0);
    Ok(())
}

/// `BTST k4, Smem, TCx` (p. 5-119) and `BTSTSET`/`BTSTCLR`/`BTSTNOT` (pp. 5-120, 5-121, 5-124): bit k4 to TCx, then
/// set, cleared or complemented in memory.
fn btst_k4<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    o: &Op<B>,
    tc: Mode,
    then: Option<BitOp>,
) -> Result<(), Stop> {
    let bit = o.f(b'k') & 15;
    let ea = ea::smem(x, o)?;
    let v = x.read16(ea)?;
    x.set_mode(tc, v >> bit & 1 != 0);
    match then {
        Some(op) => x.write16(ea, op.apply(u64::from(v), bit) as u16),
        None => Ok(()),
    }
}
