// SPDX-License-Identifier: MPL-2.0

//! The rows the translator knows, each its interpreter handler's semantics (`ngfxe-cpu-c55x::unit::{a, d, p}`) in the
//! builder's terms: the same operands, order of reads and writes and mode cases (the modes are translation-time
//! constants, so each case is a branch at translation). A stop the handler would raise on a value (a signed dual-MAC
//! operand under SXMD = 0 with bit 15 set, …) is a guard: the side exit hands the bundle to the interpreter, which
//! stops as the reference does.
//!
//! **One file a unit of the core**: a row's arm lives with the unit whose module of `ngfxe_cpu_c55x::unit` registers
//! its pattern (`p`, `a` and the D unit's `acc`, `alu`, `shift`, `mem`, `mac`, `special`); a helper lives with the
//! unit that alone uses it, here when several do. The core's table gives each pattern one owner, so the units' arms
//! are disjoint and [`semantics`] tries the units in turn, each in a separate stack frame.

mod a;
mod acc;
mod alu;
#[cfg(feature = "copr")]
mod copr;
mod mac;
mod mem;
mod p;
mod shift;
mod special;
#[cfg(test)]
mod tests;
mod xregs;

use ngfxe_cpu_c55x::facts::ST2_HIGH;
use ngfxe_cpu_c55x::regs::Reg;
use ngfxe_cpu_c55x::regs::loop_ctx::{BLOCK, COND, Kind, Levels, SINGLE};
use ngfxe_cpu_c55x::status::Mode;
use ngfxe_cpu_c55x::xlat::{self as core_x, Op, Size};
use ngfxe_cpu_c55x::{C55xBus, St2High};

use alloc::vec;
use alloc::vec::Vec;

use super::dp::{self, Carry, Dm, dm_of};
use super::ea;
use super::{C54X, Translated, Tx, no};
use crate::field::{C55xFields, Field};
use ngfxe_xlat::build::Untranslatable;
use ngfxe_xlat::ir::Val;

#[cfg(feature = "copr")]
pub(super) use copr::{Held, member as copr_member, place as copr_place};
pub(super) use mac::sum_of;

/// The 40-bit mask (the accumulators', [`ngfxe_cpu_c55x::regs::AC_MASK`]).
pub(super) const M40: i64 = ngfxe_cpu_c55x::regs::AC_MASK as i64;

/// A data address that is an MMR (`mmap(@dma)`): the tag and the MMR's address (a long word's second half `^ 1`, as
/// `Ea::lsw`).
pub(super) const MMR_TAG: i64 = 1 << 40;

