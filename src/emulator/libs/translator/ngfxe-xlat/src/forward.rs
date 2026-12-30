// SPDX-License-Identifier: MPL-2.0

//! **What the builder knows of its variables** ([`crate::build::Builder::forward`]): between which two numbers a
//! variable's value lies, whether it is written once, and whose low bits it holds. With it the builder leaves out what
//! changes nothing before it is ever written down: an extension of a value that already fits, a mask that keeps every
//! bit, a second mask or extension of the same value, a comparison its operands' bounds decide.
//!
//! The clean-up ([`crate::opt`]) knows widths from 0 upwards alone. A guest that computes in signed values and keeps
//! bit patterns (the C55x's 40-bit accumulators) extends and masks each result anew, which only signed bounds and the
//! value behind the pattern show to be the same value.

use alloc::vec::Vec;

use crate::ir::{Bin, Un, Val, Var};

/// The bounds of any value.
const ANY: (i64, i64) = (i64::MIN, i64::MAX);

/// What is known of one variable.
#[derive(Clone, Copy, Debug)]
struct Fact {
    /// Every value it can have lies from the first to the second.
    range: (i64, i64),
    /// The builder defined it, once: wherever it can be read it holds the same value.
    once: bool,
    /// It is the low bits of another variable written once.
    low: Option<Low>,
}

/// The low `bits` bits of `of`, the rest its sign's or zeros.
#[derive(Clone, Copy, Debug)]
struct Low {
    of: Var,
    bits: u8,
}

const NOTHING: Fact = Fact {
    range: ANY,
    once: false,
    low: None,
};

/// What an operation comes to ([`Facts::bin`], [`Facts::un`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Comes {
    /// Itself.
    Itself,
    /// A value there already.
    To(Val),
    /// The mask of a value further back.
    And(Val, i64),
    /// An operation on a value further back.
    Un(Un, Val),
}

/// The variables' facts, by variable.
#[derive(Clone, Debug, Default)]
pub(crate) struct Facts {
    of: Vec<Fact>,
}

/// The values of `n` bits, signed.
const fn signed(n: u8) -> (i64, i64) {
    if n == 0 || n >= 64 {
        ANY
    } else {
        (-(1 << (n - 1)), (1 << (n - 1)) - 1)
    }
}

/// The values of `n` bits from 0 upwards.
const fn unsigned(n: u8) -> (i64, i64) {
    if n >= 64 {
        ANY
    } else if n == 63 {
        (0, i64::MAX)
    } else {
        (0, (1 << n) - 1)
    }
}

/// Whether every value of `r` is one of `of`.
const fn inside(r: (i64, i64), of: (i64, i64)) -> bool {
    r.0 >= of.0 && r.1 <= of.1
}

/// Whether the mask `m` keeps the bits below one of its places, and there are any.
const fn low_bits(m: i64) -> bool {
    m > 0 && (m as u64 + 1).is_power_of_two()
}

/// The least and the greatest of `v`, any value where one is missing (it left 64 bits).
fn corners(v: [Option<i64>; 4]) -> (i64, i64) {
    let mut r = (i64::MAX, i64::MIN);
    for x in v {
        let Some(x) = x else { return ANY };
        r = (r.0.min(x), r.1.max(x));
    }
    r
}

