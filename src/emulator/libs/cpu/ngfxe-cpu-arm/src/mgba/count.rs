// SPDX-License-Identifier: MPL-2.0

//! Counting loops in closed form: a delay loop (a register counted down by an immediate, and a conditional branch back
//! to the decrement) runs any number of its instructions at once, exactly as the interpreter would one by one.
//!
//! Recognition is by the instruction pattern, with no address list. At an instruction boundary:
//! - `prefetch[0]` decrements one register by an immediate `k ≥ 1`, setting the flags: Thumb `SUB Rd, #imm8` or
//!   `SUB Rd, Rd, #imm3`, or ARM `SUBS Rd, Rd, #imm8` (no rotation, condition always, `Rd` not the pc);
//! - `prefetch[1]` branches back to it on CS, HI, NE, GE, GT or PL;
//! - the pc leads the decrement by one width, and both instructions and the two after the branch lie in the fetch
//!   window as the pipeline holds them;
//! - `nextEvent = cycles + 1`, as every step leaves it;
//! - no prefetch abort is latched or injected, and the tripwire's carry taint is clear.
//!
//! The closed form ([`Arm7tdmi::count_loop_run`]): each decrement sets N, Z, C, V as `_subtractionS` does (bits 27:24
//! cleared); the ARM one also leaves `shifterOperand = k` and `shifterCarryOut` the C flag it found (`_immediate`). A
//! taken branch refills the pipeline at the decrement (`2 + N + S` more); the exit leaves the two words after the
//! branch in the pipeline. Every instruction costs its prefetch at the window's wait states (the window never moves),
//! and the tripwire only counts both (the ARM `SUBS` clears a taint that is not there). So the core after `m`
//! instructions is a function of its state at the head, `m` and the loop. The run stays below the binding's cycle
//! rebase ([`CYCLE_REBASE_AT`], [`CountLoop::max_insns`]).
//!
//! The iterations ([`CountLoop::iterations`]): the branch is taken while its condition holds on the flags of `x − k`,
//! with `x` the register before the decrement: CS while `x ≥ k` (unsigned), HI while `x > k`, GE while `x ≥ k`
//! (signed), GT while `x > k` (signed), PL while `x − k ≥ 0` (signed, the result), NE while `x − k ≠ 0` (the smallest
//! `n ≥ 1` with `n·k ≡ x0` modulo 2^32, `x0` the register at the head; with none, the loop never ends and is not
//! recognised). The count is checked against the flags at its last iteration and the one before.
//!
//! The node decides when the loop may be passed over (`ngfxe-node-upp`'s `mcu_wait`).

use ngfxe_isa_arm::cond::passes;

use crate::mgba::MgbaBus;
use crate::mgba::cpu::{Arm7tdmi, CYCLE_REBASE_AT, MgbaCore};
use crate::mgba::exec_arm::subtraction_flags;
use crate::regs::PC;
use crate::variant::CoreVariant;

/// The conditions a counting loop may branch back on.
pub(crate) const CONDS: [u32; 6] = [0x2, 0x8, 0x1, 0xA, 0xC, 0x5];

/// A counting loop recognised at its head ([`Arm7tdmi::count_loop`]): the core's state there and what every later
/// instruction of the loop is a function of.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CountLoop {
    /// The decrement's address: the loop's head.
    pub head: u32,
    /// Thumb state.
    thumb: bool,
    /// The register counted down.
    rd: usize,
    /// The decrement.
    k: u32,
    /// The core at the head.
    base: MgbaCore,
    /// The tripwire's count of checked instructions of the state (ARM or Thumb) at the head.
    trip0: u64,
    /// The iterations to the exit.
    iters: u64,
    /// The cycles of the decrement, of the branch taken, of the branch falling through.
    cyc: [i32; 3],
    /// The two instruction words (halfwords in Thumb) after the branch, as the window holds them.
    after: [u32; 2],
    /// The most instructions a run may take ([`CountLoop::max_insns`]).
    max: u64,
}

impl CountLoop {
    /// The iterations from the head to the loop's exit (the last branch falls through).
    #[must_use]
    pub const fn iterations(&self) -> u64 {
        self.iters
    }

