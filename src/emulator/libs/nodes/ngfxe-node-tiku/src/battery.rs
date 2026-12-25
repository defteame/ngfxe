// SPDX-License-Identifier: MPL-2.0

//! The battery behind the power chip (`ngfxe_part_power::Pack`), as the power chip's converter and the current gauge
//! read it.
//!
//! With no charge chosen (`--battery`) the board's pack is full and never drains. VBAT's reading at rest is the
//! board's (its UEM setup's channel 12: a full cell). While the charger's current flows through the charge switch the
//! terminal voltage stands above it by that current times the pack's internal resistance: the firmware's charging loop
//! compares the two, and with the switch closed the reading is past the voltage it charges to, so it shortens the
//! switch's duty. The current gauge reads the charger's mean current into the battery; the phone's own draw is taken
//! as none \[S\], as for a pack that never drains. The firmware takes that current off the charger's to tell the
//! phone's draw: with a gauge that read none, it took the charging for a load and left its constant voltage phase after
//! a second \[C:run: 05.50\].
//!
//! With a charge chosen a cell of the pack's capacity stands there: it drains by the board's draw while the phone is
//! on, and fills from the charger.
//!
//! The scales are the board's (`AdcScale`), the ones the firmware applies where the phone holds no calibration of its
//! own, which no die laid here does.

use alloc::format;

use ngfxe_desc::companion::uem::UemSetup;
use ngfxe_desc::fact::FactValue;
use ngfxe_desc::{BatteryPack, CompanionSetup, Fact, ResolvedNode};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_part_power::{BatteryConfig, Pack, Scale};

/// The board's pack, at `permille` of its charge from the machine's start or full for good, behind a charger that reads
/// `ichar_on` on ICHAR while the charge switch is closed.
///
/// # Errors
///
/// [`NodeRefusal`]: a charge for a board that names no pack, or a pack without a fact the model needs.
pub(crate) fn pack(n: &ResolvedNode, ichar_on: u16, permille: Option<u32>) -> Result<Pack, NodeRefusal> {
    let refuse = |what: &str| NodeRefusal(format!("board {}: {what}", n.board.id));
    let Some(BatteryPack {
        name,
        capacity_mah,
        r_int_mohm,
    }) = n.board.battery
    else {
        return match permille {
            Some(_) => Err(refuse("--battery: the board names no pack")),
            None => Ok(Pack::default()),
        };
    };
    let Some(CompanionSetup::Uem(UemSetup { scale: Some(s), .. })) = n.node.companion().map(|c| c.setup) else {
        return Err(refuse("no scale of its battery's voltage is recorded"));
    };
    let s = need(n, s, "the scale of the battery's voltage")?;
    let scale = Scale {
        vbat_uv: s.vbat_uv,
        vbat_uv_per_count: s.vbat_uv_per_count,
        ichar_ua: s.ichar_ua,
        ichar_ua_per_count: s.ichar_ua_per_count,
    };
    let r_int_mohm = need(n, r_int_mohm, "the battery pack's internal resistance")?;
    let Some(soc_permille) = permille else {
        return Ok(Pack::full(scale, ichar_on, r_int_mohm));
    };
    let p = BatteryConfig {
        capacity_mah: need(n, capacity_mah, "the battery pack's capacity")?,
        soc_permille,
        r_int_mohm,
        load_ma: need(n, &n.board.draw_ma, "the phone's draw while on")?,
    };
    Ok(Pack::charged(name, scale, ichar_on, &p, crate::TIME_BASE.step_hz(), 0))
}

/// The fact's value, `what` it is said where the board does not record it.
fn need<T: FactValue>(n: &ResolvedNode, f: &Fact<T>, what: &'static str) -> Result<T, NodeRefusal> {
    f.require(what)
        .map_err(|m| NodeRefusal(format!("board {}: {m}", n.board.id)))
}

/// The power chip's charge switch as the pack takes it.
pub(crate) const fn switch(c: ngfxe_pmic_uem::ChargeSwitch) -> ngfxe_part_power::ChargeSwitch {
    ngfxe_part_power::ChargeSwitch {
        closed: c.closed,
        avg_q8: c.avg_q8,
        powered_on: c.powered_on,
    }
}
