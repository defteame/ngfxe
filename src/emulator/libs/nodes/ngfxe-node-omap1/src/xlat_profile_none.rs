// SPDX-License-Identifier: MPL-2.0

//! The profile of a phone's translators (`src/xlat_profile.rs`) in a build whose node has none: there is no profile,
//! and none is taken.

use alloc::vec::Vec;

use crate::node::Omap1Node;

/// No translators: no profile to write.
#[must_use]
pub const fn plain_profile(flash: &[u8], disk: &[u8], profile: &[u8]) -> Option<Vec<u8>> {
    let _ = (flash, disk, profile);
    None
}

impl Omap1Node {
    /// No translators: no profile.
    #[must_use]
    #[allow(clippy::needless_pass_by_value, reason = "the translators' build takes it")]
    pub fn xlat_profile(&self, flash: &[u8], modem_dsp: Vec<u8>) -> Option<Vec<u8>> {
        let _ = (flash, modem_dsp);
        None
    }

    /// No translators to warm.
    pub const fn warm_xlat(&mut self, flash: &[u8], profile: &[u8]) -> Option<Vec<u8>> {
        let _ = (flash, profile);
        None
    }
}
