// SPDX-License-Identifier: MPL-2.0

//! [`Clock`]: the core's clock and the arithmetic its users share.

use ngfxe_emu_core::time::{mul_fits, mul_sat};

/// The core's clock: master ticks per cycle as an exact ratio, and the local time with the carried remainder. Each
/// operation runs in 64 bits whenever its products fit ([`mul_fits`]: no 128-bit library call in wasm), with the same
/// numbers as in 128.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Clock {
    /// Master ticks per cycle: `num / den`.
    pub num: u64,
    /// The denominator (at least 1).
    pub den: u64,
    /// The local time, in master ticks.
    pub local: u64,
    /// The remainder, in `1/den` master ticks.
    pub frac: u64,
}

impl Clock {
    /// The core's rate until its node sets one from the DSPPLL model, and the bare harness's: 130 MHz at the UPP
    /// boards' 2.34 GHz master, 18 ticks a cycle \[D\].
    pub const DEFAULT: Clock = Clock {
        num: 18,
        den: 1,
        local: 0,
        frac: 0,
    };

    /// Advances by `cycles`: the quotient and remainder of `(cycles × num + frac) / den`, with no division for a whole
    /// number of ticks a cycle (`den` 1, the UPP boards' 18).
    #[inline]
    pub fn advance(&mut self, cycles: u64) {
        let den = self.den.max(1);
        let (q, r) = match mul_fits(cycles, self.num).and_then(|p| p.checked_add(self.frac)) {
            Some(t) if den == 1 => (t, 0),
            Some(t) => (t / den, t % den),
            None => {
                let t = u128::from(cycles) * u128::from(self.num) + u128::from(self.frac);
                let d = u128::from(den);
                (
                    u64::try_from(t / d).unwrap_or(u64::MAX),
                    u64::try_from(t % d).unwrap_or(0),
                )
            }
        };
        self.local = self.local.saturating_add(q);
        self.frac = r;
    }

    /// [`Clock::advance`] for `den` 1 with `cycles` and `num` under 2^32, where only the sum with the remainder needs a
    /// check; the same result.
    #[inline(always)]
    pub fn advance_whole(&mut self, cycles: u64) {
        if self.den == 1
            && (cycles | self.num) >> 32 == 0
            && let Some(t) = (cycles * self.num).checked_add(self.frac)
        {
            self.local = self.local.saturating_add(t);
            self.frac = 0;
        } else {
            self.advance(cycles);
        }
    }

    /// This clock advanced by `cycles` ([`Clock::advance`]), leaving `self` unmoved.
    #[must_use]
    #[inline]
    pub fn advanced(&self, cycles: u64) -> Clock {
        let mut c = *self;
        c.advance(cycles);
        c
    }

    /// The whole cycles a wait of `ticks` master ticks takes at this clock, rounded up (a wait state is whole cycles
    /// of the waiting core \[S\]); 0 for none.
    #[must_use]
    #[inline]
    pub fn cycles_of(&self, ticks: u64) -> u64 {
        if ticks == 0 {
            return 0;
        }
        let num = self.num.max(1);
        match mul_fits(ticks, self.den.max(1)) {
            Some(t) => t.div_ceil(num),
            None => {
                let t = u128::from(ticks) * u128::from(self.den.max(1));
                u64::try_from(t.div_ceil(u128::from(num))).unwrap_or(u64::MAX)
            }
        }
    }

    /// [`Clock::cycles_of`] with only the rounded-up division when `den` is 1; the same cycles.
    #[must_use]
    #[inline(always)]
    pub fn cycles_of_whole(&self, ticks: u64) -> u64 {
        if ticks == 0 {
            0
        } else if self.den == 1 {
            ticks.div_ceil(self.num.max(1))
        } else {
            self.cycles_of(ticks)
        }
    }

    /// The first `k` at which the local time after `k · per` cycles is at or after `t` (0 when it already is):
    /// `ceil((t·den − (local·den + frac)) / (per·num))`, the first boundary at or after `t` in a run of `per`-cycle
    /// spans (a repeated `NOP`'s iterations, a poll's rounds).
    #[must_use]
    #[inline]
    pub fn first_at(&self, per: u64, t: u64) -> u64 {
        let den = self.den.max(1);
        let fast = || {
            let at = mul_fits(self.local, den)?.checked_add(self.frac)?;
            let goal = mul_fits(t, den)?;
            let step = mul_fits(per, self.num)?;
            Some(if goal <= at || step == 0 {
                0
            } else {
                (goal - at).div_ceil(step)
            })
        };
        fast().unwrap_or_else(|| {
            let den = u128::from(den);
            let at = u128::from(self.local) * den + u128::from(self.frac);
            let goal = u128::from(t) * den;
            let step = u128::from(per) * u128::from(self.num);
            if goal <= at || step == 0 {
                0
            } else {
                u64::try_from((goal - at).div_ceil(step)).unwrap_or(u64::MAX)
            }
        })
    }

