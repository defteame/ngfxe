// SPDX-License-Identifier: MPL-2.0

//! The DSP translators' stand-in for a build without an executor (`xlat-native` natively): the DSPs' code is interpreted.

use alloc::string::String;

use crate::node::TikuNode;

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
}
