// SPDX-License-Identifier: MPL-2.0

//! **Revision 2's extended registers** (`ngfxe_cpu_c55x::unit::a::xregs` registers them): `MOV xsrc, xdst`, `AMAR Smem,
//! XAdst` and `AMOV k23, XAdst`, `MOV dbl(Lmem), XAdst`, `MOV XAsrc, dbl(Lmem)`, `POPBOTH` and `PSHBOTH` (SPRU374G
//! pp. 5-56, 5-67, 5-270, 5-280, 5-320, 5-362, 5-372). The Lead3's core stops at each of these rows, so none reaches a
//! block of its model.

use super::*;
use ngfxe_cpu_c55x::regs::PAGE_MASK;
use ngfxe_cpu_c55x::xlat::Ptr;

/// A 23-bit register: the field of its page above the field of its 16-bit part (SPRU371F §2.6).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Xa {
    Xsp,
    Xssp,
    Xdp,
    /// XCDP or XARn.
    Pointer(Ptr),
}

/// An accumulator or a 23-bit register (`xregs::xreg`, SPRU374G Table 6-2).
#[derive(Clone, Copy, PartialEq, Eq)]
enum XReg {
    Ac(u8),
    Xa(Xa),
}

fn xreg(code: u32) -> XReg {
    match code & 15 {
        n @ 0..=3 => XReg::Ac(n as u8),
        4 => XReg::Xa(Xa::Xsp),
        5 => XReg::Xa(Xa::Xssp),
        6 => XReg::Xa(Xa::Xdp),
        7 => XReg::Xa(Xa::Pointer(Ptr::Cdp)),
        n => XReg::Xa(Xa::Pointer(Ptr::Ar((n - 8) as u8))),
    }
}

/// The 23-bit register `code` names.
///
/// # Errors
/// An accumulator (the interpreter stops).
fn xa(code: u32) -> Translated<Xa> {
    match xreg(code) {
        XReg::Xa(r) => Ok(r),
        XReg::Ac(_) => Err(no(
            "an accumulator where the row takes a 23-bit register (the interpreter stops)",
        )),
    }
}

/// The fields of `r`: its page's and its 16-bit part's.
fn parts(r: Xa) -> (Field, Field) {
    match r {
        Xa::Xsp => (Field::SPH, Field::SP),
        Xa::Xssp => (Field::SPH, Field::SSP),
        Xa::Xdp => (Field::DPH, Field::DP),
        Xa::Pointer(Ptr::Cdp) => (Field::CDPH, Field::CDP),
        Xa::Pointer(Ptr::Ar(n)) => (Field::ARH[usize::from(n & 7)], Field::AR[usize::from(n & 7)]),
    }
}

/// `r`'s page and its 16-bit part as the running member reads them (`xregs::xa_get`). A pointer's page the bundle has
/// not written is taken as a memory operand takes it ([`ea::high_part`]), so its copy's is known where it is.
fn xa_get(t: &mut Tx, r: Xa) -> (Val, Val) {
    let (high, low) = parts(r);
    let page = match r {
        Xa::Pointer(p) if !t.bundle_wrote(high) => ea::high_part(t, p),
        _ => t.rd(high),
    };
    (page, t.rd(low))
}

/// `r` takes the page `page` (its seven bits, the caller's) and the 16 bits `low` (`xregs::xa_set`). DPH and SPH are
/// part of the block's key: a value not known at translation is guarded to the page the block runs under, as a write
/// through their MMRs is.
fn xa_set(t: &mut Tx, r: Xa, page: Val, low: Val) -> Translated<()> {
    let (fh, fl) = parts(r);
    let page = match (page, t.rd(fh)) {
        (Val::V(_), Val::C(k)) if !matches!(r, Xa::Pointer(_)) => {
            let same = t.b.eq(page, Val::C(k));
            t.guard(same)?;
            Val::C(k)
        }
        _ => page,
    };
    t.wr(fh, page);
    t.wr(fl, low);
    // software wrote the stack pointer
    match r {
        Xa::Xsp => t.wr(Field::SP_INIT, Val::C(1)),
        Xa::Xssp => t.wr(Field::SSP_INIT, Val::C(1)),
        _ => {}
    }
    Ok(())
}

/// The page and the 16-bit part of a value's low 23 bits.
fn split(t: &mut Tx, v: Val) -> (Val, Val) {
    let page = t.b.shru(v, 16);
    let page = t.b.and(page, Val::C(i64::from(PAGE_MASK)));
    (page, t.b.zext(v, 16))
}

