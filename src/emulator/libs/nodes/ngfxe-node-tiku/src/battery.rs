// SPDX-License-Identifier: MPL-2.0

//! The battery behind the power chip: the board's pack, full, which never drains, as the power chip's converter reads
//! it.
//!
//! VBAT's reading at rest is the board's (its UEM setup's channel 12: a full cell). While the charger's current flows
//! through the charge switch the terminal voltage stands above it by that current times the pack's internal
//! resistance ([`Pack::rise`]), as `ngfxe_part_power`'s cell has it. The firmware's charging loop compares the two:
//! with the switch closed the reading is past the voltage it charges to, so it shortens the switch's duty. The current
//! gauge reads the charger's mean current into the battery ([`Pack::out_ma`]); the phone's own draw is taken as none
//! \[S\], as for a pack that never drains. The firmware takes that current off the charger's to tell the phone's draw:
//! with a gauge that read none, it took the charging for a load and left its constant voltage phase after a second
//! \[C:run: 05.50\]. Nothing here is state: the readings follow from the switch.
//!
//! The scales are the ones the firmware applies where the phone holds no calibration of its own, which no die laid here
//! does \[C:fw: 05.50 `0x74A898`, `0x74A8C0`, `0x74A8D0`, applied at `0xBE9AA`\]. They differ from the UPP phones'
//! (`ngfxe_part_power::vbat_mv`), as the converter's do.

use ngfxe_desc::{BatteryPack, ResolvedNode};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_pmic_uem::{ADC_CH_VBAT, ChargeSwitch, Uem};

/// VBAT at count 0, mV \[C:fw\].
const VBAT_OFFSET_MV: u32 = 2500;
/// VBAT's scale, 1.0163 × 2.8283 mV a count, in µV \[C:fw\].
const VBAT_UV_PER_LSB: u32 = 2874;
/// ICHAR's scale, 0.47 × 2.8283 mA a count, in µA \[C:fw\].
const ICHAR_UA_PER_LSB: u32 = 1329;

/// The board's pack behind its charger, as the converter and the gauge see it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Pack {
    /// The charger's current through the closed switch, mA.
    charger_ma: u32,
    /// Counts on VBAT while the charge switch is closed.
    rise: u16,
}

impl Pack {
    /// The pack of `n`'s board, charged through a switch that reads `ichar_on` on ICHAR while closed.
    ///
    /// # Errors
    ///
    /// [`NodeRefusal`]: the board's pack has no internal resistance recorded.
    pub(crate) fn of(n: &ResolvedNode, ichar_on: u16) -> Result<Pack, NodeRefusal> {
        let Some(BatteryPack { r_int_mohm, .. }) = n.board.battery else {
            return Ok(Pack::default());
        };
        let ohm = r_int_mohm
            .require("the battery pack's internal resistance")
            .map_err(|m| NodeRefusal(alloc::format!("board {}: {m}", n.board.id)))?;
        Ok(Pack::new(ichar_on, ohm))
    }

    /// A pack of `r_int_mohm` mΩ behind a charger of `ichar_on` counts.
    const fn new(ichar_on: u16, r_int_mohm: u32) -> Pack {
        let ma = ichar_on as u32 * ICHAR_UA_PER_LSB / 1000;
        // mA × mΩ is µV
        Pack {
            charger_ma: ma,
            rise: (ma * r_int_mohm / VBAT_UV_PER_LSB) as u16,
        }
    }

    /// The reading a conversion of `channel` takes: VBAT's input `stored` lifted while the switch passes the charger's
    /// current, any other channel's as it is.
    pub(crate) const fn reading(self, channel: u8, stored: u16, charge: ChargeSwitch) -> u16 {
        if channel == ADC_CH_VBAT && charge.closed {
            stored.saturating_add(self.rise)
        } else {
            stored
        }
    }

    /// The current out of the battery, mA: the charger's mean through the switch's cycle goes in.
    pub(crate) const fn out_ma(self, charge: ChargeSwitch) -> i32 {
        -((self.charger_ma * charge.avg_q8 / 256) as i32)
    }

    /// The battery's voltage at `now`, mV, as a conversion would read it.
    pub(crate) fn millivolts(self, uem: &Uem, now: u64) -> u32 {
        let raw = self.reading(ADC_CH_VBAT, uem.adc_read(ADC_CH_VBAT), uem.charge_switch(now));
        vbat_mv(raw)
    }
}

/// A VBAT count in millivolts.
const fn vbat_mv(raw: u16) -> u32 {
    VBAT_OFFSET_MV + (raw as u32 * VBAT_UV_PER_LSB + 500) / 1000
}

#[cfg(test)]
mod tests {
    use super::{Pack, vbat_mv};
    use ngfxe_pmic_uem::{ADC_CH_VBAT, ChargeSwitch};

    /// The 6230's pack, full at rest at 4.18 V, past the 4195 mV its firmware charges to while the charger's 543 mA
    /// flow; no other channel moves.
    #[test]
    fn a_full_pack_rises_while_it_is_charged() {
        let p = Pack::new(0x0199, 150);
        let open = ChargeSwitch::default();
        let closed = ChargeSwitch { closed: true, ..open };
        assert_eq!(vbat_mv(p.reading(ADC_CH_VBAT, 0x0248, open)), 4178);
        assert_eq!(vbat_mv(p.reading(ADC_CH_VBAT, 0x0248, closed)), 4259);
        assert_eq!(p.reading(6, 0x01B6, closed), 0x01B6);
        assert_eq!(
            (p.out_ma(open), p.out_ma(ChargeSwitch { avg_q8: 128, ..closed })),
            (0, -271)
        );
    }
}
