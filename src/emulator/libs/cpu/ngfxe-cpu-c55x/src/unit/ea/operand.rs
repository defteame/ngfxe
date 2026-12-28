// SPDX-License-Identifier: MPL-2.0

//! The operand entry points the units call: single, dual and coefficient operands, the address-only forms and the
//! address phase, bytes, the next word in a page.

use super::*;
use crate::unit::p::rows;

/// A direct operand (SPRU371F §6.3, §6.6.2, §6.9.2) \[C:doc\].
fn direct<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, d: u16, q: Quals) -> Result<Ea, Stop> {
    if q.mmap && q.port() {
        return Err(Stop::Invalid("mmap() and port() on one operand"));
    }
    if q.mmap {
        // DPH, DP and CPL taken as 0; the words past the MMRs are not reached this way (SPRU374G p. 5-237) unless the
        // bus's core reaches them (`crate::facts::MmapHigh`)
        if d >= 0x60 {
            return match B::CORE.mmap_high {
                crate::facts::MmapHigh::Stops => Err(Stop::Invalid(
                    "mmap() of a word past the MMRs (60h-7Fh), which it does not reach",
                )),
                crate::facts::MmapHigh::ReachesPage0 => Ok(Ea::data_in(u32::from(d), x.cfg().page)),
            };
        }
        return Ok(Ea::Mmr(d as u8));
    }
    let r = x.ad();
    if q.port() {
        // PDP direct: a 128-word page of the I/O space
        return Ok(Ea::Io((r.pdp() & PDP_MASK) << 7 | d));
    }
    Ok(if x.ad_mode(Mode::Cpl) {
        Ea::data_in(join(r.sph(), r.sp().wrapping_add(d)), x.cfg().page)
    } else {
        Ea::data_in(join(r.dph(), r.dp().wrapping_add(d)), x.cfg().page)
    })
}

fn no_qualifier(q: Quals, what: &'static str) -> Result<(), Stop> {
    if q.mmap || q.port() {
        return Err(Stop::Invalid(what));
    }
    Ok(())
}

/// The single operand's address and the update it implies (not made); sets the port direction for the instruction's
/// I/O accesses ([`Exec::set_port`]).
#[inline(always)]
fn locate<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    op: &Op<B>,
    q: Quals,
    size: Size,
) -> Result<(Ea, Option<Stage>), Stop> {
    let r = locate_operand(x, op, q, size)?;
    x.set_port((q.port() && matches!(r.0, Ea::Io(_))).then_some(q.write_port));
    Ok(r)
}

#[inline(always)]
fn locate_operand<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    op: &Op<B>,
    q: Quals,
    size: Size,
) -> Result<(Ea, Option<Stage>), Stop> {
    match single(x, op)? {
        Operand::Direct(d) => Ok((direct(x, d, q)?, None)),
        Operand::Abs16(k) => {
            no_qualifier(q, "a qualifier on *abs16(#k16)")?;
            Ok((Ea::data_in(join(x.ad().dph(), k), x.cfg().page), None))
        }
        Operand::Abs23(k) => {
            no_qualifier(q, "a qualifier on *(#k23)")?;
            Ok((Ea::data_in(k, x.cfg().page), None))
        }
        Operand::Port16(k) => {
            if q.mmap {
                return Err(Stop::Invalid("mmap() on port(#k16)"));
            }
            Ok((Ea::Io(k), None))
        }
        Operand::Ind(p, m, k16) => {
            if q.mmap {
                return Err(Stop::Invalid("mmap() on an indirect operand"));
            }
            let g = stage(x, p, m, size, circular(x, q, p))?;
            let ea = place(x, &g, q.port());
            // which bus a soft-dual's operands take on the Lead3 is open (US 6,658,578 Table 47 against SPRU371F Table
            // 6-20), and with it whether one may reach an MMR, but for the members' word reads: the first's reaches it
            // (L3-SD-XMEM-MMR), the second's raises the bus error (L3-SD-YMEM-MMR)
            if op.dual.is_some()
                && let Ea::Mmr(mmr) = ea
            {
                x.soft_dual_mmr(mmr, size == Size::Word)?;
            }
            if q.port() && k16 {
                // *ARn(#K16), *+ARn(#K16), *CDP(#K16), *+CDP(#K16) cannot reach I/O space (SPRU371F Table 6-24)
                x.refuse(ea, q.write_port)?;
            }
            Ok((ea, Some(g)))
        }
    }
}

