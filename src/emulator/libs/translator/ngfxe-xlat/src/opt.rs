// SPDX-License-Identifier: MPL-2.0

//! **The IR's clean-up**, before any executor sees the IR: copies and constants propagated, folds made, definitions
//! nothing reads dropped. Every executor runs the same, smaller code (the browser's engines compile it nearly as it
//! is: JavaScriptCore's baseline tier keeps every copy).
//!
//! - **A copy** `d = a`, with `d` defined there alone at the body's top level (so it dominates every use), is replaced
//!   by `a` wherever `d` is read: always for a constant; for a variable `s` defined once, when `s` holds the same value
//!   at every use of `d`: defined in the prologue (a field the block never writes), or at the top level before the copy
//!   with no resume point between its definition and the last use (a run begun there would not have defined it;
//!   `Builder::finish`).
//! - **A fold**: an operation whose operands became constants is a constant (the IR's own `fold_bin`, `fold_un`).
//! - **A dead definition**: a pure operation (no port, no memory written, no exit) whose result nothing reads is
//!   dropped.
//! - **What the widths make redundant** (`widths_too`, [`crate::exec::Caps::widths`]): an extension of a value that
//!   already fits, a mask that keeps every bit the value can have (both become copies), two constant additions in a row
//!   (made one). The browser's engines run the result faster (JavaScriptCore ~10 %) and Cranelift slower (~6 %), so the
//!   desktop executor declines it. The widths come from [`value_bits`], which the browser executor's lowering also runs
//!   with its own [`WidthRules`].
//! - **A field written back as it was read**: a variable's copy to itself is dropped.
//! - **What is overwritten before anything reads it** (`dse_too`, `crate::live`): a definition dead on every path from
//!   it, by liveness over the structured code.
//!
//! [`clean`] hands back where each top-level position moved (for the resume points). Exact by construction: each step
//! preserves every value read and every effect.

use alloc::vec::Vec;

use crate::field::{Field, FieldInfo};
use crate::ir::{Bin, Inst, Un, Val, Var, fold_bin, fold_un};

/// Where a variable's definitions and uses are, by the body's top-level positions.
#[derive(Clone, Copy, Default)]
struct Info {
    defs: u32,
    uses: u32,
    /// The single definition's top-level position in the body (`None`: elsewhere, or several).
    def_at: Option<usize>,
    /// Defined in the prologue (once).
    in_prologue: bool,
    /// The last top-level position that reads it (the epilogue's: the body's length).
    last_use: usize,
}

/// What the clean-up does beyond the copies, the folds and the dead definitions ([`clean`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tidy {
    /// What the widths make redundant.
    pub widths: bool,
    /// What is overwritten before anything reads it (`dse_too`).
    pub dse: bool,
}

