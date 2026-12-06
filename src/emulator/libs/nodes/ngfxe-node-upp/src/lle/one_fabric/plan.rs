// SPDX-License-Identifier: MPL-2.0

//! The layout plan of the board's facts: the Lead3 subsystem's [`Plan`] (`ngfxe_subsys_lead3::fabric`) from the DSP's
//! side of the die and the MCU's PDRAM and DSP window.

use super::*;

/// The layout of `bf`'s DSP side (the RHEA bus's facts are checked where the dual view is built,
/// [`crate::lle::rhea::RheaBus::of`]).
///
/// # Errors
///
/// The board records no DSP; a bank's window is not the top of one aligned bank; the banks inside or outside the PDRAM
/// are not one run each; the boot window is not in the small banks; the flash window's DSP address is not known.
pub(crate) fn plan_of(bf: &BoardFacts) -> Result<Plan, NodeRefusal> {
    let map = bf.dsp.as_deref().map_err(|m| refuse(format!("{m}")))?.lead3();
    let win = |w: crate::board::MemWin| ngfxe_subsys_lead3::fabric::MemWin {
        base: w.base,
        bytes: w.bytes,
    };
    Plan::new(map, win(bf.pdram), win(bf.dspwin)).map_err(|r| NodeRefusal(r.0))
}