#[inline(always)]
fn operand<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, op: &Op<B>, size: Size) -> Result<Ea, Stop> {
    let q = quals(op)?;
    let (ea, g) = locate(x, op, q, size)?;
    if let Some(g) = g {
        commit_one(x, g);
    }
    Ok(ea)
}

/// The effective address of `op`'s single memory operand read or written as a word, the pointer modified.
///
/// # Errors
/// [`Stop::Invalid`] for a qualifier that does not fit the operand; the unknown-access policy's stop for an I/O
/// access through a K16 operand.
#[inline(always)]
pub fn smem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, op: &Op<B>) -> Result<Ea, Stop> {
    operand(x, op, Size::Word)
}

/// The effective address of `op`'s single memory operand read or written as a long word (`Lmem`): its most
/// significant word's ([`Ea::lsw`] the other's); the pointer steps by 2.
///
/// # Errors
/// As [`smem`].
#[inline(always)]
pub fn lmem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, op: &Op<B>) -> Result<Ea, Stop> {
    operand(x, op, Size::Long)
}

/// The pointer updates a soft-dual member makes in the address phase (its dual operand's pointer and, beside a `Cmem`,
/// CDP), computed from [`Exec::ad`] without making them, for the other member's execute phase ([`crate::cpu`]): in
/// `MOV CDP, *AR0+ || MACMR T3 = *(AR2 + T1), *CDP+, AC0` the first sees the second's CDP update. `long`: a long-word
/// member.
///
/// # Errors
/// A circular buffer's broken rule ([`circ_check`]), as the member's own address stage would stop.
pub(crate) fn dual_updates<B: C55xBus, const P: bool>(
    x: &Exec<'_, B, P>,
    op: &Op<B>,
    long: bool,
) -> Result<[Option<(Ptr, u16)>; 2], Stop> {
    let Some((g, c)) = soft_dual_stages(x, op, long)? else {
        return Ok([None, None]);
    };
    let c = c.and_then(|c| c.update).map(|v| (Ptr::Cdp, v));
    Ok([g.update.map(|v| (g.ptr, v)), c])
}

/// A soft-dual member's address stages from [`Exec::ad`]: its dual operand's and, beside a `Cmem`, CDP's; `None`
/// without a dual operand.
///
/// # Errors
/// A circular buffer's broken rule ([`circ_check`]).
#[inline(always)]
fn soft_dual_stages<B: C55xBus, const P: bool>(
    x: &Exec<'_, B, P>,
    op: &Op<B>,
    long: bool,
) -> Result<Option<(Stage, Option<Stage>)>, Stop> {
    let Some(code) = op.dual else { return Ok(None) };
    let q = quals(op)?;
    let p = Ptr::Ar((code >> 3) & 7);
    let size = if long { Size::Long } else { Size::Word };
    let g = stage(x, p, dual_modifier(u32::from(code)), size, circular(x, q, p))?;
    let c = if op.has_c() {
        Some(cmem_stage(x, op, q, size)?)
    } else {
        None
    };
    Ok(Some((g, c)))
}

/// A soft-dual member's address phase alone (a false `XCCPART`, a conditional repeat's lookahead): its dual operand's
/// pointer modification and its `Cmem`'s, nothing accessed, so no MMR is reached (`L3-SD-UNDECIDED` (8) stops an
/// access, not an address).
///
/// # Errors
/// A circular buffer's broken rule ([`circ_check`]); two updates of one pointer.
pub(crate) fn dual_address_only<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    op: &Op<B>,
    long: bool,
) -> Result<(), Stop> {
    match soft_dual_stages(x, op, long)? {
        None => Ok(()),
        Some((g, Some(gc))) => commit_two(x, g, gc),
        Some((g, None)) => {
            commit_one(x, g);
            Ok(())
        }
    }
}

/// `AMAR Smem` (SPRU374G p. 5-54): the operand's pointer modification for a word, nothing accessed.
///
/// # Errors
/// As [`smem`], the access checks aside.
pub fn modify<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, op: &Op<B>) -> Result<(), Stop> {
    let q = quals(op)?;
    if let Operand::Ind(p, m, _) = single(x, op)? {
        let g = stage(x, p, m, Size::Word, circular(x, q, p))?;
        commit_one(x, g);
    }
    Ok(())
}

