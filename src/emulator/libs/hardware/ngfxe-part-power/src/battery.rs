// SPDX-License-Identifier: MPL-2.0

//! The cell, in integer arithmetic.
//!
//! - The charge integrates the current through the cell in mA × machine ticks, clamped to empty and full.
//! - The open-circuit voltage follows a generic Li-ion (graphite / LiCoO₂) curve over the state of charge, up to
//!   4180 mV full \[S\]: the chemistry's shape, not a measured pack. Over the last percent it falls from the curve to
//!   the pack's cut-off, 3.1 V when the cell is empty **\[C\]**, in a straight line \[S\].
//! - The terminal voltage is OCV + I × R, R the internal resistance \[S\], so a closed charge switch reads higher than
//!   an open one (the pair the firmware's CSV/OSV measurement compares).
//! - The phone's own consumption is a constant draw while on \[S\].
//!
//! Every `u64` product and sum wraps at 2^64 (`wrapping_*`), so a loaded state outside the usual range (a charge above
//! full, a clock that overflows the capacity product) follows the same rules; no snapshot value indexes anything.

use ngfxe_emu_core::{Fidelity, Rung};
use ngfxe_emu_state::Visit;

/// VBAT's offset in the ROM calibration the firmware falls back on without PMM 7/0..7/3: 2581 mV at count 0 (06.34
/// `0x01708DA2`) **\[C\]**.
pub const VBAT_OFFSET_MV: u32 = 2581;
/// VBAT's scale, 2.6085 mV a count rounded to µV **\[C\]**.
pub const VBAT_UV_PER_LSB: u32 = 2608;
/// ICHAR's scale, 1.4174 mA a count rounded to µA (06.34 `0x01708DC4`) **\[C\]**.
pub const ICHAR_UA_PER_LSB: u32 = 1417;

/// The `battery` section's version.
pub const STATE_VERSION: u32 = 1;
/// The cell's section leaf (`battery` on the UPP node, a flat name its format keeps).
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("battery", STATE_VERSION);

/// Millivolts to a VBAT count, rounded, clamped to `0..=0x3FF`.
#[must_use]
pub fn vbat_raw(mv: u32) -> u16 {
    if mv <= VBAT_OFFSET_MV {
        return 0;
    }
    // ((mv - offset) * 1000 + uv / 2) / uv, all u32 (wraps for an absurd mv; kept).
    let raw = (mv - VBAT_OFFSET_MV)
        .wrapping_mul(1000)
        .wrapping_add(VBAT_UV_PER_LSB / 2)
        / VBAT_UV_PER_LSB;
    if raw > 0x3FF { 0x3FF } else { raw as u16 }
}

/// A VBAT count to millivolts.
#[must_use]
pub fn vbat_mv(raw: u16) -> u32 {
    VBAT_OFFSET_MV + (u32::from(raw) * VBAT_UV_PER_LSB + 500) / 1000
}

/// An ICHAR count to milliamps.
#[must_use]
pub fn ichar_ma(raw: u16) -> u32 {
    (u32::from(raw) * ICHAR_UA_PER_LSB + 500) / 1000
}

/// The open-circuit voltage over the state of charge, `(permille, mV)` **\[S\]**: a steep knee below 10 %, a long
/// plateau round 3.8 V, and the climb to the 4.18 V the firmware's constant-voltage phase aims at (`0x01111B24`). No
/// pack was measured.
const OCV: [(u32, u32); 12] = [
    (0, 3300),
    (50, 3550),
    (100, 3650),
    (200, 3720),
    (300, 3760),
    (400, 3790),
    (500, 3820),
    (600, 3860),
    (700, 3920),
    (800, 3990),
    (900, 4070),
    (1000, 4180),
];

/// The voltage of an empty cell, mV: the "nominal discharge cut-off voltage" Nokia gives for each pack the phones are
/// sold with, 3.1 V for all four: BLB-2 (NHM-7 System Module p. 24), BLD-3 (RM-37 p. 29), BL-5B (NPL-4/5 p. 35) and
/// BL-5C (RH-12 p. 20) **\[C\]**.
const CUT_OFF_MV: u32 = 3_100;
/// The charge below which the cell leaves the curve for its cut-off, millionths of a full one **\[S\]**.
const KNEE_PPM: u32 = 10_000;

/// The pack's configuration, which its node supplies: the board's facts and the `--battery` charge a scenario starts
/// from.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct BatteryConfig {
    /// The rated capacity, mAh (780 for the pack the RH-20 boards name).
    pub capacity_mah: u32,
    /// The state of charge the scenario starts at, ‰ (clamped to 1000).
    pub soc_permille: u32,
    /// The internal resistance, mΩ **\[S\]**.
    pub r_int_mohm: u32,
    /// The phone's own draw while it is on, mA **\[S\]**.
    pub load_ma: u32,
}

/// The cell, and its state visit: the `battery` section, version 1 — the pack's parameters, the clock and the full
/// charge as build facts, then the charge held, how far it has been integrated and the lifetime charge in and out.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Visit)]
pub struct Battery {
    #[fact("the pack's capacity")]
    capacity_mah: u32,
    #[fact("the charge the pack started at (--battery)")]
    soc_permille: u32,
    #[fact("the pack's internal resistance")]
    r_int_mohm: u32,
    #[fact("the phone's own draw")]
    load_ma: u32,
    #[fact("the machine clock")]
    tps: u64,
    #[fact("the pack's full charge")]
    full_q: u64,
    /// The charge held, mA × ticks.
    #[state]
    charge_q: u64,
    /// Integrated up to here.
    #[state]
    last: u64,
    /// The lifetime charge in, mA × ticks.
    #[state]
    in_q: u64,
    /// The lifetime charge out, mA × ticks.
    #[state]
    out_q: u64,
}