    /// The instructions the loop runs from the head to its exit, the exit's branch included: two an iteration.
    #[must_use]
    pub const fn insns(&self) -> u64 {
        self.iters.saturating_mul(2)
    }

    /// The most instructions [`Arm7tdmi::count_loop_run`] may run from the head: [`CountLoop::insns`], fewer when the
    /// cycles would reach the binding's rebase first.
    #[must_use]
    pub const fn max_insns(&self) -> u64 {
        self.max
    }

    /// The instruction width.
    const fn width(&self) -> u32 {
        if self.thumb { 2 } else { 4 }
    }

    /// The cycles of the first `m` instructions from the head (`m` ≤ [`CountLoop::insns`]).
    fn cycles_of(&self, m: u64) -> i64 {
        let [dec, back, out] = self.cyc.map(i64::from);
        let (q, r) = (m / 2, m % 2);
        if r == 1 {
            q as i64 * (dec + back) + dec
        } else if q == self.iters && q != 0 {
            (q as i64 - 1) * (dec + back) + dec + out
        } else {
            q as i64 * (dec + back)
        }
    }
}

/// N, Z, C, V of `m − n` as `_subtractionS` sets them (bits 31:28).
pub(crate) const fn sub_flags(m: u32, n: u32) -> u32 {
    subtraction_flags(m, n, m.wrapping_sub(n))
}

/// The inverse of odd `a` modulo 2^32 (Newton's iteration: each step doubles the bits that are right).
const fn inv_odd(a: u32) -> u32 {
    let mut x = a; // right to 3 bits for an odd a
    let mut i = 0;
    while i < 4 {
        x = x.wrapping_mul(2u32.wrapping_sub(a.wrapping_mul(x)));
        i += 1;
    }
    x
}

/// The iterations a decrement by `k` from `x0` runs before the branch on `cond` falls through; `None` for a condition
/// not handled or a loop that never ends.
pub(crate) fn iterations(x0: u32, k: u32, cond: u32) -> Option<u64> {
    if k == 0 || k >= 1 << 31 {
        return None;
    }
    let ku = u64::from(k);
    let n = match cond {
        // CS: x ≥ k
        0x2 => {
            if x0 < k {
                1
            } else {
                u64::from(x0) / ku + 1
            }
        }
        // HI: x > k
        0x8 => {
            if x0 <= k {
                1
            } else {
                (u64::from(x0) - ku).div_ceil(ku) + 1
            }
        }
        // GE: x ≥ k, signed
        0xA => {
            let a = i64::from(x0 as i32);
            let kk = i64::from(k);
            if a < kk { 1 } else { (a / kk) as u64 + 1 }
        }
        // GT: x > k, signed
        0xC => {
            let a = i64::from(x0 as i32);
            let kk = i64::from(k);
            if a <= kk { 1 } else { ((a - kk) as u64).div_ceil(ku) + 1 }
        }
        // PL: x − k ≥ 0, signed
        0x5 => {
            let r1 = x0.wrapping_sub(k) as i32;
            if r1 < 0 { 1 } else { u64::from(r1 as u32) / ku + 2 }
        }
        // NE: x − k ≠ 0, modulo 2^32
        0x1 => {
            let tz = k.trailing_zeros();
            if x0 & ((1u32 << tz) - 1) != 0 {
                return None;
            }
            let modulus = 1u64 << (32 - tz);
            let i = u64::from((x0 >> tz).wrapping_mul(inv_odd(k >> tz))) & (modulus - 1);
            if i == 0 { modulus } else { i }
        }
        _ => return None,
    };
    // the check: the branch falls through after the n-th decrement, and was taken after the one before
    let x_before = |i: u64| x0.wrapping_sub((i.wrapping_sub(1) as u32).wrapping_mul(k));
    if passes(cond, sub_flags(x_before(n), k)) {
        return None;
    }
    if n >= 2 && !passes(cond, sub_flags(x_before(n - 1), k)) {
        return None;
    }
    Some(n)
}

