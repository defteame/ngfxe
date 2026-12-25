// SPDX-License-Identifier: MPL-2.0

//! A phone's battery as its power chip meets it ([`Pack`]): what the converter reads on VBAT, and the current the gauge
//! measures.
//!
//! With no charge chosen the pack is full and never drains: VBAT reads what the board records at rest. While the
//! charge switch passes the charger's current the terminal voltage stands above that by the current times the pack's
//! internal resistance, so a charging loop finds a full pack and shortens the switch's duty. The gauge reads the
//! charger's mean current into the battery; the phone's own draw is taken as none \[S\], as for a pack that never
//! drains.
//!
//! With a charge chosen a [`Battery`] stands behind the converter: it drains by the phone's draw, fills from the
//! charger, and VBAT and the gauge follow it. Its last percent falls from the cell's own curve to the pack's cut-off,
//! 3.1 V when it is empty: the BL-5C is "4.2V charging. 3.1V cut-off" (RH-12 System Module p. 20) **\[C\]**, the
//! straight fall over that percent \[S\].

use alloc::format;
use alloc::string::String;

use crate::battery::{Battery, BatteryConfig};
use crate::scale::Scale;
use crate::wire::{BatteryWire, ChargeSwitch};

/// The charge below which the pack falls to its cut-off, millionths of a full one \[S\].
const KNEE_PPM: u32 = 10_000;
/// What the cell's own curve ends at when it is empty, less the pack's cut-off, mV.
const TO_CUT_OFF_MV: u32 = 3_300 - 3_100;

/// How far the pack stands below its cell's own curve, mV.
fn below_curve(cell: &Battery) -> u32 {
    let left = cell.soc_ppm().min(KNEE_PPM);
    TO_CUT_OFF_MV * (KNEE_PPM - left) / KNEE_PPM
}

/// The voltage between the terminals with `ma` flowing into the pack, mV.
fn terminal_mv(cell: &Battery, ma: i32) -> u32 {
    cell.terminal_mv(ma).saturating_sub(below_curve(cell))
}

/// The voltage at rest, mV.
fn at_rest_mv(cell: &Battery) -> u32 {
    cell.ocv_mv() - below_curve(cell)
}

/// The pack behind the power chip.
#[derive(Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Pack {
    scale: Scale,
    wire: BatteryWire,
    /// Counts on VBAT while the charge switch is closed, for a pack that stays full.
    rise: u16,
    /// The pack's type name and its capacity in mAh, for the run's lines on a chosen charge.
    label: (&'static str, u32),
    cell: Option<Battery>,
}

impl Pack {
    /// A full pack that never drains, of `r_int_mohm` mΩ, behind a charger that reads `ichar_on` on ICHAR while the
    /// charge switch is closed.
    #[must_use]
    pub fn full(scale: Scale, ichar_on: u16, r_int_mohm: u32) -> Pack {
        let charger_ma = scale.ichar_ma(ichar_on);
        Pack {
            scale,
            wire: BatteryWire { charger_ma, load_ma: 0 },
            // mA × mΩ is µV
            rise: (charger_ma * r_int_mohm)
                .checked_div(scale.vbat_uv_per_count)
                .unwrap_or(0) as u16,
            label: ("", 0),
            cell: None,
        }
    }

    /// The pack `name` as a cell that drains and fills, from the charge `p` gives at `now`, behind the same charger;
    /// `ticks_per_second` is the clock's.
    #[must_use]
    pub fn charged(
        name: &'static str,
        scale: Scale,
        ichar_on: u16,
        p: &BatteryConfig,
        ticks_per_second: u64,
        now: u64,
    ) -> Pack {
        Pack {
            wire: BatteryWire {
                charger_ma: scale.ichar_ma(ichar_on),
                load_ma: p.load_ma,
            },
            label: (name, p.capacity_mah),
            cell: Some(Battery::new(p, ticks_per_second, now)),
            ..Pack::full(scale, ichar_on, p.r_int_mohm)
        }
    }

