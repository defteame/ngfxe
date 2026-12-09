// SPDX-License-Identifier: MPL-2.0

//! An access staged and committed: the linear and the circular lanes, the stages of one instruction made
//! together (one, two or three), the address placed.

use super::*;

/// The address stage for pointer `p` under modifier `m`, from `Exec::ad`: the offset and the update, which the
/// operand's entry point commits with the instruction's other stages.
///
/// # Errors
/// A circular buffer's broken rule ([`circ_check`]).
#[inline(always)]
pub fn stage<B: C55xBus, const P: bool>(
    x: &Exec<'_, B, P>,
    p: Ptr,
    m: Modifier,
    size: Size,
    circ: bool,
) -> Result<Stage, Stop> {
    if !circ {
        return Ok(linear(x, p, m, size));
    }
    circular_stage(x, p, m, size)
}

/// [`stage()`] of a linear pointer (the common case): 16-bit wrapping moves, reading only the registers the modifier
/// names.
#[inline(always)]
fn linear<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, p: Ptr, m: Modifier, size: Size) -> Stage {
    let (index, new, updates) = linear_lane(x, p, m, size);
    Stage {
        ptr: p,
        index,
        offset: index,
        update: updates.then_some(new),
    }
}

/// [`linear`] as scalars (the index, the new value, whether it is updated), which stay in registers where a stage's
/// `Option` would go through memory.
#[inline(always)]
fn linear_lane<B: C55xBus, const P: bool>(x: &Exec<'_, B, P>, p: Ptr, m: Modifier, size: Size) -> (u16, u16, bool) {
    let r = x.ad();
    let v = match p {
        Ptr::Ar(n) => r.ar(n & 7),
        Ptr::Cdp => r.cdp(),
    };
    let unit: u16 = match size {
        Size::Word => 1,
        Size::Long if x.fault(Fault::LongStep) => 1,
        Size::Long => 2,
    };
    // T0, or AR0 in the C54x-compatible mode (Tables 6-4, 6-7, 6-10)
    let t0 = || if x.ad_mode(Mode::C54cm) { r.ar(0) } else { r.t(0) };
    match m {
        Modifier::None => (v, v, false),
        Modifier::PostInc => (v, v.wrapping_add(unit), true),
        Modifier::PostDec => (v, v.wrapping_sub(unit), true),
        Modifier::PostAddT0 => (v, v.wrapping_add(t0()), true),
        Modifier::PostSubT0 => (v, v.wrapping_sub(t0()), true),
        Modifier::PostAddT1 => (v, v.wrapping_add(r.t(1)), true),
        Modifier::PostSubT1 => (v, v.wrapping_sub(r.t(1)), true),
        Modifier::PostAddT0B => (v, rev_move(v, t0(), false, x.fault(Fault::BitRevWidth)), true),
        Modifier::PostSubT0B => (v, rev_move(v, t0(), true, x.fault(Fault::BitRevWidth)), true),
        Modifier::IndexT0 => (v.wrapping_add(t0()), v, false),
        Modifier::IndexT1 => (v.wrapping_add(r.t(1)), v, false),
        Modifier::Index(k) => (v.wrapping_add(k), v, false),
        Modifier::PreInc => {
            let n = v.wrapping_add(unit);
            (n, n, true)
        }
        Modifier::PreDec => {
            let n = v.wrapping_sub(unit);
            (n, n, true)
        }
        Modifier::PreAdd(k) => {
            let n = v.wrapping_add(k);
            (n, n, true)
        }
    }
}

/// [`stage()`] as [`linear_lane`]'s scalars, the offset with a circular buffer's start added.
///
/// # Errors
/// A circular buffer's broken rule ([`circ_check`]).
#[inline(always)]
pub(super) fn lane<B: C55xBus, const P: bool>(
    x: &Exec<'_, B, P>,
    p: Ptr,
    m: Modifier,
    size: Size,
    circ: bool,
) -> Result<(u16, u16, bool), Stop> {
    if circ {
        let g = circular_stage(x, p, m, size)?;
        return Ok((g.offset, g.update.unwrap_or(0), g.update.is_some()));
    }
    Ok(linear_lane(x, p, m, size))
}

