// SPDX-License-Identifier: MPL-2.0

//! WD2's revision of DSPMIF: the die's one DSP held by its interface's hold bits, TIKU's ([`super::tiku::HOLD_BITS`]),
//! read from the MCU's writes alone. The hold is a rule beside the block, never inside it, so the UPP's DSPMIF and
//! TIKU's rule keep their layout and code.
//!
//! The start \[C:fw: 4.0421.4's DSP start at `0x528AFD48`\]: the MCU writes `DSP_DMIfCtrlR1` ← 2, `DSP_DMIfCtrlR2` ←
//! `0x2A`, copies the program's vector table and boot block to the DSP's side, and writes `DSP_DMIfCtrlR2` ← `0x500`, its
//! last store. `0x2A` carries hold bits 1, 3 and 5, as TIKU's parks do; `0x500` none, as TIKU's releases \[D: TIKU's
//! rule, which the UPP's (`DSP_DMIfCtrlR1` ← `0x0AA9`, written last) does not fit: WD2 writes `R1` first\].
//!
//! The DSP writes the same register in its own reset handler, `0x5911` and then `0x5980` (port `0x5802`, the block's
//! `+4` by the RHEA rule) \[C:fw: the boot block's handler\], and `0x5980` carries hold bit 7. The block keeps one latch
//! for both masters, so a rule over that latch would hold the DSP in its own handler. The rule reads the MCU's last
//! `R2` write instead, kept beside the block ([`McuCtrl2`]) \[D\]. The die's reset holds the DSP ([`McuCtrl2::AT_RESET`])
//! \[S: TIKU's and the UPP's hold from reset until the start\].

use ngfxe_emu_state::Visit;

use super::CTRL2;
use super::tiku::HOLD_BITS;

/// The section's version.
pub const STATE_VERSION: u32 = 1;
/// The section's leaf (`wd2.dspmif.mcu`): the MCU's last `R2` write and the releases it made.
pub const SECTION: ngfxe_emu_core::Leaf = ngfxe_emu_core::leaf!("dspmif", "mcu", STATE_VERSION);

/// The MCU's last `DSP_DMIfCtrlR2` write, which holds or releases the DSP.
#[derive(Visit, Copy, Clone, PartialEq, Eq, Hash, Debug)]
#[schema(prefix = "h->")]
pub struct McuCtrl2 {
    /// The value the MCU last wrote (the hold bits at the die's reset).
    #[state]
    pub value: u16,
    /// The MCU's `R2` writes.
    #[state]
    pub writes: u64,
    /// The writes that released the DSP: its hold bits cleared where they were set.
    #[state]
    pub releases: u64,
    /// The writes that held it again.
    #[state]
    pub holds: u64,
}

impl McuCtrl2 {
    /// At the die's reset: the hold bits set, the DSP held.
    pub const AT_RESET: McuCtrl2 = McuCtrl2 {
        value: HOLD_BITS,
        writes: 0,
        releases: 0,
        holds: 0,
    };

    /// Whether the MCU's last `R2` holds the DSP.
    #[must_use]
    pub const fn held(&self) -> bool {
        self.value & HOLD_BITS != 0
    }

    /// An MCU write of `value` at the block's offset `off`: kept when it is `R2`'s. Call it for the MCU's writes only.
    pub fn mcu_write(&mut self, off: u32, value: u32) {
        if off != CTRL2 {
            return;
        }
        let was = self.held();
        self.value = value as u16;
        self.writes = self.writes.wrapping_add(1);
        match (was, self.held()) {
            (true, false) => self.releases = self.releases.wrapping_add(1),
            (false, true) => self.holds = self.holds.wrapping_add(1),
            _ => {}
        }
    }
}

impl Default for McuCtrl2 {
    fn default() -> Self {
        McuCtrl2::AT_RESET
    }
}

#[cfg(test)]
mod tests {
    use super::super::CTRL1;
    use super::*;

    /// The cellular software's start: `R1` ← 2 holds nothing new, `R2` ← `0x2A` holds, `R2` ← `0x500` releases, once;
    /// the DSP's own `0x5911` and `0x5980` never reach the rule, which takes the MCU's writes only.
    #[test]
    fn the_mcu_s_park_holds_and_its_last_store_releases() {
        let mut h = McuCtrl2::AT_RESET;
        assert!(h.held(), "the die's reset holds the DSP");
        h.mcu_write(CTRL1, 2);
        assert!(h.held() && h.writes == 0);
        h.mcu_write(CTRL2, 0x2A);
        assert!(h.held(), "0x2A carries hold bits 1, 3 and 5");
        h.mcu_write(CTRL2, 0x500);
        assert!(!h.held(), "0x500 carries none");
        assert_eq!((h.writes, h.releases, h.holds), (2, 1, 0));
        // the DSP's own writes carry hold bit 7 (0x5980) or none (0x5911): either would move a rule over the shared
        // latch, and this rule never sees them
        assert_eq!((0x5911 & HOLD_BITS, 0x5980 & HOLD_BITS), (0, 0x80));
        h.mcu_write(CTRL2, 0x2A);
        assert!(h.held() && h.holds == 1, "a park again holds again");
    }
}