    /// VBAT's conversion at `now`, `stored` the reading the board records at rest.
    pub fn vbat(&mut self, now: u64, stored: u16, sw: ChargeSwitch) -> u16 {
        match self.cell.as_mut() {
            Some(cell) => {
                cell.advance(now, self.wire.ma(sw, false));
                self.scale.vbat_count(terminal_mv(cell, self.wire.ma(sw, true)))
            }
            None if sw.closed => stored.saturating_add(self.rise),
            None => stored,
        }
    }

    /// The charge current is about to change, or a run ends: `sw` held until `now`.
    pub fn note(&mut self, now: u64, sw: ChargeSwitch) {
        if let Some(cell) = self.cell.as_mut() {
            self.wire.on_charge(cell, now, sw);
        }
    }

    /// The current out of the battery, mA, the charger's its mean over the switch's cycle; negative into it.
    #[must_use]
    pub fn out_ma(&self, sw: ChargeSwitch) -> i32 {
        -self.wire.ma(sw, false)
    }

    /// The voltage between the pack's terminals, mV, `stored` the reading the board records at rest. A pack with a
    /// charge gives it as of its last conversion or change of current.
    #[must_use]
    pub fn millivolts(&self, stored: u16, sw: ChargeSwitch) -> u32 {
        match self.cell.as_ref() {
            Some(cell) => terminal_mv(cell, self.wire.ma(sw, true)),
            None if sw.closed => self.scale.vbat_mv(stored.saturating_add(self.rise)),
            None => self.scale.vbat_mv(stored),
        }
    }

    /// The cell, where a charge was chosen.
    #[must_use]
    pub const fn cell(&self) -> Option<&Battery> {
        self.cell.as_ref()
    }

    /// The cell for its state's visit, where a charge was chosen.
    pub const fn cell_mut(&mut self) -> Option<&mut Battery> {
        self.cell.as_mut()
    }

    /// The run's opening line on a chosen charge; `None` for a pack that stays full.
    #[must_use]
    pub fn line(&self) -> Option<String> {
        let cell = self.cell.as_ref()?;
        let soc = cell.soc_permille();
        Some(format!(
            "battery   {} {} mAh Li-ion cell at {}.{}% (OCV {} mV), charged at {} mA by the charger, {} mA drawn while \
             on [S model: ngfxe-part-power]",
            self.label.0,
            self.label.1,
            soc / 10,
            soc % 10,
            at_rest_mv(cell),
            self.wire.charger_ma,
            self.wire.load_ma
        ))
    }