/// Revision 2's extended registers' rows, an arm each; [`Unmade::Elsewhere`] for any other.
#[inline(never)]
pub(super) fn rows<B: C55xBus>(t: &mut Tx, o: &Op<B>, d: Decoded<'_>) -> Arm {
    let bits = d.bits;
    let made: Translated<()> = match bits {
        // MOV xsrc, xdst: an accumulator's low 23 bits to a 23-bit register, a 23-bit register zero-extended into an
        // accumulator, or one 23-bit register to another
        "10010000 XXXXYYYY" => match (xreg(o.f(b'X')), xreg(o.f(b'Y'))) {
            (XReg::Ac(_), XReg::Ac(_)) => Err(no("MOV xsrc, xdst between two accumulators (the interpreter stops)")),
            (XReg::Ac(n), XReg::Xa(to)) => {
                let v = ac(t, n);
                let (page, low) = split(t, v);
                xa_set(t, to, page, low)
            }
            (XReg::Xa(from), XReg::Ac(n)) => {
                let (page, low) = xa_get(t, from);
                let h = t.b.shl(page, 16);
                let v = t.b.or(h, low);
                acc_set(t, n, v);
                Ok(())
            }
            (XReg::Xa(from), XReg::Xa(to)) => {
                let (page, low) = xa_get(t, from);
                xa_set(t, to, page, low)
            }
        },
        // AMAR Smem, XAdst, and its *(#k23) form AMOV k23, XAdst: the operand's 23-bit address (an address-phase row)
        "11101100 MMMMMMMM YYYY1110" /* not-a-model-name: an opcode bit pattern */ => {
            let to = xa(o.f(b'Y'))?;
            let (page, low) = ea::address(t, o)?;
            xa_set(t, to, page, low)
        }
        // MOV dbl(Lmem), XAdst: the long word's low 23 bits
        "11101101 MMMMMMMM YYYY1111" => {
            let to = xa(o.f(b'Y'))?;
            let (hi, lo) = lword(t, o)?;
            let page = t.b.and(hi, Val::C(i64::from(PAGE_MASK)));
            xa_set(t, to, page, lo)
        }
        // MOV XAsrc, dbl(Lmem), in the printed form and the assembler's: the register read after the address phase
        "11101101 MMMMMMMM XXXX0101" | "11101011 MMMMMMMM XXXX0101" => {
            let from = xa(o.f(b'X'))?;
            let a = ea::smem(t, o, Size::Long)?;
            let (page, low) = xa_get(t, from);
            t.write(a, page)?;
            let a1 = t.b.xor(a, Val::C(1));
            t.write(a1, low)
        }
        // PSHBOTH xsrc: bits 15-0 at the data stack's new top, bits 31-16 at the system stack's; a stack pointer's own
        // push gives its moved value
        "0101000E XXXX0101" => {
            a::no_single32(t)?;
            let (hi, lo) = match xreg(o.f(b'X')) {
                XReg::Ac(n) => {
                    let v = ac(t, n);
                    let h = t.b.shru(v, 16);
                    (t.b.zext(h, 16), t.b.zext(v, 16))
                }
                XReg::Xa(r) => {
                    let (page, low) = xa_get(t, r);
                    let low = if matches!(r, Xa::Xsp | Xa::Xssp) {
                        let n = t.b.sub(low, Val::C(1));
                        t.b.zext(n, 16)
                    } else {
                        low
                    };
                    (page, low)
                }
            };
            let sph = t.rd(Field::SPH);
            let (sp, ssp) = (t.rd(Field::SP), t.rd(Field::SSP));
            let sp1 = t.b.sub(sp, Val::C(1));
            let sp1 = t.b.zext(sp1, 16);
            let ssp1 = t.b.sub(ssp, Val::C(1));
            let ssp1 = t.b.zext(ssp1, 16);
            let (ad, at) = (t.data(sph, sp1)?, t.data(sph, ssp1)?);
            t.wr_ad(Field::SP, sp1);
            t.wr_ad(Field::SSP, ssp1);
            t.write(ad, lo)?;
            t.write(at, hi)
        }
        // POPBOTH xdst: bits 15-0 from the data stack's top, bits 31-16 from the system stack's; an accumulator's guard
        // bits kept. Into a stack pointer, moved in both phases, the interpreter's
        "0101000E YYYY0100" => {
            a::no_single32(t)?;
            let to = xreg(o.f(b'Y'));
            if matches!(to, XReg::Xa(Xa::Xsp | Xa::Xssp)) {
                return Err(no("POPBOTH into a stack pointer").into());
            }
            let (lo, hi) = p::pop_both(t)?;
            match to {
                XReg::Ac(n) => {
                    let h = t.b.shl(hi, 16);
                    let v = t.b.or(h, lo);
                    acc_merge(t, n, v, 0xFFFF_FFFF);
                    Ok(())
                }
                XReg::Xa(r) => {
                    let page = t.b.and(hi, Val::C(i64::from(PAGE_MASK)));
                    xa_set(t, r, page, lo)
                }
            }
        }
        _ => return Err(Unmade::Elsewhere),
    };
    made.map_err(Unmade::No)
}
