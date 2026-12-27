// SPDX-License-Identifier: MPL-2.0

//! The MCU translator's stand-in for a build without an executor (`xlat-native` natively, `mcu-xlat-wasm` in a wasm
//! module). The node holds `Option<Box<McuXlat>>`, always `None` here; every call site compiles against these names.

use alloc::string::String;

use crate::node::UppNode;

pub use crate::mcu_xlat_setup::{McuXlatMode, McuXlatSetup};

/// No translator: no value.
#[derive(Debug)]
pub enum McuXlat {}

impl McuXlat {
    /// Never at work.
    #[inline(always)]
    pub(crate) const fn live_at(&self, _: u64) -> bool {
        match *self {}
    }

    /// Never at work.
    #[inline(always)]
    pub(crate) const fn heads(&self) -> bool {
        match *self {}
    }

    /// No translator: nothing kept.
    pub(crate) const fn loaded(&mut self) {
        match *self {}
    }
}

impl UppNode {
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

    /// No translator to make blocks.
    pub(crate) const fn mcu_xlat_makings(&mut self, on: bool) {
        let _ = on;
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

    /// How the MCU's code runs: interpreted, in this build.
    #[must_use]
    pub const fn mcu_xlat_mode(&self) -> McuXlatMode {
        McuXlatMode::Off
    }

    /// No translator in this build: anything but off is refused.
    ///
    /// # Errors
    ///
    /// Always but for [`McuXlatMode::Off`].
    pub fn set_mcu_xlat(&mut self, mode: McuXlatMode) -> Result<(), String> {
        match mode {
            McuXlatMode::Off => Ok(()),
            _ => Err(String::from("no MCU translator in this build")),
        }
    }

    /// No translator in this build: anything but off is refused.
    ///
    /// # Errors
    ///
    /// Always but for [`McuXlatMode::Off`].
    pub fn set_mcu_xlat_with(&mut self, mode: McuXlatMode, setup: McuXlatSetup) -> Result<(), String> {
        let _ = setup;
        self.set_mcu_xlat(mode)
    }

    /// Nothing to pause.
    pub fn set_mcu_xlat_paused(&mut self, paused: bool) {
        let _ = paused;
    }

    /// No runs to offer.
    pub fn set_mcu_xlat_heads(&mut self, heads: bool) {
        let _ = heads;
    }

    /// No translator: nothing made away.
    #[must_use]
    pub fn mcu_xlat_away(&self) -> bool {
        false
    }

    /// No counts.
    #[must_use]
    pub fn mcu_xlat_report(&self) -> Option<String> {
        None
    }

    /// No lockstep.
    #[must_use]
    pub fn mcu_xlat_checks(&self) -> Option<(u64, u64, u64)> {
        None
    }

    /// Never a run.
    #[inline(always)]
    pub(crate) fn mcu_xlat_step<const WAIT: bool>(&mut self, until_step: u64, n: &mut u64) -> bool {
        let _ = (until_step, n);
        false
    }

    /// Nothing pending.
    #[inline(always)]
    pub(crate) fn xlat_verify(&mut self) {}

    /// Nothing pending.
    #[inline(always)]
    pub(crate) fn xlat_pending(&self) -> bool {
        false
    }
}
