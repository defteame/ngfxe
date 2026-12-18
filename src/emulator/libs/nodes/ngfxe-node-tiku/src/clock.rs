// SPDX-License-Identifier: MPL-2.0

//! The MCU's clock and its memory's cost (known-limitations rows `ngfxe-node-tiku::mcu-clock` and
//! `ngfxe-node-tiku::mcu-memory`).
//!
//! **The clock.** The TI925T runs on its reset clock, the 26 MHz reference ([`MCU_RESET_HZ`]), until the firmware
//! selects the PLL, and on the PLL's 123.5 MHz ([`MCU_HZ`]) while it is selected: BRAIN's `SCR` bit 0, which `SSR1` bit
//! 29 reports (`ngfxe_ip_wd2::brain`) \[D: the image's clock switch sets `SCR` bit 1 and then bit 0 and waits for bit
//! 29, 8.3 ms into its start, where the UPP's firmware programs its MCU PLL; its sleep routine clears bit 0 first and
//! waits for 29 to fall before the stop, and sets it again once the PLL has locked after the wake\]. The node takes a
//! change after the storing instruction, as it takes the idle stop: the core's clock moves from its last instruction's
//! end ([`ngfxe_cpu_arm::Arm::set_clock`]). The PLL's own registers change nothing: its rate is fixed.
//!
//! **The memory.** Each instruction the TI925T fetches from the NOR or the SDRAM costs [`MEMORY_FOLD`] eighths of a cycle
//! beyond its cycles (the ARM9TDMI's, the core's table): the caches' misses, not modelled one by one, spread over every
//! instruction run there. The fold rides on the two regions' wait states, which the `space` section saves and which
//! both the core and the translator read ([`FOLD_WS`]). Code in the on-chip RAM, which the firmware maps cached, pays
//! none; nor does a device access or an uncached one.

use ngfxe_emu_core::ClockDomain;
use ngfxe_ip_wd2::brain::Row;

use crate::node::TikuNode;
use crate::{MCU_DEN, MCU_NUM, MCU_RESET_DEN, MCU_RESET_NUM};

#[cfg(doc)]
use crate::{MCU_HZ, MCU_RESET_HZ, MEMORY_FOLD};

/// The regions' wait states that carry the memory's fold: the first, `seq16`, is the eighths an instruction fetched
/// there costs; the core reads no other.
pub(crate) const FOLD_WS: [[u8; 2]; 2] = [[crate::MEMORY_FOLD, 0], [0, 0]];

/// The MCU's clock on its PLL: [`MCU_HZ`].
pub(crate) const fn pll() -> ClockDomain {
    match ClockDomain::new(MCU_NUM, MCU_DEN) {
        Some(d) => d,
        None => unreachable!(),
    }
}

/// The MCU's reset clock: [`MCU_RESET_HZ`].
pub(crate) const fn reset() -> ClockDomain {
    match ClockDomain::new(MCU_RESET_NUM, MCU_RESET_DEN) {
        Some(d) => d,
        None => unreachable!(),
    }
}

impl TikuNode {
    /// Whether BRAIN selects the PLL as the MCU's clock (`SCR` bit 0).
    fn pll_selected(&self) -> bool {
        self.fab.d.brain.output(Row::Scr) & 1 != 0
    }

    /// The MCU's clock as BRAIN selects it.
    fn selected_clock(&self) -> ClockDomain {
        if self.pll_selected() { pll() } else { reset() }
    }

    /// After an MCU access, with the lines stale: a store that changed BRAIN's selection moves the core to the other
    /// clock from the end of its last instruction.
    #[inline]
    pub(crate) fn take_clock_switch(&mut self) {
        let pll = self.pll_selected();
        if pll != self.mcu_on_pll {
            self.mcu_on_pll = pll;
            let c = self.selected_clock();
            self.cpu.set_clock(c);
            self.mcu_rate_to(c);
        }
    }

    /// After a load or a reset: the core's rate (and its agent's) as BRAIN selects it, the clock's origin and count
    /// kept, which are the core's section's.
    pub(crate) fn clock_from_brain(&mut self) {
        self.mcu_on_pll = self.pll_selected();
        let c = self.selected_clock();
        self.cpu.set_rate(c);
        self.mcu_rate_to(c);
    }

    /// The MCU agent's rate, its gate kept.
    fn mcu_rate_to(&mut self, c: ClockDomain) {
        let d = &mut self.agents[0].domain;
        let gate = d.gate;
        *d = c;
        d.gate = gate;
    }
}