/// The bounds of `a op b`, given theirs.
fn bin_range(op: Bin, a: (i64, i64), b: (i64, i64)) -> (i64, i64) {
    let both = |lo: Option<i64>, hi: Option<i64>| lo.zip(hi).unwrap_or(ANY);
    // a shift's count as the IR takes it, where it is one of 0 to 63
    let count = b.0 >= 0 && b.1 <= 63;
    match op {
        Bin::Add => both(a.0.checked_add(b.0), a.1.checked_add(b.1)),
        Bin::Sub => both(a.0.checked_sub(b.1), a.1.checked_sub(b.0)),
        Bin::Mul => corners([
            a.0.checked_mul(b.0),
            a.0.checked_mul(b.1),
            a.1.checked_mul(b.0),
            a.1.checked_mul(b.1),
        ]),
        Bin::And if a.0 >= 0 && b.0 >= 0 => (0, a.1.min(b.1)),
        Bin::And if a.0 >= 0 => (0, a.1),
        Bin::And if b.0 >= 0 => (0, b.1),
        Bin::Or | Bin::Xor if a.0 >= 0 && b.0 >= 0 => unsigned((64 - a.1.max(b.1).leading_zeros()) as u8),
        // of two signed numbers of n bits, one of n bits
        Bin::And | Bin::Or | Bin::Xor => {
            let bits = |x: i64| 65 - if x < 0 { !x } else { x }.leading_zeros();
            signed(bits(a.0).max(bits(a.1)).max(bits(b.0)).max(bits(b.1)) as u8)
        }
        Bin::Shl if count && b.1 <= 62 => corners([
            a.0.checked_mul(1 << b.0),
            a.0.checked_mul(1 << b.1),
            a.1.checked_mul(1 << b.0),
            a.1.checked_mul(1 << b.1),
        ]),
        Bin::Shl => ANY,
        Bin::ShrU if a.0 >= 0 && count => (a.0 >> b.1, a.1 >> b.0),
        Bin::ShrU if a.0 >= 0 => (0, a.1),
        Bin::ShrU if count && b.0 > 0 => unsigned(64 - b.0 as u8),
        Bin::ShrU => ANY,
        Bin::ShrS if count => {
            let (lo, hi) = (b.0, b.1);
            (
                if a.0 < 0 { a.0 >> lo } else { a.0 >> hi },
                if a.1 < 0 { a.1 >> hi } else { a.1 >> lo },
            )
        }
        Bin::ShrS => (a.0.min(0), a.1.max(-1)),
        Bin::Eq | Bin::Ne | Bin::LtS | Bin::LtU | Bin::LeS | Bin::LeU | Bin::GtS | Bin::GtU | Bin::GeS | Bin::GeU => {
            (0, 1)
        }
    }
}

/// What a comparison of values with these bounds comes to, where they decide it; `same`: both are one value.
fn decided(op: Bin, a: (i64, i64), b: (i64, i64), same: bool) -> Option<bool> {
    let less = |a: (i64, i64), b: (i64, i64)| {
        if same || a.0 >= b.1 {
            Some(false)
        } else if a.1 < b.0 {
            Some(true)
        } else {
            None
        }
    };
    // from 0 upwards an unsigned comparison is the signed one
    let plain = a.0 >= 0 && b.0 >= 0 || same;
    match op {
        Bin::Eq | Bin::Ne => {
            let eq = if same || a.0 == a.1 && a == b {
                true
            } else if a.1 < b.0 || b.1 < a.0 {
                false
            } else {
                return None;
            };
            Some(eq == (op == Bin::Eq))
        }
        Bin::LtS => less(a, b),
        Bin::GtS => less(b, a),
        Bin::GeS => less(a, b).map(|x| !x),
        Bin::LeS => less(b, a).map(|x| !x),
        Bin::LtU if plain => less(a, b),
        Bin::GtU if plain => less(b, a),
        Bin::GeU if plain => less(a, b).map(|x| !x),
        Bin::LeU if plain => less(b, a).map(|x| !x),
        _ => None,
    }
}

impl Facts {
    fn get(&self, v: Var) -> Fact {
        self.of.get(v as usize).copied().unwrap_or(NOTHING)
    }

    fn put(&mut self, v: Var, f: Fact) {
        let i = v as usize;
        if self.of.len() <= i {
            self.of.resize(i + 1, NOTHING);
        }
        if let Some(x) = self.of.get_mut(i) {
            *x = f;
        }
    }

    /// The bounds of `v`.
    pub(crate) fn range(&self, v: Val) -> (i64, i64) {
        match v {
            // a budget check's placeholder: its number comes when the block is done
            Val::C(k) if k >= crate::build::BUDGET_MARK => ANY,
            Val::C(k) => (k, k),
            Val::V(x) => self.get(x).range,
        }
    }

    /// Whether `v` holds one value wherever it can be read.
    pub(crate) fn once(&self, v: Val) -> bool {
        match v {
            Val::C(_) => true,
            Val::V(x) => self.get(x).once,
        }
    }

