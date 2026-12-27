// SPDX-License-Identifier: MPL-2.0

//! What stands in the DSP's place: its boot ROM's idle path. Its core runs no instruction.
//!
//! The MPU releases the DSP by `ARM_RSTCT1`'s `DSP_EN`, and the DSP's boot ROM reads the boot mode the MPU left in the
//! MPUI's `DSP_BOOT_CONFIG`. In the idle boot mode it puts all its domains to idle and stays there until it is reset
//! \[C:doc: SPRU890A §12.4.3.3\], which `ARM_SYSST`'s `IDLE_DSP` tells the MPU: the power extension of the phones'
//! software waits for that bit \[C:fw\]. Here the bit is set with the release, the few hundred instructions of the boot
//! ROM not counted. In any other mode the DSP would run a program: here it does nothing, and the MPU never sees it
//! idle.

use alloc::format;
use alloc::string::String;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_ip_omap::omap1::clocks::DSP_EN;
use ngfxe_ip_omap::omap1::latches::DSP_BOOT_CONFIG;

use crate::devs::Devs;
use crate::map::MPUI;

/// The stand-in's known-limitations row.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the DSP's core is not built: its boot ROM's idle path is its one answer
    Fidelity {
        device: "dsp",
        rung: Rung::L0,
        target: Rung::L2,
    },
];

/// The idle boot mode, of `DSP_BOOT_CONFIG`'s low four bits \[C:doc: SPRU890A table 105\].
pub const IDLE_BOOT: u32 = 2;

/// The boot mode the DSP starts in, or would.
#[must_use]
pub fn boot_mode(d: &Devs) -> u32 {
    d.kept[MPUI].get(DSP_BOOT_CONFIG) & 0xF
}

/// The DSP was put in reset or let out of it.
pub(crate) fn released(d: &mut Devs) {
    d.clkm.dsp_idle = d.clkm.rstct1 & DSP_EN != 0 && boot_mode(d) == IDLE_BOOT;
}

/// The report's line.
#[must_use]
pub fn line(d: &Devs) -> String {
    if d.clkm.rstct1 & DSP_EN == 0 {
        return String::from("dsp       in reset");
    }
    if d.clkm.dsp_idle {
        return String::from("dsp       idle, as its boot ROM leaves it");
    }
    format!(
        "dsp       released in boot mode {}: its core is not built, so nothing runs",
        boot_mode(d)
    )
}
