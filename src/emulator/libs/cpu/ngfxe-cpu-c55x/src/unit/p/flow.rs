// SPDX-License-Identifier: MPL-2.0

//! Branches, calls and returns (SPRU374G pp. 5-85 to 5-99, 5-125 to 5-134, 5-377 to 5-380; SPRU371F §4.3, §4.4)
//! \[C:doc\], in all three stack configurations.
//!
//! - Labels: a relative label counts from the end of the bundle (the pair, when the branch opens one) \[D\]. A signed
//!   offset (`L`) is sign-extended from its width, an unsigned one (`l`) is not; `P24` is absolute.
//! - Calls save the return address (the bundle's end) and the loop context, and clear the loop context for the callee
//!   ([`save_return`]); returns undo it in the opposite order ([`restore_return`]).
//! - With C54CM = 1, a far branch (`B P24`) and a far call (`CALL P24`) clear BRAF (SPRU371F §2.10.2.2 names `FB` and
//!   `FCALL`, their C54x mnemonics) \[S: the mapping\]; `BCC P24` and `CALLCC P24` do not ("BRAF is not cleared by
//!   the execution of other call or branch instructions") \[C:doc\].
//! - The compare and branch `BCC[U] L8, src RELOP K8` (p. 5-97) compares `src` with K8 sign-extended (zero-extended
//!   with `U`): 16 bits for an auxiliary or temporary register; for an accumulator 32 bits (ACx(31–0)) when M40 = 0
//!   and 40 when M40 = 1, as if M40 = 1 when C54CM = 1. RELOP `00` ==, `01` <, `10` >=, `11` != (Table 6-2).
//! - The branch on an auxiliary register `BCC L16, ARn_mod != #0` (p. 5-94) runs the operand's address generation and
//!   branches when the register is not 0: read *after a pre-modification*, *before a post-modification*, and as is for
//!   `*ARn(#K16)`, `*ARn(T0)`, control mode's short offsets and the other offset forms (the page's example 1: "the
//!   content of AR1 is compared") \[C:doc\].
//! - The MPNMC tripwire's categories (SPRU371F Table 2-14): I the static branches and calls and the fast returns, II
//!   the slow returns, III `B ACx` and `CALL ACx`. The compare-and-branch and the branch on an auxiliary register,
//!   absent from the table, count as category I \[S\].

use ngfxe_isa_c55x::operand::{MemMode, mem_mode};

use crate::bus::C55xBus;
use crate::cost::CostClass;
use crate::exec::{Ea, Exec};
use crate::fault::Fault;
use crate::predecode::Op;
use crate::regs::{AC_MASK, PROG_MASK, Reg, sext40};
use crate::status::Mode;
use crate::stop::Stop;
use crate::unit::{cond, ea};

use super::rpt;

/// Table 2-14's category I.
pub(crate) const CAT_I: u8 = 1;
/// Category II.
pub(crate) const CAT_II: u8 = 2;
/// Category III.
pub(crate) const CAT_III: u8 = 3;

/// The target of `o`'s label.
pub(crate) fn target<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, o: &Op<B>) -> u32 {
    if o.has(b'L') {
        let off = if x.fault(Fault::BranchSign) {
            o.f(b'L') as i32
        } else {
            o.fs(b'L')
        };
        return x.next().wrapping_add(off as u32) & PROG_MASK;
    }
    if o.has(b'l') {
        return x.next().wrapping_add(o.f(b'l')) & PROG_MASK;
    }
    o.f(b'P') & PROG_MASK
}

/// Continues at `t` after the bundle, noting the branch's MPNMC category.
fn go<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, t: u32, cat: u8) -> Result<(), Stop> {
    x.put_branch_cat(cat);
    x.jump(t)
}

/// A far branch or call clears BRAF when C54CM = 1 (SPRU371F §2.10.2.2).
fn far<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>) {
    if x.mode(Mode::C54cm) {
        x.set_mode(Mode::Braf, false);
    }
}