impl Battery {
    /// The model's fidelity: L1, its target (no bus device; nothing is timed beyond the integration).
    pub const FIDELITY: Fidelity = Fidelity {
        device: "battery",
        rung: Rung::L1,
        target: Rung::L1,
    };

    /// A cell: the charge `p.soc_permille` (clamped to 1000) of the capacity, integrated from `now`; `ticks_per_second`
    /// 0 is taken as 1.
    #[must_use]
    pub fn new(p: &BatteryConfig, ticks_per_second: u64, now: u64) -> Battery {
        let soc = p.soc_permille.min(1000);
        let tps = if ticks_per_second == 0 { 1 } else { ticks_per_second };
        // capacity_mah * 3600 * tps, then full_q / 1000 * soc_permille, in u64 wrapping at 2^64 (kept).
        let full_q = u64::from(p.capacity_mah).wrapping_mul(3600).wrapping_mul(tps);
        Battery {
            capacity_mah: p.capacity_mah,
            soc_permille: soc,
            r_int_mohm: p.r_int_mohm,
            load_ma: p.load_ma,
            tps,
            full_q,
            charge_q: (full_q / 1000).wrapping_mul(u64::from(soc)),
            last: now,
            in_q: 0,
            out_q: 0,
        }
    }

    /// Integrates from the last call to `now` with `ma` flowing into the cell (negative: out of it) the whole time,
    /// clamped to empty and full. A `now` at or before the last is a no-op.
    pub fn advance(&mut self, now: u64, ma: i32) {
        if now <= self.last {
            return;
        }
        let dt = now - self.last;
        self.last = now;
        if ma >= 0 {
            let dq = u64::from(ma.unsigned_abs()).wrapping_mul(dt);
            self.in_q = self.in_q.wrapping_add(dq);
            self.charge_q = if self.full_q.wrapping_sub(self.charge_q) < dq {
                self.full_q
            } else {
                self.charge_q.wrapping_add(dq)
            };
        } else {
            // -ma widened to i64, as u64, times dt
            let dq = (-i64::from(ma)).cast_unsigned().wrapping_mul(dt);
            self.out_q = self.out_q.wrapping_add(dq);
            self.charge_q = self.charge_q.saturating_sub(dq); // clamped at empty
        }
    }

    /// The state of charge, ‰: 0 for a cell with no capacity.
    #[must_use]
    pub fn soc_permille(&self) -> u32 {
        self.charge_q
            .wrapping_mul(1000)
            .checked_div(self.full_q)
            .map_or(0, |s| s as u32)
    }

    /// The charge held in millionths of a full one: 0 for a cell with no capacity.
    #[must_use]
    pub fn soc_ppm(&self) -> u32 {
        self.charge_q
            .checked_div(self.full_q / 1_000_000)
            .map_or(0, |s| s.min(1_000_000) as u32)
    }

    /// The open-circuit voltage at the present state of charge, mV: the curve, and over the last percent the fall to
    /// the cut-off.
    #[must_use]
    pub fn ocv_mv(&self) -> u32 {
        let left = self.soc_ppm().min(KNEE_PPM);
        self.curve_mv() - (OCV[0].1 - CUT_OFF_MV) * (KNEE_PPM - left) / KNEE_PPM
    }

    /// The curve at the present state of charge, mV: linear between its points.
    fn curve_mv(&self) -> u32 {
        let s = self.soc_permille();
        for i in 1..OCV.len() {
            let (s1, v1) = OCV[i];
            if s <= s1 {
                let (s0, v0) = OCV[i - 1];
                return v0 + (v1 - v0) * (s - s0) / (s1 - s0);
            }
        }
        OCV[OCV.len() - 1].1
    }

    /// The terminal voltage with `ma` flowing into the cell right now, mV: OCV + I × R, the product divided toward
    /// zero, 0 below zero.
    #[must_use]
    pub fn terminal_mv(&self, ma: i32) -> u32 {
        let v = i64::from(self.ocv_mv()) + i64::from(ma) * i64::from(self.r_int_mohm) / 1000;
        if v < 0 { 0 } else { v as u32 }
    }

    /// Machine ticks per second.
    #[must_use]
    pub const fn ticks_per_second(&self) -> u64 {
        self.tps
    }

    /// The charge held, mA × ticks.
    #[must_use]
    pub const fn charge_q(&self) -> u64 {
        self.charge_q
    }

    /// How far the cell has been integrated.
    #[must_use]
    pub const fn last(&self) -> u64 {
        self.last
    }

    /// The lifetime charge in, mA × ticks (the runner's end line prints it in mAh).
    #[must_use]
    pub const fn in_q(&self) -> u64 {
        self.in_q
    }

    /// The lifetime charge out, mA × ticks.
    #[must_use]
    pub const fn out_q(&self) -> u64 {
        self.out_q
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_curve_holds_at_every_point() {
        for &(s, v) in &OCV {
            let b = Battery::new(
                &BatteryConfig {
                    capacity_mah: 780,
                    soc_permille: s,
                    ..BatteryConfig::default()
                },
                1_000_000,
                0,
            );
            assert_eq!(b.soc_permille(), s);
            assert_eq!(b.curve_mv(), v);
            assert_eq!(b.ocv_mv(), if s == 0 { CUT_OFF_MV } else { v });
        }
    }

    #[test]
    fn a_cell_with_no_capacity_reads_empty() {
        let b = Battery::new(&BatteryConfig::default(), 0, 0);
        assert_eq!((b.soc_permille(), b.ocv_mv(), b.ticks_per_second()), (0, CUT_OFF_MV, 1));
    }
}