    /// Variable `v` holds a field of `bits` bits, now one value and then another.
    pub(crate) fn field(&mut self, v: Var, bits: u8) {
        self.put(
            v,
            Fact {
                range: unsigned(bits),
                ..NOTHING
            },
        );
    }

    /// `a` is written to the field variable `v` of `bits` bits: where it may not fit them, `v` may hold anything from
    /// here on.
    pub(crate) fn stored(&mut self, v: Var, a: Val, bits: u8) {
        if !inside(self.range(a), unsigned(bits)) {
            self.put(v, NOTHING);
        }
    }

    /// Variable `d` is written once, with a value of `bits` bits.
    pub(crate) fn bits(&mut self, d: Var, bits: u8) {
        self.defined(d, unsigned(bits));
    }

    /// Variable `d` is written once, with a value within `range`.
    fn defined(&mut self, d: Var, range: (i64, i64)) {
        self.put(
            d,
            Fact {
                range,
                once: true,
                low: None,
            },
        );
    }

    /// Variable `d` is `a op b`.
    pub(crate) fn define_bin(&mut self, d: Var, op: Bin, a: Val, b: Val) {
        let range = bin_range(op, self.range(a), self.range(b));
        let low = match (op, a, b) {
            (Bin::And, Val::V(of), Val::C(m)) | (Bin::And, Val::C(m), Val::V(of))
                if low_bits(m) && self.get(of).once =>
            {
                Some(Low {
                    of,
                    bits: m.count_ones() as u8,
                })
            }
            _ => None,
        };
        self.put(d, Fact { range, once: true, low });
    }

    /// Variable `d` is `op a`.
    pub(crate) fn define_un(&mut self, d: Var, op: Un, a: Val) {
        let r = self.range(a);
        let (range, low) = match op {
            Un::Sext(n) => (signed(n), Some(n)),
            Un::Zext(n) if r.0 >= 0 => ((0, r.1.min(unsigned(n).1)), Some(n)),
            Un::Zext(n) => (unsigned(n), Some(n)),
            Un::Eqz => ((0, 1), None),
            Un::Rev16 => (unsigned(16), None),
            Un::Clz | Un::Popcnt => ((0, 64), None),
        };
        let low = match (low, a) {
            (Some(bits), Val::V(of)) if self.get(of).once => Some(Low { of, bits }),
            _ => None,
        };
        self.put(d, Fact { range, once: true, low });
    }

    /// Variable `d` is one of `a` and `b`.
    pub(crate) fn define_either(&mut self, d: Var, a: Val, b: Val) {
        let (x, y) = (self.range(a), self.range(b));
        self.defined(d, (x.0.min(y.0), x.1.max(y.1)));
    }

    /// The value whose low bits `a` holds, where they are at least `n`.
    fn behind(&self, a: Val, n: u8) -> Option<Val> {
        match a {
            Val::V(v) => self.get(v).low.filter(|l| l.bits >= n).map(|l| Val::V(l.of)),
            Val::C(_) => None,
        }
    }

    /// What `a op b` comes to.
    pub(crate) fn bin(&self, op: Bin, a: Val, b: Val) -> Comes {
        let (x, y) = (self.range(a), self.range(b));
        if let Some(t) = decided(op, x, y, a == b) {
            return Comes::To(Val::C(i64::from(t)));
        }
        match (op, a, b) {
            (Bin::And | Bin::Or, _, _) if a == b => Comes::To(a),
            (Bin::Xor | Bin::Sub, _, _) if a == b => Comes::To(Val::C(0)),
            (Bin::And, v, Val::C(m)) | (Bin::And, Val::C(m), v) if m > 0 => {
                // the bits the mask keeps lie under these
                let n = (64 - m.leading_zeros()) as u8;
                let r = self.range(v);
                if low_bits(m) && inside(r, (0, m)) {
                    Comes::To(v)
                } else if let Some(of) = self.behind(v, n) {
                    Comes::And(of, m)
                } else {
                    Comes::Itself
                }
            }
            // nothing left above the shift
            (Bin::ShrU, _, Val::C(k)) if (1..64).contains(&k) && x.0 >= 0 && x.1 >> k == 0 => Comes::To(Val::C(0)),
            _ => Comes::Itself,
        }
    }