/// `B L7`, `B L16` (p. 5-87), `B P24` (p. 5-88).
pub(crate) fn branch<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    o: &Op<B>,
    class: CostClass,
) -> Result<(), Stop> {
    let t = target(x, o);
    if o.has(b'P') {
        far(x);
    }
    x.charge(class);
    go(x, t, CAT_I)
}

/// `B ACx`: to ACx's bits 23–0 (p. 5-86).
pub(crate) fn branch_acc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let t = (x.r().ac(o.f(b's') as u8) as u32) & PROG_MASK;
    x.charge(CostClass::BranchInd);
    go(x, t, CAT_III)
}

/// `BCC label, cond` (pp. 5-90 to 5-93).
pub(crate) fn bcc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, class: CostClass) -> Result<(), Stop> {
    if cond::eval(x, o.f(b'C'))? {
        let t = target(x, o);
        x.charge(class);
        go(x, t, CAT_I)
    } else {
        x.charge(CostClass::CondNotTaken);
        Ok(())
    }
}

/// `BCC[U] L8, src RELOP K8` (p. 5-97).
pub(crate) fn compare_branch<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let unsigned = o.f(b'u') == 1;
    let k = o.f(b'K') & 0xFF;
    let src = Reg::of(o.f(b'S'));
    // both sides as i128 so every width compares exactly
    let (s, kv): (i128, i128) = match src {
        Reg::Ac(n) => {
            let v = x.r().ac(n);
            let wide = x.mode(Mode::M40) || x.mode(Mode::C54cm);
            let kv = if unsigned {
                i128::from(k)
            } else {
                i128::from(k as u8 as i8)
            };
            let s = match (wide, unsigned) {
                (true, false) => i128::from(sext40(v)),
                (true, true) => i128::from(v & AC_MASK),
                (false, false) => i128::from(v as u32 as i32),
                (false, true) => i128::from(v as u32),
            };
            (s, kv)
        }
        r => {
            let v = x.r().reg16(r);
            if unsigned {
                (i128::from(v), i128::from(k))
            } else {
                (i128::from(v as i16), i128::from(k as u8 as i8))
            }
        }
    };
    let taken = match o.f(b'R') & 3 {
        0 => s == kv,
        1 => s < kv,
        2 => s >= kv,
        _ => s != kv,
    };
    if taken {
        let t = target(x, o);
        x.charge(CostClass::CompareTaken);
        go(x, t, CAT_I)
    } else {
        x.charge(CostClass::CompareNotTaken);
        Ok(())
    }
}

/// `BCC L16, ARn_mod != #0` (p. 5-94).
pub(crate) fn bcc_ar<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let Some((m, _)) = o.mem() else {
        return Err(Stop::Invalid("BCC ARn_mod: no operand"));
    };
    let MemMode::Ar { n, code } = mem_mode(m) else {
        return Err(Stop::Invalid(
            "BCC L16, ARn_mod != #0 with an operand that is not AR-indirect (p. 5-94)",
        ));
    };
    let before = x.r().ar(n);
    // the address generation runs whatever the outcome (the page's example 2: AR3 decremented, the branch not taken)
    let _: Ea = ea::smem(x, o)?;
    // the pre-modifications: *+ARn(#K16) (0111) in both modes; *+ARn (1100) and *-ARn (1101) in DSP mode only, since
    // control mode (ARMS = 1) reads codes 1000-1111 as short offsets, which modify nothing (SPRU371F §6.4)
    let pre = code == 0b0111 || (!x.mode(Mode::Arms) && matches!(code, 0b1100 | 0b1101));
    let v = if pre { x.r().ar(n) } else { before };
    if v != 0 {
        let t = target(x, o);
        x.charge(CostClass::CondTaken);
        go(x, t, CAT_I)
    } else {
        x.charge(CostClass::CondNotTaken);
        Ok(())
    }
}