/// The 23-bit data address `op`'s single operand forms, nothing accessed: `AMAR Smem, XAdst` and `AMOV k23, XAdst`
/// (SPRU374G pp. 5-56, 5-67), which take the offset modes but no pointer modification and no `port()`.
///
/// # Errors
/// [`Stop::Invalid`] for a modifying mode or an I/O operand.
pub fn address<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, op: &Op<B>) -> Result<u32, Stop> {
    let q = quals(op)?;
    let (ea, g) = locate(x, op, q, Size::Word)?;
    if g.is_some_and(|g| g.update.is_some()) {
        return Err(Stop::Invalid(
            "a pointer modification where the row takes an address only",
        ));
    }
    match ea {
        Ea::Data(w) => Ok(w),
        Ea::Mmr(a) => Ok(u32::from(a)),
        Ea::Io(_) => Err(Stop::Invalid("an I/O operand where the row takes a data address")),
    }
}

/// The bit number of `op`'s register-bit operand (`Baddr`, SPRU371F §6.8), the pointer modified: `@bitoffset` itself,
/// or the pointer's offset.
///
/// # Errors
/// [`Stop::Invalid`] for an absolute operand or a qualifier, which no register bit takes.
pub fn baddr<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, op: &Op<B>, size: Size) -> Result<u16, Stop> {
    let q = quals(op)?;
    if q.mmap || q.port() {
        return Err(Stop::Invalid("a qualifier on a register-bit operand"));
    }
    match single(x, op)? {
        Operand::Direct(d) => Ok(d),
        Operand::Abs16(_) | Operand::Abs23(_) | Operand::Port16(_) => {
            Err(Stop::Invalid("an absolute operand for a register bit"))
        }
        Operand::Ind(p, m, _) => {
            let g = stage(x, p, m, size, circular(x, q, p))?;
            commit_one(x, g);
            Ok(g.offset)
        }
    }
}

fn is_mmr(ea: Ea) -> bool {
    matches!(ea, Ea::Mmr(_))
}

/// Which of the dual operands a `port()` qualifier moves to I/O space (SPRU374G p. 5-363): the read one for
/// `port()` read, the written one for `port()` write.
#[inline(always)]
fn dual_io(q: Quals, kind: Dual, size: Size) -> Result<(bool, bool), Stop> {
    if q.mmap {
        return Err(Stop::Invalid("mmap() on a dual operand"));
    }
    if !q.port() {
        return Ok((false, false));
    }
    if size == Size::Long {
        return Err(Stop::Invalid("port() on a long dual operand"));
    }
    let xio = q.read_port && matches!(kind, Dual::Read | Dual::Move);
    let yio = q.write_port && matches!(kind, Dual::Write | Dual::Move);
    if (q.read_port && !xio) || (q.write_port && !yio) {
        return Err(Stop::Invalid("a port() qualifier no dual operand takes"));
    }
    Ok((xio, yio))
}

/// `op`'s `Xmem` and `Ymem`: each operand's code (`XXX MMM`, `YYY MMM`) and the auxiliary register it names.
#[inline(always)]
fn dual_ptrs<B: C55xBus>(op: &Op<B>) -> [(Ptr, u32); 2] {
    let (fx, fy) = (u32::from(op.xyc[0]), u32::from(op.xyc[1]));
    [
        (Ptr::Ar(((fx >> 3) & 7) as u8), fx),
        (Ptr::Ar(((fy >> 3) & 7) as u8), fy),
    ]
}

/// The qualifiers of `op`'s dual operands and the I/O space each takes ([`dual_io`]); the port direction is cleared,
/// since the qualifier gives each operand's.
#[inline(always)]
fn dual_quals<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    op: &Op<B>,
    kind: Dual,
    size: Size,
) -> Result<(Quals, (bool, bool)), Stop> {
    let q = quals(op)?;
    x.set_port(None);
    Ok((q, dual_io(q, kind, size)?))
}