impl<V: CoreVariant, B: MgbaBus> Arm7tdmi<V, B> {
    /// The counting loop whose head the core stands at, or `None`. `bus` is read through the fetch path (nothing
    /// counted) for the loop's two words and the two after the branch.
    pub fn count_loop(&self, bus: &mut B) -> Option<CountLoop> {
        let c = &self.core;
        if self.bind.pending_pabt || self.bind.inject_pabt_at != 0 || self.bind.trip.c_taint {
            return None;
        }
        if c.next_event != c.cycles.wrapping_add(1) || c.cycles < 0 {
            return None;
        }
        let w: u32 = if c.thumb { 2 } else { 4 };
        let head = c.gprs[PC].wrapping_sub(w);
        let win = self.win.region?;
        if !win.contains(head) || !win.contains(head.wrapping_add(4 * w - 1)) {
            return None;
        }
        let (dec, br) = (c.prefetch[0], c.prefetch[1]);
        let (rd, k, cond) = if c.thumb {
            let (rd, k) = match dec & 0xF800 {
                // SUB Rd, #imm8
                0x3800 => (((dec >> 8) & 7) as usize, dec & 0xFF),
                // SUB Rd, Rn, #imm3 with Rn = Rd
                _ if dec & 0xFE00 == 0x1E00 && (dec >> 3) & 7 == dec & 7 => ((dec & 7) as usize, (dec >> 6) & 7),
                _ => return None,
            };
            // Bcc back to the decrement: from the branch's pc + 4, −6 bytes
            if br & 0xF000 != 0xD000 || br & 0xFF != 0xFD {
                return None;
            }
            (rd, k, (br >> 8) & 0xF)
        } else {
            // SUBS Rd, Rd, #imm8, always
            if dec & 0xFFF0_0F00 != 0xE250_0000 || (dec >> 16) & 0xF != (dec >> 12) & 0xF {
                return None;
            }
            let rd = ((dec >> 12) & 0xF) as usize;
            if rd == PC {
                return None;
            }
            // Bcc back to the decrement: from the branch's pc + 8, −12 bytes
            if br & 0x0F00_0000 != 0x0A00_0000 || br & 0x00FF_FFFF != 0x00FF_FFFD {
                return None;
            }
            (rd, dec & 0xFF, br >> 28)
        };
        if !CONDS.contains(&cond) {
            return None;
        }
        // the pipeline holds what the window holds, and the two words after the branch
        let word = |bus: &mut B, a: u32| -> u32 {
            let off = a & self.win.mask;
            if c.thumb {
                u32::from(V::ENDIAN.half(bus.fetch16(self.win.id, off)))
            } else {
                V::ENDIAN.word(bus.fetch32(self.win.id, off))
            }
        };
        if word(bus, head) != dec || word(bus, head.wrapping_add(w)) != br {
            return None;
        }
        let after = [word(bus, head.wrapping_add(2 * w)), word(bus, head.wrapping_add(3 * w))];
        let iters = iterations(c.gprs[rd], k, cond)?;
        let (pf, refill) = if c.thumb {
            (self.prefetch_cycles_16(), self.refill_cycles_16())
        } else {
            (self.prefetch_cycles_32(), self.refill_cycles_32())
        };
        let trip0 = if c.thumb {
            self.bind.trip.n_thumb
        } else {
            self.bind.trip.n_arm
        };
        let mut l = CountLoop {
            head,
            thumb: c.thumb,
            rd,
            k,
            base: c.clone(),
            trip0,
            iters,
            cyc: [pf, pf.wrapping_add(refill), pf],
            after,
            max: 0,
        };
        if l.cyc.iter().any(|&x| x < 1) {
            return None;
        }
        // the most instructions whose cycles stay below the rebase, by bisection (each adds at least one cycle, so the
        // sum grows with m)
        let room = i64::from(CYCLE_REBASE_AT) - 1 - i64::from(c.cycles);
        let (mut lo, mut hi) = (0u64, l.insns());
        while lo < hi {
            let mid = lo + (hi - lo).div_ceil(2);
            if l.cycles_of(mid) <= room {
                lo = mid;
            } else {
                hi = mid - 1;
            }
        }
        l.max = lo;
        Some(l)
    }

