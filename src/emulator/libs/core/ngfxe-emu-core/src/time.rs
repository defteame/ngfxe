// SPDX-License-Identifier: MPL-2.0

//! Master time, the public step, the board's time base, clock domains and gate reasons.
//!
//! [`Time`] counts ticks of the board's master frequency. The public step ([`Steps`]) is one tick of the board's
//! *ungated* reference clock: `steps` and `now` advance together through sleep and power-off
//! (`docs/architecture/machine.md#time`), and a step agent executes one instruction per step while its gate is open.
//! A board supplies both rates as its [`TimeBase`]. The master is a common multiple of the board's clocks, so their
//! periods (and the radio's bit and frame) are whole numbers of ticks, and a `u64` of ticks lasts centuries \[D\]. One
//! step per reference-clock period is an emulator convention \[S\].
//!
//! Clock domains ([`ClockDomain`]) are exact rationals, so no error accumulates. Models computed in closed form keep
//! their integer formula exactly ([`CeilEdgeSchedule`]); new domains use the rational. [`mul_fits`] and [`mul_sat`]
//! form a clock's products in 64 bits without a library call.

use core::fmt;
use core::num::NonZeroU64;

/// Master ticks: periods of the board's master frequency ([`TimeBase::master_hz`]).
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Time(pub u64);

impl Time {
    /// Time zero.
    pub const ZERO: Time = Time(0);
    /// Never: the due time of a model with nothing to do.
    pub const NEVER: Time = Time(u64::MAX);

    /// Whether this is [`Time::NEVER`].
    #[must_use]
    pub const fn is_never(self) -> bool {
        self.0 == u64::MAX
    }

    /// `self + d`, saturating at [`Time::NEVER`] (a due time never wraps into the past).
    #[must_use]
    pub const fn saturating_add(self, d: u64) -> Time {
        Time(self.0.saturating_add(d))
    }
}

impl fmt::Display for Time {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.is_never() {
            f.write_str("never")
        } else {
            write!(f, "{}t", self.0)
        }
    }
}

/// The public step count: ticks of the board's ungated reference clock ([`TimeBase::step_hz`]).
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default)]
pub struct Steps(pub u64);

impl Steps {
    /// The master time of this step boundary at `ticks_per_step` master ticks per step, saturating at [`Time::NEVER`]
    /// (never in steps stays never in time).
    #[must_use]
    pub const fn to_time(self, ticks_per_step: u64) -> Time {
        Time(self.0.saturating_mul(ticks_per_step))
    }
}

/// A board's time base (`docs/architecture/machine.md#time`), a node crate's constant: the master frequency [`Time`]
/// counts in, and the step frequency [`Steps`] count in.
///
/// The master is a whole multiple of the step rate ([`TimeBase::new`] checks), so every step boundary is a whole master
/// tick. A clock that divides no master (a 32,768 Hz sleep clock) is a rational [`ClockDomain`] of it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct TimeBase {
    master_hz: u64,
    step_hz: u64,
    ticks_per_step: u64,
}

impl TimeBase {
    /// The time base of a master at `master_hz` and steps at `step_hz`; `None` when either is zero or the master is
    /// not a whole multiple of the step rate (in a `const`, `.expect(..)` makes that a build error).
    #[must_use]
    pub const fn new(master_hz: u64, step_hz: u64) -> Option<TimeBase> {
        if master_hz == 0 || step_hz == 0 || !master_hz.is_multiple_of(step_hz) {
            return None;
        }
        Some(TimeBase {
            master_hz,
            step_hz,
            ticks_per_step: master_hz / step_hz,
        })
    }

    /// The master frequency, Hz.
    #[must_use]
    pub const fn master_hz(&self) -> u64 {
        self.master_hz
    }

    /// The step frequency, Hz: public steps per guest second.
    #[must_use]
    pub const fn step_hz(&self) -> u64 {
        self.step_hz
    }

    /// Master ticks per public step (exact, at least 1).
    #[must_use]
    pub const fn ticks_per_step(&self) -> u64 {
        self.ticks_per_step
    }

    /// The master time of a step boundary.
    #[must_use]
    pub const fn time(&self, steps: Steps) -> Time {
        steps.to_time(self.ticks_per_step)
    }

    /// The domain of a clock at `hz` on this master (a rational when `hz` does not divide it); `None` for 0 Hz.
    #[must_use]
    pub const fn domain(&self, hz: u64) -> Option<ClockDomain> {
        ClockDomain::from_hz(self.master_hz, hz)
    }

