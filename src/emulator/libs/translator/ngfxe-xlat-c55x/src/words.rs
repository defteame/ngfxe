// SPDX-License-Identifier: MPL-2.0

//! **The C55x's state words** ([`ngfxe_xlat::guest::Guest::state_word`]): the registers a link checks, those of a
//! variant's key ([`crate::front::Key`]) first of all, several side by side in a 64-bit word. A link compares each word
//! it needs once under a mask ([`ngfxe_xlat::exec::LinkHead`]), where its checks one by one would read each register
//! through the field table.
//!
//! | Word | Holds |
//! |---|---|
//! | 0 | the pc; above it whether each tripwire's age has reached 255, and the MPNMC value seen |
//! | 1 | ST0–ST3 |
//! | 2 | DPH, MDP05, MDP67, SPH, the loop context, the INTM window, the stack's mode, the XCC verdict |
//! | 3, 4 | RSA0 and RSA1, REA0 and REA1 |
//! | 5 | the two IBQ counts |
//! | 6, 7 | AR0–AR3, AR4–AR7 |
//! | 8 | BK03, BK47, BKC, SP |
//! | 9–12 | AC0–AC3, one each |
//! | 13 | AR0H–AR7H (revision 2's pages of the pointers) |
//! | 14 | CDPH |
//!
//! A head compares its words in this order, the pc first: a link to another place fails there.

use ngfxe_cpu_c55x::regs::Regs;
use ngfxe_xlat::exec::{Compare, KeyCheck};
use ngfxe_xlat::frame::Head;

use crate::field::{C55xFields, Field};

/// The most an age counts to.
const AGED: i64 = 255;

/// The ages' fields, each its bit from [`AGES`] on in word 0.
const AGE: [Field; 3] = [Field::BRC_AGE0, Field::BRC_AGE1, Field::MPNMC_AGE];

/// The accumulators, a word each from [`ACS`] on.
const AC: [Field; 4] = [Field::AC0, Field::AC1, Field::AC2, Field::AC3];

/// AC0's word.
const ACS: u8 = 9;

/// The auxiliary registers' high parts' word.
const ARHS: u8 = 13;

/// The ages' lowest bit in word 0.
const AGES: u32 = 32;

/// Each register's word and lowest bit.
const PLACES: [(Field, u8, u32); 41] = [
    (Field::PC, 0, 0),
    (Field::MPNMC_SEEN, 0, AGES + 3),
    (Field::ST0, 1, 0),
    (Field::ST1, 1, 16),
    (Field::ST2, 1, 32),
    (Field::ST3, 1, 48),
    (Field::DPH, 2, 0),
    (Field::MDP05, 2, 8),
    (Field::MDP67, 2, 16),
    (Field::SPH, 2, 24),
    (Field::LOOP_CTX, 2, 32),
    (Field::INTM_WINDOW, 2, 40),
    (Field::STACK, 2, 48),
    (Field::XCC, 2, 56),
    (Field::RSA0, 3, 0),
    (Field::RSA1, 3, 32),
    (Field::REA0, 4, 0),
    (Field::REA1, 4, 32),
    (Field::IBQ0, 5, 0),
    (Field::IBQ1, 5, 32),
    (Field::AR0, 6, 0),
    (Field::AR1, 6, 16),
    (Field::AR2, 6, 32),
    (Field::AR3, 6, 48),
    (Field::AR4, 7, 0),
    (Field::AR5, 7, 16),
    (Field::AR6, 7, 32),
    (Field::AR7, 7, 48),
    (Field::BK0, 8, 0),
    (Field::BK1, 8, 16),
    (Field::BK2, 8, 32),
    (Field::SP, 8, 48),
    (Field::ARH0, ARHS, 0),
    (Field::ARH1, ARHS, 8),
    (Field::ARH2, ARHS, 16),
    (Field::ARH3, ARHS, 24),
    (Field::ARH4, ARHS, 32),
    (Field::ARH5, ARHS, 40),
    (Field::ARH6, ARHS, 48),
    (Field::ARH7, ARHS, 56),
    (Field::CDPH, 14, 0),
];

