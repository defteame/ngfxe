// SPDX-License-Identifier: MPL-2.0

//! The DSP translator's stand-in for a build without an executor (`xlat-native` natively): the DSP's code is interpreted.

use alloc::string::String;
use alloc::vec::Vec;

use crate::node::Wd2Node;

/// No translator: a list names nothing.
pub(crate) const fn blocks_in(list: &[u8]) -> u64 {
    let _ = list;
    0
}

impl Wd2Node {
    /// No translator in this build: anything but off is refused.
    ///
    /// # Errors
    ///
    /// `on`.
    pub fn set_dsp_xlat(&mut self, on: bool) -> Result<(), String> {
        if on {
            return Err(String::from("this build has no translator for the DSP"));
        }
        Ok(())
    }

    /// No translator: none of its places taken.
    #[allow(clippy::unused_self, reason = "the translator's own takes it")]
    pub(crate) const fn dsp_places(&self) -> u32 {
        0
    }

    /// No translator to begin anew.
    #[allow(clippy::unused_self, reason = "the translator's own takes it")]
    pub(crate) const fn dsp_xlat_afresh(&mut self) {}

    /// No translator: it made no block.
    #[allow(clippy::unused_self, reason = "the translator's own takes it")]
    pub(crate) const fn dsp_made_since(&self, told: usize, most: usize) -> (Vec<u8>, usize) {
        let _ = most;
        (Vec::new(), told)
    }

    /// No translator to warm.
    #[allow(clippy::unused_self, reason = "the translator's own takes it")]
    pub(crate) const fn dsp_warm(&mut self, list: &[u8]) {
        let _ = list;
    }

    /// No translator: no report.
    #[must_use]
    pub const fn dsp_xlat_report(&self) -> Option<String> {
        None
    }
}
