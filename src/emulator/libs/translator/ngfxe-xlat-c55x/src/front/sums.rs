// SPDX-License-Identifier: MPL-2.0

//! **A repeat's products summed ahead** ([`ahead`]): a single repeat over a multiply-and-add (`RPT` over `MACM`, the
//! dual `MAC`s, a square's: [`rows::sum_of`]) is one sum of products, so its iterations but the last run as a loop that
//! does nothing else: two words, a product, the pointers. What each iteration asks anew in [`super::loops`]' form is
//! settled once, for all of them:
//!
//! - **the budget**: it holds as far as the last iteration's own check;
//! - **the addresses**: a pointer moves by one step an iteration, so its words lie between its first and its last, or
//!   in its buffer: every granule there is read for its attributes before the loop;
//! - **a circular pointer's rules**: its index inside the buffer and a step of at most the buffer's size stay so.
//!
//! **An overflow is found after the loop**: an accumulator runs with its range's lower bound taken off, so an
//! intermediate sum past either bound leaves a bit above the range, and those bits are collected; `8000h × 8000h` under
//! SMUL likewise. Nothing is written before that test.
//!
//! Where anything fails, nothing has happened (a read of the internal RAM leaves no trace but the count, which is not
//! made), and the repeat runs as it always did. Else the pointers, the accumulators, T3, RPTC and the counters stand
//! as after those iterations, and the last one runs in the usual form, which ends the repeat or leaves the block
//! before it.

use super::ea::{Ring, Step, Walk};
use super::*;
use ngfxe_xlat::ir::{Inst, Var};

/// The fewest iterations worth summing ahead: the checks before the loop cost about what two iterations do.
const LEAST: i64 = 4;

/// The most words a pointer's range may span for each iteration: its granules are read one by one.
const SPAN: i64 = 64;

/// A repeated multiply-and-add ([`rows::sum_of`]).
pub(super) struct Sum {
    /// Its operands' pointers, no two the same, and whether the word there is read (`AMAR Xmem` only moves its own).
    pub(super) walks: Vec<(Walk, bool)>,
    /// What each iteration adds.
    pub(super) products: Vec<Product>,
    /// Whether T3 takes the first operand's word.
    pub(super) t3: bool,
    /// The modes its results are made under.
    pub(super) modes: dp::Dm,
}

impl Sum {
    /// The sum of `products` over `walks`, T3 left alone.
    ///
    /// # Errors
    /// One pointer walked twice.
    pub(super) fn of(walks: Vec<(Walk, bool)>, products: Vec<Product>, modes: dp::Dm) -> Translated<Sum> {
        for (i, (w, _)) in walks.iter().enumerate() {
            if walks.iter().take(i).any(|(v, _)| v.field == w.field) {
                return Err(no("two operands of a sum through one pointer"));
            }
        }
        Ok(Sum {
            walks,
            products,
            t3: false,
            modes,
        })
    }
}

/// One product of an iteration, added to an accumulator or taken from it.
pub(super) struct Product {
    /// The accumulator, both a source and the destination.
    pub(super) acc: u8,
    /// Taken from it.
    pub(super) minus: bool,
    /// The factors: the operand each reads (an index of [`Sum::walks`]) and whether it is unsigned.
    pub(super) of: [(usize, bool); 2],
}

/// A pointer over the iterations summed ahead, as addresses.
struct Way {
    /// Its first address.
    first: Val,
    /// The step (in a buffer, the one forward that ends where the pointer's own does), and the buffer's end and size.
    step: Val,
    end: Option<(Val, i64)>,
    /// The lowest and the highest address it may stand on.
    lo: Val,
    hi: Val,
    /// The pointer's value from the address after the last step; none where it does not move.
    after: After,
}

/// A pointer's value after its last step.
enum After {
    Still,
    /// Known before the loop.
    At(Val),
    /// In a buffer: the address less the buffer's start, under the pointer's bits above the index.
    Ring {
        start: Val,
        high: Val,
    },
}