/// MMR `a` read (`Core::mmr_of`) through the member's view: any register the field table holds.
pub(super) fn mmr_read(t: &mut Tx, a: u8) -> Translated<Val> {
    use core_x::MmrReg as M;
    let r = core_x::mmr_decode(t.opts.model.page(), a).ok_or(no("an MMR the map lacks"))?;
    let w = |t: &mut Tx, v: Val, sh: i64, bits: u8| {
        let s = t.b.shru(v, sh);
        t.b.zext(s, bits)
    };
    // a C54x alias shows 0 for the bits its layout protects (`status::protected`): revision 2's, none on the Lead3
    if let M::StAlias(i) = r
        && t.rev2()
    {
        let v = if i == 0 {
            st0_view(t)
        } else {
            t.rd(Field::ST[usize::from(i & 3)])
        };
        let shown = !ngfxe_cpu_c55x::status::protected(t.opts.model.status(), i);
        return Ok(t.b.and(v, Val::C(i64::from(shown))));
    }
    Ok(match r {
        M::Ier0 => t.rd(Field::IER0),
        M::Ier1 => t.rd(Field::IER1),
        M::Ifr0 => t.rd(Field::IFR0),
        M::Ifr1 => t.rd(Field::IFR1),
        // ST0_55 as a whole; the Lead3's aliases protect nothing (`L3-ALIAS-OPEN`)
        M::St(0) | M::StAlias(0) => st0_view(t),
        // ST2_55's bits 12-14 as the core reads them (`ngfxe_cpu_c55x::facts::St2High`), its alias as the layout keeps it
        M::St(2) if matches!(t.facts.st2_high, St2High::Zero) => {
            let v = t.rd(Field::ST[2]);
            t.b.and(v, Val::C(i64::from(!ST2_HIGH)))
        }
        M::St(i) | M::StAlias(i) => t.rd(Field::ST[usize::from(i & 3)]),
        M::AcL(n) => {
            let v = ac(t, n);
            w(t, v, 0, 16)
        }
        M::AcH(n) => {
            let v = ac(t, n);
            w(t, v, 16, 16)
        }
        M::AcG(n) => {
            let v = ac(t, n);
            w(t, v, 32, 8)
        }
        M::T(n) => t.rd(Field::T[usize::from(n & 3)]),
        M::Trn(n) => t.rd(Field::TRN[usize::from(n & 1)]),
        M::Ar(n) => t.rd(Field::AR[usize::from(n & 7)]),
        M::Sp => t.rd(Field::SP),
        M::Ssp => t.rd(Field::SSP),
        M::Sph => t.rd(Field::SPH),
        M::Bk(n) => t.rd(Field::BK[usize::from(n)]),
        M::Bsa(n) => t.rd(Field::BSA[usize::from(n)]),
        M::Brc(n) => t.rd(Field::BRC[usize::from(n & 1)]),
        M::Brs1 => t.rd(Field::BRS1),
        M::Csr => t.rd(Field::CSR),
        M::Cdp => t.rd(Field::CDP),
        M::Dp => t.rd(Field::DP),
        M::Dph => t.rd(Field::DPH),
        M::Mdp05 => t.rd(Field::MDP05),
        M::Mdp67 => t.rd(Field::MDP67),
        M::Pdp => t.rd(Field::PDP),
        M::RsaL(n) => {
            let v = t.rd(Field::RSA[usize::from(n & 1)]);
            w(t, v, 0, 16)
        }
        M::RsaH(n) => {
            let v = t.rd(Field::RSA[usize::from(n & 1)]);
            w(t, v, 16, 8)
        }
        M::ReaL(n) => {
            let v = t.rd(Field::REA[usize::from(n & 1)]);
            w(t, v, 0, 16)
        }
        M::ReaH(n) => {
            let v = t.rd(Field::REA[usize::from(n & 1)]);
            w(t, v, 16, 8)
        }
        M::Rptc => match t.rd(Field::LOOP_CTX) {
            Val::C(lc) if lc & i64::from(SINGLE) == 0 => t.rd(Field::RPTC),
            _ => return Err(no("RPTC read under a single repeat")),
        },
        M::Cdph => t.rd(Field::CDPH),
        M::Dbier(n) => t.rd(if n & 1 == 0 { Field::DBIER0 } else { Field::DBIER1 }),
        M::Ivpd => t.rd(Field::IVPD),
        M::Ivph => t.rd(Field::IVPH),
        M::Xpc => t.rd(Field::XPC),
        M::Mmr5c => t.rd(Field::MMR5C),
        // the Lead3's acknowledgement: ST3_55's idle requests and cache clear, at once (`L3-MMR-37`, `L3-CACLR-ACK`)
        M::Mmr37 if t.rev2() => return Err(no("revision 2's MMR 37h, a register the block does not hold")),
        M::Mmr37 => {
            let s = t.rd(Field::ST3);
            t.b.and(s, Val::C(i64::from(ngfxe_cpu_c55x::status::IDLE_REQUESTS | (1 << 13))))
        }
        M::Test05 | M::Reserved => Val::C(0),
    })
}

/// ST0_55 as a whole (`Regs::st0`): bits 15-9 the register's, 8-0 DP(15-7).
fn st0_view(t: &mut Tx) -> Val {
    let s = t.rd(Field::ST0);
    let s = t.b.and(s, Val::C(0xFE00));
    let dp = t.rd(Field::DP);
    let d = t.b.shru(dp, 7);
    t.b.or(s, d)
}