/// Check `c` as a comparison of its register's word; `None` for a register in none, or a check no comparison under a
/// mask makes (that a register differs from a value; of an age, any but whether it has reached 255).
pub(crate) fn check(c: &KeyCheck) -> Option<(u8, Compare)> {
    if let Some(k) = AGE.iter().position(|&f| f == c.field) {
        let mask = 1u64 << (AGES + k as u32);
        let whole = c.mask == 0xFF && c.value == 0xFF;
        let value = if c.ne { 0 } else { mask };
        return whole.then_some((0, Compare { mask, value }));
    }
    if let Some(k) = AC.iter().position(|&f| f == c.field) {
        let shift = if c.high { 32 } else { 0 };
        let (mask, value) = (u64::from(c.mask) << shift, u64::from(c.value) << shift);
        return (!c.ne).then_some((ACS + k as u8, Compare { mask, value }));
    }
    if c.high {
        return None;
    }
    let &(_, word, shift) = PLACES.iter().find(|p| p.0 == c.field)?;
    let bits = c.field.width().bits();
    if c.ne || (bits < 32 && c.mask >> bits != 0) {
        return None;
    }
    let mask = u64::from(c.mask) << shift;
    let value = u64::from(c.value) << shift;
    Some((word, Compare { mask, value }))
}

/// Word `k` of `r` under `mask`, the ages those of `head` after `instr` further instructions.
#[inline(always)]
pub(crate) fn word(r: &Regs, head: &Head, k: u8, mask: u64, instr: &u64) -> u64 {
    let four =
        |a: u16, b: u16, c: u16, d: u16| u64::from(a) | u64::from(b) << 16 | u64::from(c) << 32 | u64::from(d) << 48;
    let two = |v: [u32; 2]| u64::from(v[0]) | u64::from(v[1]) << 32;
    let w = match k {
        0 if mask >> AGES == 0 => u64::from(r.pc),
        0 => {
            let aged = |i: usize| u64::from(head.age(i, *instr) == AGED) << i;
            let ages = aged(0) | aged(1) | aged(2) | u64::from(r.flow.mpnmc_seen) << 3;
            u64::from(r.pc) | ages << AGES
        }
        1 => four(r.st[0], r.st[1], r.st[2], r.st[3]),
        2 => u64::from_le_bytes([
            r.dph,
            r.mdp05,
            r.mdp67,
            r.sph,
            r.loop_ctx,
            r.intm_window,
            r.stack as u8,
            r.flow.xcc,
        ]),
        3 => two(r.rsa),
        4 => two(r.rea),
        5 => two(r.flow.ibq),
        6 => four(r.ar[0], r.ar[1], r.ar[2], r.ar[3]),
        7 => four(r.ar[4], r.ar[5], r.ar[6], r.ar[7]),
        8 => four(r.bk[0], r.bk[1], r.bk[2], r.sp),
        ARHS => u64::from_le_bytes(r.arh),
        14 => u64::from(r.cdph),
        _ => r.ac[usize::from(k - ACS) & 3],
    };
    w & mask
}

#[cfg(test)]
mod tests {
    use alloc::boxed::Box;
    use alloc::vec::Vec;

    use ngfxe_xlat::exec::{HeldLink, KeyCheck, Link, LinkHead};
    use ngfxe_xlat::frame::{CYCLES, INSTR, NCTR};
    use ngfxe_xlat::guest::Guest;

    use super::{AC, AGE, PLACES, Regs};
    use crate::field::{self, C55xFields, Field};
    use crate::frame::{Frame, Ram64K};
    use crate::front::{Key, key_checks};
    use crate::guest::C55x;

    type G = C55x<Ram64K>;