/// The iterations but the last of the repeat over `bd`, summed where nothing stands against it, before the loop that
/// runs whatever is left. The caller has forgotten what the bundle writes and RPTC.
///
/// # Errors
/// A bundle that is no sum of products, or operands the block does not know to walk: nothing to be made here (the
/// caller rolls back and goes on).
pub(super) fn ahead<B: C55xBus>(t: &mut Tx, bd: &Bundle<B>) -> Translated<()> {
    if bd.b().is_some() || bd.soft_dual().is_some() || bd.xcc || bd.holds_copr() || t.xcc_next.is_some() {
        return Err(no("no single multiply-and-add"));
    }
    let sum = rows::sum_of(t, &bd.a)?;
    let window = t.b.ld(Field::INTM_WINDOW);
    if matches!(window, Val::C(w) if w != 0) {
        return Err(no("a sum while an interrupt mask's change is on its way"));
    }
    let accs: Vec<Val> = sum.products.iter().map(|p| rows::ac(t, p.acc)).collect();
    let count = t.b.ld(Field::RPTC);
    let mark = budget_mark(t);
    let (unit, cycles) = (t.opts.unit, cycles_of(&t.opts.cost, CostClass::Plain));
    let slow = t.opts.slow_pages;
    // the counters' straight-line part first: an arm that goes on may not take it over
    t.b.materialize();
    let worth = t.b.geu(count, Val::C(LEAST));
    t.b.if_(
        worth,
        |b| {
            let n = b.copy(count);
            let time = match unit {
                Unit::Bundles => n,
                Unit::Cycles => b.mul(n, Val::C(cycles)),
            };
            let mut ok = budget_holds(b, unit, mark, time);
            if window != Val::C(0) {
                let quiet = b.eqz(window);
                ok = b.and(ok, quiet);
            }
            let ways: Vec<Way> = sum
                .walks
                .iter()
                .map(|(w, _)| {
                    let (way, fits) = way(b, w, n, slow);
                    ok = b.and(ok, fits);
                    way
                })
                .collect();
            b.if_(
                ok,
                |b| {
                    let plain = if slow { plain(b, &ways) } else { Val::C(1) };
                    b.if_(plain, |b| summed(b, &sum, &ways, &accs, n, cycles), |_| {});
                },
                |_| {},
            );
        },
        |_| {},
    );
    Ok(())
}

/// Pointer `w`'s way over `n` iterations, and whether its rules hold over all of them (0/1). With `slow` the words'
/// attributes are still to be asked ([`plain`]); without, the range is held past the MMRs here.
fn way(b: &mut Builder, w: &Walk, n: Val, slow: bool) -> (Way, Val) {
    let step = match w.step {
        Step::By(k) => Val::C(k),
        Step::Up(v) => b.sext(v, 16),
        Step::Down(v) => {
            let d = b.sext(v, 16);
            b.sub(Val::C(0), d)
        }
    };
    let (at, high) = match w.ring {
        Some(r) => (b.and(w.at, Val::C(r.mask)), b.and(w.at, Val::C(!r.mask & 0xFFFF))),
        None => (w.at, Val::C(0)),
    };
    let base = b.add(w.start, high);
    let steps = b.sub(n, Val::C(1));
    let far = b.mul(steps, step);
    let last = b.add(at, far);
    let back = b.lts(step, Val::C(0));
    let (lo, hi) = (b.select(back, last, at), b.select(back, at, last));
    let (lo, hi, ok, forward) = match w.ring {
        // a step round the buffer: its words are the buffer's
        Some(Ring { size, .. }) => {
            let inside = b.ltu(last, Val::C(size));
            let (lo, hi) = (b.select(inside, lo, Val::C(0)), b.select(inside, hi, Val::C(size - 1)));
            let index = b.ltu(at, Val::C(size));
            let (up, down) = (b.les(step, Val::C(size)), b.ge_s(step, Val::C(-size)));
            let short = b.and(up, down);
            let round = b.add(step, Val::C(size));
            (lo, hi, b.and(index, short), b.select(back, round, step))
        }
        None => (lo, hi, b.ltu(last, Val::C(1 << 16)), step),
    };
    let span = b.sub(hi, lo);
    let most = b.mul(n, Val::C(SPAN));
    let near = b.les(span, most);
    let mut ok = b.and(ok, near);
    let (lo, hi) = (b.add(base, lo), b.add(base, hi));
    if base != Val::C(0) {
        let fits = b.bin(Bin::LeU, hi, Val::C(0xFFFF));
        ok = b.and(ok, fits);
    }
    if !slow {
        let past = b.geu(lo, Val::C(i64::from(MMR_END)));
        ok = b.and(ok, past);
    }
    let start = b.add(base, Val::C(w.page));
    let after = match w.ring {
        _ if step == Val::C(0) => After::Still,
        Some(_) => After::Ring { start, high },
        None => {
            let moved = b.add(last, step);
            After::At(b.zext(moved, 16))
        }
    };
    let way = Way {
        first: b.add(start, at),
        step: forward,
        end: w.ring.map(|r| (b.add(start, Val::C(r.size)), r.size)),
        lo: b.add(lo, Val::C(w.page)),
        hi: b.add(hi, Val::C(w.page)),
        after,
    };
    (way, ok)
}

/// A variable the loops here count or collect in, holding `v`.
fn holding(b: &mut Builder, v: Val) -> Var {
    let x = b.var();
    b.emit(Inst::Set(x, v));
    x
}

/// Leaves the loop where `c`.
fn leave(b: &mut Builder, c: Val) {
    b.if_(c, |b| b.emit(Inst::Break(0)), |_| {});
}

/// Whether every word of `ways` is the internal RAM's plain memory (0/1): the attributes of its granules, one by one.
fn plain(b: &mut Builder, ways: &[Way]) -> Val {
    let seen = holding(b, Val::C(0));
    for w in ways {
        let (lo, hi) = (b.shru(w.lo, 5), b.shru(w.hi, 5));
        let g = holding(b, lo);
        b.loop_begin(Vec::new());
        let at = b.attr(Val::V(g));
        b.emit(Inst::Bin(seen, Bin::Or, Val::V(seen), at));
        let done = b.geu(Val::V(g), hi);
        leave(b, done);
        b.emit(Inst::Bin(g, Bin::Add, Val::V(g), Val::C(1)));
        b.loop_end();
    }
    let bad = b.and(Val::V(seen), Val::C(i64::from(SLOW | MMR)));
    b.eqz(bad)
}