/// `Xmem`'s and `Ymem`'s lanes ([`lane`], each with its pointer), both from the registers before either.
#[inline(always)]
fn dual_lanes<B: C55xBus, const P: bool>(
    x: &Exec<'_, B, P>,
    op: &Op<B>,
    q: Quals,
    size: Size,
) -> Result<[(Ptr, u16, u16, bool); 2], Stop> {
    let [(px, fx), (py, fy)] = dual_ptrs(op);
    let (ox, nx, ux) = lane(x, px, dual_modifier(fx), size, circular(x, q, px))?;
    let (oy, ny, uy) = lane(x, py, dual_modifier(fy), size, circular(x, q, py))?;
    Ok([(px, ox, nx, ux), (py, oy, ny, uy)])
}

/// The two pointers' address stages of `op`'s `Xmem` and `Ymem`, from the registers as they were before either.
#[inline(always)]
fn dual_stages<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    op: &Op<B>,
    q: Quals,
    size: Size,
) -> Result<[Stage; 2], Stop> {
    let [(px, fx), (py, fy)] = dual_ptrs(op);
    let gx = stage(x, px, dual_modifier(fx), size, circular(x, q, px))?;
    if x.fault(Fault::DualOrder) {
        // The mutation tests: X's update made before Y's address is formed
        commit_one(x, gx);
        let gy = stage(x, py, dual_modifier(fy), size, circular(x, q, py))?;
        return Ok([Stage { update: None, ..gx }, gy]);
    }
    let gy = stage(x, py, dual_modifier(fy), size, circular(x, q, py))?;
    Ok([gx, gy])
}

/// The bus checks of a dual access (SPRU371F Table 6-20): where its `Ymem` is accessed.
#[inline(always)]
fn dual_buses<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, kind: Dual, ex: Ea, ey: Ea) -> Result<Ea, Stop> {
    match kind {
        Dual::Read if is_mmr(ey) => ymem_mmr(x, ey),
        Dual::Write if is_mmr(ex) => x.refuse(ex, true).map(|()| ey),
        _ => Ok(ey),
    }
}

/// A dual read's `Ymem` at an MMR, which its bus does not reach. Revision 2 raises the bus error and goes on
/// (`R2-YMEM-MMR`); no document assures the word read, which is 0 here, what a reserved MMR gives \[S\].
///
/// # Errors
/// The unknown-access policy's stop under the Lead3's page model.
#[cold]
#[inline(never)]
fn ymem_mmr<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, ey: Ea) -> Result<Ea, Stop> {
    if x.cfg().page == PageModel::Rev2 {
        x.raise_bus_error();
        return Ok(Ea::Mmr(RESERVED));
    }
    x.refuse(ey, false).map(|()| ey)
}

/// An MMR address revision 2 reserves (SPRU371F Table 2-2: 50h to 5Fh).
const RESERVED: u8 = 0x5F;

/// The effective addresses of `op`'s `Xmem` and `Ymem` (SPRU371F §6.4.2), both formed from the registers before the
/// instruction, then both pointers modified. The stages stay scalars (`lane`): as [`Stage`]s the updates would go
/// through memory (scalars: 0.989 of the core's time on a call's instructions, with [`dual_cmem`]'s). The mutation
/// tests' `DualOrder` defect takes the stages' path.
///
/// # Errors
/// [`Stop::Invalid`] for a qualifier no operand takes or two updates of one pointer; the unknown-access policy's
/// stop for an MMR on a bus that does not reach it.
#[inline(always)]
pub fn dual<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    op: &Op<B>,
    size: Size,
    kind: Dual,
) -> Result<(Ea, Ea), Stop> {
    let (q, (xio, yio)) = dual_quals(x, op, kind, size)?;
    if x.fault(Fault::DualOrder) {
        let [gx, gy] = dual_stages(x, op, q, size)?;
        let (ex, ey) = (place(x, &gx, xio), place(x, &gy, yio));
        let ey = dual_buses(x, kind, ex, ey)?;
        commit_two(x, gx, gy)?;
        return Ok((ex, ey));
    }
    let [(px, ox, nx, ux), (py, oy, ny, uy)] = dual_lanes(x, op, q, size)?;
    let (ex, ey) = (place_lane(x, px, ox, xio), place_lane(x, py, oy, yio));
    let ey = dual_buses(x, kind, ex, ey)?;
    commit_lanes(x, (px, nx, ux), (py, ny, uy))?;
    Ok((ex, ey))
}