    /// The cycles in which a run at this clock may start bundles before its local time reaches `t`: a bundle starts
    /// while `local < t`, so below `((t − local) × den − frac) / num`, rounded up.
    #[must_use]
    #[inline]
    pub fn cycles_until(&self, t: u64) -> u64 {
        if t <= self.local {
            return 0;
        }
        let num = self.num.max(1);
        // in 64 bits whenever the product fits
        if let Some(d) = mul_fits(t - self.local, self.den.max(1)) {
            return d.saturating_sub(self.frac).div_ceil(num);
        }
        let d = u128::from(t - self.local) * u128::from(self.den.max(1));
        let x = d.saturating_sub(u128::from(self.frac));
        u64::try_from(x.div_ceil(u128::from(num))).unwrap_or(u64::MAX)
    }

    /// Whether fewer than `n` cycles lie between the local time and `t` ([`Clock::cycles_until`] below `n`, without
    /// its division: `(t − local) · den − frac ≤ (n − 1) · num`); never for `n` 0.
    #[must_use]
    #[inline(always)]
    pub fn short_of(&self, t: u64, n: u32) -> bool {
        if n == 0 {
            return false;
        }
        let d = mul_sat(t.saturating_sub(self.local), self.den.max(1)).saturating_sub(self.frac);
        d <= mul_sat(u64::from(n - 1), self.num.max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::Clock;

    /// The clock's 64-bit paths give the 128-bit arithmetic's numbers: small products, products past 64 bits, a whole
    /// number of ticks a cycle and fractions.
    #[test]
    fn the_clock_advances_as_in_128_bits() {
        let mut x: u64 = 0x9E37_79B9_7F4A_7C15;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for k in 0..50_000u32 {
            let big = k % 7 == 0;
            let num = if big { next() >> 1 } else { 1 + next() % 40 };
            let den = 1 + next() % 9;
            let mut c = Clock {
                num,
                den,
                local: next() % 1_000_000,
                frac: next() % den,
            };
            let cycles = if big { next() } else { next() % 100_000 };
            let want = {
                let t = u128::from(cycles) * u128::from(num) + u128::from(c.frac);
                let q = u64::try_from(t / u128::from(den)).unwrap_or(u64::MAX);
                (
                    c.local.saturating_add(q),
                    u64::try_from(t % u128::from(den)).unwrap_or(0),
                )
            };
            let mut w = c;
            let ahead = c.advanced(cycles);
            c.advance(cycles);
            assert_eq!((c.local, c.frac), want, "{num}/{den} by {cycles}");
            assert_eq!(ahead, c, "advanced: {num}/{den} by {cycles}");
            // the whole ticks' paths are the same arithmetic
            w.advance_whole(cycles);
            assert_eq!((w.local, w.frac), want, "whole: {num}/{den} by {cycles}");
            let ticks = next() >> (next() % 64);
            assert_eq!(
                w.cycles_of_whole(ticks),
                w.cycles_of(ticks),
                "{num}/{den}: {ticks} ticks"
            );
        }
    }

    /// [`Clock::advance_whole`] gives [`Clock::advance`]'s numbers, with a remainder left by another rate and next to
    /// the 64 bits' ends.
    #[test]
    fn the_whole_ticks_path_is_the_clocks_arithmetic() {
        for (num, local, frac, cycles) in [
            (18, 0, 0, 1),
            (18, 123, 0, 0),
            (18, u64::MAX - 5, 0, 3),
            (18, 7, 3, 2),
            (18, 7, u64::MAX, 2),
            (0xFFFF_FFFF, 1, 0, 0xFFFF_FFFF),
            (0x1_0000_0000, 1, 0, 2),
            (18, 1, 0, 0x1_0000_0000),
        ] {
            let mut a = Clock {
                num,
                den: 1,
                local,
                frac,
            };
            let mut b = a;
            a.advance(cycles);
            b.advance_whole(cycles);
            assert_eq!((a.local, a.frac), (b.local, b.frac), "{num} {local} {frac} {cycles}");
        }
    }

    /// [`Clock::cycles_until`] is the boundary [`Clock::advance`] crosses (every smaller count starts a bundle before
    /// `t`, the count itself does not), and [`Clock::short_of`] is that count below `n`.
    #[test]
    fn the_cycles_until_a_time_are_the_clocks() {
        let mut x: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for _ in 0..20_000 {
            let (num, den) = (1 + next() % 40, 1 + next() % 7);
            let start = Clock {
                num,
                den,
                local: next() % 1_000_000,
                frac: 0,
            };
            // a remainder: some cycles first
            let mut clock = start;
            clock.advance(next() % 50);
            let t = clock.local + next() % 400;
            let b = clock.cycles_until(t);
            let at = |c: u64| clock.advanced(c).local;
            if b > 0 {
                assert!(
                    at(b - 1) < t,
                    "{clock:?} {t}: {b} cycles, the last before it starts at {}",
                    at(b - 1)
                );
            }
            assert!(
                at(b) >= t || t <= clock.local,
                "{clock:?} {t}: {b} cycles, then {}",
                at(b)
            );
            // the run's short budget: fewer than n cycles, without the division
            for n in [0u32, 1, 2, 8, 9, 64] {
                assert_eq!(
                    clock.short_of(t, n),
                    n != 0 && b < u64::from(n),
                    "{clock:?} {t}: {b} cycles against {n}"
                );
            }
        }
    }
}
