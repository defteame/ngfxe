// SPDX-License-Identifier: MPL-2.0

//! **What the translators of a phone with this node beside its modem translated**, for a later session of the same
//! firmware to start warm from ([`Omap1Node::xlat_profile`], [`Omap1Node::warm_xlat`]): one file
//! (`ngfxe_xlat_c55x::phone_profile`) with a part for each translator of the phone. A DSP's part names its blocks with
//! the state each was made for, a main processor's the addresses of its two sides' blocks with a hash of the code there
//! (`ngfxe_xlat_arm::dispatch::listed`).
//!
//! | Part | Whose |
//! |---|---|
//! | 0 | the modem's DSP |
//! | 1 | the MPU |
//! | 2 | the DSP |
//! | 3 | the modem's MCU: empty, its translator keeps no list |
//! | 4 | the modem's DSP, of the blocks made on a second processor core: empty, it runs on none |
//!
//! None holds code: a block it names is made at its first meeting instead of after many, from the code as it stands and
//! checked as any other. Not state.
//!
//! The file is of one firmware of both nodes: it is known by the start of the modem's flash and by what the DiskOnChip
//! was made with.

use alloc::vec::Vec;

use ngfxe_card::disk::Disk;
use ngfxe_emu_core::PhoneIo as _;
use ngfxe_xlat_c55x::phone_profile::{phone_profile_bytes, phone_profile_parts};

use crate::mpu_xlat::SIDES;
use crate::node::Omap1Node;

const PARTS: usize = 5;
const MODEM_DSP: usize = 0;
const MPU: usize = 1;
const DSP: usize = 2;

/// The first bytes of the modem's flash, which its firmware is known by: the phone writes far above them.
const FIRMWARE_BYTES: usize = 0x1_0000;

/// The bytes the firmware of a phone is known by whose modem's flash is `flash`: its first ([`FIRMWARE_BYTES`]), then
/// what each DiskOnChip was `made` with.
fn known_by(flash: &[u8], made: impl Iterator<Item = u64>) -> Vec<u8> {
    let start = flash.get(..FIRMWARE_BYTES).unwrap_or(flash);
    start.iter().copied().chain(made.flat_map(u64::to_le_bytes)).collect()
}

/// The profile `profile` ([`Omap1Node::xlat_profile`]) of the phone whose modem's flash is `flash` and whose
/// DiskOnChip's file is `disk`, in the form a flash image brings one: written again from what its entries say, the DSPs'
/// registers a block does not depend on at plain values. `None` for bytes that are not one, another firmware's, and one
/// with a part this node leaves empty. The plain form's own is itself.
#[must_use]
pub fn plain_profile(flash: &[u8], disk: &[u8], profile: &[u8]) -> Option<Vec<u8>> {
    let firmware = known_by(flash, core::iter::once(Disk::open(disk).ok()?.made()));
    let mut parts = phone_profile_parts::<PARTS>(profile, &firmware)?;
    for (i, p) in parts.iter_mut().enumerate().filter(|(_, p)| !p.is_empty()) {
        *p = match i {
            MODEM_DSP | DSP => ngfxe_xlat_c55x::cache::plain_profile(p)?,
            MPU => ngfxe_xlat_arm::dispatch::listed::plain::<SIDES>(p)?,
            _ => return None,
        };
    }
    Some(phone_profile_bytes(&firmware, &parts))
}

impl Omap1Node {
    /// The profile of this session and those it was warmed from, the modem's flash being `flash` and `modem_dsp` its
    /// DSP's part; the part of a translator that is off is as it was given or left. `None` without any part.
    #[must_use]
    pub fn xlat_profile(&self, flash: &[u8], modem_dsp: Vec<u8>) -> Option<Vec<u8>> {
        let mut parts = [const { Vec::new() }; PARTS];
        parts[MODEM_DSP] = modem_dsp;
        parts[MPU] = self.mpu_lists();
        parts[DSP] = match self.fab.dsp_xlat.as_deref() {
            Some(x) => x.profile(),
            None => self.dsp_ahead.profile.clone(),
        };
        let any = parts.iter().any(|p| !p.is_empty());
        any.then(|| phone_profile_bytes(&self.known_by(flash), &parts))
    }

    /// Warms the node's translators from earlier sessions' profiles ([`Omap1Node::xlat_profile`]'s, back to back) and
    /// gives the modem's DSP's part back; one that is off is warmed once a switch turns it on. It is for before the
    /// first step: an address the MPU met earlier is counted as if no list had it. `None` where none was taken: another
    /// firmware's or a damaged one is not.
    pub fn warm_xlat(&mut self, flash: &[u8], profile: &[u8]) -> Option<Vec<u8>> {
        let mut parts = phone_profile_parts::<PARTS>(profile, &self.known_by(flash))?;
        self.mpu_keep_lists(&parts[MPU]);
        let dsp = core::mem::take(&mut parts[DSP]);
        match self.fab.dsp_xlat.as_deref_mut() {
            Some(x) if !dsp.is_empty() => {
                let _ = x.warm_from(&dsp);
            }
            Some(_) => (),
            None => self.dsp_ahead.profile = dsp,
        }
        Some(core::mem::take(&mut parts[MODEM_DSP]))
    }

    /// The bytes the phone's firmware is known by, its modem's flash being `flash`.
    fn known_by(&self, flash: &[u8]) -> Vec<u8> {
        known_by(flash, (0..self.media()).filter_map(|i| self.medium(i)?.made()))
    }
}