/// [`commit_two`] of `Xmem`'s and `Ymem`'s lanes (`(pointer, new value, updated)`): both auxiliary registers, so
/// `stage::clash`'s rule is one register updated to two values.
///
/// # Errors
/// As [`commit_two`].
#[inline(always)]
fn commit_lanes<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    (px, nx, ux): (Ptr, u16, bool),
    (py, ny, uy): (Ptr, u16, bool),
) -> Result<(), Stop> {
    if ux && uy && px == py && nx != ny {
        return Err(twice());
    }
    if ux {
        x.address_update(px, nx);
    }
    if uy {
        x.address_update(py, ny);
    }
    Ok(())
}

/// The coefficient operand's address stage (`Cmem` through CDP, SPRU371F §6.4.4).
#[inline(always)]
fn cmem_stage<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, op: &Op<B>, q: Quals, size: Size) -> Result<Stage, Stop> {
    stage(
        x,
        Ptr::Cdp,
        cmem_modifier(u32::from(op.xyc[2])),
        size,
        circular(x, q, Ptr::Cdp),
    )
}

/// The effective addresses of `op`'s `Xmem`, `Ymem` and `Cmem` (the dual-MAC and `FIRSADD` families; the coefficient
/// on the B bus, no MMRs), all formed before any pointer is modified, as scalars like [`dual`]'s.
///
/// # Errors
/// As [`dual`].
#[inline(always)]
pub fn dual_cmem<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    op: &Op<B>,
    size: Size,
    kind: Dual,
    csize: Size,
) -> Result<(Ea, Ea, Ea), Stop> {
    let (q, (xio, yio)) = dual_quals(x, op, kind, size)?;
    if x.fault(Fault::DualOrder) {
        let [gx, gy] = dual_stages(x, op, q, size)?;
        let gc = cmem_stage(x, op, q, csize)?;
        let (ex, ey, ec) = (place(x, &gx, xio), place(x, &gy, yio), place(x, &gc, false));
        let ey = dual_buses(x, kind, ex, ey)?;
        if is_mmr(ec) {
            x.refuse(ec, false)?;
        }
        commit_three(x, gx, gy, gc)?;
        return Ok((ex, ey, ec));
    }
    let [(px, ox, nx, ux), (py, oy, ny, uy)] = dual_lanes(x, op, q, size)?;
    let mc = cmem_modifier(u32::from(op.xyc[2]));
    let (oc, nc, uc) = lane(x, Ptr::Cdp, mc, csize, circular(x, q, Ptr::Cdp))?;
    let (ex, ey, ec) = (
        place_lane(x, px, ox, xio),
        place_lane(x, py, oy, yio),
        place_lane(x, Ptr::Cdp, oc, false),
    );
    let ey = dual_buses(x, kind, ex, ey)?;
    if is_mmr(ec) {
        x.refuse(ec, false)?;
    }
    // commit_three's rule: CDP is no auxiliary register, so only Xmem's and Ymem's pointers can clash
    commit_lanes(x, (px, nx, ux), (py, ny, uy))?;
    if uc {
        x.address_update(Ptr::Cdp, nc);
    }
    Ok((ex, ey, ec))
}

/// The effective addresses of `op`'s single operand and its `Cmem`, formed before either pointer is modified; `bb`
/// when the coefficient travels on the B bus (the arithmetic rows: no MMR), not for `MOV Cmem, Smem` and the other
/// memory moves (SPRU371F §6.4.4.1). A CDP-indirect `Smem` and the coefficient both address CDP's old value
/// (`MACMZ *CDP+, *CDP`); two modifications of CDP stop (`MACM *CDP+, *CDP+`).
///
/// # Errors
/// As [`smem`] and [`dual`].
#[inline(always)]
pub fn smem_cmem<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    op: &Op<B>,
    size: Size,
    csize: Size,
    bb: bool,
) -> Result<(Ea, Ea), Stop> {
    let q = quals(op)?;
    let (es, gs) = locate(x, op, q, size)?;
    let ec = cmem_beside(x, op, q, csize, bb, gs)?;
    Ok((es, ec))
}