/// [`place`] of a lane: pointer `p`'s operand at `offset`, in I/O space when `io`.
#[inline(always)]
pub(super) fn place_lane<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, p: Ptr, offset: u16, io: bool) -> Ea {
    if io {
        Ea::Io(offset)
    } else {
        let pg = page(x, p);
        crate::exec::data_ea!(B, join(pg, offset), x.cfg().page)
    }
}

/// [`stage()`] of a circular pointer: the buffer's rules checked, each move modulo its size.
#[inline(never)]
fn circular_stage<B: C55xBus, const P: bool>(
    x: &Exec<'_, B, P>,
    p: Ptr,
    m: Modifier,
    size: Size,
) -> Result<Stage, Stop> {
    let r = x.ad();
    let c54cm = x.ad_mode(Mode::C54cm);
    let v = match p {
        Ptr::Ar(n) => r.ar(n & 7),
        Ptr::Cdp => r.cdp(),
    };
    // T0, or AR0 in the C54x-compatible mode (Tables 6-4, 6-7, 6-10)
    let t0 = if c54cm { r.ar(0) } else { r.t(0) };
    let t1 = r.t(1);
    let unit: i32 = match size {
        Size::Word => 1,
        Size::Long if x.fault(Fault::LongStep) => 1,
        Size::Long => 2,
    };
    let (bk, bsa) = buffer(r, c54cm && !x.fault(Fault::C54cmBk), p);
    let late = x.fault(Fault::CircWrap);
    let narrow = x.fault(Fault::BitRevWidth);
    let lead3 = x.cfg().page == PageModel::Lead3Mdp;
    // a move: a programmed step (an offset, a constant, T0, AR0, T1), or the size's fixed ±1/±2
    let step = |from: u16, d: i32, programmed: bool| -> Result<u16, Stop> {
        circ_check(from, d, bk, programmed)?;
        Ok(circ_step_at(from, d, bk, late))
    };
    let signed = |w: u16| i32::from(w as i16);
    // under the Lead3 a bit-reversed pointer is no circular pointer, its BSAxx only added (L3-REV-CIRC)
    let rev = lead3 && matches!(m, Modifier::PostAddT0B | Modifier::PostSubT0B);
    // a pointer used and not moved in a buffer of zero words: the bus's core says whether it is linear
    // (`crate::facts::CircularZero`)
    let unmoved_zero =
        bk == 0 && matches!(m, Modifier::None) && matches!(B::CORE.circular_zero, crate::facts::CircularZero::Linear);
    if !rev && !unmoved_zero {
        // the pointer is in its buffer whatever the operand does with it
        circ_check(v, 0, bk, false)?;
    }
    let (index, update) = match m {
        Modifier::None => (v, None),
        Modifier::PostInc => (v, Some(step(v, unit, false)?)),
        Modifier::PostDec => (v, Some(step(v, -unit, false)?)),
        Modifier::PostAddT0 => (v, Some(step(v, signed(t0), true)?)),
        Modifier::PostSubT0 => (v, Some(step(v, -signed(t0), true)?)),
        Modifier::PostAddT1 => (v, Some(step(v, signed(t1), true)?)),
        Modifier::PostSubT1 => (v, Some(step(v, -signed(t1), true)?)),
        // a bit-reversed pointer configured circular has its buffer start added; revision 2's stays (SPRU371F
        // §6.5.3.9's note), the Lead3's moves with reverse carry (L3-REV-CIRC)
        Modifier::PostAddT0B => (v, lead3.then(|| rev_move(v, t0, false, narrow))),
        Modifier::PostSubT0B => (v, lead3.then(|| rev_move(v, t0, true, narrow))),
        Modifier::IndexT0 => (step(v, signed(t0), true)?, None),
        Modifier::IndexT1 => (step(v, signed(t1), true)?, None),
        Modifier::Index(k) => (step(v, signed(k), true)?, None),
        Modifier::PreInc => {
            let n = step(v, unit, false)?;
            (n, Some(n))
        }
        Modifier::PreDec => {
            let n = step(v, -unit, false)?;
            (n, Some(n))
        }
        Modifier::PreAdd(k) => {
            let n = step(v, signed(k), true)?;
            (n, Some(n))
        }
    };
    let offset = if !x.fault(Fault::CircBsa) {
        // "the BSAxx or BSAC addition must not increment the address beyond FFFFh" (SPRU371F §6.11.2)
        if u32::from(bsa) + u32::from(index) > 0xFFFF {
            return Err(Stop::Invalid(
                "a circular buffer's start plus its pointer past FFFFh (SPRU371F §6.11.2: undefined)",
            ));
        }
        bsa.wrapping_add(index)
    } else {
        index
    };
    Ok(Stage {
        ptr: p,
        index,
        offset,
        update,
    })
}