/// Cleans the block's code as `tidy` asks; `marks` are the resume points' top-level positions, `fields`
/// the guest's field table. Returns, for each old top-level position, its new one (the next instruction kept).
#[must_use]
pub fn clean(
    prologue: &mut Vec<Inst>,
    body: &mut Vec<Inst>,
    epilogue: &mut [Inst],
    nvars: u32,
    marks: &[usize],
    tidy: Tidy,
    fields: &[FieldInfo],
) -> Vec<usize> {
    let Tidy {
        widths: widths_too,
        dse: dse_too,
    } = tidy;
    let n = body.len();
    // each kept top-level instruction's position before the clean-up
    let mut orig: Vec<usize> = (0..n).collect();
    for _ in 0..8 {
        let info = scan(prologue, body, epilogue, nvars as usize);
        let mut subst: Vec<Option<Val>> = alloc::vec![None; nvars as usize];
        let mut changed = false;
        for (j, x) in body.iter().enumerate() {
            let Inst::Set(d, a) = x else { continue };
            let Some(di) = info.get(*d as usize) else { continue };
            if di.defs != 1 {
                continue;
            }
            let ok = match *a {
                Val::C(_) => true,
                Val::V(s) => info.get(s as usize).is_some_and(|si| {
                    si.defs == 1
                        && s != *d
                        && (si.in_prologue
                            || si.def_at.is_some_and(|p| {
                                p < j && {
                                    let (from, to) = (orig[p], orig.get(di.last_use).copied().unwrap_or(n));
                                    !marks.iter().any(|&m| from < m && m <= to)
                                }
                            }))
                }),
            };
            if ok {
                subst[*d as usize] = Some(*a);
            }
        }
        // chains: a copy of a copy reads the first
        for d in 0..subst.len() {
            let mut a = subst[d];
            let mut k = 0;
            while let Some(Val::V(s)) = a
                && let Some(Some(next)) = subst.get(s as usize)
                && k < 64
            {
                a = Some(*next);
                k += 1;
            }
            subst[d] = a;
        }
        if subst.iter().any(Option::is_some) {
            for x in prologue.iter_mut().chain(body.iter_mut()).chain(epilogue.iter_mut()) {
                changed |= rewrite(x, &subst);
            }
        }
        // what the values' widths make redundant: an extension of a value that already fits, a mask that keeps every
        // bit it can have; two constant additions in a row one
        if widths_too {
            let widths = value_bits(
                prologue,
                body,
                epilogue,
                nvars,
                &|f| fields.get(f.index()).map_or(64, |i| i.w.bits()),
                // a port's value a 16-bit word, a write's result its access's code (0, 1 or 2)
                &WidthRules {
                    port_value: 16,
                    port_write_ok: 2,
                    bound_add_shl: true,
                    pinned: &[],
                },
            );
            for x in prologue.iter_mut().chain(body.iter_mut()) {
                changed |= simplify(x, &widths);
            }
            let info = scan(prologue, body, epilogue, nvars as usize);
            changed |= merge_adds(body, &info);
        }
        // the definitions overwritten before anything reads them (`crate::live`)
        if dse_too {
            let (keep, dropped) = crate::live::sweep(body, epilogue, nvars as usize);
            if dropped {
                changed = true;
                let mut it = keep.iter();
                body.retain(|_| *it.next().unwrap_or(&true));
                let mut it = keep.iter();
                orig.retain(|_| *it.next().unwrap_or(&true));
            }
        }
        // the copies replaced, the folds made, the dead definitions dropped
        let info = scan(prologue, body, epilogue, nvars as usize);
        let dead = |v: Var| info.get(v as usize).is_some_and(|i| i.uses == 0);
        changed |= drop_dead(prologue, &dead);
        let before = body.len();
        let mut k = 0;
        let mut keep = Vec::with_capacity(body.len());
        body.retain_mut(|x| {
            let live = !strip(x, &dead);
            keep.push(live);
            k += 1;
            live
        });
        if body.len() != before {
            changed = true;
            let mut it = keep.iter();
            orig.retain(|_| *it.next().unwrap_or(&true));
        }
        if !changed {
            break;
        }
    }
    // the old positions' new ones: the first kept instruction at or after each
    let mut map = alloc::vec![body.len(); n + 1];
    let mut j = body.len();
    for i in (0..=n).rev() {
        while j > 0 && orig[j - 1] >= i {
            j -= 1;
        }
        map[i] = j;
    }
    map
}

/// The bits a value can have: `w` when it lies in `[0, 2^w)` (64: any), given each variable's (`widths`).
fn width_of(v: Val, widths: &[u8]) -> u8 {
    match v {
        Val::C(k) if k >= 0 => (64 - k.leading_zeros()) as u8,
        Val::C(_) => 64,
        Val::V(x) => widths.get(x as usize).copied().unwrap_or(64),
    }
}