/// MMR `a` written (`Exec::mmr_store`): the registers the field table holds, with the store's rules — a status
/// register by `write_status` (INTM, DBGM and the read-only bits kept; `ST0_55`'s DP field to DP; `ST3_55` the
/// interpreter's), a page masked to its seven bits, a BRC load seen by the tripwires' memory, the interrupt enables
/// ending the block (the next boundary the dispatcher's to judge), an interrupt flag cleared by a 1.
pub(super) fn mmr_write(t: &mut Tx, a: u8, v: Val) -> Translated<()> {
    use core_x::MmrReg as M;
    let r = core_x::mmr_decode_write(t.opts.model.page(), a).ok_or(no("an MMR write the map refuses"))?;
    let v = t.b.zext(v, 16);
    match r {
        M::Ier0 | M::Ier1 => {
            let (f, mask) = if matches!(r, M::Ier0) {
                (Field::IER0, i64::from(ngfxe_cpu_c55x::regs::IR0_MASK))
            } else {
                (Field::IER1, i64::from(ngfxe_cpu_c55x::regs::IR1_MASK))
            };
            let n = t.b.and(v, Val::C(mask));
            t.wr(f, n);
            t.bundle.end_after = true;
        }
        M::Ifr0 | M::Ifr1 => {
            let (f, mask) = if matches!(r, M::Ifr0) {
                (Field::IFR0, i64::from(ngfxe_cpu_c55x::regs::IR0_MASK))
            } else {
                (Field::IFR1, i64::from(ngfxe_cpu_c55x::regs::IR1_MASK))
            };
            let old = t.rd(f);
            let clear = t.b.and(v, Val::C(mask));
            let keep = t.b.xor(clear, Val::C(0xFFFF));
            let n = t.b.and(old, keep);
            t.wr(f, n);
        }
        M::St(i) => write_status(t, i, v, false)?,
        M::StAlias(i) => write_status(t, i, v, true)?,
        M::AcL(n) => acc_merge(t, n, v, 0xFFFF),
        M::AcH(n) => {
            let s = t.b.shl(v, 16);
            acc_merge(t, n, s, 0xFFFF_0000);
        }
        M::AcG(n) => {
            let g = t.b.and(v, Val::C(0xFF));
            let s = t.b.shl(g, 32);
            acc_merge(t, n, s, 0xFF_0000_0000);
        }
        M::T(n) => set_t(t, n, v),
        M::Trn(n) => t.wr(Field::TRN[usize::from(n & 1)], v),
        M::Ar(n) => set_ar(t, n, v),
        M::Sp => t.wr(Field::SP, v),
        M::Ssp => t.wr(Field::SSP, v),
        M::Sph | M::Dph | M::Mdp05 | M::Mdp67 => {
            let f = match r {
                M::Sph => Field::SPH,
                M::Dph => Field::DPH,
                M::Mdp05 => Field::MDP05,
                _ => Field::MDP67,
            };
            let n = t.b.and(v, Val::C(i64::from(ngfxe_cpu_c55x::regs::PAGE_MASK)));
            // a page is part of the key and every address after it reads it: a value not known here (a context
            // restore's) is guarded to the page the block runs under (the usual case), so the block goes on
            let n = match (n, t.rd(f)) {
                (Val::V(_), Val::C(k)) => {
                    let same = t.b.eq(n, Val::C(k));
                    t.guard(same)?;
                    Val::C(k)
                }
                _ => n,
            };
            t.wr(f, n);
        }
        M::Bk(n) => t.wr(Field::BK[usize::from(n)], v),
        M::Bsa(n) => t.wr(Field::BSA[usize::from(n)], v),
        M::Brc(n) => {
            brc_load(t, usize::from(n & 1), v)?;
            if n & 1 == 1 {
                t.wr(Field::BRS1, v);
            }
        }
        M::Brs1 => t.wr(Field::BRS1, v),
        M::Csr => t.wr(Field::CSR, v),
        M::Cdp => t.wr(Field::CDP, v),
        M::Dp => t.wr(Field::DP, v),
        M::Pdp => {
            let n = t.b.and(v, Val::C(i64::from(ngfxe_cpu_c55x::regs::PDP_MASK)));
            t.wr(Field::PDP, n);
        }
        M::Rptc => match t.rd(Field::LOOP_CTX) {
            Val::C(lc) if lc & i64::from(SINGLE) == 0 => t.wr(Field::RPTC, v),
            _ => return Err(no("RPTC written under a single repeat")),
        },
        // a block repeat's addresses, while none runs (a running loop's are the interpreter's: its next pass)
        M::RsaL(n) | M::RsaH(n) | M::ReaL(n) | M::ReaH(n) => {
            let Val::C(lc) = t.rd(Field::LOOP_CTX) else {
                return Err(no("the loop context unknown"));
            };
            if lc & i64::from(BLOCK) != 0 {
                return Err(no("a block repeat's address written while one runs"));
            }
            let f = match r {
                M::RsaL(_) | M::RsaH(_) => Field::RSA[usize::from(n & 1)],
                _ => Field::REA[usize::from(n & 1)],
            };
            let old = t.rd(f);
            let n = if matches!(r, M::RsaL(_) | M::ReaL(_)) {
                let keep = t.b.and(old, Val::C(!0xFFFF & 0xFF_FFFF));
                t.b.or(keep, v)
            } else {
                let keep = t.b.and(old, Val::C(0xFFFF));
                let h = t.b.and(v, Val::C(0xFF));
                let h = t.b.shl(h, 16);
                t.b.or(keep, h)
            };
            t.wr(f, n);
        }
        M::Cdph => {
            let n = t.b.and(v, Val::C(i64::from(ngfxe_cpu_c55x::regs::PAGE_MASK)));
            t.wr(Field::CDPH, n);
        }
        M::Dbier(n) => {
            let (f, mask) = if n & 1 == 0 {
                (Field::DBIER0, i64::from(ngfxe_cpu_c55x::regs::IR0_MASK))
            } else {
                (Field::DBIER1, i64::from(ngfxe_cpu_c55x::regs::IR1_MASK))
            };
            let m = t.b.and(v, Val::C(mask));
            t.wr(f, m);
        }
        M::Ivpd => t.wr(Field::IVPD, v),
        M::Ivph => t.wr(Field::IVPH, v),
        M::Xpc => {
            let m = t.b.and(v, Val::C(0xFF));
            t.wr(Field::XPC, m);
        }
        M::Mmr5c => t.wr(Field::MMR5C, v),
        // the Lead3's acknowledgement word: the handlers' restores write it, and nothing changes
        M::Mmr37 if !t.rev2() => {}
        _ => return Err(no("an MMR write the translator does not map")),
    }
    Ok(())
}

