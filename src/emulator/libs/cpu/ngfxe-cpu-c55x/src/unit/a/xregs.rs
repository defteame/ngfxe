// SPDX-License-Identifier: MPL-2.0

//! Revision 2's extended registers: `MOV xsrc, xdst` (SPRU374G p. 5-280), `AMAR Smem, XAdst` and `AMOV k23, XAdst`
//! (5-56, 5-67), `MOV dbl(Lmem), XAdst` (5-270), `MOV XAsrc, dbl(Lmem)` (5-320), `POPBOTH`/`PSHBOTH` (5-362,
//! 5-372) \[C:doc\]: the Table 6-1 rows only the revision-2 reading decodes (the Lead3's lists them as stops,
//! `L3-XAR`), and the store as TI's assembler writes it (`R2-XA-STORE` \[D\]).

use crate::bus::C55xBus;
use crate::exec::{Exec, Page, Seen, field};
use crate::predecode::Op;
use crate::regs::PAGE_MASK;
use crate::stop::Stop;
use crate::unit::{Table, d, ea};

/// Revision 2's extended registers' rows.
pub(super) fn register<B: C55xBus, const P: bool>(t: &mut Table<B, P>) {
    // ---- revision 2's extended registers
    t.on("10010000 XXXXYYYY", mov_x_x);
    t.on("11101100 MMMMMMMM YYYY1110", amar_xa); // not-a-model-name: an opcode bit pattern
    t.on("11101101 MMMMMMMM YYYY1111", mov_dbl_xa);
    t.on("11101101 MMMMMMMM XXXX0101", mov_xa_dbl);
    t.on("11101011 MMMMMMMM XXXX0101", mov_xa_dbl);
    t.on("0101000E YYYY0100", popboth);
    t.on("0101000E XXXX0101", pshboth);
}

/// An accumulator or one of revision 2's 23-bit registers (`XSSS`/`XDDD`, SPRU374G Table 6-2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum XReg {
    Ac(u8),
    Xsp,
    Xssp,
    Xdp,
    Xcdp,
    Xar(u8),
}

const fn xreg(code: u32) -> XReg {
    match code & 15 {
        n @ 0..=3 => XReg::Ac(n as u8),
        4 => XReg::Xsp,
        5 => XReg::Xssp,
        6 => XReg::Xdp,
        7 => XReg::Xcdp,
        n => XReg::Xar((n - 8) as u8),
    }
}

/// The 23-bit register `code` names; an accumulator is not one.
fn xa(code: u32) -> Result<XReg, Stop> {
    match xreg(code) {
        XReg::Ac(_) => Err(Stop::Invalid("an accumulator where the row takes a 23-bit register")),
        r => Ok(r),
    }
}

/// A 23-bit register's value: its page above its 16-bit part (SPRU371F §2.6).
fn xa_get(r: Seen<'_>, x: XReg) -> u32 {
    let (page, low) = match x {
        XReg::Xsp => (r.sph(), r.sp()),
        XReg::Xssp => (r.sph(), r.ssp()),
        XReg::Xdp => (r.dph(), r.dp()),
        XReg::Xcdp => (r.cdph(), r.cdp()),
        XReg::Xar(n) => (r.arh(n), r.ar(n)),
        XReg::Ac(_) => (0, 0),
    };
    u32::from(page) << 16 | u32::from(low)
}

/// Writes a 23-bit register: its 7-bit page from bits 22–16 of `v`, its 16-bit part from bits 15–0. XSP and XSSP
/// both write SPH (SPRU371F Table 2-8: "SPH is affected by writes to XSP or XSSP"; Table 4-1 says the opposite, and in
/// the same cell that SPH is reached through them; Table 2-8's reading taken \[S\]).
fn xa_set<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, r: XReg, v: u32) {
    let (page, low) = (u16::from((v >> 16) as u8 & PAGE_MASK), v as u16);
    match r {
        XReg::Xsp => {
            x.set_page(Page::Sph, page);
            x.set_sp(low);
        }
        XReg::Xssp => {
            x.set_page(Page::Sph, page);
            x.set_ssp(low);
        }
        XReg::Xdp => {
            x.set_page(Page::Dph, page);
            x.wrote(field::DP);
            x.put_dp(low);
        }
        XReg::Xcdp => {
            x.set_page(Page::Cdph, page);
            x.wrote(field::CDP);
            x.put_cdp(low);
        }
        XReg::Xar(n) => {
            x.wrote(field::arh(n));
            x.wrote(field::ar(n));
            x.put_arh(n, page as u8);
            x.put_ar(n, low);
        }
        XReg::Ac(_) => {}
    }
}