/// What a value-width analysis takes from its caller ([`value_bits`]): the bounds of the results whose form is the
/// caller's (a port's value is the guest's word to the clean-up, a lowering's packed trampoline word to the browser
/// executor's), whether a sum and a left shift are bounded, and the variables that live in their fields' homes.
#[derive(Clone, Copy, Debug)]
pub struct WidthRules<'a> {
    /// The bits a port's or a far word's value fits in ([`Inst::PortRead`]'s, [`Inst::FarRead`]'s `dst`; twice that
    /// [`Inst::FarRead2`]'s, at most 64).
    pub port_value: u8,
    /// The bits a port write's result fits in ([`Inst::PortWrite`]'s `ok`, [`Inst::FarWrite`]'s too).
    pub port_write_ok: u8,
    /// A sum of two values narrower than 64 bits fits one bit more than the wider, a left shift by a constant
    /// `0..64` its operand's bits plus the shift; else (and without this) either fits 64.
    pub bound_add_shl: bool,
    /// Each variable's home field, where it lives in one: its bits are the field's whatever its definitions compute (a
    /// home's writes are stores, truncated to the width). None past the slice's end.
    pub pinned: &'a [Option<Field>],
}

/// The bits each variable's values fit in (`w`: every value lies in `[0, 2^w)`; 64 any): the least fixed point
/// over every definition of the block's code, arms and bodies included. A field's load fits its width (`field_bits`), a
/// memory read its access's, the attributes 8, a comparison, a test, a cache check or a crossing 1, a port's or a far
/// word's value and a port write's result as `rules` says (a read's `ok` 2), a mask the narrower operand, an or, an
/// exclusive or, a select or a copy the wider, a right shift by a constant `k` its operand's less `k & 63`, a zero
/// extension its width, a count of leading zeros or of ones 7, a bit reversal 16; anything else 64. Each variable
/// starts at 0 (a pinned one at its field's width, fixed); every bound is monotone and at most 64, so the iteration
/// stops where none grows. A definition is looked at again only when an operand's bits grew: a sum that goes round a
/// loop grows one bit at a time.
#[must_use]
pub fn value_bits(
    prologue: &[Inst],
    body: &[Inst],
    epilogue: &[Inst],
    nvars: u32,
    field_bits: &dyn Fn(Field) -> u8,
    rules: &WidthRules<'_>,
) -> Vec<u8> {
    let n = nvars as usize;
    let mut w = alloc::vec![0u8; n];
    for (v, h) in rules.pinned.iter().enumerate() {
        if let (Some(f), Some(b)) = (h, w.get_mut(v)) {
            *b = field_bits(*f);
        }
    }
    // whether variable `d` grows to `b` bits
    let grow = |w: &mut [u8], d: Var, b: u8| {
        !rules.pinned.get(d as usize).is_some_and(Option::is_some)
            && w.get_mut(d as usize).is_some_and(|c| {
                let grew = b > *c;
                *c = b.max(*c);
                grew
            })
    };
    // the code once: a definition bounded by its form alone is done with it, one bounded by its operands is looked at
    // again as they grow
    let mut open: Vec<(Var, &Inst)> = Vec::new();
    for x in prologue.iter().chain(body).chain(epilogue) {
        x.walk(&mut |y| {
            // a coprocessor's operation: its two results any value, its code 0 or 1 (three definitions, where
            // `result_bits` gives two)
            #[cfg(feature = "copr")]
            if let Inst::Copr { dst, dst2, ok, .. } = *y {
                for (d, b) in [(dst, 64), (dst2, 64), (ok, 2)] {
                    grow(&mut w, d, b);
                }
                return;
            }
            let defs = result_bits(y, &w, field_bits, rules);
            for (d, b) in defs.into_iter().flatten() {
                grow(&mut w, d, b);
            }
            if let ([Some((d, _)), None], true) = (defs, follows(y).iter().any(Option::is_some)) {
                open.push((d, y));
            }
        });
    }
    // the open definitions that read each variable, side by side: `v`'s are `readers[from[v]..from[v + 1]]`
    let mut from = alloc::vec![0u32; n + 1];
    let each_read = |f: &mut dyn FnMut(usize, u32)| {
        for (k, (_, y)) in open.iter().enumerate() {
            for v in follows(y).into_iter().flatten().filter(|v| *v < nvars) {
                f(v as usize, k as u32);
            }
        }
    };
    each_read(&mut |v, _| from[v + 1] += 1);
    for v in 0..n {
        from[v + 1] += from[v];
    }
    let (mut at, mut readers) = (from.clone(), alloc::vec![0u32; from[n] as usize]);
    each_read(&mut |v, k| {
        readers[at[v] as usize] = k;
        at[v] += 1;
    });
    // each open definition once more, then those whose operands grew since
    let mut due: Vec<u32> = (0..open.len() as u32).collect();
    let mut waits = alloc::vec![true; open.len()];
    while !due.is_empty() {
        for k in core::mem::take(&mut due) {
            waits[k as usize] = false;
            let (d, y) = open[k as usize];
            let Some((_, b)) = result_bits(y, &w, field_bits, rules)[0] else {
                continue;
            };
            if grow(&mut w, d, b) {
                let d = d as usize;
                for &r in &readers[from[d] as usize..from[d + 1] as usize] {
                    if !core::mem::replace(&mut waits[r as usize], true) {
                        due.push(r);
                    }
                }
            }
        }
    }
    w
}

