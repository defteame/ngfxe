// SPDX-License-Identifier: MPL-2.0

//! The battery behind the power chip (`ngfxe_part_power::Pack`), and what the power chip reaches of the models around
//! it ([`PowerPeers`]).
//!
//! With no charge chosen (`--battery`) the board's pack is full and never drains: VBAT reads the board's level at rest,
//! and a little above it while the charger's current flows. With one, a cell of the pack's capacity stands there: it
//! drains by the board's draw while the phone is on, and fills from the charger. The software's bars, its warnings, its
//! switching off and its charging follow from VBAT and from the current gauge, which reads the battery's current
//! \[C:fw: the 7610's `0x529A3780` and the 6600's `0x529943C8` warn at 3339 mV, or 3169 mV under load, and switch off
//! at 3299 mV, or 3099 mV under load\].

use ngfxe_desc::{BatteryPack, ResolvedNode};
use ngfxe_emu_core::Ctx;
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_part_power::{BatteryConfig, Pack, Scale};
use ngfxe_pmic_uem::{ADC_CH_VBAT, ChargeSwitch, UemPorts};

use crate::builder::{companion_setup, err, need};
use crate::sim::SimSide;

/// The board's pack, at `permille` of its charge from the machine's start or full for good, behind a charger that reads
/// `ichar_on` on ICHAR while the charge switch is closed.
///
/// # Errors
///
/// [`NodeRefusal`]: a charge for a board that names no pack, or a pack without a fact the model needs.
pub(crate) fn pack(n: &ResolvedNode, ichar_on: u16, permille: Option<u32>) -> Result<Pack, NodeRefusal> {
    let Some(BatteryPack {
        name,
        capacity_mah,
        r_int_mohm,
    }) = n.board.battery
    else {
        return match permille {
            Some(_) => Err(err("--battery: this board names no pack")),
            None => Ok(Pack::default()),
        };
    };
    let s = companion_setup(n)?
        .scale
        .as_ref()
        .ok_or_else(|| err("the board records no scale of its battery's voltage"))?;
    let s = need(s, "the scale of the battery's voltage")?;
    let scale = Scale {
        vbat_uv: s.vbat_uv,
        vbat_uv_per_count: s.vbat_uv_per_count,
        ichar_ua: s.ichar_ua,
        ichar_ua_per_count: s.ichar_ua_per_count,
    };
    let r_int_mohm = need(r_int_mohm, "the battery pack's internal resistance")?;
    let Some(soc_permille) = permille else {
        return Ok(Pack::full(scale, ichar_on, r_int_mohm));
    };
    let p = BatteryConfig {
        capacity_mah: need(capacity_mah, "the battery pack's capacity")?,
        soc_permille,
        r_int_mohm,
        load_ma: need(&n.board.draw_ma, "the phone's draw while on")?,
    };
    Ok(Pack::charged(name, scale, ichar_on, &p, crate::TIME_BASE.step_hz(), 0))
}

/// The power chip's charge switch as the pack takes it.
pub(crate) const fn switch(c: ChargeSwitch) -> ngfxe_part_power::ChargeSwitch {
    ngfxe_part_power::ChargeSwitch {
        closed: c.closed,
        avg_q8: c.avg_q8,
        powered_on: c.powered_on,
    }
}

/// What the power chip calls in the models around it: the battery at its converter and behind its charge switch, the
/// SIM card on its supply.
pub struct PowerPeers<'a> {
    /// The SIM UART and its card.
    pub sim: SimSide<'a>,
    /// The battery.
    pub pack: &'a mut Pack,
}

/// The power chip's peers out of the node's devices `$d` (a `Devs`): a macro, so that the power chip and the others
/// stay free beside them.
macro_rules! power_peers {
    ($d:expr) => {
        $crate::battery::PowerPeers {
            sim: $crate::sim::SimSide {
                simif: &mut $d.simif,
                card: $d.card.as_deref_mut(),
            },
            pack: &mut $d.pack,
        }
    };
}
pub(crate) use power_peers;

impl UemPorts for PowerPeers<'_> {
    fn adc_input(&mut self, cx: &Ctx, channel: u8, stored: u16, charge: ChargeSwitch) -> u16 {
        if channel == ADC_CH_VBAT {
            self.pack.vbat(cx.now, stored, switch(charge))
        } else {
            stored
        }
    }
    fn charge_note(&mut self, cx: &Ctx, charge: ChargeSwitch) {
        self.pack.note(cx.now, switch(charge));
    }
    fn sim_supply(&mut self, cx: &mut Ctx, sugr: u16, cbcreg: u16) {
        self.sim.sim_supply(cx, sugr, cbcreg);
    }
}
