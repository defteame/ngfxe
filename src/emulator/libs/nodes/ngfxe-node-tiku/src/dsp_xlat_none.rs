// SPDX-License-Identifier: MPL-2.0

//! The DSP translators' stand-in for a build without an executor (`xlat-native` natively): the DSPs' code is interpreted.

use alloc::string::String;
use alloc::vec::Vec;

use crate::node::TikuNode;

/// No translator: a part of a profile names nothing.
pub(crate) const fn blocks_in(part: &[u8]) -> u64 {
    let _ = part;
    0
}

impl TikuNode {
    /// No translator in this build: only off is as asked.
    pub const fn set_dsp_xlat(&mut self, on: bool) -> bool {
        !on
    }

    /// No translator: no report.
    #[must_use]
    pub const fn dsp_xlat_report(&self, k: usize) -> Option<String> {
        let _ = k;
        None
    }

    /// No translator: no profile.
    #[must_use]
    pub const fn dsp_xlat_profile(&self) -> Option<Vec<u8>> {
        None
    }

    /// No translator: nothing to tell another node's.
    pub(crate) const fn dsp_profile_since(&self, k: usize, told: &mut Option<usize>, most: usize) -> Vec<u8> {
        let _ = (k, told, most);
        Vec::new()
    }

    /// No translator: none of its places taken.
    pub(crate) const fn dsp_places(&self, k: usize) -> u32 {
        let _ = k;
        0
    }

    /// No translator to begin anew.
    pub(crate) const fn dsp_xlat_afresh(&mut self, k: usize) {
        let _ = k;
    }

    /// No translator to warm.
    pub(crate) const fn warm_dsp(&mut self, k: usize, part: &[u8]) -> bool {
        let _ = (k, part);
        false
    }

    /// No translator to warm.
    pub const fn warm_dsp_xlat(&mut self, profile: &[u8]) -> bool {
        let _ = profile;
        false
    }
}