/// `Exec::write_status` by MMR: status register `i` takes `v` but INTM, DBGM and its read-only bits (`ST0_55`'s DP
/// field writing DP); a BRAF change (its tripwire) is guarded off; `ST3_55` — the cache's bits, MPNMC, the idle
/// handshake — is the interpreter's. Through its C54x alias the layout's protected bits are kept too. On revision 2 a
/// C54CM change is guarded off with BRAF's: its blocks run with the mode off (`key::entry_state`).
fn write_status(t: &mut Tx, i: u8, v: Val, alias: bool) -> Translated<()> {
    use ngfxe_cpu_c55x::status::{self, Place};
    if i >= 3 {
        return Err(no("an MMR write of ST3_55 (the cache, MPNMC, the idle handshake)"));
    }
    let layout = t.opts.model.status();
    let bit_of = |m: Mode| match status::place(layout, m) {
        Place::At { reg, bit } if reg == i => 1i64 << bit,
        _ => 0,
    };
    let shut = if alias { status::protected(layout, i) } else { 0 };
    let keep = i64::from(status::read_only(i) | shut) | bit_of(Mode::Intm) | bit_of(Mode::Dbgm);
    if bit_of(Mode::Caclr) | bit_of(Mode::Cberr) != 0 {
        return Err(no("an MMR write of a status register with CACLR or CBERR"));
    }
    let old = if i == 0 {
        st0_view(t)
    } else {
        t.rd(Field::ST[usize::from(i)])
    };
    let kept = t.b.and(old, Val::C(keep));
    let taken = t.b.and(v, Val::C(!keep & 0xFFFF));
    let new = t.b.or(kept, taken);
    let mut still = bit_of(Mode::Braf);
    if t.rev2() {
        still |= bit_of(Mode::C54cm);
    }
    if still != 0 {
        // a BRAF change trips (`store_status`): the interpreter's
        let x = t.b.xor(old, new);
        let c = t.b.and(x, Val::C(still));
        let ok = t.b.eqz(c);
        t.guard(ok)?;
    }
    if i == 0 {
        // bits 15-9 to the register, 8-0 to DP(15-7)
        let s = t.b.and(new, Val::C(0xFE00));
        t.wr(Field::ST0, s);
        t.member().st0_mask |= 0xFE00;
        let dp = t.rd(Field::DP);
        let low = t.b.and(dp, Val::C(0x7F));
        let f = t.b.and(new, Val::C(0x1FF));
        let f = t.b.shl(f, 7);
        let d = t.b.or(low, f);
        t.wr(Field::DP, d);
    } else {
        t.wr(Field::ST[usize::from(i)], new);
    }
    Ok(())
}