/// Whether stage `g` updates a pointer an earlier stage `h` updates, which stops the instruction ([`twice`]); not under
/// the Lead3 when both leave one auxiliary register at one value (`L3-DUAL-ONE-MOD` \[D\]).
#[inline(always)]
fn clash(lead3: bool, g: &Stage, h: &Stage) -> bool {
    match (g.update, h.update) {
        (Some(u), Some(v)) => g.ptr == h.ptr && !(lead3 && matches!(g.ptr, Ptr::Ar(_)) && u == v),
        _ => false,
    }
}

/// [`clash`]'s stop.
#[cold]
pub(super) const fn twice() -> Stop {
    Stop::Invalid("one pointer modified twice by one instruction's operands")
}

/// Commits one stage: its update, if any, made as the address phase's write (`Exec::address_update`, which a parallel
/// pair's second instruction sees).
#[inline(always)]
pub(super) fn commit_one<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, g: Stage) {
    if let Some(v) = g.update {
        x.address_update(g.ptr, v);
    }
}

/// Two stages committed, in order, under [`clash`]'s rule. They come by value, here and in [`commit_three`]: a slice
/// would store them field by field and read them back whole (by value: 0.974 of a slice's time on a call's
/// instructions).
///
/// # Errors
/// [`Stop::Invalid`] ([`twice`]) when the second modifies the first's pointer otherwise.
#[inline(always)]
pub(super) fn commit_two<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, a: Stage, b: Stage) -> Result<(), Stop> {
    if clash(x.cfg().page == PageModel::Lead3Mdp, &b, &a) {
        return Err(twice());
    }
    commit_one(x, a);
    commit_one(x, b);
    Ok(())
}

/// Three stages committed, in order, under [`clash`]'s rule, each against the ones before it.
///
/// # Errors
/// As [`commit_two`].
#[inline(always)]
pub(super) fn commit_three<B: C55xBus, const P: bool>(
    x: &mut Exec<'_, B, P>,
    a: Stage,
    b: Stage,
    c: Stage,
) -> Result<(), Stop> {
    let lead3 = x.cfg().page == PageModel::Lead3Mdp;
    if clash(lead3, &b, &a) || clash(lead3, &c, &a) || clash(lead3, &c, &b) {
        return Err(twice());
    }
    commit_one(x, a);
    commit_one(x, b);
    commit_one(x, c);
    Ok(())
}

/// Where `g` addresses: I/O space when `io`, else data space in the pointer's page.
#[inline(always)]
pub(super) fn place<B: C55xBus, const P: bool>(x: &mut Exec<'_, B, P>, g: &Stage, io: bool) -> Ea {
    place_lane(x, g.ptr, g.offset, io)
}