    /// A small generator (xorshift).
    struct Rng(u64);

    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
        fn below(&mut self, n: u64) -> u64 {
            (self.next() >> 11) % n
        }
    }

    /// A state whose checked registers hold one of a few values, so that checks made of another state often hold; the
    /// ages in the frame, near where they reach 255.
    fn state(g: &mut Rng) -> (Regs, Box<Frame<Ram64K>>) {
        let (mut r, mut fr) = (Regs::zero(), Frame::<Ram64K>::new());
        for &(f, _, _) in &PLACES {
            let v = match g.below(4) {
                0 => g.next() as i64,
                1 => 0x8421_8421,
                _ => 0,
            };
            // the stack's mode has three values, the loop context few bits of meaning: any the state can hold
            let v = if f == Field::STACK { (v & 0xFF) % 3 } else { v };
            field::set(&mut r, &mut fr, f, v);
        }
        for f in AC {
            // one of a few values, some of them alike in one half
            let half = |g: &mut Rng| [0, 1, 0x80][g.below(3) as usize];
            let v = half(g) << 32 | half(g);
            field::set(&mut r, &mut fr, f, v);
        }
        field::set(&mut r, &mut fr, Field::CDP, g.below(2) as i64);
        fr.head.link_gen = 1 + g.below(8) / 7;
        fr.head.budget = 1_000;
        fr.head.edge = 1_000;
        fr.head.counters = [100; NCTR];
        fr.head.counters[INSTR] = g.below(8);
        for a in &mut fr.head.ages {
            *a = 245 + g.below(12) as i64;
        }
        (r, fr)
    }

    /// Up to 16 checks a link might make: a variant's by its key, of a pc, of an age, of registers in no word, and of
    /// bits another check asks a different value of.
    fn checks(g: &mut Rng) -> Vec<KeyCheck> {
        let (r, fr) = state(g);
        // the bits of the key asked for: of a third of its fields, an age's when 255
        let need = Key::pack(&core::array::from_fn(|_| match g.below(6) {
            0 => 255,
            1 => (g.next() & g.next()) as i64,
            _ => 0,
        }));
        let mut out = key_checks(Key::of(&r), need);
        for &(f, _, _) in &PLACES {
            if g.below(12) == 0 {
                let bits = f.width().bits();
                let mask = (g.next() as u32) & if bits < 32 { (1 << bits) - 1 } else { u32::MAX };
                out.push(KeyCheck {
                    field: f,
                    mask,
                    value: field::get(&r, &fr, f) as u32 & mask,
                    ne: g.below(16) == 0,
                    high: false,
                });
            }
        }
        for f in AGE {
            if g.below(6) == 0 {
                out.push(KeyCheck {
                    field: f,
                    mask: 0xFF,
                    value: if g.below(8) == 0 { 254 } else { 0xFF },
                    ne: g.below(2) == 0,
                    high: false,
                });
            }
        }
        for f in AC {
            if g.below(8) == 0 {
                let v = field::get(&r, &fr, f) as u64;
                for high in [false, true] {
                    out.push(KeyCheck {
                        field: f,
                        mask: u32::MAX,
                        value: if high { (v >> 32) as u32 } else { v as u32 },
                        ne: g.below(16) == 0,
                        high,
                    });
                }
            }
        }
        if g.below(16) == 0 {
            out.push(KeyCheck {
                field: Field::CDP,
                mask: 0xFFFF,
                value: 1,
                ne: false,
                high: false,
            });
        }
        out.truncate(16);
        out
    }

    /// **A link's head holds exactly when the link does**: over random links and states, the checks compared word by
    /// word against the same checks made one by one, with the budget, the step's edge and the generation.
    #[test]
    fn a_links_head_holds_exactly_when_its_checks_do() {
        let mut g = Rng(0x9E37_79B9_7F4A_7C15);
        // links by whether their head makes every check, and whether they held
        let mut seen = [[0u32; 2]; 2];
        for _ in 0..200_000 {
            let checks = checks(&mut g);
            let l = HeldLink::of(&Link {
                to: &(),
                entry: 0,
                need: 890 + g.below(12),
                delta: [0; NCTR],
                generation: 1,
                edge_need: if g.below(4) == 0 { 890 + g.below(12) } else { 0 },
                token: 0,
                target: 0,
                checks: &checks,
                fetched: &[],
                instr: g.below(8),
            });
            let h = LinkHead::of::<G>(&l);
            // the state the checks were made of, or another
            let (mut r, fr) = state(&mut g);
            if g.below(2) == 0 {
                for c in checks.iter().filter(|c| !AGE.contains(&c.field) && !c.ne) {
                    let mut f = Frame::<Ram64K>::new();
                    let shift = if c.high { 32 } else { 0 };
                    let mask = i64::from(c.mask) << shift;
                    let v = field::get(&r, &f, c.field);
                    field::set(&mut r, &mut f, c.field, v & !mask | i64::from(c.value) << shift & mask);
                }
            }
            let one = l.holds::<G>(&r, &fr, CYCLES as u8);
            assert_eq!(h.holds::<G>(&l, &r, &fr, CYCLES as u8), one, "{checks:?} {h:?}");
            seen[usize::from(h.n == 0)][usize::from(one)] += 1;
        }
        assert!(seen.iter().flatten().all(|&n| n > 1_000), "{seen:?}");
    }

    /// Every register of a variant's key is in a word: a link checking a key whole needs its words alone, and reads
    /// them in no more comparisons than a head has.
    #[test]
    fn a_keys_checks_need_no_register_on_its_own() {
        for f in crate::front::KEY_FIELDS {
            let c = KeyCheck {
                field: f,
                mask: if AGE.contains(&f) { 0xFF } else { 1 },
                value: if AGE.contains(&f) { 0xFF } else { 1 },
                ne: false,
                high: false,
            };
            assert!(G::state_check(&c).is_some(), "{f:?}");
        }
    }
}
