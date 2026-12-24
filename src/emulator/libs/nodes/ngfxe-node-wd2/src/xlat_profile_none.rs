// SPDX-License-Identifier: MPL-2.0

//! The profile's stand-in for a build without an executor: nothing translates, so there is none to keep.

use alloc::vec::Vec;

use crate::node::Wd2Node;

impl Wd2Node {
    /// No translator: no profile.
    #[must_use]
    pub const fn xlat_profile(&self) -> Option<Vec<u8>> {
        None
    }

    /// No translator to warm.
    pub const fn warm_xlat(&mut self, profile: &[u8]) -> bool {
        let _ = profile;
        false
    }
}
