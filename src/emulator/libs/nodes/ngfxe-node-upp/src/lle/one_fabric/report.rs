// SPDX-License-Identifier: MPL-2.0

//! The one fabric's end-of-run lines: the instance's (the Lead3 subsystem's) and the bank windows'.

use super::*;

impl UppNode {
    /// The one fabric's end-of-run lines (the DSP's views, the banks each master reached that the other held); nothing
    /// without it. LLE mode prints them.
    ///
    /// # Errors
    ///
    /// The writer's.
    pub fn write_dsp_fabric_report(&self, f: &mut dyn fmt::Write) -> fmt::Result {
        let Some(d) = self.fab.dsp.as_deref() else {
            return Ok(());
        };
        d.report(f)?;
        match &self.fab.d.banks {
            Some(b) => b.report(f),
            None => Ok(()),
        }
    }
}
