// SPDX-License-Identifier: MPL-2.0

//! The sleep clock's meter (LLE mode): `CTSISCFMTR`, `CTSISCFMR` and bit 9 of `CTSIMCUCCSR2`.
//!
//! One program uses it: the power-up self-test of a two-node phone's modem (its version 4.55.01, `0x01191C54`). It
//! writes 2 to `CTSISCFMTR`, sets bit 9 of `CTSIMCUCCSR2` and waits for the source `0x410`. That interrupt's handler
//! (`0x01191C34`) reads `CTSISCFMR`, acknowledges and masks the source and clears bit 9 through `CTSIMCUCCCR2`. The
//! test passes on 395 to 398 and is tried ten times \[C:fw\].
//!
//! A sleep clock period is 396.7 system clocks of 13 MHz. So the meter counts the system clocks from the first sleep
//! clock edge after its clock is turned on to the n-th, n what `CTSISCFMTR` holds: with 2, one period. That fits the
//! one value written; two periods of a 6.5 MHz clock would fit it as well \[S\]. The measurement ends once: the next
//! begins when the clock is turned on again \[S\]. No other build read writes `CTSISCFMTR`, so on the other phones the
//! meter never runs.

use super::*;

/// The meter's source, group 3 bit 8: a measurement ended \[C:fw\].
pub const IRQ_SLEEP_METER: u32 = 0x410;
/// Bit 9 of `CTSIMCUCCSR2/CCCR2`: the meter's clock \[C:fw\].
const CLOCK: u16 = 0x0200;
/// `CTSISCFMR`'s and `CTSISCFMTR`'s slots of the DSP half's latches.
const RESULT: usize = 0x122 >> 1;
const EDGES: usize = 0x124 >> 1;
/// In `CTSISCFMR`'s word, which holds the measurement while it runs: it runs, and the sleep clock edges left are the
/// bits below. A read of the register then gives 0 \[S\].
const RUNS: u16 = 0x8000;

/// What `CTSISCFMR` reads with `word` in its slot: 0 while a measurement runs.
pub(super) const fn result(word: u16) -> u16 {
    if word & RUNS != 0 { 0 } else { word }
}

impl Ctsi {
    /// The meter's word, and the edges `CTSISCFMTR` asks for; both 0 with no DSP half.
    fn meter(&self) -> (u16, u16) {
        self.lle
            .as_deref()
            .map_or((0, 0), |h| (h.latch[RESULT], h.latch[EDGES]))
    }

    fn set_meter(&mut self, word: u16) {
        if let Some(h) = self.lle.as_deref_mut() {
            h.latch[RESULT] = word;
        }
    }

    /// The sleep clock edges left to the measurement's end, `u64::MAX` with none running.
    pub(super) fn meter_left(&self) -> u64 {
        match self.meter().0 {
            w if w & RUNS != 0 => u64::from(w & !RUNS),
            _ => u64::MAX,
        }
    }

    /// `CTSISCFMR`'s read.
    pub(super) fn scfmr_rd(&mut self, _: &Access, _: &mut Effects) -> u32 {
        u32::from(result(self.meter().0))
    }

    /// `CTSIMCUCCSR2`'s write: bit 9 turned on starts a measurement where `CTSISCFMTR` holds a count.
    pub(super) fn cc2_set_lle(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        let on = v as u16 & !self.cc2 & CLOCK != 0;
        self.cc2_set(a, fx, v);
        let edges = self.meter().1;
        if on && edges != 0 {
            // the edges so far are the past's
            self.sync(clock::ticks(a.time), fx);
            self.set_meter(RUNS | edges.min(!RUNS));
        }
    }

    /// `CTSIMCUCCCR2`'s write: bit 9 turned off stops a measurement, which then has no result.
    pub(super) fn cc2_clr_lle(&mut self, a: &Access, fx: &mut Effects, v: u32) {
        if v as u16 & CLOCK != 0 && self.meter_left() != u64::MAX {
            // one that ended before this access keeps its result
            self.sync(clock::ticks(a.time), fx);
            if self.meter_left() != u64::MAX {
                self.set_meter(0);
            }
        }
        self.cc2_clr(a, fx, v);
    }

    /// The meter over the `edges` sleep clock edges after edge `done`: at the last it counts, the result and the
    /// source.
    pub(super) fn meter_advance(&mut self, done: u64, edges: u64, fx: &mut Effects) {
        let left = self.meter_left();
        if left == u64::MAX {
            return;
        }
        if edges < left {
            self.set_meter(RUNS | (left - edges) as u16);
            return;
        }
        let end = done.wrapping_add(left);
        let first = end.wrapping_sub(u64::from(self.meter().1.min(!RUNS)).saturating_sub(1));
        let clocks = self.sys_clocks_by(self.edge_at(end)) - self.sys_clocks_by(self.edge_at(first));
        self.set_meter(clocks.min(u64::from(!RUNS)) as u16);
        fx.raise(NetId(IRQ_SLEEP_METER as u16));
    }

    /// The system clocks by machine tick `t`.
    fn sys_clocks_by(&self, t: u64) -> u64 {
        (u128::from(t) * u128::from(self.sys_hz) / u128::from(self.machine_hz.max(1))) as u64
    }
}