/// A load of BRCx (`Exec::set_brc`): the counter and its seen value (its age restarts after the bundle); with BRC1 the
/// caller loads BRS1. Under C54CM = 1 a BRC0 of 0 clears BRAF a cycle later: the interpreter's.
fn brc_load(t: &mut Tx, l: usize, v: Val) -> Translated<()> {
    if t.mode(Mode::C54cm)? {
        return Err(no("a BRC load under C54CM"));
    }
    t.wr(Field::BRC[l], v);
    t.wr(Field::BRC_SEEN[l], v);
    t.bundle.brc_set[l] = true;
    Ok(())
}

// ---- registers ------------------------------------------------------------------------------------------------------

/// A generic register's 16-bit value (an accumulator's bits 15–0).
pub(super) fn reg16(t: &mut Tx, r: Reg) -> Val {
    match r {
        Reg::Ac(n) => {
            let a = t.rd(Field::AC[usize::from(n & 3)]);
            t.b.zext(a, 16)
        }
        Reg::T(n) => t.rd(Field::T[usize::from(n & 3)]),
        Reg::Ar(n) => t.rd(Field::AR[usize::from(n & 7)]),
    }
}

/// An accumulator's 40-bit pattern.
pub(super) fn ac(t: &mut Tx, n: u8) -> Val {
    let f = Field::AC[usize::from(n & 3)];
    t.rd(f)
}

/// `acc_set`: accumulator `n` takes the 40-bit pattern of `v`.
pub(super) fn acc_set(t: &mut Tx, n: u8, v: Val) {
    let v = t.b.and(v, Val::C(M40));
    let f = Field::AC[usize::from(n & 3)];
    t.wr(f, v);
}

/// `acc_merge`: the bits `mask` of accumulator `n` from `v`.
pub(super) fn acc_merge(t: &mut Tx, n: u8, v: Val, mask: i64) {
    let a = ac(t, n);
    let keep = t.b.and(a, Val::C(!mask & M40));
    let take = t.b.and(v, Val::C(mask & M40));
    let r = t.b.or(keep, take);
    let f = Field::AC[usize::from(n & 3)];
    t.wr(f, r);
}

pub(super) fn set_t(t: &mut Tx, n: u8, v: Val) {
    let v = t.b.zext(v, 16);
    let f = Field::T[usize::from(n & 3)];
    t.wr(f, v);
}

pub(super) fn set_ar(t: &mut Tx, n: u8, v: Val) {
    let v = t.b.zext(v, 16);
    let f = Field::AR[usize::from(n & 7)];
    t.wr(f, v);
}

