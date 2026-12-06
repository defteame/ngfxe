// SPDX-License-Identifier: MPL-2.0

//! The runner's half of the battery scenario ([`BatteryWire`]): the current into the cell, the charge-change hook and
//! the ADC's VBAT query — the cell's own arithmetic.
//!
//! The cell sits behind the UEM: the charge switch decides the current into it, the phone draws its own while on, and
//! VBAT is read through the ADC at the moment of each conversion. Both hooks run inside UEM register writes and touch
//! only the cell (`docs/architecture/machine.md#ports`). The UEM's side of each call — whether its charge switch is
//! closed at this instant, the switch's averaged duty, whether it is in `PWR_ON` — is a pure reading of the UEM's state
//! (the switch's conduction rule); the UEM hands it in as a [`ChargeSwitch`], and nothing changes it while a hook runs
//! \[D\].

use crate::battery::{Battery, ichar_ma, vbat_raw};

/// What the UEM reports of its charge switch and power mode at the hook's `now`.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct ChargeSwitch {
    /// The switch passes current at this instant.
    pub closed: bool,
    /// The switch's duty averaged over its PWM period, in units of 1/256 (its `avg_q8`).
    pub avg_q8: u32,
    /// The UEM is in `PWR_ON`: the phone draws its own current.
    pub powered_on: bool,
}

/// The wiring between the cell, the charger and the phone's draw.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct BatteryWire {
    /// What the closed switch passes, mA (the board's charger-on ICHAR count through the ROM scale).
    pub charger_ma: u32,
    /// The phone's own draw while on, mA.
    pub load_ma: u32,
}

impl BatteryWire {
    /// The wire as the runner builds it: the charger's current from the board's charger-on ICHAR count, the draw from
    /// the board's pack.
    #[must_use]
    pub fn new(ichar_on: u16, load_ma: u32) -> BatteryWire {
        BatteryWire {
            charger_ma: ichar_ma(ichar_on),
            load_ma,
        }
    }

    /// The current into the cell, mA: the charger's through the switch — at this instant, or averaged over the
    /// switch's PWM — less the phone's draw while on, in `i32` casts and a wrapping `i32` subtraction (kept).
    #[must_use]
    pub fn ma(&self, sw: ChargeSwitch, instant: bool) -> i32 {
        let load = if sw.powered_on { self.load_ma as i32 } else { 0 };
        let into = if instant {
            if sw.closed { self.charger_ma as i32 } else { 0 }
        } else {
            (u64::from(self.charger_ma) * u64::from(sw.avg_q8) / 256) as i32
        };
        into.wrapping_sub(load)
    }

    /// The UEM is about to change the charge current (its charge note): the cell integrates to `now` at the averaged
    /// current under the old state. The runner calls it once more at the end of a run.
    pub fn on_charge(&self, cell: &mut Battery, now: u64, sw: ChargeSwitch) {
        cell.advance(now, self.ma(sw, false));
    }

    /// The ADC converts VBAT at `now` (channel 12, the UEM's ADC query): the cell integrates to `now` at the averaged
    /// current, then reads its terminal voltage at the instantaneous one, as a count.
    pub fn adc_vbat(&self, cell: &mut Battery, now: u64, sw: ChargeSwitch) -> u16 {
        cell.advance(now, self.ma(sw, false));
        vbat_raw(cell.terminal_mv(self.ma(sw, true)))
    }

    /// The ADC's hook for any channel: VBAT (`channel == vbat_channel`, 12 on the UEM) from the cell, every other
    /// channel the stored reading unchanged.
    pub fn adc(
        &self,
        cell: &mut Battery,
        now: u64,
        channel: u8,
        vbat_channel: u8,
        stored: u16,
        sw: ChargeSwitch,
    ) -> u16 {
        if channel == vbat_channel {
            self.adc_vbat(cell, now, sw)
        } else {
            stored
        }
    }
}