/// The variables whose bits bound the one instruction `x` defines ([`result_bits`]); none where its form alone does.
fn follows(x: &Inst) -> [Option<Var>; 2] {
    let var = |v: Val| match v {
        Val::V(x) => Some(x),
        Val::C(_) => None,
    };
    match *x {
        Inst::Set(_, a) | Inst::Un(_, Un::Zext(_), a) | Inst::Bin(_, Bin::Shl | Bin::ShrU, a, _) => [var(a), None],
        Inst::Select(_, _, a, b) | Inst::Bin(_, Bin::And | Bin::Or | Bin::Xor | Bin::Add, a, b) => [var(a), var(b)],
        _ => [None, None],
    }
}

/// The bits each variable instruction `x` defines itself fits in ([`value_bits`]'s rules), given each variable's `w`.
fn result_bits(x: &Inst, w: &[u8], field_bits: &dyn Fn(Field) -> u8, rules: &WidthRules<'_>) -> [Option<(Var, u8)>; 2] {
    let one = |d: Var, b: u8| [Some((d, b)), None];
    let of = |v: Val| width_of(v, w);
    match *x {
        Inst::Set(d, a) => one(d, of(a)),
        Inst::Load(d, f) => one(d, field_bits(f)),
        Inst::Read(d, _, acc) => one(d, acc.w.bits()),
        Inst::Attr(d, _) => one(d, 8),
        Inst::Fetched { dst, .. } | Inst::Mirrored { dst, .. } | Inst::Cross { dst, .. } => one(dst, 1),
        Inst::Fill { dst, .. } | Inst::Waits { dst } | Inst::Ask { dst, .. } => one(dst, 64),
        Inst::PortRead { dst, ok, .. } | Inst::FarRead { dst, ok, .. } => {
            [Some((dst, rules.port_value)), Some((ok, 2))]
        }
        Inst::FarRead2 { dst, ok, .. } => [Some((dst, rules.port_value.saturating_mul(2).min(64))), Some((ok, 2))],
        Inst::PortWrite { ok, .. } | Inst::FarWrite { ok, .. } => one(ok, rules.port_write_ok),
        Inst::Select(d, _, a, b) => one(d, of(a).max(of(b))),
        Inst::Un(d, op, a) => one(
            d,
            match op {
                Un::Zext(n) => n.min(of(a)),
                Un::Eqz => 1,
                Un::Rev16 => 16,
                Un::Clz | Un::Popcnt => 7,
                Un::Sext(_) => 64,
            },
        ),
        Inst::Bin(d, op, a, b) => {
            let (x, y) = (of(a), of(b));
            let r = match op {
                Bin::Eq
                | Bin::Ne
                | Bin::LtS
                | Bin::LtU
                | Bin::LeS
                | Bin::LeU
                | Bin::GtS
                | Bin::GtU
                | Bin::GeS
                | Bin::GeU => 1,
                Bin::And => x.min(y),
                Bin::Or | Bin::Xor => x.max(y),
                Bin::Add if rules.bound_add_shl && x < 64 && y < 64 => x.max(y) + 1,
                // any 64-bit value shifted right by k fits 64 - k bits
                Bin::ShrU => match b {
                    Val::C(k) => x.saturating_sub((k & 63) as u8),
                    Val::V(_) => x,
                },
                Bin::Shl if rules.bound_add_shl => match b {
                    Val::C(k) if (0..64).contains(&k) && x < 64 => (x + k as u8).min(64),
                    _ => 64,
                },
                _ => 64,
            };
            one(d, r)
        }
        Inst::Store(..)
        | Inst::Write(..)
        | Inst::If(..)
        | Inst::Loop(_)
        | Inst::Continue(_)
        | Inst::Break(_)
        | Inst::Exit(_) => [None, None],
        // its three, in `value_bits`
        #[cfg(feature = "copr")]
        Inst::Copr { .. } => [None, None],
    }
}

