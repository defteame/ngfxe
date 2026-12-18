// SPDX-License-Identifier: MPL-2.0

//! **TI's hardware extensions** (`copr()`, `ngfxe_cpu_c55x::copr`): a bundle that holds one of their encodings is one
//! operation of the bus's coprocessor (`ngfxe_isa_c55x::copr::of`). Each member plays its part as the interpreter's
//! `copr::member` has it:
//!
//! - the computing member forms its addresses and moves its pointers as the instruction it qualifies would (the dual
//!   operands, the coefficient, the long operand: `ea`), reads its words and the two accumulators, and holds the
//!   operation for the bundle's commit ([`Held`]), which makes the call past every guard of the bundle
//!   ([`ngfxe_xlat::ir::Inst::Copr`]); its two results are the accumulators' final values, the member's last writes;
//! - the storing member (the 24-bit form) writes `dbl(Lmem) = ACz`, ACz as the pair began;
//! - `copr(k6)`'s own instruction does nothing;
//! - an arrangement outside the data flows asks the coprocessor once, with nothing formed, read or written.

use super::*;

use ngfxe_isa_c55x::copr::{Copr, Shape};
use ngfxe_xlat::ir::Var;

use crate::front::tx::Wr;
use crate::guest::copr_op;

/// A bundle's operation, held for its commit: the guest's operation word ([`copr_op`]), ACx and ACy as the computing
/// member read them, the words it read (`Xmem`, `Ymem`, `Cmem`, or a long word's two halves, 16 bits each from bit 0),
/// and the variables its two results go to.
#[derive(Clone, Copy, Debug)]
pub(in crate::front) struct Held {
    pub(in crate::front) op: u32,
    pub(in crate::front) acx: Val,
    pub(in crate::front) acy: Val,
    pub(in crate::front) mem: Val,
    pub(in crate::front) x: Var,
    pub(in crate::front) y: Var,
}

/// Which of its bundle's members `o` is, by the decoded op itself: a soft-dual packet's two members share one pc (the
/// packet's), so the pc cannot tell them apart. Compared, never followed.
pub(in crate::front) fn place<B: C55xBus>(o: &Op<B>) -> usize {
    core::ptr::from_ref(o).addr()
}

/// Member `i` (0 the bundle's first) of the bundle whose operation is `c`.
pub(in crate::front) fn member<B: C55xBus>(t: &mut Tx, o: &Op<B>, i: usize, c: &Copr) -> Translated<()> {
    match c.shape {
        // a no-operation, asked of the coprocessor once (by the first member)
        None if i == 0 => hold(t, c.code, None, (0, 0), [Val::C(0); 3]),
        None => Ok(()),
        Some(shape) if usize::from(c.computes) == i => operation(t, o, c.code, shape),
        Some(_) if c.stores.is_some_and(|s| usize::from(s) == i) => store(t, o),
        Some(_) => Ok(()),
    }
}

/// The operation `shape` with `code`, its operands named by `o`'s fields (`copr::operation`).
fn operation<B: C55xBus>(t: &mut Tx, o: &Op<B>, code: u8, shape: Shape) -> Translated<()> {
    let (nx, ny) = match shape {
        Shape::Dual => (o.f(b'd') as u8, o.f(b'b') as u8),
        Shape::Xy | Shape::Acc | Shape::Long => (o.f(b's') as u8, o.f(b'd') as u8),
    };
    let z = Val::C(0);
    let mem = match shape {
        Shape::Xy => {
            let (ax, ay) = ea::dual(t, o, Size::Word)?;
            [t.read(ax), t.read(ay), z]
        }
        Shape::Dual => {
            let (ax, ay, ac_) = ea::dual_cmem(t, o)?;
            [t.read(ax), t.read(ay), t.read(ac_)]
        }
        Shape::Long => {
            let (hi, lo) = lword(t, o)?;
            [hi, lo, z]
        }
        Shape::Acc => [z; 3],
    };
    hold(t, code, Some(shape), (nx, ny), mem)
}

/// Holds the operation for the commit and makes its results the member's last writes: ACx, then ACy (one accumulator
/// for both: the second write stands, as the interpreter's two leave it). An arrangement outside the data flows writes
/// nothing.
fn hold(t: &mut Tx, code: u8, shape: Option<Shape>, (nx, ny): (u8, u8), mem: [Val; 3]) -> Translated<()> {
    if t.bundle.copr_held.is_some() {
        return Err(no("two copr() operations in a bundle"));
    }
    let (acx, acy) = match shape {
        Some(_) => (ac(t, nx), ac(t, ny)),
        None => (Val::C(0), Val::C(0)),
    };
    let mut m = Val::C(0);
    for (k, w) in mem.into_iter().enumerate() {
        let w = t.b.zext(w, 16);
        let w = t.b.shl(w, 16 * k as i64);
        m = t.b.or(m, w);
    }
    let (acx, acy, mem) = (t.b.copy(acx), t.b.copy(acy), t.b.copy(m));
    let (x, y) = (t.b.var(), t.b.var());
    t.bundle.copr_held = Some(Held {
        op: copr_op(code, shape, nx == ny),
        acx,
        acy,
        mem,
        x,
        y,
    });
    if shape.is_some() {
        // the call's results, which the commit defines before it makes the writes
        let m = t.member();
        m.writes.push(Wr::Reg(Field::AC[usize::from(nx & 3)], Val::V(x)));
        m.writes.push(Wr::Reg(Field::AC[usize::from(ny & 3)], Val::V(y)));
    }
    Ok(())
}

/// The 24-bit form's store, `dbl(Lmem) = ACz`: ACz's bits 31-0 as the member reads it (`copr::store`).
fn store<B: C55xBus>(t: &mut Tx, o: &Op<B>) -> Translated<()> {
    let v = ac(t, o.f(b's') as u8);
    let a = ea::smem(t, o, Size::Long)?;
    let hi = t.b.shru(v, 16);
    let hi = t.b.zext(hi, 16);
    let lo = t.b.zext(v, 16);
    t.write(a, hi)?;
    let a1 = t.b.xor(a, Val::C(1));
    t.write(a1, lo)
}