/// `op`'s `Cmem` (as `csize`) beside its other operand's stage `gs` (none for a direct or absolute one), from the
/// registers before either: its address, refused on the B bus (`bb`) when it is an MMR, and both pointers then
/// modified under `stage::clash`'s rule.
///
/// # Errors
/// The unknown-access policy's stop for an MMR on the B bus; two updates of one pointer.
#[inline(always)]
fn cmem_beside<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    op: &Op<B>,
    q: Quals,
    csize: Size,
    bb: bool,
    gs: Option<Stage>,
) -> Result<Ea, Stop> {
    let gc = cmem_stage(x, op, q, csize)?;
    let ec = place(x, &gc, false);
    if bb && is_mmr(ec) {
        x.refuse(ec, false)?;
    }
    match gs {
        Some(gs) => commit_two(x, gs, gc)?,
        None => commit_one(x, gc),
    }
    Ok(ec)
}

/// The coefficient operand (`Cmem` through CDP), CDP modified, for a row that forms its other operand first (the D
/// unit's `Smem, Cmem` rows, [`smem`]); the order matters only when the `Smem` is CDP-indirect too ([`smem_cmem`]).
/// `bb`: the coefficient travels on the B bus, which does not reach the MMRs (SPRU371F Table 6-20).
///
/// # Errors
/// As [`smem`]; the unknown-access policy's stop for an MMR on the B bus.
pub fn cmem<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, op: &Op<B>, size: Size, bb: bool) -> Result<Ea, Stop> {
    let q = quals(op)?;
    cmem_beside(x, op, q, size, bb, None)
}

/// The address phase alone of an instruction with dual or coefficient operands (a false `XCCPART`; the iterations a
/// failing `RPTCC` has in the pipeline, SPRU374G p. 5-408): every address formed from the registers before the
/// instruction, then each pointer modified as the access would, nothing accessed (SPRU371F Figure 1-7) \[C:doc\].
/// `Xmem`/`Ymem` are long words for `MOV dbl(Xmem), dbl(Ymem)`; `Cmem` is a long word beside a long single operand
/// (`MOV Cmem, dbl(Lmem)`); `long`: the single operand is a long word.
///
/// # Errors
/// [`Stop::Invalid`] for a qualifier no operand takes or two updates of one pointer.
pub fn address_phase<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, op: &Op<B>, long: bool) -> Result<(), Stop> {
    let q = quals(op)?;
    let size = if long { Size::Long } else { Size::Word };
    let coefficient = op.has_c();
    if op.has_xy() {
        let dsize = if rows::address_steps(op.row) & rows::LONG_DUAL != 0 {
            Size::Long
        } else {
            Size::Word
        };
        let [gx, gy] = dual_stages(x, op, q, dsize)?;
        if coefficient {
            let gc = cmem_stage(x, op, q, Size::Word)?;
            return commit_three(x, gx, gy, gc);
        }
        return commit_two(x, gx, gy);
    }
    let gs = if op.mem().is_some() {
        locate(x, op, q, size)?.1
    } else {
        None
    };
    let gc = if coefficient {
        Some(cmem_stage(x, op, q, size)?)
    } else {
        None
    };
    match (gs, gc) {
        (Some(s), Some(c)) => commit_two(x, s, c),
        (Some(s), None) => {
            commit_one(x, s);
            Ok(())
        }
        (None, Some(c)) => {
            commit_one(x, c);
            Ok(())
        }
        (None, None) => Ok(()),
    }
}

/// `AMAR Xmem, Ymem, Cmem` (SPRU374G p. 5-57): the three pointer modifications, nothing accessed.
///
/// # Errors
/// [`Stop::Invalid`] for two updates of one pointer.
pub fn modify3<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, op: &Op<B>) -> Result<(), Stop> {
    let q = quals(op)?;
    let [gx, gy] = dual_stages(x, op, q, Size::Word)?;
    let gc = cmem_stage(x, op, q, Size::Word)?;
    commit_three(x, gx, gy, gc)
}