    /// The step clock's domain.
    #[must_use]
    pub const fn step_domain(&self) -> ClockDomain {
        ClockDomain {
            num: self.ticks_per_step,
            den: 1,
            gate: GateReasons::OPEN,
        }
    }
}

/// Why a clock domain's gate is held. The gate is open only when no reason holds it: a DSP can be stopped by the SoC's
/// clock control, an interface hold and its own `IDLE` at once, and a single flag would restart it too early.
///
/// Bits 0..=7 are the generic reasons below, bits 8..=15 a node crate's ([`GateReasons::node`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Default)]
pub struct GateReasons(pub u16);

impl GateReasons {
    /// No reason: the gate is open.
    pub const OPEN: GateReasons = GateReasons(0);
    /// A clock-control register stopped the domain (a SoC stopping its MCU).
    pub const CLOCK_CONTROL: GateReasons = GateReasons(1 << 0);
    /// An interface holds the processor (a DSP held by its MCU interface).
    pub const HOLD: GateReasons = GateReasons(1 << 1);
    /// The processor's own idle instruction.
    pub const IDLE: GateReasons = GateReasons(1 << 2);
    /// Held in reset.
    pub const RESET: GateReasons = GateReasons(1 << 3);
    /// Its power domain is off.
    pub const POWER: GateReasons = GateReasons(1 << 4);

    /// A node crate's reason `n` (0..=7), bit `8 + n`; `None` past 7.
    #[must_use]
    pub const fn node(n: u8) -> Option<GateReasons> {
        if n < 8 { Some(GateReasons(1 << (8 + n))) } else { None }
    }

    /// Whether no reason holds the gate.
    #[must_use]
    pub const fn is_open(self) -> bool {
        self.0 == 0
    }

    /// Whether any bit of `reason` holds the gate.
    #[must_use]
    pub const fn holds(self, reason: GateReasons) -> bool {
        self.0 & reason.0 != 0
    }

    /// Add a reason.
    pub fn hold(&mut self, reason: GateReasons) {
        self.0 |= reason.0;
    }

    /// Remove a reason; the gate opens when the last one goes.
    pub fn release(&mut self, reason: GateReasons) {
        self.0 &= !reason.0;
    }
}

impl fmt::Debug for GateReasons {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        // bit 5 is reserved for a debugger's halt; no model raises it
        const NAMES: [&str; 6] = ["clock-control", "hold", "idle", "reset", "power", "debug"];
        if self.is_open() {
            return f.write_str("GateReasons(open)");
        }
        f.write_str("GateReasons(")?;
        let mut first = true;
        for bit in 0..16u16 {
            if self.0 & (1 << bit) == 0 {
                continue;
            }
            if !first {
                f.write_str("|")?;
            }
            first = false;
            match NAMES.get(usize::from(bit)) {
                Some(n) => f.write_str(n)?,
                None => write!(f, "node{}", bit.saturating_sub(8))?,
            }
        }
        f.write_str(")")
    }
}

/// A clock domain: one domain tick is exactly `num / den` master ticks, with a gate.
///
/// The ratio is reduced at construction, so two domains of one rate compare equal. Arithmetic is exact and saturates at
/// [`Time::NEVER`]: in 64 bits where the product fits, as it does for every clock and count a machine meets, and with
/// 128-bit intermediates past that (a browser's 128-bit division is a library routine, on every lead of the 6230's MCU).
/// Whether it fits is [`mul_fits`]'s leading zeros, not `checked_mul`, which takes a 128-bit multiply in a browser.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct ClockDomain {
    num: u64,
    den: u64,
    /// Why the domain is stopped ([`GateReasons::OPEN`] when running).
    pub gate: GateReasons,
}

const fn gcd(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a
}

impl ClockDomain {
    /// A domain whose tick is `num / den` master ticks; `None` when either is zero.
    #[must_use]
    pub const fn new(num: u64, den: u64) -> Option<ClockDomain> {
        if num == 0 || den == 0 {
            return None;
        }
        let g = gcd(num, den);
        Some(ClockDomain {
            num: num / g,
            den: den / g,
            gate: GateReasons::OPEN,
        })
    }

    /// The domain of a clock at `hz` on a master at `master_hz`; `None` when either is zero.
    #[must_use]
    pub const fn from_hz(master_hz: u64, hz: u64) -> Option<ClockDomain> {
        ClockDomain::new(master_hz, hz)
    }

    /// The reduced ratio `(num, den)`.
    #[must_use]
    pub const fn ratio(&self) -> (u64, u64) {
        (self.num, self.den)
    }