    /// What `op a` comes to.
    pub(crate) fn un(&self, op: Un, a: Val) -> Comes {
        let r = self.range(a);
        match op {
            Un::Sext(n) if inside(r, signed(n)) => Comes::To(a),
            Un::Zext(n) if n >= 64 || inside(r, unsigned(n)) => Comes::To(a),
            Un::Sext(n) | Un::Zext(n) => self.behind(a, n).map_or(Comes::Itself, |of| Comes::Un(op, of)),
            Un::Eqz if r.0 > 0 || r.1 < 0 => Comes::To(Val::C(0)),
            Un::Eqz if r == (0, 0) => Comes::To(Val::C(1)),
            _ => Comes::Itself,
        }
    }

    /// Which of a selection's two its condition's bounds choose: `Some(true)` the first.
    pub(crate) fn chosen(&self, c: Val) -> Option<bool> {
        let r = self.range(c);
        if r.0 > 0 || r.1 < 0 {
            Some(true)
        } else if r == (0, 0) {
            Some(false)
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Comes, Facts, NOTHING, bin_range, decided, inside};
    use crate::ir::{Bin, Un, Val, fold_bin, fold_un};
    use alloc::vec::Vec;

    const OPS: [Bin; 19] = [
        Bin::Add,
        Bin::Sub,
        Bin::Mul,
        Bin::And,
        Bin::Or,
        Bin::Xor,
        Bin::Shl,
        Bin::ShrU,
        Bin::ShrS,
        Bin::Eq,
        Bin::Ne,
        Bin::LtS,
        Bin::LtU,
        Bin::LeS,
        Bin::LeU,
        Bin::GtS,
        Bin::GtU,
        Bin::GeS,
        Bin::GeU,
    ];

    /// Made-up numbers, many of them at a width's edge.
    fn pick(s: &mut u64) -> u64 {
        *s ^= *s << 13;
        *s ^= *s >> 7;
        *s ^= *s << 17;
        *s
    }

    fn number(s: &mut u64) -> i64 {
        let w = pick(s) % 65;
        let near = (pick(s) % 5) as i64 - 2;
        match pick(s) % 4 {
            0 => (pick(s) >> w.min(63)) as i64,
            1 => -((pick(s) >> w.min(63)) as i64 >> 1),
            2 => 1i64.checked_shl(w as u32).unwrap_or(0).wrapping_add(near),
            _ => near.wrapping_mul(13),
        }
    }

    fn range(s: &mut u64) -> (i64, i64) {
        let (a, b) = (number(s), number(s));
        if pick(s).is_multiple_of(6) {
            (a, a)
        } else {
            (a.min(b), a.max(b))
        }
    }

    /// A number of a range: an edge of it, or one between.
    fn of(s: &mut u64, r: (i64, i64)) -> i64 {
        match pick(s) % 4 {
            0 => r.0,
            1 => r.1,
            _ => {
                let n = (r.1 as i128 - r.0 as i128 + 1) as u128;
                (r.0 as i128 + (u128::from(pick(s)) % n) as i128) as i64
            }
        }
    }

    /// Every operation on numbers within two bounds gives one within the bounds said, and what the bounds decide of a
    /// comparison is what it gives.
    #[test]
    fn a_result_lies_within_its_bounds() {
        let mut s = 0x9E37_79B9_7F4A_7C15u64;
        let (mut tight, mut told) = (0u32, 0u32);
        for _ in 0..60_000 {
            let op = OPS[(pick(&mut s) % 19) as usize];
            let a = range(&mut s);
            let shift = matches!(op, Bin::Shl | Bin::ShrU | Bin::ShrS) && !pick(&mut s).is_multiple_of(4);
            let b = if shift {
                let (x, y) = ((pick(&mut s) % 64) as i64, (pick(&mut s) % 64) as i64);
                (x.min(y), x.max(y))
            } else {
                range(&mut s)
            };
            let r = bin_range(op, a, b);
            tight += u32::from(r != super::ANY);
            for _ in 0..12 {
                let (x, y) = (of(&mut s, a), of(&mut s, b));
                let v = fold_bin(op, x, y);
                assert!(
                    inside((v, v), r),
                    "{op:?} of {x} in {a:?} and {y} in {b:?}: {v} outside {r:?}"
                );
                if let Some(t) = decided(op, a, b, false) {
                    assert_eq!(i64::from(t), v, "{op:?} of {x} in {a:?} and {y} in {b:?}");
                    told += 1;
                }
                if let Some(t) = decided(op, a, a, true) {
                    assert_eq!(i64::from(t), fold_bin(op, x, x), "{op:?} of {x} and itself");
                }
            }
        }
        assert!(tight > 20_000 && told > 40_000, "{tight} bounds, {told} comparisons");
    }

    /// Chains of made-up operations, each value beside what the builder would read in its place: the same numbers,
    /// within their bounds.
    #[test]
    fn what_an_operation_comes_to_is_its_value() {
        let mut s = 0x2545_F491_4F6C_DD1Du64;
        let mut kinds = [0u32; 4];
        for _ in 0..20_000 {
            let mut f = Facts::default();
            let mut is: Vec<i64> = Vec::new();
            // four fields' variables, then forty values
            for (v, bits) in [(0u32, 16u8), (1, 40), (2, 64), (3, 1)] {
                f.field(v, bits);
                is.push((pick(&mut s) & u64::MAX.checked_shr(64 - u32::from(bits)).unwrap_or(0)) as i64);
            }
            let get = |is: &[i64], v: Val| match v {
                Val::C(k) => k,
                Val::V(x) => is[x as usize],
            };
            while is.len() < 44 {
                let val = |s: &mut u64| match pick(s) % 5 {
                    0 => Val::C(number(s)),
                    1 => Val::C([0xFFFF, 0xFF_FFFF_FFFF, 0xFFFF_FFFF, 1, 16, 24][(pick(s) % 6) as usize]),
                    _ => Val::V((pick(s) % is.len() as u64) as u32),
                };
                let (a, b) = (val(&mut s), val(&mut s));
                let d = is.len() as u32;
                let n = [1, 8, 16, 17, 32, 40, 41, 64][(pick(&mut s) % 8) as usize];
                let (comes, v) = match pick(&mut s) % 3 {
                    0 => {
                        let op = [
                            Un::Sext(n),
                            Un::Zext(n),
                            Un::Sext(40),
                            Un::Eqz,
                            Un::Rev16,
                            Un::Clz,
                            Un::Popcnt,
                        ][(pick(&mut s) % 7) as usize];
                        let c = f.un(op, a);
                        f.define_un(d, op, a);
                        (c, fold_un(op, get(&is, a)))
                    }
                    k => {
                        let op = if k == 1 {
                            Bin::And
                        } else {
                            OPS[(pick(&mut s) % 19) as usize]
                        };
                        let c = f.bin(op, a, b);
                        f.define_bin(d, op, a, b);
                        (c, fold_bin(op, get(&is, a), get(&is, b)))
                    }
                };
                let (kind, same) = match comes {
                    Comes::Itself => (0, v),
                    Comes::To(x) => (1, get(&is, x)),
                    Comes::And(x, m) => (2, get(&is, x) & m),
                    Comes::Un(op, x) => (3, fold_un(op, get(&is, x))),
                };
                assert_eq!(same, v, "{comes:?} of {a:?} and {b:?}: {is:?}");
                kinds[kind] += 1;
                is.push(v);
                assert!(
                    inside((v, v), f.range(Val::V(d))),
                    "{v} outside {:?}",
                    f.range(Val::V(d))
                );
            }
        }
        assert!(kinds.iter().all(|k| *k > 1_000), "{kinds:?}");
    }

    /// A field's variable that was once written wider than the field holds anything from there on, and never counts as
    /// written once.
    #[test]
    fn a_field_written_wider_is_unknown() {
        let mut f = Facts::default();
        f.field(0, 16);
        assert_eq!(f.range(Val::V(0)), (0, 0xFFFF));
        f.stored(0, Val::C(0xFFFF), 16);
        assert_eq!(f.range(Val::V(0)), (0, 0xFFFF));
        assert!(!f.once(Val::V(0)));
        f.stored(0, Val::C(-1), 16);
        assert_eq!(f.range(Val::V(0)), NOTHING.range);
        f.stored(0, Val::C(1), 16);
        assert_eq!(f.range(Val::V(0)), NOTHING.range);
    }
}