/// `MOV xsrc, xdst` (p. 5-280): an accumulator's low 23 bits to a 23-bit register, a 23-bit register zero-extended
/// into an accumulator, or one 23-bit register to another; two accumulators are `MOV src, dst`'s encoding, never
/// this one's.
fn mov_x_x<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    match (xreg(o.f(b'X')), xreg(o.f(b'Y'))) {
        (XReg::Ac(_), XReg::Ac(_)) => Err(Stop::Invalid("MOV xsrc, xdst between two accumulators")),
        (XReg::Ac(n), d) => {
            let v = x.r().ac(n) as u32 & 0x7F_FFFF;
            xa_set(x, d, v);
            Ok(())
        }
        (s, XReg::Ac(n)) => {
            let v = xa_get(x.r(), s);
            d::acc_set(x, n, u64::from(v));
            Ok(())
        }
        (s, d) => {
            let v = xa_get(x.r(), s);
            xa_set(x, d, v);
            Ok(())
        }
    }
}

/// `AMAR Smem, XAdst` (p. 5-56), and `AMOV k23, XAdst` (p. 5-67), its `*(#k23)` form: the operand's 23-bit address.
fn amar_xa<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let d = xa(o.f(b'Y'))?;
    let v = ea::address(x, o)?;
    xa_set(x, d, v);
    Ok(())
}

/// `MOV dbl(Lmem), XAdst` (p. 5-270): the long word's low 23 bits.
fn mov_dbl_xa<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let d = xa(o.f(b'Y'))?;
    let ea = ea::lmem(x, o)?;
    let v = x.read32(ea)?;
    xa_set(x, d, v & 0x7F_FFFF);
    Ok(())
}

/// `MOV XAsrc, dbl(Lmem)` (p. 5-320), in the printed form and the tools': the 23-bit register, its upper 9 bits 0, read after the address phase
/// (`moves::mov_src_smem`).
fn mov_xa_dbl<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let ea = ea::lmem(x, o)?;
    let v = xa_get(x.r(), xa(o.f(b'X'))?);
    x.write32(ea, v)
}

/// `PSHBOTH xsrc` (p. 5-372): bits 15–0 at the data stack's new top, bits 31–16 at the system stack's (a 23-bit
/// register's upper 9 bits 0); SP and SSP down by one each. The pointers move in the address phase and the source is
/// read in the execute phase (SPRU371F Figure 1-7), so `PSHBOTH XSP` and `PSHBOTH XSSP` push the moved pointer.
fn pshboth<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let r = x.r();
    let v = match xreg(o.f(b'X')) {
        XReg::Ac(n) => r.ac(n) as u32,
        XReg::Xsp => u32::from(r.sph()) << 16 | u32::from(r.sp().wrapping_sub(1)),
        XReg::Xssp => u32::from(r.sph()) << 16 | u32::from(r.ssp().wrapping_sub(1)),
        s => xa_get(r, s),
    };
    x.push_both(v as u16, (v >> 16) as u16)
}

/// `POPBOTH xdst` (p. 5-362): bits 15–0 from the data stack's top, bits 31–16 from the system stack's (7 of them
/// into a 23-bit register's page; an accumulator's guard bits kept); SP and SSP up by one each.
fn popboth<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, o: &Op<B>) -> Result<(), Stop> {
    let (lo, hi) = x.pop_both()?;
    let v = u32::from(hi) << 16 | u32::from(lo);
    match xreg(o.f(b'Y')) {
        XReg::Ac(n) => d::acc_merge(x, n, u64::from(v), 0xFFFF_FFFF),
        r => xa_set(x, r, v),
    }
    Ok(())
}
