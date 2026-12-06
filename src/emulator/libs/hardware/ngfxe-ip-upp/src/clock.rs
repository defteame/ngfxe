// SPDX-License-Identifier: MPL-2.0

//! The UPP boards' time base, the UPP node's tick and master time.
//!
//! [`TIME_BASE`] is a 2.34 GHz master with the 26 MHz system clock as the step. It is a constant here: these blocks
//! and their node count in it on their hot paths, where its 90 ticks a step must stay a compile-time divisor.
//!
//! The models count time in the node tick, one period of the 26 MHz system clock, and their saved state holds times
//! in that unit (the CTSI's edge epoch and next edge, the PLL's lock deadline). They convert only at the framework's
//! boundary, where [`Time`] is master ticks: an access's [`Access::time`](ngfxe_emu_core::Access) and a
//! [`Timed`](ngfxe_emu_core::Timed) model's due and advance.
//!
//! `Time = Steps × 90` at every step boundary ([`MASTER_PER_TICK`]), and an access happens at its step's `now`, so the
//! conversion is exact both ways \[D\].

use ngfxe_emu_core::{Time, TimeBase};

/// The UPP boards' time base. Every clock the boards know divides the 2.34 GHz master (26, 13, 117 and 130 MHz), and
/// the GSM quarter-bit (2,160 ticks) and the TDMA frame (10,800,000 ticks) are whole \[D\]. The public step is one
/// period of the 26 MHz system clock, the emulator's convention \[S\]. Every UPP board's clock graph states the same
/// base (`GSM_26MHZ` in `ngfxe-products-upp`); `ngfxe-node-upp`'s tests check that they agree.
pub const TIME_BASE: TimeBase = TimeBase::new(2_340_000_000, 26_000_000).expect("26 MHz divides 2.34 GHz");

/// The UPP boards' master frequency, 2.34 GHz.
pub const MASTER_HZ: u64 = TIME_BASE.master_hz();
/// The UPP boards' system clock, 26 MHz: one node tick, one public step.
pub const SYSCLK_HZ: u64 = TIME_BASE.step_hz();
/// Master ticks per UPP node tick: 90 (the 26 MHz system clock on the 2.34 GHz master base).
pub const MASTER_PER_TICK: u64 = TIME_BASE.ticks_per_step();

/// The node tick of master time `t`; [`Time::NEVER`] stays `u64::MAX`.
#[inline]
#[must_use]
pub const fn ticks(t: Time) -> u64 {
    if t.is_never() { u64::MAX } else { t.0 / MASTER_PER_TICK }
}

/// The master time of node tick `n`; `u64::MAX` (the tick's "never") is [`Time::NEVER`], and a product past it
/// saturates. It gives `saturating_mul`'s value for every `n` by a bound test and the plain product: in wasm,
/// `saturating_mul`'s overflow check is a 128-bit library multiply (`__multi3`), a call at every due a model converts.
#[inline]
#[must_use]
pub const fn time(n: u64) -> Time {
    if n <= u64::MAX / MASTER_PER_TICK {
        Time(n * MASTER_PER_TICK)
    } else {
        Time::NEVER
    }
}

/// The framework's products for the engines' clocks and periods, without the library call of `checked_mul` and
/// `saturating_mul` in wasm (the TDMA syncs at every device phase that reads the engine).
pub(crate) use ngfxe_emu_core::time::{mul_fits, mul_sat};

#[cfg(test)]
mod tests {
    use super::*;

    /// The UPP boards' base: every clock the boards know divides the master, and the radio's quarter-bit and frame
    /// are whole numbers of ticks.
    #[test]
    fn the_time_base_is_the_upp_boards() {
        assert_eq!((MASTER_HZ, SYSCLK_HZ, MASTER_PER_TICK), (2_340_000_000, 26_000_000, 90));
        for hz in [26_000_000u64, 13_000_000, 117_000_000, 130_000_000] {
            assert_eq!(MASTER_HZ % hz, 0, "{hz}");
        }
        // the GSM quarter-bit (270.833 kHz × 4 = 1.0833 MHz → 2,160 ticks) and the TDMA frame (4.615 ms)
        assert_eq!(MASTER_HZ * 6 / 1_625_000 / 4, 2_160);
        assert_eq!(MASTER_HZ * 60 / 13_000, 10_800_000);
        assert_eq!(TIME_BASE.time(ngfxe_emu_core::Steps(1)), Time(90));
        assert_eq!(TIME_BASE.step_domain().ratio(), (90, 1));
        // the 32,768 Hz sleep clock divides no base: 71,411.1328125 master ticks an edge, exactly 9,140,625 / 128
        assert_eq!(TIME_BASE.domain(32_768).map(|d| d.ratio()), Some((9_140_625, 128)));
    }

    #[test]
    fn the_conversion_is_exact_at_step_boundaries() {
        assert_eq!(MASTER_PER_TICK, 90);
        for n in [0u64, 1, 793, 794, 26_000_000, 1 << 40] {
            assert_eq!(ticks(time(n)), n);
        }
        assert_eq!(time(u64::MAX), Time::NEVER);
        assert_eq!(ticks(Time::NEVER), u64::MAX);
    }

    /// `time` is the saturating product at every edge.
    #[test]
    fn the_products_are_the_checked_ones() {
        let last = u64::MAX / MASTER_PER_TICK;
        for n in [
            0,
            1,
            2,
            26_000_000,
            last - 1,
            last,
            last + 1,
            last + 2,
            u64::MAX - 1,
            u64::MAX,
        ] {
            let want = if n == u64::MAX {
                Time::NEVER
            } else {
                Time(n.saturating_mul(MASTER_PER_TICK))
            };
            assert_eq!(time(n), want, "{n}");
        }
    }
}