    /// Sets the core, tripwire count included, where `m` instructions of `l` from its head leave it (`m` ≤
    /// [`CountLoop::max_insns`]). The core must not have moved since `l` was recognised, except by this call.
    pub fn count_loop_run(&mut self, l: &CountLoop, m: u64) {
        debug_assert!(m <= l.max);
        let m = m.min(l.max);
        let w = l.width();
        let (q, r) = (m / 2, m % 2);
        // the decrements run, and where the core stands: at the head (0), at the branch (1), past the exit (2)
        let s = q + r;
        let at = if r == 1 {
            1
        } else if q == l.iters && q != 0 {
            2
        } else {
            0
        };
        let mut core = l.base.clone();
        let x0 = l.base.gprs[l.rd];
        if s != 0 {
            let before = x0.wrapping_sub(((s - 1) as u32).wrapping_mul(l.k));
            core.gprs[l.rd] = before.wrapping_sub(l.k);
            core.cpsr = (l.base.cpsr & 0x00FF_FFFF) | sub_flags(before, l.k);
            if !l.thumb {
                // `_immediate`: the operand, and the C flag the decrement found (the one before's, or the head's)
                core.shifter_operand = l.k;
                let c_in = if s == 1 {
                    (l.base.cpsr >> 29) & 1
                } else {
                    (sub_flags(before.wrapping_add(l.k), l.k) >> 29) & 1
                };
                core.shifter_carry_out = c_in as i32;
            }
        }
        let (dec, br) = (l.base.prefetch[0], l.base.prefetch[1]);
        match at {
            0 => {
                core.gprs[PC] = l.head.wrapping_add(w);
                core.prefetch = [dec, br];
            }
            1 => {
                core.gprs[PC] = l.head.wrapping_add(2 * w);
                core.prefetch = [br, l.after[0]];
            }
            _ => {
                core.gprs[PC] = l.head.wrapping_add(3 * w);
                core.prefetch = l.after;
            }
        }
        let cycles = i64::from(l.base.cycles) + l.cycles_of(m);
        core.cycles = cycles as i32;
        core.next_event = core.cycles.wrapping_add(1);
        self.core = core;
        let n = l.trip0.wrapping_add(m);
        if l.thumb {
            self.bind.trip.n_thumb = n;
        } else {
            self.bind.trip.n_arm = n;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The closed count against the decrements run one by one (a small, exhaustive sweep and the edges).
    #[test]
    fn iterations_are_the_decrements_run_one_by_one() {
        let slow = |x0: u32, k: u32, cond: u32| -> Option<u64> {
            let mut x = x0;
            for i in 1..=100_000u64 {
                let f = sub_flags(x, k);
                x = x.wrapping_sub(k);
                if !passes(cond, f) {
                    return Some(i);
                }
            }
            None
        };
        let xs = [
            0u32,
            1,
            2,
            3,
            7,
            8,
            9,
            100,
            255,
            256,
            1000,
            0x7FFF_FFFF,
            0x8000_0000,
            0x8000_0001,
            0xFFFF_FFFF,
            0xFFFF_FFF0,
        ];
        for &cond in &CONDS {
            for k in [1u32, 2, 3, 4, 7, 8, 255] {
                for &x0 in &xs {
                    let fast = iterations(x0, k, cond);
                    match slow(x0, k, cond) {
                        Some(n) => assert_eq!(fast, Some(n), "x0 {x0:#x} k {k} cond {cond:#x}"),
                        // too long to count here; the closed form checks itself
                        None => {
                            if let Some(n) = fast {
                                assert!(n > 100_000, "x0 {x0:#x} k {k} cond {cond:#x}: {n}");
                            }
                        }
                    }
                }
            }
        }
        // NE with no solution never ends
        assert_eq!(iterations(3, 2, 0x1), None);
        assert_eq!(iterations(0, 1, 0x1), Some(1 << 32));
        assert_eq!(inv_odd(3).wrapping_mul(3), 1);
        assert_eq!(inv_odd(0xFFFF_FFFF).wrapping_mul(0xFFFF_FFFF), 1);
    }
}