/// Saves the return address `ret` and the loop context, then clears the loop context (SPRU371F §4.3, §4.4.1, §4.4.3)
/// \[C:doc\]. The slow return pushes `loop context : ret(23–16)` to the system stack and `ret(15–0)` to the data stack,
/// each pointer decremented first; the fast return pushes RETA and CFCT that way, then keeps `ret` in RETA and the
/// context in CFCT.
pub(crate) fn save_return<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, ret: u32) -> Result<(), Stop> {
    let (fast, ctx) = (x.r().stack().fast_return(), x.r().loop_ctx());
    if fast {
        let (reta, cfct) = (x.r().reta(), x.r().cfct());
        x.push_both(reta as u16, u16::from(cfct) << 8 | (reta >> 16) as u16 & 0xFF)?;
        x.put_reta(ret & PROG_MASK);
        x.put_cfct(ctx);
    } else {
        x.push_both(ret as u16, u16::from(ctx) << 8 | (ret >> 16) as u16 & 0xFF)?;
    }
    if !x.fault(Fault::CallKeepsLoop) {
        x.put_loop_ctx(0);
    }
    Ok(())
}

/// Restores what a call or an interrupt saved, in the opposite order (§4.4): the slow return from the stacks, the fast
/// return from RETA and CFCT, then reloaded from the stacks. Returns the return address and its MPNMC category (Table
/// 2-14: I fast, II slow).
pub(crate) fn restore_return<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>) -> Result<(u32, u8), Stop> {
    if x.r().stack().fast_return() {
        let (reta, cfct) = (x.r().reta(), x.r().cfct());
        let ctx = rpt::restored(cfct)?;
        let (d, s) = x.pop_both()?;
        x.put_loop_ctx(ctx);
        x.put_reta((u32::from(s & 0xFF) << 16) | u32::from(d));
        x.put_cfct((s >> 8) as u8);
        Ok((reta, CAT_I))
    } else {
        let (d, s) = x.pop_both()?;
        let ctx = rpt::restored((s >> 8) as u8)?;
        x.put_loop_ctx(ctx);
        Ok(((u32::from(s & 0xFF) << 16) | u32::from(d), CAT_II))
    }
}

/// `CALL L16` (p. 5-127), `CALL P24` (p. 5-128).
pub(crate) fn call<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>, class: CostClass) -> Result<(), Stop> {
    call_to(x, o, class, o.has(b'P'))
}

/// A call to `o`'s label; `fcall` for `CALL P24`, the C54x's `FCALL`.
fn call_to<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    o: &Op<B>,
    class: CostClass,
    fcall: bool,
) -> Result<(), Stop> {
    let t = target(x, o);
    let ret = x.next();
    save_return(x, ret)?;
    if fcall {
        far(x);
    }
    x.charge(class);
    go(x, t, CAT_I)
}

/// `CALL ACx` (p. 5-126).
pub(crate) fn call_acc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let t = (x.r().ac(o.f(b's') as u8) as u32) & PROG_MASK;
    let ret = x.next();
    save_return(x, ret)?;
    x.charge(CostClass::CallInd);
    go(x, t, CAT_III)
}

/// `CALLCC label, cond` (pp. 5-129 to 5-134).
pub(crate) fn callcc<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    o: &Op<B>,
    class: CostClass,
) -> Result<(), Stop> {
    if cond::eval(x, o.f(b'C'))? {
        call_to(x, o, class, false)
    } else {
        x.charge(CostClass::CondNotTaken);
        Ok(())
    }
}

/// `RET` (p. 5-377).
pub(crate) fn ret<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>) -> Result<(), Stop> {
    let (t, cat) = restore_return(x)?;
    x.charge(CostClass::Return);
    go(x, t, cat)
}

/// `RETCC cond` (p. 5-379).
pub(crate) fn retcc<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    if cond::eval(x, o.f(b'C'))? {
        ret(x)
    } else {
        x.charge(CostClass::CondNotTaken);
        Ok(())
    }
}