/// `set16`: a T or AR register's 16 bits, an accumulator the word zero-extended.
pub(super) fn set16(t: &mut Tx, r: Reg, v: Val) {
    match r {
        Reg::Ac(n) => {
            let v = t.b.zext(v, 16);
            acc_set(t, n, v);
        }
        Reg::T(n) => set_t(t, n, v),
        Reg::Ar(n) => set_ar(t, n, v),
    }
}

/// `swap_set`: an accumulator takes the 40-bit pattern of `v`, a T or AR register its 16 bits.
pub(super) fn set_reg(t: &mut Tx, r: Reg, v: Val) {
    match r {
        Reg::Ac(n) => acc_set(t, n, v),
        r => set16(t, r, v),
    }
}

/// A word extended by SXMD to a 40-bit pattern (`extend16`).
pub(super) fn extend16(t: &mut Tx, v: Val) -> Translated<Val> {
    let sxmd = t.mode(Mode::Sxmd)?;
    Ok(dp::w40(t, v, sxmd))
}

// ---- the conditions (`unit::cond::eval`) ----------------------------------------------------------------------------

/// Condition `code` as a 0/1 value (an ACOVx test clears the flag), as the core decodes it ([`core_x::Cond`]).
pub(super) fn cond(t: &mut Tx, code: u32) -> Translated<Val> {
    use core_x::{Cond, Relop, TcOp};
    let n1 = |t: &mut Tx, v: Val, neg: bool| if neg { t.b.not1(v) } else { v };
    Ok(match Cond::decode(code) {
        Cond::Compare(src, op) => {
            let s = match src {
                Reg::Ac(n) => {
                    let v = ac(t, n);
                    if t.mode(Mode::M40)? || t.mode(Mode::C54cm)? {
                        t.b.sext(v, 40)
                    } else {
                        t.b.sext(v, 32)
                    }
                }
                r => {
                    let v = reg16(t, r);
                    t.b.sext(v, 16)
                }
            };
            let z = Val::C(0);
            match op {
                Relop::Eq => t.b.eq(s, z),
                Relop::Ne => t.b.ne(s, z),
                Relop::Lt => t.b.lts(s, z),
                Relop::Le => t.b.les(s, z),
                Relop::Gt => t.b.gts(s, z),
                Relop::Ge => t.b.ge_s(s, z),
            }
        }
        Cond::Overflow(n, neg) => {
            let m = Mode::acov(n);
            let ov = t.flag(m);
            t.set_flag(m, Val::C(0))?;
            n1(t, ov, neg)
        }
        Cond::Tc1(neg) => {
            let v = t.flag(Mode::Tc1);
            n1(t, v, neg)
        }
        Cond::Tc2(neg) => {
            let v = t.flag(Mode::Tc2);
            n1(t, v, neg)
        }
        Cond::Carry(neg) => {
            let v = t.flag(Mode::Carry);
            n1(t, v, neg)
        }
        Cond::Tcs { not1, not2, op } => {
            let (tc1, tc2) = (t.flag(Mode::Tc1), t.flag(Mode::Tc2));
            let a = n1(t, tc1, not1);
            let b = n1(t, tc2, not2);
            match op {
                TcOp::And => t.b.and(a, b),
                TcOp::Or => t.b.or(a, b),
                TcOp::Xor => t.b.xor(a, b),
            }
        }
        // a reserved code is true under the Lead3's page model; under revision 2's the interpreter stops
        Cond::Reserved if t.rev2() => return Err(no("a reserved condition code (the interpreter stops)")),
        Cond::Reserved => Val::C(1),
    })
}

// ---- operands -------------------------------------------------------------------------------------------------------

/// The word at the row's `Smem` operand (`alu::word`).
fn word<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<Val> {
    let a = ea::smem(t, o, Size::Word)?;
    Ok(t.read(a))
}

