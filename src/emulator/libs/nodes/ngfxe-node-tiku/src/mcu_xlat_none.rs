// SPDX-License-Identifier: MPL-2.0

//! The MCU translator's stand-in for a build without an executor (`xlat-native` natively). The node holds
//! `Option<Box<McuXlat>>`, always `None` here; every call site compiles against these names.

use alloc::string::String;

use ngfxe_cpu_arm::arch::stretch::Stretch;

use crate::node::TikuNode;

pub use crate::mcu_xlat_setup::{MaskStats, McuXlatMode, McuXlatSetup};

/// No translator: no value.
#[derive(Debug)]
pub enum McuXlat {}

impl TikuNode {
    /// How the MCU's code runs: interpreted, in this build.
    #[must_use]
    pub const fn mcu_xlat_mode(&self) -> McuXlatMode {
        McuXlatMode::Off
    }

    /// No translator in this build: anything but off is refused.
    ///
    /// # Errors
    ///
    /// Any mode but [`McuXlatMode::Off`].
    pub fn set_mcu_xlat(&mut self, mode: McuXlatMode) -> Result<(), String> {
        self.set_mcu_xlat_with(mode, McuXlatSetup::default())
    }

    /// As [`TikuNode::set_mcu_xlat`].
    ///
    /// # Errors
    ///
    /// Any mode but [`McuXlatMode::Off`].
    pub fn set_mcu_xlat_with(&mut self, mode: McuXlatMode, setup: McuXlatSetup) -> Result<(), String> {
        let _ = setup;
        match mode {
            McuXlatMode::Off => Ok(()),
            _ => Err(String::from("this build has no translator for the MCU")),
        }
    }

    /// No translator: no report.
    #[must_use]
    pub const fn mcu_xlat_report(&self) -> Option<String> {
        None
    }

    /// No translator to take another's place.
    #[allow(clippy::boxed_local)] // the translator's signature: the box it keeps
    pub(crate) fn mcu_xlat_put(&mut self, x: alloc::boxed::Box<McuXlat>) -> bool {
        match *x {}
    }

    /// No translator to give up.
    pub(crate) const fn mcu_xlat_take(&mut self) -> Option<alloc::boxed::Box<McuXlat>> {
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

    /// No translator to keep records.
    pub(crate) const fn mcu_xlat_record(&mut self, on: bool) {
        let _ = on;
    }

    /// No translator: no record.
    pub(crate) const fn mcu_xlat_records(&self) -> usize {
        0
    }

    /// No translator's records.
    pub(crate) const fn mcu_xlat_store(&self) -> Option<alloc::vec::Vec<u8>> {
        None
    }

    /// No translator: a store's part for it is passed over.
    pub(crate) const fn mcu_xlat_reads(&self, bytes: &[u8]) -> bool {
        let _ = bytes;
        true
    }

    /// No translator to take a store.
    pub(crate) const fn mcu_xlat_take_store(&mut self, bytes: &[u8]) -> bool {
        let _ = bytes;
        false
    }

    /// No lockstep.
    #[must_use]
    pub const fn mcu_xlat_checks(&self) -> Option<(u64, u64)> {
        None
    }

    /// No masking: no translator.
    #[must_use]
    pub const fn mcu_xlat_mask(&self) -> Option<MaskStats> {
        None
    }

    /// The MCU's instructions to count `last`, interpreted (with the waiting loops' rule, `crate::mcu_wait`).
    #[inline(always)]
    pub(crate) fn mcu_code(&mut self, last: u64) -> Stretch {
        self.mcu_interpret(last)
    }
}
