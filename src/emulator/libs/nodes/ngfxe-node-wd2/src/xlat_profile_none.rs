// SPDX-License-Identifier: MPL-2.0

//! The profile's stand-in for a build without an executor: nothing translates, so there is none to keep.

use alloc::vec::Vec;

use crate::node::Wd2Node;

/// No translator: it reads none.
#[must_use]
pub const fn plain_profile(nor: &[u8], profile: &[u8]) -> Option<Vec<u8>> {
    let _ = (nor, profile);
    None
}

impl Wd2Node {
    /// No translator: no profile.
    #[must_use]
    pub const fn xlat_profile(&self) -> Option<Vec<u8>> {
        None
    }

    /// No translator: the second node made no block.
    #[allow(clippy::unused_self, reason = "the translator's own takes it")]
    pub(crate) const fn second_list(&self) -> Vec<u8> {
        Vec::new()
    }

    /// No translator: nothing to keep.
    #[allow(clippy::unused_self, reason = "the translator's own takes it")]
    pub(crate) const fn keep_second(&mut self, made: &[u8]) {
        let _ = made;
    }

    /// No translator to warm.
    pub const fn warm_xlat(&mut self, profile: &[u8]) -> bool {
        let _ = profile;
        false
    }
}