/// `x` (its arms and body too) with an extension of a value that already fits it, and a mask that keeps every bit
/// the value can have, made copies: whether anything changed.
fn simplify(x: &mut Inst, widths: &[u8]) -> bool {
    let fits = |v: &Val, n: u8| width_of(*v, widths) <= n;
    let keeps_all = |v: &Val, m: i64| {
        let w = width_of(*v, widths);
        m >= 0 && w < 64 && ((1u64 << w) - 1) & !(m as u64) == 0
    };
    let mut changed = false;
    let y = match x {
        Inst::Un(d, Un::Zext(n), a) if fits(a, *n) => Some(Inst::Set(*d, *a)),
        Inst::Bin(d, Bin::And, a, Val::C(m)) if keeps_all(a, *m) => Some(Inst::Set(*d, *a)),
        Inst::Bin(d, Bin::And, Val::C(m), a) if keeps_all(a, *m) => Some(Inst::Set(*d, *a)),
        Inst::If(_, a, b) => {
            for y in a.iter_mut().chain(b.iter_mut()) {
                changed |= simplify(y, widths);
            }
            None
        }
        Inst::Loop(b) => {
            for y in b.iter_mut() {
                changed |= simplify(y, widths);
            }
            None
        }
        _ => None,
    };
    if let Some(y) = y {
        *x = y;
        changed = true;
    }
    changed
}

/// Two additions of constants in a row — `x = a + c1` read only by the next, `d = x + c2` — made one, `d = a + (c1 +
/// c2)` (`x` then dead): in every list of `xs`, arms and bodies included. Whether any were.
fn merge_adds(xs: &mut [Inst], info: &[Info]) -> bool {
    let mut changed = false;
    for i in 0..xs.len() {
        if let [
            ..,
            Inst::Bin(x, Bin::Add, a, Val::C(c1)),
            Inst::Bin(_, Bin::Add, v, Val::C(c2)),
        ] = &mut xs[..=i]
            && *v == Val::V(*x)
            && info.get(*x as usize).is_some_and(|n| n.uses == 1)
        {
            *v = *a;
            *c2 = c2.wrapping_add(*c1);
            changed = true;
        }
        match &mut xs[i] {
            Inst::If(_, a, b) => {
                changed |= merge_adds(a, info);
                changed |= merge_adds(b, info);
            }
            Inst::Loop(b) => changed |= merge_adds(b, info),
            _ => {}
        }
    }
    changed
}

/// Every variable's [`Info`].
fn scan(prologue: &[Inst], body: &[Inst], epilogue: &[Inst], nvars: usize) -> Vec<Info> {
    let mut info = alloc::vec![Info::default(); nvars];
    for x in prologue {
        each(x, &mut |v, def| {
            if let Some(i) = info.get_mut(v as usize) {
                if def {
                    i.defs += 1;
                    i.in_prologue = i.defs == 1;
                } else {
                    i.uses += 1;
                }
            }
        });
    }
    for (j, x) in body.iter().enumerate() {
        let top = !matches!(x, Inst::If(..) | Inst::Loop(_));
        each(x, &mut |v, def| {
            if let Some(i) = info.get_mut(v as usize) {
                if def {
                    i.defs += 1;
                    i.in_prologue = false;
                    i.def_at = (i.defs == 1 && top).then_some(j);
                } else {
                    i.uses += 1;
                    i.last_use = i.last_use.max(j);
                }
            }
        });
    }
    for x in epilogue {
        each(x, &mut |v, def| {
            if let Some(i) = info.get_mut(v as usize) {
                if def {
                    i.defs += 1;
                    i.in_prologue = false;
                    i.def_at = None;
                } else {
                    i.uses += 1;
                    i.last_use = body.len();
                }
            }
        });
    }
    info
}