    /// Replaces the rate (a PLL relocked), keeping the gate; `false` and no change when either is zero.
    pub fn set_rate(&mut self, num: u64, den: u64) -> bool {
        match ClockDomain::new(num, den) {
            Some(d) => {
                self.num = d.num;
                self.den = d.den;
                true
            }
            None => false,
        }
    }

    /// The master time of domain edge `e` (1-based, counted from `t0`): `t0 + ceil(e · num / den)`.
    #[must_use]
    pub fn edge_time(&self, t0: Time, e: u64) -> Time {
        let off = match mul_fits(e, self.num) {
            Some(n) => n.div_ceil(self.den),
            None => match u64::try_from((u128::from(e) * u128::from(self.num)).div_ceil(u128::from(self.den))) {
                Ok(o) => o,
                Err(_) => return Time::NEVER,
            },
        };
        t0.saturating_add(off)
    }

    /// The domain edges arrived by master time `t`, counting from `t0`: `floor((t − t0) · den / num)`; zero before
    /// `t0`.
    #[must_use]
    pub fn edges_by(&self, t0: Time, t: Time) -> u64 {
        if t.0 <= t0.0 {
            return 0;
        }
        let dt = t.0 - t0.0;
        match mul_fits(dt, self.den) {
            Some(n) => n / self.num,
            None => u64::try_from(u128::from(dt) * u128::from(self.den) / u128::from(self.num)).unwrap_or(u64::MAX),
        }
    }
}

/// A closed-form edge schedule in exact integer arithmetic: a timer counting a sleep-clock input in machine ticks.
///
/// Input edge `e` (1-based since the epoch `t0`) arrives at machine tick `t0 + ceil(e·clk_m/clk_in)`, so by tick `now`
/// `floor((now − t0)·clk_in/clk_m)` have arrived. **The products are 64-bit and wrap** past 2^64 (after
/// `2^64 / clk_in` machine ticks, 250 days at 26 MHz and 32 kHz). The wrap is kept: a model using this keeps the
/// recorded value at every tick, including those the wrap gets wrong.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct CeilEdgeSchedule {
    /// The epoch, in machine ticks.
    pub t0: u64,
    /// The machine clock, Hz (the board's step rate).
    pub clk_m: NonZeroU64,
    /// The input clock, Hz (32,768 for a sleep clock).
    pub clk_in: NonZeroU64,
}

impl CeilEdgeSchedule {
    /// The edges arrived by `now`; the product wraps.
    #[must_use]
    pub const fn edges_by(&self, now: u64) -> u64 {
        if now > self.t0 {
            (now - self.t0).wrapping_mul(self.clk_in.get()) / self.clk_m.get()
        } else {
            0
        }
    }

    /// The time of edge `e`; the arithmetic wraps.
    #[must_use]
    pub const fn edge_at(&self, e: u64) -> u64 {
        self.t0
            .wrapping_add(e.wrapping_mul(self.clk_m.get()).wrapping_add(self.clk_in.get() - 1) / self.clk_in.get())
    }
}

/// `a × b` when it fits 64 bits; equals `u64::checked_mul` for every pair. It takes the plain product when the
/// operands' widths leave room, as they do for a clock's products: in wasm, `checked_mul` and `saturating_mul` check
/// overflow with a 128-bit library multiply (`__multi3`), a call whenever an operand may be 2 or more.
#[inline(always)]
#[must_use]
pub const fn mul_fits(a: u64, b: u64) -> Option<u64> {
    if a.leading_zeros() + b.leading_zeros() >= u64::BITS {
        Some(a.wrapping_mul(b))
    } else {
        a.checked_mul(b)
    }
}