/// The long word at the row's `Lmem` operand: (high, low) words; with [`super::BusRules::FAR_READS`] another
/// page's too, both its words read in one access ([`Tx::read_long`]).
fn lword<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<(Val, Val)> {
    t.long_far = t.opts.bus.has(super::BusRules::FAR_READS);
    let a = ea::smem(t, o, Size::Long);
    t.long_far = false;
    let a = a?;
    Ok(long_at(t, a))
}

/// The long word at `a`: (high, low) words, another page's in one access.
fn long_at(t: &mut Tx, a: Val) -> (Val, Val) {
    if t.is_far(a) {
        return t.read_long(a);
    }
    let hi = t.read(a);
    let a1 = t.b.xor(a, Val::C(1));
    let lo = t.read(a1);
    (hi, lo)
}

/// A generic row's operand (`alu::Opd`).
#[derive(Clone, Copy)]
enum Opd {
    Reg(Reg),
    Word(Val),
    Uns(Val),
}

/// A bitwise operation.
#[derive(Clone, Copy)]
enum Bit {
    And,
    Or,
    Xor,
}

fn apply(t: &mut Tx, f: Bit, a: Val, b: Val) -> Val {
    match f {
        Bit::And => t.b.and(a, b),
        Bit::Or => t.b.or(a, b),
        Bit::Xor => t.b.xor(a, b),
    }
}

// ---- the D unit's helpers -------------------------------------------------------------------------------------------

/// `shift_add`: `ACn = a ± (v << count)` through the signed shifter (its overflow detected unless C54CM = 1).
#[allow(clippy::too_many_arguments)]
fn shift_add(t: &mut Tx, n: u8, a: Val, v: Val, count: Val, sub: bool, rule: Carry, m: Dm) -> Translated<()> {
    let (sh, _) = dp::sfts_dyn(t, v, count, m.m40_c54(), m.sxmd)?;
    let b = dp::stage(t, n, sh, m.m40, m.satd, !m.c54cm)?;
    if sub {
        dp::sub(t, n, a, b, Val::C(0), m, rule)
    } else {
        dp::add(t, n, a, b, Val::C(0), m, rule)
    }
}

/// `mac::load_hi`: `ACn = w << #16`, extended by SXMD, through the signed shifter, the overflow detected.
fn load_hi(t: &mut Tx, n: u8, w: Val, m: Dm) -> Translated<()> {
    let v = dp::w40(t, w, m.sxmd);
    let (sh, _) = dp::sfts(t, v, 16, m.m40, m.sxmd)?;
    dp::finish(t, n, sh, m.m40, m.satd)
}

/// `mem::dual16`: accumulator `n` takes `hi(a) ∘ hi(b)` (24 bits) and `lo(a) ∘ lo(b)` (16), each its overflow.
fn dual16(
    t: &mut Tx,
    n: u8,
    (ah, bh, subh): (Val, Val, bool),
    (al, bl, subl): (Val, Val, bool),
    m: Dm,
) -> Translated<()> {
    let (sat, lo_detect) = (m.satd && !m.c54cm, !m.c54cm);
    let vh = if subh { t.b.sub(ah, bh) } else { t.b.add(ah, bh) };
    let (xh, yh) = (t.b.and(ah, Val::C(0xFFFF)), t.b.and(bh, Val::C(0xFFFF)));
    let ch = if subh {
        t.b.geu(xh, yh)
    } else {
        let s = t.b.add(xh, yh);
        t.b.bin(ngfxe_xlat::ir::Bin::GtU, s, Val::C(0xFFFF))
    };
    t.set_flag(Mode::Carry, ch)?;
    let clamp = |t: &mut Tx, v: Val, detect: bool| -> Translated<Val> {
        let lo_ok = t.b.ge_s(v, Val::C(-0x8000));
        let hi_ok = t.b.lts(v, Val::C(0x8000));
        let fits = t.b.and(lo_ok, hi_ok);
        let ovf = t.b.not1(fits);
        if detect {
            dp::flag_overflow(t, n, ovf)?;
        }
        if sat {
            let neg = t.b.lts(v, Val::C(0));
            let s = t.b.select(neg, Val::C(-0x8000), Val::C(0x7FFF));
            Ok(t.b.select(ovf, s, v))
        } else {
            Ok(v)
        }
    };
    let vh = clamp(t, vh, true)?;
    let vl = if subl { t.b.sub(al, bl) } else { t.b.add(al, bl) };
    let vl = clamp(t, vl, lo_detect)?;
    let h = t.b.shl(vh, 16);
    let h = t.b.and(h, Val::C(0xFF_FFFF_0000));
    let l = t.b.and(vl, Val::C(0xFFFF));
    let r = t.b.or(h, l);
    acc_set(t, n, r);
    Ok(())
}

