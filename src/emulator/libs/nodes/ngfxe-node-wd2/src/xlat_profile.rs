// SPDX-License-Identifier: MPL-2.0

//! **What the translators translated**, for a later session of the same firmware to start warm from
//! ([`Wd2Node::xlat_profile`], [`Wd2Node::warm_xlat`]): one file (`ngfxe_xlat_c55x::phone_profile`) with a part each. The
//! DSP's names its blocks with the state each was made for, the MCU's the addresses of its two sides' blocks with a hash
//! of the code there (`ngfxe_xlat_arm::dispatch::listed`). Neither holds code: a block it names is made at its first
//! meeting instead of after many, from the code as it stands and checked as any other. Not state.

use alloc::vec::Vec;

use ngfxe_xlat_c55x::phone_profile::{phone_profile_bytes, phone_profile_parts};

use crate::node::Wd2Node;

/// The file's parts: the DSP's, then the MCU's.
pub(crate) const PARTS: usize = 2;
pub(crate) const DSP: usize = 0;
#[cfg(mcu_xlat)]
pub(crate) const MCU: usize = 1;

/// The boot flash's first bytes, which the running firmware is known by in a profile: Nokia's ROM digests lie there
/// (`ngfxe_fw_mcu::wd2`), and the phone writes far above them.
const FIRMWARE_BYTES: usize = 0x1_0000;

impl Wd2Node {
    /// The bytes the running firmware is known by ([`FIRMWARE_BYTES`]).
    fn firmware_bytes(&self) -> &[u8] {
        let nor = self
            .fab
            .mem
            .banks
            .first()
            .map_or(&[][..], |b| self.fab.mem.stores.bytes(b.0));
        nor.get(..FIRMWARE_BYTES).unwrap_or(nor)
    }

    /// The profile of this session and those it was warmed from, while a translator is on; the part of one that is off is
    /// as it was given or left.
    #[must_use]
    pub fn xlat_profile(&self) -> Option<Vec<u8>> {
        let dsp = self.dsp.lead3().and_then(|a| a.xlat.as_deref()).map(|x| x.profile());
        #[cfg(mcu_xlat)]
        let mcu = self.mcu_xlat.as_deref().map(crate::mcu_xlat::McuXlat::lists);
        #[cfg(not(mcu_xlat))]
        let mcu = None;
        if dsp.is_none() && mcu.is_none() {
            return None;
        }
        let mut parts = self.xlat_parts.clone();
        for (part, now) in parts.iter_mut().zip([dsp, mcu]) {
            if let Some(now) = now {
                *part = now;
            }
        }
        Some(phone_profile_bytes(self.firmware_bytes(), &parts))
    }

    /// Warms the translators from earlier sessions' profiles ([`Wd2Node::xlat_profile`]'s, back to back); one that is off
    /// is warmed once a switch turns it on. Whether one was taken: another firmware's or a damaged one is not.
    pub fn warm_xlat(&mut self, profile: &[u8]) -> bool {
        let Some(parts) = phone_profile_parts::<PARTS>(profile, self.firmware_bytes()) else {
            return false;
        };
        self.xlat_parts = parts;
        if let Some(x) = self.dsp.lead3_mut().and_then(|a| a.xlat.as_mut()) {
            let _ = x.warm_from(&core::mem::take(&mut self.xlat_parts[DSP]));
        }
        #[cfg(mcu_xlat)]
        if let Some(x) = self.mcu_xlat.as_deref_mut() {
            x.keep_lists(&core::mem::take(&mut self.xlat_parts[MCU]));
        }
        true
    }
}
