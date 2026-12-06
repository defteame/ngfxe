// SPDX-License-Identifier: MPL-2.0

//! **Dead definitions by liveness** (the clean-up's `dse_too`): a definition that no path reads before the variable is
//! defined again or the block leaves without it is dropped, such as a field written twice with no exit between (a
//! counter's countdown, `INTM_WINDOW`'s) and the work feeding it. [`crate::opt`] drops a definition nothing reads
//! anywhere; this drops one overwritten first on every path, through the IR's structured control: an `If`'s arms, a
//! loop to its fixed point (its head reached from its end and every `Continue`, its exit from every `Break`), and an
//! exit reading every variable the epilogue stores.
//!
//! **Exact by construction** \[D\]: only a pure definition goes (no memory, no port, no exit), and only where no path
//! from it reads its variable before redefining it. A resume point is an entry where nothing the code before it defined
//! is read (the builder's crossing rule), so a definition dead on every path through it is dead on the paths that begin
//! there too.

use alloc::vec::Vec;

use crate::ir::{Inst, Val, Var};

/// A set of variables.
#[derive(Clone, PartialEq, Eq)]
struct Set(Vec<u64>);

impl Set {
    fn new(n: usize) -> Set {
        Set(alloc::vec![0; n.div_ceil(64)])
    }
    fn has(&self, v: Var) -> bool {
        self.0.get(v as usize / 64).is_some_and(|w| w >> (v % 64) & 1 != 0)
    }
    fn add(&mut self, v: Var) {
        if let Some(w) = self.0.get_mut(v as usize / 64) {
            *w |= 1 << (v % 64);
        }
    }
    fn del(&mut self, v: Var) {
        if let Some(w) = self.0.get_mut(v as usize / 64) {
            *w &= !(1 << (v % 64));
        }
    }
    fn or(&mut self, o: &Set) {
        for (a, b) in self.0.iter_mut().zip(&o.0) {
            *a |= *b;
        }
    }
    fn val(&mut self, v: &Val) {
        if let Val::V(x) = v {
            self.add(*x);
        }
    }
}

/// The walk's context: what an exit reads, each open loop's head's and after's live sets.
struct Cx {
    exit: Set,
    loops: Vec<(Set, Set)>,
}

/// Whether `x` may leave the block (a memory access's miss, [`crate::ir::Acc::miss`]): what an exit reads is live
/// before it.
const fn may_leave(x: &Inst) -> bool {
    matches!(x, Inst::Read(_, _, acc) | Inst::Write(_, _, acc) if acc.miss != 0)
}

/// `live` before `x` (not a structure: an `If`'s condition and its arms are [`back`]'s), from `live` after it: its
/// definitions out, then its uses in.
fn step(x: &Inst, live: &mut Set) {
    if matches!(x, Inst::If(..)) {
        return;
    }
    x.for_each_def(|d| live.del(d));
    x.for_each_use(|v| live.add(v));
}

