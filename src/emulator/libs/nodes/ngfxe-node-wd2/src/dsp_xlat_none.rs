// SPDX-License-Identifier: MPL-2.0

//! The DSP translator's stand-in for a build without an executor (`xlat-native` natively): the DSP's code is interpreted.

use alloc::string::String;

use crate::node::Wd2Node;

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

    /// No translator: no report.
    #[must_use]
    pub const fn dsp_xlat_report(&self) -> Option<String> {
        None
    }
}