    /// A run's last line on a chosen charge, the cell taken to `now` under `sw`; `None` for a pack that stays full.
    pub fn end_line(&mut self, now: u64, sw: ChargeSwitch) -> Option<String> {
        self.note(now, sw);
        let cell = self.cell.as_ref()?;
        let soc = cell.soc_permille();
        // mA times ticks in tenths of a mAh, to the nearest
        let mah = |q: u64| {
            let hour = cell.ticks_per_second() * 3_600;
            let tenths = (u128::from(q) * 10 + u128::from(hour) / 2) / u128::from(hour);
            format!("{}.{}", tenths / 10, tenths % 10)
        };
        Some(format!(
            "battery   {}.{}% (OCV {} mV) at the end; {} mAh in, {} mAh out",
            soc / 10,
            soc % 10,
            at_rest_mv(cell),
            mah(cell.in_q()),
            mah(cell.out_q())
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The 6230's lines.
    const S: Scale = Scale {
        vbat_uv: 2_500_000,
        vbat_uv_per_count: 2_874,
        ichar_ua: 0,
        ichar_ua_per_count: 1_329,
    };
    const HZ: u64 = 1_000;
    const HOUR: u64 = 3_600 * HZ;
    const IDLE: ChargeSwitch = ChargeSwitch {
        closed: false,
        avg_q8: 0,
        powered_on: true,
    };
    const CHARGING: ChargeSwitch = ChargeSwitch {
        closed: true,
        avg_q8: 256,
        powered_on: true,
    };

    fn pack(permille: u32) -> Pack {
        let p = BatteryConfig {
            capacity_mah: 850,
            soc_permille: permille,
            r_int_mohm: 150,
            load_ma: 15,
        };
        Pack::charged("BL-5C", S, 0x0199, &p, HZ, 0)
    }

    /// The 6230's pack, full at rest at 4.18 V, past the 4195 mV its firmware charges to while the charger's 543 mA
    /// flow; the gauge reads the charger's mean alone.
    #[test]
    fn a_full_pack_rises_while_it_is_charged_and_never_drains() {
        let mut p = Pack::full(S, 0x0199, 150);
        assert_eq!(
            (p.vbat(0, 0x0248, IDLE), p.vbat(100 * HOUR, 0x0248, IDLE)),
            (0x0248, 0x0248)
        );
        assert_eq!(
            (p.millivolts(0x0248, IDLE), p.millivolts(0x0248, CHARGING)),
            (4_178, 4_259)
        );
        assert_eq!(p.vbat(0, 0x0248, CHARGING), 0x0248 + 28);
        let half = ChargeSwitch {
            avg_q8: 128,
            ..CHARGING
        };
        assert_eq!((p.out_ma(IDLE), p.out_ma(half)), (0, -271));
        assert_eq!(p.end_line(200 * HOUR, IDLE), None);
        assert_eq!((p.cell(), p.line()), (None, None));
    }

    /// A pack with a charge: VBAT falls as the phone draws and rises as the charger fills it; the gauge reads the draw
    /// less the charger's mean.
    #[test]
    fn a_charged_pack_drains_and_fills() {
        let mut p = pack(500);
        let at_rest = p.vbat(0, 0x0248, IDLE);
        assert_eq!(at_rest, S.vbat_count(3_820 - 2), "3.82 V less 15 mA through 150 mOhm");
        assert_eq!((p.out_ma(IDLE), p.out_ma(CHARGING)), (15, 15 - 543));
        // ten hours of the draw: 150 of 850 mAh
        let drained = p.vbat(10 * HOUR, 0x0248, IDLE);
        assert!(drained < at_rest);
        assert_eq!(p.cell().unwrap().soc_permille(), 323);
        // an hour of charging puts 528 mAh back
        p.note(10 * HOUR, IDLE);
        let filling = p.vbat(11 * HOUR, 0x0248, CHARGING);
        assert_eq!(p.cell().unwrap().soc_permille(), 944);
        assert!(filling > at_rest);
        assert_eq!(p.millivolts(0x0248, CHARGING), p.cell().unwrap().terminal_mv(528));
        assert_eq!(
            p.end_line(11 * HOUR, CHARGING).unwrap(),
            "battery   94.4% (OCV 4118 mV) at the end; 528.0 mAh in, 150.0 mAh out"
        );
    }

    /// The lines a run prints.
    #[test]
    fn a_chosen_charge_is_told() {
        assert_eq!(
            pack(505).line().unwrap(),
            "battery   BL-5C 850 mAh Li-ion cell at 50.5% (OCV 3822 mV), charged at 543 mA by the charger, 15 mA drawn \
             while on [S model: ngfxe-part-power]"
        );
    }

    /// The last percent falls from the cell's curve to the pack's 3.1 V; above it the curve stands alone.
    #[test]
    fn the_last_percent_falls_to_the_cut_off() {
        let off = ChargeSwitch::default();
        let at = |permille: u32| pack(permille).millivolts(0, off);
        assert_eq!(
            [50, 11, 10, 5, 4, 1, 0].map(at),
            [3_550, 3_355, 3_350, 3_225, 3_200, 3_125, 3_100]
        );
        assert!(pack(5).line().unwrap().contains(" at 0.5% (OCV 3225 mV)"));
    }

    /// A phone that is off draws nothing; an empty pack stays empty.
    #[test]
    fn off_it_keeps_its_charge_and_empty_it_stays_empty() {
        let off = ChargeSwitch::default();
        let mut p = pack(500);
        p.note(100 * HOUR, off);
        assert_eq!(p.cell().unwrap().soc_permille(), 500);
        let mut p = pack(1);
        p.note(100 * HOUR, IDLE);
        assert_eq!((p.cell().unwrap().soc_permille(), p.millivolts(0, off)), (0, 3_100));
    }
}