/// Calls `f(v, false)` for every variable `x` reads and `f(v, true)` for every one it defines, its arms' and body's
/// included (each instruction's reads before its definitions).
fn each(x: &Inst, f: &mut impl FnMut(Var, bool)) {
    x.walk(&mut |y| {
        y.for_each_use(|v| f(v, false));
        y.for_each_def(|v| f(v, true));
    });
}

/// `x` with every read of a variable `subst` names replaced, and what then folds folded: whether anything changed.
fn rewrite(x: &mut Inst, subst: &[Option<Val>]) -> bool {
    let mut changed = false;
    x.for_each_use_mut(|a| {
        if let Val::V(v) = *a
            && let Some(Some(b)) = subst.get(v as usize)
        {
            *a = *b;
            changed = true;
        }
    });
    match x {
        Inst::If(_, a, b) => {
            for y in a.iter_mut().chain(b.iter_mut()) {
                changed |= rewrite(y, subst);
            }
        }
        Inst::Loop(b) => {
            for y in b.iter_mut() {
                changed |= rewrite(y, subst);
            }
        }
        _ => {}
    }
    // a constant's fold
    let folded = match *x {
        Inst::Bin(d, op, Val::C(a), Val::C(b)) => Some(Inst::Set(d, Val::C(fold_bin(op, a, b)))),
        Inst::Un(d, op, Val::C(a)) => Some(Inst::Set(d, Val::C(fold_un(op, a)))),
        Inst::Select(d, Val::C(c), a, b) => Some(Inst::Set(d, if c != 0 { a } else { b })),
        _ => None,
    };
    if let Some(y) = folded {
        *x = y;
        changed = true;
    }
    changed
}

/// Whether `x` is a pure definition `dead` says nothing reads (to be dropped: [`Inst::pure_def`] — a read that may
/// leave at its miss stays), or a copy of a variable to itself; a structure's arms and body cleaned.
fn strip(x: &mut Inst, dead: &dyn Fn(Var) -> bool) -> bool {
    match x {
        // a field written back as it was
        Inst::Set(d, Val::V(s)) if d == s => true,
        Inst::If(_, a, b) => {
            a.retain_mut(|y| !strip(y, dead));
            b.retain_mut(|y| !strip(y, dead));
            false
        }
        Inst::Loop(b) => {
            b.retain_mut(|y| !strip(y, dead));
            false
        }
        other => other.pure_def().is_some_and(dead),
    }
}

/// Drops the dead pure definitions of `xs` (arms and bodies included): whether any went.
fn drop_dead(xs: &mut Vec<Inst>, dead: &dyn Fn(Var) -> bool) -> bool {
    let n = xs.len();
    xs.retain_mut(|y| !strip(y, dead));
    xs.len() != n
}

#[cfg(test)]
mod tests {
    use super::{WidthRules, clean, value_bits};
    use crate::field::Field;
    use crate::ir::{Bin, Inst, Un, Val};
    use alloc::vec;