/// Reads byte `half` of the word at `ea` (`high_byte(Smem)`, `low_byte(Smem)`).
///
/// # Errors
/// An MMR is refused ([`Exec::refuse`]: no instruction reaches a byte of one, SPRU371F §6.7; under BERR the read
/// completes as 0). A byte in I/O space stops: `port()` qualifies word accesses (SPRU374G p. 5-363) \[C:doc\]. The
/// read's own stops.
pub fn read_byte<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, ea: Ea, half: Half) -> Result<u8, Stop> {
    match ea {
        Ea::Mmr(_) => {
            x.refuse(ea, false)?;
            return Ok(0);
        }
        Ea::Io(_) => return Err(Stop::Invalid("a byte access in I/O space")),
        Ea::Data(_) => {}
    }
    let w = x.read16(ea)?;
    Ok(match half {
        Half::High => (w >> 8) as u8,
        Half::Low => w as u8,
    })
}

/// Writes byte `half` of the word at `ea`, the other byte kept (the word read and written back \[S\]: the bus carries
/// words).
///
/// # Errors
/// As [`read_byte`] (under BERR a write to an MMR is dropped).
pub fn write_byte<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, ea: Ea, half: Half, v: u8) -> Result<(), Stop> {
    match ea {
        Ea::Mmr(_) => return x.refuse(ea, true),
        Ea::Io(_) => return Err(Stop::Invalid("a byte access in I/O space")),
        Ea::Data(_) => {}
    }
    let w = x.read16(ea)?;
    let n = match half {
        Half::High => (w & 0x00FF) | u16::from(v) << 8,
        Half::Low => (w & 0xFF00) | u16::from(v),
    };
    x.write16(ea, n)
}

/// `DELAY`'s two addresses, its pointer modified: the operand's, and the word after it in the same main data page:
/// "the two address register arithmetic units ARAU X and Y... compute the two addresses Smem and Smem + 1", a linear
/// step even from a circular buffer's end (SPRU374G p. 5-150; SPRU375G p. 5-212) \[C:doc\], so the offset wraps in its
/// 64K page. The next word is found in the page model's map (under the Lead3's, the MMRs of every page).
///
/// # Errors
/// As [`smem`].
pub fn smem_and_next<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, op: &Op<B>) -> Result<(Ea, Ea), Stop> {
    let q = quals(op)?;
    let (ea, g) = locate(x, op, q, Size::Word)?;
    let next = next_in_page(x, op, q, ea, g.as_ref())?;
    if let Some(g) = g {
        commit_one(x, g);
    }
    Ok((ea, next))
}

/// [`smem_cmem`]'s addresses and the single operand's next word in its page, as [`smem_and_next`] finds it (`MACMZ`'s
/// `delay(Smem)`).
///
/// # Errors
/// As [`smem_cmem`].
pub fn smem_cmem_next<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    op: &Op<B>,
    size: Size,
    csize: Size,
    bb: bool,
) -> Result<(Ea, Ea, Ea), Stop> {
    let q = quals(op)?;
    let (es, gs) = locate(x, op, q, size)?;
    let next = next_in_page(x, op, q, es, gs.as_ref())?;
    let ec = cmem_beside(x, op, q, csize, bb, gs)?;
    Ok((es, ec, next))
}

/// The word after the single operand at `ea` (its address stage `g`) in the same main data page, found in the page
/// model's map: the MMR block's words are contiguous in any page, and the word after the last MMR is 60h of the
/// operand's page.
fn next_in_page<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    op: &Op<B>,
    q: Quals,
    ea: Ea,
    g: Option<&Stage>,
) -> Result<Ea, Stop> {
    let lay = x.cfg().page;
    Ok(match (ea, g) {
        (Ea::Io(p), _) => Ea::Io(p.wrapping_add(1)),
        (Ea::Data(w), _) => crate::exec::data_ea!(B, (w & !0xFFFF) | (w.wrapping_add(1) & 0xFFFF), lay),
        (Ea::Mmr(a), _) if a < 0x5F => Ea::Mmr(a + 1),
        (Ea::Mmr(_), Some(g)) => {
            let p = page(x, g.ptr);
            crate::exec::data_ea!(B, join(p, 0x60), lay)
        }
        (Ea::Mmr(_), None) => {
            let r = x.ad();
            let p = match single(x, op)? {
                Operand::Abs23(k) => (k >> 16) as u8,
                Operand::Direct(_) if q.mmap => 0,
                Operand::Direct(_) if x.ad_mode(Mode::Cpl) => r.sph(),
                _ => r.dph(),
            };
            crate::exec::data_ea!(B, join(p, 0x60), lay)
        }
    })
}