/// The signed 24-bit high part (bits 39–16) of an accumulator.
fn acc_hi(t: &mut Tx, acc: Val) -> Val {
    let s = t.b.shru(acc, 16);
    t.b.sext(s, 24)
}

/// A shift count (`shift::count`): the `h` field, or a T register's (`tx_count`, saturating with the flag).
fn count_t<B: C55xBus>(t: &mut Tx, o: &Op<B>, c54cm: bool) -> Translated<(Val, Val)> {
    let f = Field::T[o.f(b't') as usize & 3];
    let tv = t.rd(f);
    dp::tx_count(t, tv, c54cm)
}

/// `mac::hi_shift_t2`: `HI(acc << T2)`, the accumulator's 40 bits through the signed shifter by T2's count, bits
/// 31–16.
fn hi_shift_t2(t: &mut Tx, acc: Val, m: Dm) -> Translated<Val> {
    let t2 = t.rd(Field::T[2]);
    let (n, _) = dp::tx_count(t, t2, m.c54cm)?;
    let (sh, _) = dp::sfts_dyn(t, acc, n, true, m.sxmd)?;
    let w = t.b.shrs(sh, 16);
    Ok(t.b.zext(w, 16))
}

/// TC1 or TC2 by a one-bit field.
const fn tc(v: u32) -> Mode {
    if v & 1 == 0 { Mode::Tc1 } else { Mode::Tc2 }
}

// ---- the rows -------------------------------------------------------------------------------------------------------

/// A row's fields as its arms read them: its pattern, the accumulators `s` and `d`, the registers `S` and `D`.
#[derive(Clone, Copy)]
struct Decoded<'a> {
    bits: &'a str,
    acs: u8,
    acd: u8,
    src: Reg,
    dst: Reg,
}

/// Why a unit's arms made nothing of a row: it is another unit's, or the translator refuses it.
enum Unmade {
    /// None of the unit's arms holds the row's pattern.
    Elsewhere,
    /// The row's arm refuses it, for this reason.
    No(Untranslatable),
}

impl From<Untranslatable> for Unmade {
    fn from(why: Untranslatable) -> Unmade {
        Unmade::No(why)
    }
}

/// What a unit's arms made of a row: its semantics, or why none ([`Unmade`]).
type Arm = Result<(), Unmade>;

/// A unit's arms (or one family's, where a unit's arms need more than one stack frame).
type Arms<B> = fn(&mut Tx, &Op<B>, Decoded<'_>) -> Arm;

/// The refusal of a row no unit holds.
const UNKNOWN: &str = "a row the translator does not know";

/// One row's semantics: the arm of the unit that holds its pattern.
pub(super) fn semantics<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<()> {
    let d = Decoded {
        bits: o.row().bits,
        acs: o.f(b's') as u8,
        acd: o.f(b'd') as u8,
        src: Reg::of(o.f(b'S')),
        dst: Reg::of(o.f(b'D')),
    };
    let units: [Arms<B>; 11] = [
        p::rows,
        a::registers,
        a::moves,
        a::bit_ops,
        acc::rows,
        alu::rows,
        shift::rows,
        mem::rows,
        mac::rows,
        special::rows,
        xregs::rows,
    ];
    for unit in units {
        match unit(t, o, d) {
            Ok(()) => return Ok(()),
            Err(Unmade::No(why)) => return Err(why),
            Err(Unmade::Elsewhere) => {}
        }
    }
    Err(no(UNKNOWN))
}
