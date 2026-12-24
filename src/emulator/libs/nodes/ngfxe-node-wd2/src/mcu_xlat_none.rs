// SPDX-License-Identifier: MPL-2.0

//! The MCU translator's stand-in for a build without an executor. The node holds `Option<Box<McuXlat>>`, always `None`
//! here; every call site compiles against these names.

use alloc::boxed::Box;
use alloc::string::String;

use crate::mcu_xlat_setup::{McuXlatMode, McuXlatSetup};
use crate::node::Wd2Node;
use crate::node::stretch::End;

/// No translator: no value.
#[derive(Debug)]
pub(crate) enum McuXlat {}

impl Wd2Node {
    /// No translator in this build: anything but off is refused.
    ///
    /// # Errors
    ///
    /// Any mode but [`McuXlatMode::Off`].
    pub fn set_mcu_xlat(&mut self, mode: McuXlatMode, setup: McuXlatSetup) -> Result<(), String> {
        let _ = setup;
        match mode {
            McuXlatMode::Off => Ok(()),
            _ => Err(String::from("this build has no translator for the MCU")),
        }
    }

    /// How the MCU's code runs: interpreted, in this build.
    #[must_use]
    pub const fn mcu_xlat_mode(&self) -> McuXlatMode {
        McuXlatMode::Off
    }

    /// No translator to look at what was loaded.
    pub(crate) const fn mcu_xlat_loaded(&mut self) {}

    /// No translator to take up a breakpoint.
    pub(crate) const fn mcu_xlat_stopped(&mut self) {}

    /// No translator: no report.
    #[must_use]
    pub const fn mcu_xlat_report(&self) -> Option<String> {
        None
    }

    /// No translator: no run.
    #[must_use]
    pub const fn mcu_xlat_ran(&self) -> Option<u64> {
        None
    }

    /// No lockstep.
    #[must_use]
    pub const fn mcu_xlat_checks(&self) -> Option<(u64, u64)> {
        None
    }

    /// No translator to take another's place.
    #[allow(clippy::boxed_local)] // the translator's signature: the box it keeps
    pub(crate) fn mcu_xlat_put(&mut self, x: Box<McuXlat>) -> bool {
        match *x {}
    }

    /// No translator to give up.
    pub(crate) const fn mcu_xlat_take(&mut self) -> Option<Box<McuXlat>> {
        None
    }

    /// No translator: no block.
    pub(crate) fn mcu_xlat_blocks(x: &McuXlat) -> usize {
        match *x {}
    }

    /// No translator: nothing in flight.
    pub(crate) const fn mcu_xlat_queued(&self) -> usize {
        0
    }

    /// No translator: nothing in flight.
    pub(crate) const fn mcu_xlat_settle(&mut self, budget_us: u64) -> usize {
        let _ = budget_us;
        0
    }

    /// The MCU's instructions to count `last`, interpreted.
    pub(crate) fn mcu_code(&mut self, last: u64) -> End {
        self.run_long(last, false)
    }
}