    /// The widths under the clean-up's rules and the browser executor's: a sum and a left shift bounded only where
    /// asked, a port's value and a port write's result as the caller says, a pinned variable its field's whatever it is
    /// set to, a right shift by a constant counted as the IR shifts (the count's low 6 bits), and a sum growing round a
    /// loop followed to its fixed point (one bit a pass: past any fixed number of passes).
    #[test]
    fn the_widths_follow_their_callers_rules() {
        let (narrow, wide) = (Field::new(0), Field::new(1));
        let field_bits = |f: Field| if f == narrow { 16 } else { 64 };
        let pro = vec![Inst::Load(0, narrow), Inst::Load(9, wide), Inst::Set(8, Val::C(0))];
        let body = vec![
            Inst::Bin(1, Bin::Add, Val::V(0), Val::C(1)),
            Inst::Bin(2, Bin::Shl, Val::V(0), Val::C(4)),
            Inst::PortRead {
                dst: 3,
                ok: 4,
                port: Val::C(0x40),
                at: 0,
            },
            Inst::PortWrite {
                ok: 5,
                port: Val::C(0x40),
                value: Val::V(0),
                at: 0,
            },
            Inst::Bin(6, Bin::ShrU, Val::V(9), Val::C(68)),
            Inst::Bin(7, Bin::Mul, Val::V(0), Val::V(0)),
            Inst::Loop(vec![
                Inst::Bin(8, Bin::Add, Val::V(8), Val::C(1)),
                Inst::Bin(10, Bin::LtU, Val::V(8), Val::C(100)),
                Inst::If(Val::V(10), vec![Inst::Continue(0)], vec![Inst::Break(0)]),
            ]),
            Inst::Exit(1),
        ];
        let epi = vec![Inst::Store(narrow, Val::V(7))];
        let clean_up = WidthRules {
            port_value: 16,
            port_write_ok: 2,
            bound_add_shl: true,
            pinned: &[],
        };
        let mut pinned = vec![None; 11];
        pinned[7] = Some(narrow);
        let lowering = WidthRules {
            port_value: 62,
            port_write_ok: 64,
            bound_add_shl: false,
            pinned: &pinned,
        };
        let a = value_bits(&pro, &body, &epi, 11, &field_bits, &clean_up);
        let b = value_bits(&pro, &body, &epi, 11, &field_bits, &lowering);
        assert_eq!(a, vec![16, 17, 20, 16, 2, 2, 60, 64, 64, 64, 1]);
        assert_eq!(b, vec![16, 64, 64, 62, 2, 64, 60, 16, 64, 64, 1]);
    }

    /// [`value_bits`] by its definition: every instruction again and again until no variable grows.
    fn widths_by_passes(
        code: &[Inst],
        nvars: u32,
        field_bits: &dyn Fn(Field) -> u8,
        rules: &WidthRules<'_>,
    ) -> vec::Vec<u8> {
        let mut w = vec![0u8; nvars as usize];
        for (v, h) in rules.pinned.iter().enumerate() {
            if let Some(f) = h {
                w[v] = field_bits(*f);
            }
        }
        loop {
            let was = w.clone();
            for x in code {
                x.walk(&mut |y| {
                    for (d, b) in super::result_bits(y, &w, field_bits, rules).into_iter().flatten() {
                        if !rules.pinned.get(d as usize).is_some_and(Option::is_some) {
                            w[d as usize] = w[d as usize].max(b);
                        }
                    }
                });
            }
            if w == was {
                return w;
            }
        }
    }