/// The sum over `n` iterations, and where no overflow came, everything as they leave it.
fn summed(b: &mut Builder, sum: &Sum, ways: &[Way], accs: &[Val], n: Val, cycles: i64) {
    let m = sum.modes;
    let bits: i64 = if m.m40 { 40 } else { 32 };
    let bound = Val::C(1 << (bits - 1));
    let totals: Vec<Var> = accs
        .iter()
        .map(|&a| {
            let v = b.sext(a, 40);
            let v = b.add(v, bound);
            holding(b, v)
        })
        .collect();
    let places: Vec<Var> = ways.iter().map(|w| holding(b, w.first)).collect();
    // the last iteration takes T3 anew, but may leave the block before it does
    let t3 = sum.t3.then(|| holding(b, Val::C(0)));
    let left = holding(b, n);
    let past = holding(b, Val::C(0));
    // `dp::mpy`'s one product SMUL saturates: 8000h × 8000h, both signed
    let smul = m.smul && m.frct && m.satd;
    let corner = |p: &Product| smul && !p.of[0].1 && !p.of[1].1;
    let corners = sum.products.iter().any(corner).then(|| holding(b, Val::C(0)));

    b.loop_begin(Vec::new());
    let words: Vec<Val> = places
        .iter()
        .zip(&sum.walks)
        .map(|(&p, (_, read))| if *read { b.read(Val::V(p), Acc::BE16) } else { Val::C(0) })
        .collect();
    if let (Some(t3), Some(&word)) = (t3, words.first()) {
        b.emit(Inst::Set(t3, word));
    }
    for (&p, w) in places.iter().zip(ways) {
        if w.step == Val::C(0) {
            continue;
        }
        let next = b.add(Val::V(p), w.step);
        let next = match w.end {
            Some((end, size)) => {
                let round = b.sub(next, Val::C(size));
                let inside = b.lts(next, end);
                b.select(inside, next, round)
            }
            None => next,
        };
        b.emit(Inst::Set(p, next));
    }
    let mut factors: Vec<((usize, bool), Val)> = Vec::new();
    for (p, &total) in sum.products.iter().zip(&totals) {
        let [x, y] = p.of.map(|f| match factors.iter().find(|(g, _)| *g == f) {
            Some(&(_, v)) => v,
            None => {
                let word = words[f.0];
                let v = if f.1 { b.zext(word, 16) } else { b.sext(word, 16) };
                factors.push((f, v));
                v
            }
        });
        let v = b.mul(x, y);
        if let Some(c) = corners
            && corner(p)
        {
            // the product alone reaches 2^30: with as much added, it alone has bit 31
            let q = b.add(v, Val::C(1 << 30));
            b.emit(Inst::Bin(c, Bin::Or, Val::V(c), q));
        }
        let v = if m.frct { b.shl(v, 1) } else { v };
        let op = if p.minus { Bin::Sub } else { Bin::Add };
        b.emit(Inst::Bin(total, op, Val::V(total), v));
        b.emit(Inst::Bin(past, Bin::Or, Val::V(past), Val::V(total)));
    }
    b.emit(Inst::Bin(left, Bin::Sub, Val::V(left), Val::C(1)));
    let done = b.eqz(Val::V(left));
    leave(b, done);
    b.loop_end();

    let mut bad = b.shru(Val::V(past), bits);
    if let Some(c) = corners {
        let c = b.shru(Val::V(c), 31);
        bad = b.or(bad, c);
    }
    let fine = b.eqz(bad);
    b.if_(
        fine,
        |b| {
            for (p, &total) in sum.products.iter().zip(&totals) {
                let v = b.sub(Val::V(total), bound);
                let v = b.and(v, Val::C(rows::M40));
                b.st(Field::AC[usize::from(p.acc & 3)], v);
            }
            if let Some(t3) = t3 {
                b.st(Field::T[3], Val::V(t3));
            }
            for ((w, _), (way, &p)) in sum.walks.iter().zip(ways.iter().zip(&places)) {
                match way.after {
                    After::Still => {}
                    After::At(v) => b.st(w.field, v),
                    After::Ring { start, high } => {
                        let index = b.sub(Val::V(p), start);
                        let v = b.or(high, index);
                        b.st(w.field, v);
                    }
                }
            }
            let reads = sum.walks.iter().filter(|(_, read)| *read).count();
            let reads = b.mul(n, Val::C(i64::try_from(reads).unwrap_or(0)));
            let time = b.mul(n, Val::C(cycles));
            for (counter, v) in [(STEPS, n), (INSTR, n), (CYCLES, time), (READS, reads)] {
                b.count_val(counter, v);
            }
            b.st(Field::RPTC, Val::C(0));
        },
        |_| {},
    );
}
