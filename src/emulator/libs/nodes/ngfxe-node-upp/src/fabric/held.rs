// SPDX-License-Identifier: MPL-2.0

//! The banks the MCU holds (the one fabric): a big bank `DSP_DMIfCtrlR2` gives to the MCU is its own memory. The 1600's
//! firmware keeps its heap in bank 7 (`0x000E0000`, 64 KiB); the 1100's, the 2300's, the 3100's and the 8310's keep
//! data there too \[C:run\].
//!
//! The window ([`crate::lle::one_fabric::banks`]) stays a device in the view, for the banks the DSP holds, a moved bank
//! and BRAIN's DMA. An access of the MCU's own bank through it is no access of a shared register: the poll detector is
//! not told of a load there ([`Observer::held`]), and the windows' count passes it over.

use ngfxe_emu_core::{MasterId, StoreId};

use super::*;

impl Fab {
    /// Where MCU address `pa` lives when it lies in a big bank the MCU holds: its store and offset there.
    #[inline]
    pub(crate) fn held_at(&self, pa: u32) -> Option<(StoreId, u32)> {
        let b = self.d.banks.as_deref()?;
        b.held(pa, &|k| self.d.dspmif.dsp_owns(u32::from(k)))
    }

    /// Whether `master`'s access at `pa` is the MCU's of a bank it holds.
    #[inline]
    pub(super) fn own_bank(&self, master: MasterId, pa: u32) -> bool {
        master == MasterId::MCU && self.held_at(pa).is_some()
    }
}