/// `a × b` saturating; equals `u64::saturating_mul` for every pair, by [`mul_fits`].
#[inline(always)]
#[must_use]
pub const fn mul_sat(a: u64, b: u64) -> u64 {
    match mul_fits(a, b) {
        Some(p) => p,
        None => u64::MAX,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    /// [`mul_fits`] and [`mul_sat`] equal `checked_mul` and `saturating_mul` at the edges of 32 and 64 bits and over
    /// operands of every width, so the widths' sum falls on both sides of 64.
    #[test]
    fn the_products_are_checked_muls() {
        let edges = [
            0u64,
            1,
            2,
            18,
            90,
            0xFFFF_FFFF,
            0x1_0000_0000,
            0x1_0000_0001,
            0x7FFF_FFFF_FFFF_FFFF,
            0x8000_0000_0000_0000,
            u64::MAX - 1,
            u64::MAX,
        ];
        let mut x: u64 = 0x2545_F491_4F6C_DD1D;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        let mut pairs: alloc::vec::Vec<(u64, u64)> = edges.iter().flat_map(|&a| edges.map(|b| (a, b))).collect();
        for _ in 0..100_000 {
            let (a, b) = (next() >> (next() % 64), next() >> (next() % 64));
            pairs.push((a, b));
        }
        for (a, b) in pairs {
            assert_eq!(mul_fits(a, b), a.checked_mul(b), "{a} x {b}");
            assert_eq!(mul_sat(a, b), a.saturating_mul(b), "{a} x {b}");
        }
    }

    /// A test master: a common multiple of a 26 MHz reference and the clocks beside it, 90 ticks a step.
    const MASTER_HZ: u64 = 2_340_000_000;

    #[test]
    fn a_master_divides_every_clock_it_is_a_multiple_of() {
        for hz in [26_000_000u64, 13_000_000, 117_000_000, 130_000_000] {
            assert_eq!(MASTER_HZ % hz, 0, "{hz}");
        }
        // a radio's quarter-bit (270.833 kHz × 4 = 1.0833 MHz → 2,160 ticks) and frame (4.615 ms) are whole too
        assert_eq!(MASTER_HZ * 6 / 1_625_000 / 4, 2_160);
        assert_eq!(MASTER_HZ * 60 / 13_000, 10_800_000);
        assert_eq!(Steps(1).to_time(MASTER_HZ / 26_000_000), Time(90));
        assert_eq!(Steps(u64::MAX).to_time(90), Time::NEVER);
    }

    /// A time base exists only when the master is a whole multiple of the step rate; its domains are the master's.
    #[test]
    fn a_time_base_is_checked_where_it_is_made() {
        // a test board: a 38.4 MHz reference on a 2.496 GHz master, 65 ticks a step
        const BOARD: TimeBase = TimeBase::new(2_496_000_000, 38_400_000).expect("the step rate divides the master");
        assert_eq!(
            (BOARD.master_hz(), BOARD.step_hz(), BOARD.ticks_per_step()),
            (2_496_000_000, 38_400_000, 65)
        );
        assert_eq!(BOARD.time(Steps(3)), Time(195));
        assert_eq!(BOARD.time(Steps(u64::MAX)), Time::NEVER);
        assert_eq!(BOARD.step_domain().ratio(), (65, 1));
        assert_eq!(BOARD.domain(38_400_000), Some(BOARD.step_domain()));
        assert!(BOARD.step_domain().gate.is_open());
        // a clock that divides the master is integral, one that does not is a rational of it, none at 0 Hz
        assert_eq!(BOARD.domain(26_000_000).map(|d| d.ratio()), Some((96, 1)));
        assert_eq!(BOARD.domain(32_768).map(|d| d.ratio()), Some((609_375, 8)));
        assert_eq!(BOARD.domain(0), None);
        // no time base: a rate of zero, a step rate that does not divide the master (38.4 MHz on 2.34 GHz is 60.9375)
        assert_eq!(TimeBase::new(0, 1), None);
        assert_eq!(TimeBase::new(1, 0), None);
        assert_eq!(TimeBase::new(2_340_000_000, 38_400_000), None);
        assert_eq!(TimeBase::new(7, 7).map(|t| t.ticks_per_step()), Some(1));
        assert_ne!(TimeBase::new(180, 2), TimeBase::new(90, 1));
    }

    #[test]
    fn domain_arithmetic_is_exact() {
        let sys = ClockDomain::from_hz(MASTER_HZ, 26_000_000).unwrap();
        assert_eq!(sys.ratio(), (90, 1));
        assert_eq!(sys.edge_time(Time::ZERO, 5), Time(450));
        assert_eq!(sys.edges_by(Time::ZERO, Time(449)), 4);
        assert_eq!(sys.edges_by(Time::ZERO, Time(450)), 5);

        // 32,768 Hz: 71,411.1328125 master ticks per edge, reduced to 9,140,625 / 128
        let rtc = ClockDomain::from_hz(MASTER_HZ, 32_768).unwrap();
        assert_eq!(rtc.ratio(), (9_140_625, 128));
        // edge e at ceil(e · 9140625 / 128); no drift after a second's worth of edges
        assert_eq!(rtc.edge_time(Time::ZERO, 1), Time(71_412));
        assert_eq!(rtc.edge_time(Time::ZERO, 32_768), Time(MASTER_HZ));
        assert_eq!(rtc.edges_by(Time::ZERO, Time(MASTER_HZ)), 32_768);
        assert_eq!(rtc.edges_by(Time::ZERO, Time(MASTER_HZ - 1)), 32_767);
        for e in [1u64, 2, 3, 1000, 32_767, 1 << 40] {
            let t = rtc.edge_time(Time(7), e);
            assert_eq!(rtc.edges_by(Time(7), t), e, "edge {e} arrives at its own time");
            assert_eq!(rtc.edges_by(Time(7), Time(t.0 - 1)), e - 1, "and not a tick earlier");
        }
        assert!(ClockDomain::new(0, 1).is_none() && ClockDomain::new(1, 0).is_none());
    }

    /// The 64-bit path where the product fits and the 128-bit one past it give the 128-bit arithmetic's edges: around
    /// each product's limit, both ways, and at the extremes of the counts, the times and the ratios.
    #[test]
    fn the_products_take_128_bits_only_past_64() {
        let wide_time = |d: &ClockDomain, t0: Time, e: u64| {
            let (num, den) = d.ratio();
            let off = (u128::from(e) * u128::from(num)).div_ceil(u128::from(den));
            u64::try_from(off).map_or(Time::NEVER, |o| t0.saturating_add(o))
        };
        let wide_by = |d: &ClockDomain, t0: Time, t: Time| {
            if t.0 <= t0.0 {
                return 0;
            }
            let (num, den) = d.ratio();
            u64::try_from(u128::from(t.0 - t0.0) * u128::from(den) / u128::from(num)).unwrap_or(u64::MAX)
        };
        for (num, den) in [
            (90, 1),
            (9_140_625, 128),
            (360, 19),
            (45, 19),
            (u64::MAX, 3),
            (7, u64::MAX),
            (u64::MAX - 1, u64::MAX),
            (1, 1),
        ] {
            let d = ClockDomain::new(num, den).unwrap();
            let (n, dn) = d.ratio();
            let fits = u64::MAX / n;
            for e in [
                0,
                1,
                2,
                fits - 1,
                fits,
                fits.saturating_add(1),
                fits.saturating_add(2),
                u64::MAX / 2,
                u64::MAX,
            ] {
                for t0 in [Time::ZERO, Time(7), Time(u64::MAX - 10)] {
                    assert_eq!(
                        d.edge_time(t0, e),
                        wide_time(&d, t0, e),
                        "edge_time {num}/{den}: edge {e} from {t0:?}"
                    );
                }
            }
            let fits = u64::MAX / dn;
            for t in [
                0,
                1,
                fits - 1,
                fits,
                fits.saturating_add(1),
                fits.saturating_add(9),
                u64::MAX - 1,
                u64::MAX,
            ] {
                for t0 in [Time::ZERO, Time(7)] {
                    assert_eq!(
                        d.edges_by(t0, Time(t)),
                        wide_by(&d, t0, Time(t)),
                        "edges_by {num}/{den}: by {t} from {t0:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn gate_reasons_open_only_when_all_are_released() {
        let mut g = GateReasons::OPEN;
        g.hold(GateReasons::CLOCK_CONTROL);
        g.hold(GateReasons::HOLD);
        g.hold(GateReasons::IDLE);
        g.release(GateReasons::HOLD);
        assert!(!g.is_open(), "IDLE and the clock control still hold it");
        g.release(GateReasons::CLOCK_CONTROL);
        g.release(GateReasons::IDLE);
        assert!(g.is_open());
        assert_eq!(GateReasons::node(0), Some(GateReasons(0x100)));
        assert_eq!(GateReasons::node(8), None);
        assert_eq!(
            format!("{:?}", GateReasons(0x103)),
            "GateReasons(clock-control|hold|node0)"
        );
    }

    #[test]
    fn edge_schedule_is_the_arithmetic_of_record() {
        // clk_m 26 MHz, clk_in 32,768 Hz: 793.457 machine ticks per edge
        let s = CeilEdgeSchedule {
            t0: 1000,
            clk_m: NonZeroU64::new(26_000_000).unwrap(),
            clk_in: NonZeroU64::new(32_768).unwrap(),
        };
        assert_eq!(s.edges_by(1000), 0);
        assert_eq!(s.edges_by(999), 0);
        assert_eq!(s.edge_at(1), 1000 + 794);
        assert_eq!(s.edges_by(1000 + 793), 0);
        assert_eq!(s.edges_by(1000 + 794), 1);
        assert_eq!(s.edge_at(32_768), 1000 + 26_000_000);
        // the u64 products wrap: past 2^64 / clk_in ticks the count is the wrapped one, not the true one
        let far = s.t0 + (u64::MAX / 32_768) + 10;
        let wrapped = (far - s.t0).wrapping_mul(32_768) / 26_000_000;
        assert_eq!(s.edges_by(far), wrapped);
        assert!(
            wrapped < 1_000_000,
            "the wrapped count is small: the wrapping arithmetic is kept"
        );
    }
}
