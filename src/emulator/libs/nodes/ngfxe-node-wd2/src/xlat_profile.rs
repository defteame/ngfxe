// SPDX-License-Identifier: MPL-2.0

//! **What the translators translated**, for a later session of the same firmware to start warm from
//! ([`Wd2Node::xlat_profile`], [`Wd2Node::warm_xlat`]): one file (`ngfxe_xlat_c55x::phone_profile`) with a part each. The
//! DSP's names its blocks with the state each was made for, the MCU's the addresses of its two sides' blocks with a hash
//! of the code there (`ngfxe_xlat_arm::dispatch::listed`). The third is the DSP's again, of the blocks made in the second
//! node ([`crate::second`]), whose translator is told of those alone: it makes all it is told of ahead, and each takes
//! memory in the page's second worker, met or not. None holds code: a block it names is made at its first meeting instead
//! of after many, from the code as it stands and checked as any other. Not state.

use alloc::vec::Vec;

use ngfxe_xlat_c55x::cache::{parse_profiles, profile_bytes, profile_within};
use ngfxe_xlat_c55x::phone_profile::{phone_profile_bytes, phone_profile_parts};

use crate::node::Wd2Node;

/// The file's parts: the DSP's, the MCU's, then the DSP's in the second node.
pub(crate) const PARTS: usize = 3;
pub(crate) const DSP: usize = 0;
#[cfg(mcu_xlat)]
pub(crate) const MCU: usize = 1;
pub(crate) const SECOND: usize = 2;

/// The bytes of the second node's list at most, some 4,400 blocks: it goes with one start, and a page's line has room for
/// no more beside the rest (`ngfxe-core`'s `src/second.ts`: `ORDER_BYTES`).
const SECOND_BYTES: usize = 1 << 20;

/// The boot flash's first bytes, which the running firmware is known by in a profile: Nokia's ROM digests lie there
/// (`ngfxe_fw_mcu::wd2`), and the phone writes far above them.
const FIRMWARE_BYTES: usize = 0x1_0000;

/// `parts` as the file of the firmware in the boot flash `nor`: without the second node's list where there is none, as such
/// a file was before there was one.
fn file(nor: &[u8], parts: &[Vec<u8>; PARTS]) -> Vec<u8> {
    let n = if parts[SECOND].is_empty() { SECOND } else { PARTS };
    phone_profile_bytes(known_by(nor), &parts[..n])
}

/// The bytes the firmware in the boot flash `nor` is known by ([`FIRMWARE_BYTES`]).
fn known_by(nor: &[u8]) -> &[u8] {
    nor.get(..FIRMWARE_BYTES).unwrap_or(nor)
}

/// The profile `profile` ([`Wd2Node::xlat_profile`]) of the firmware in the boot flash `nor` in the form a flash image
/// brings one: written again from what its entries say, the DSP's registers a block does not depend on at plain values.
/// `None` for bytes that are not one, or another firmware's. The plain form's own is itself.
#[must_use]
pub fn plain_profile(nor: &[u8], profile: &[u8]) -> Option<Vec<u8>> {
    let mut parts = phone_profile_parts::<PARTS>(profile, known_by(nor))?;
    parts[DSP] = ngfxe_xlat_c55x::cache::plain_profile(&parts[DSP])?;
    #[cfg(mcu_xlat)]
    if !parts[MCU].is_empty() {
        parts[MCU] = ngfxe_xlat_arm::dispatch::listed::plain::<{ crate::mcu_xlat::LISTED }>(&parts[MCU])?;
    }
    if !parts[SECOND].is_empty() {
        parts[SECOND] = ngfxe_xlat_c55x::cache::plain_profile(&parts[SECOND])?;
    }
    Some(file(nor, &parts))
}

impl Wd2Node {
    /// The bytes the running firmware is known by ([`FIRMWARE_BYTES`]).
    fn firmware_bytes(&self) -> &[u8] {
        let nor = self
            .fab
            .mem
            .banks
            .first()
            .map_or(&[][..], |b| self.fab.mem.stores.bytes(b.0));
        known_by(nor)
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
        parts[SECOND] = self.second_list();
        Some(file(self.firmware_bytes(), &parts))
    }

    /// The blocks the second node's translator made in this session and those it was warmed from, each once, the first ones
    /// where they are more than [`SECOND_BYTES`]; empty where there is none.
    pub(crate) fn second_list(&self) -> Vec<u8> {
        match parse_profiles(&self.xlat_parts[SECOND]) {
            Some(made) if !made.is_empty() => profile_bytes(profile_within(&made, SECOND_BYTES)),
            _ => Vec::new(),
        }
    }

    /// Keeps the blocks `made` names, which the second node's translator made since it was last asked.
    pub(crate) fn keep_second(&mut self, made: &[u8]) {
        self.xlat_parts[SECOND].extend_from_slice(made);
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