/// The live set before `xs` from `out` after it (`drop`: its dead pure definitions dropped as met, nested lists in
/// place; the list's own returned in `keep` when given, else dropped too). Whether anything was dropped.
fn back(xs: &mut Vec<Inst>, out: Set, cx: &mut Cx, drop: bool, keep: Option<&mut Vec<bool>>) -> (Set, bool) {
    let mut live = out;
    let mut changed = false;
    let mut flags = alloc::vec![true; xs.len()];
    for (i, x) in xs.iter_mut().enumerate().rev() {
        match x {
            Inst::Exit(_) => live = cx.exit.clone(),
            Inst::Continue(d) => {
                let k = cx.loops.len().saturating_sub(1 + *d as usize);
                live = cx.loops.get(k).map_or_else(|| cx.exit.clone(), |l| l.0.clone());
            }
            Inst::Break(d) => {
                let k = cx.loops.len().saturating_sub(1 + *d as usize);
                live = cx.loops.get(k).map_or_else(|| cx.exit.clone(), |l| l.1.clone());
            }
            Inst::If(c, t, e) => {
                let (lt, ct) = back(t, live.clone(), cx, drop, None);
                let (le, ce) = back(e, live, cx, drop, None);
                changed |= ct | ce;
                live = lt;
                live.or(&le);
                live.val(c);
            }
            Inst::Loop(b) => {
                // the head's live set to its fixed point: reached from the body's end and every Continue
                let after = live;
                let mut head = Set::new(after.0.len() * 64);
                for _ in 0..64 {
                    cx.loops.push((head.clone(), after.clone()));
                    let (lb, _) = back(b, head.clone(), cx, false, None);
                    cx.loops.pop();
                    let mut next = head.clone();
                    next.or(&lb);
                    if next == head {
                        break;
                    }
                    head = next;
                }
                if drop {
                    cx.loops.push((head.clone(), after));
                    let (_, cb) = back(b, head.clone(), cx, true, None);
                    cx.loops.pop();
                    changed |= cb;
                }
                live = head;
            }
            other => match other.pure_def() {
                Some(d) if !live.has(d) => {
                    // dead: its uses not added
                    if drop {
                        flags[i] = false;
                        changed = true;
                    }
                }
                _ => {
                    step(other, &mut live);
                    if may_leave(other) {
                        live.or(&cx.exit);
                    }
                }
            },
        }
    }
    if drop {
        match keep {
            Some(k) => *k = flags,
            None => {
                let mut it = flags.iter();
                xs.retain(|_| *it.next().unwrap_or(&true));
            }
        }
    }
    (live, changed)
}

/// The body's dead definitions: nested ones dropped in place, the top level's marked in the returned
/// flags (`false`: drop) for the caller to drop with their positions; whether any is dead.
pub(crate) fn sweep(body: &mut Vec<Inst>, epilogue: &[Inst], nvars: usize) -> (Vec<bool>, bool) {
    let mut exit = Set::new(nvars);
    for x in epilogue {
        // the epilogue reads what it stores, and what its own work reads
        let mut l = Set::new(nvars);
        step(x, &mut l);
        exit.or(&l);
    }
    let mut cx = Cx {
        exit: exit.clone(),
        loops: Vec::new(),
    };
    let mut keep = Vec::new();
    // falling off the body's end runs the epilogue (an exit)
    let (_, changed) = back(body, exit, &mut cx, true, Some(&mut keep));
    (keep, changed)
}

#[cfg(test)]
mod tests {
    use super::sweep;
    use crate::field::Field;
    use crate::ir::{Bin, Inst, Val};
    use alloc::vec;

    /// A field written twice with no exit between: the first write goes; written again after an exit: both stay.
    #[test]
    fn a_write_overwritten_before_any_exit_goes() {
        let mut body = vec![
            Inst::Set(0, Val::C(6)), // dead: overwritten before any exit
            Inst::Set(0, Val::C(5)), // read by the exit below
            Inst::If(Val::V(1), vec![Inst::Exit(1)], vec![]),
            Inst::Bin(2, Bin::Add, Val::V(3), Val::C(1)), // dead: only feeds a dead write
            Inst::Set(0, Val::V(2)),                      // dead
            Inst::Set(0, Val::C(4)),
            Inst::Exit(2),
        ];
        let epi = vec![Inst::Store(Field::new(57), Val::V(0))];
        let (keep, changed) = sweep(&mut body, &epi, 4);
        assert!(changed);
        assert_eq!(keep, vec![false, true, true, false, false, true, true]);
    }

    /// A loop carries its writes to its next iteration: a write read at the loop's head stays.
    #[test]
    fn a_loop_carries_what_its_head_reads() {
        let mut body = vec![
            Inst::Set(0, Val::C(0)),
            Inst::Loop(vec![
                Inst::Bin(1, Bin::Add, Val::V(0), Val::C(1)), // reads the last iteration's write
                Inst::Set(0, Val::V(1)),
                Inst::If(Val::V(2), vec![Inst::Break(0)], vec![]),
            ]),
            Inst::Exit(1),
        ];
        let epi = vec![Inst::Store(Field::new(4), Val::V(0))];
        let before = body.clone();
        let (keep, _) = sweep(&mut body, &epi, 3);
        assert_eq!(keep, vec![true, true, true]);
        assert_eq!(body, before);
    }
}