    /// The widths of 4,000 made-up codes, their variables defined several times, read before they are defined and
    /// carried round loops within loops, under both callers' rules: those of the definition's passes.
    #[test]
    fn the_widths_are_the_least_that_hold() {
        let mut s = 0x9E37_79B9_7F4A_7C15u64;
        let mut pick = |n: u64| {
            s ^= s << 13;
            s ^= s >> 7;
            s ^= s << 17;
            s % n
        };
        fn code(pick: &mut dyn FnMut(u64) -> u64, deep: u32, n: u32) -> vec::Vec<Inst> {
            let mut out = vec![];
            for _ in 0..1 + pick(9) {
                let d = pick(u64::from(n)) as u32;
                let val = |pick: &mut dyn FnMut(u64) -> u64| match pick(4) {
                    0 => Val::C([0, 1, 5, 0xFF, 0xFFFF, -1, 1 << 40][pick(7) as usize]),
                    _ => Val::V(pick(u64::from(n)) as u32),
                };
                let (a, b) = (val(pick), val(pick));
                let ops = [
                    Bin::Add,
                    Bin::Add,
                    Bin::Sub,
                    Bin::Mul,
                    Bin::And,
                    Bin::Or,
                    Bin::Xor,
                    Bin::Shl,
                    Bin::ShrU,
                    Bin::ShrS,
                    Bin::LtU,
                ];
                out.push(match pick(12) {
                    0 => Inst::Set(d, a),
                    1 => Inst::Load(d, Field::new(pick(3) as u8)),
                    2 => Inst::Select(d, a, b, val(pick)),
                    3 => Inst::Un(d, [Un::Zext(8), Un::Sext(8), Un::Eqz, Un::Clz][pick(4) as usize], a),
                    4 => Inst::PortRead {
                        dst: d,
                        ok: pick(u64::from(n)) as u32,
                        port: a,
                        at: 0,
                    },
                    5 if deep < 3 => Inst::Loop(code(pick, deep + 1, n)),
                    6 if deep < 3 => Inst::If(a, code(pick, deep + 1, n), code(pick, deep + 1, n)),
                    _ => Inst::Bin(d, ops[pick(11) as usize], a, b),
                });
            }
            out
        }
        let field_bits = |f: Field| [16, 40, 64][f.index()];
        let mut wide = 0;
        for k in 0..4_000 {
            let n = 2 + pick(14) as u32;
            let parts = [code(&mut pick, 0, n), code(&mut pick, 0, n), code(&mut pick, 0, n)];
            let mut pinned = vec![None; n as usize];
            if pick(2) == 0 {
                pinned[pick(u64::from(n)) as usize] = Some(Field::new(pick(3) as u8));
            }
            for (bound_add_shl, port_value, pinned) in [(true, 16, &[][..]), (false, 62, &pinned[..])] {
                let rules = WidthRules {
                    port_value,
                    port_write_ok: 2,
                    bound_add_shl,
                    pinned,
                };
                let all = parts.concat();
                let want = widths_by_passes(&all, n, &field_bits, &rules);
                assert_eq!(
                    value_bits(&parts[0], &parts[1], &parts[2], n, &field_bits, &rules),
                    want,
                    "code {k}: {all:?}"
                );
                wide += want.iter().filter(|b| (17..64).contains(*b)).count();
            }
        }
        assert!(wide > 1_000, "{wide} widths between a word's and the widest");
    }

    /// A copy of a constant and a copy of a once-defined value replaced, the fold made, the dead copies dropped, the
    /// positions mapped.
    #[test]
    fn copies_and_constants_go() {
        let mut pro = vec![Inst::Set(0, Val::C(0))];
        let mut body = vec![
            Inst::Set(1, Val::C(5)),                      // 0: a constant copy
            Inst::Bin(2, Bin::Add, Val::V(1), Val::C(2)), // 1: folds to 7
            Inst::Set(3, Val::V(2)),                      // 2: a copy
            Inst::Bin(0, Bin::Add, Val::V(0), Val::V(3)), // 3: reads the copy
            Inst::Exit(1),                                // 4
        ];
        let mut epi = vec![Inst::Store(Field::new(4), Val::V(0))];
        let map = clean(
            &mut pro,
            &mut body,
            &mut epi,
            4,
            &[],
            super::Tidy {
                widths: true,
                ..super::Tidy::default()
            },
            &[],
        );
        assert_eq!(body, vec![Inst::Bin(0, Bin::Add, Val::V(0), Val::C(7)), Inst::Exit(1)]);
        assert_eq!(map, vec![0, 0, 0, 0, 1, 2]);
    }

    /// A copy whose source a resume point separates from its last use stays.
    #[test]
    fn a_resume_point_keeps_a_copy() {
        let mut pro = vec![Inst::Set(0, Val::C(0))];
        let mut body = vec![
            Inst::Bin(1, Bin::Add, Val::V(0), Val::C(1)), // 0
            Inst::Set(2, Val::V(1)),                      // 1: a copy of a body value
            Inst::Store(Field::new(5), Val::V(2)),        // 2 (a resume point here)
            Inst::Exit(1),                                // 3
        ];
        let mut epi = vec![Inst::Store(Field::new(4), Val::V(0))];
        let _ = clean(
            &mut pro,
            &mut body,
            &mut epi,
            3,
            &[2],
            super::Tidy {
                widths: true,
                ..super::Tidy::default()
            },
            &[],
        );
        assert!(body.contains(&Inst::Set(2, Val::V(1))), "{body:?}");
    }
}
