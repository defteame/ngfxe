// SPDX-License-Identifier: MPL-2.0

//! The MPU translator's stand-in for a build without an executor. The node holds `Option<Box<MpuXlat>>`, always `None`
//! here; every call site compiles against these names.

use alloc::string::String;

use ngfxe_emu_bus::Stores;
use ngfxe_emu_core::{RunExit, RunOn, StoreId, Time};

use crate::mpu_xlat_setup::{MpuXlatMode, MpuXlatSetup};
use crate::node::Omap1Node;

/// No translator: no value.
#[derive(Debug)]
pub(crate) enum MpuXlat {}

/// No translator to lay the memories out for: each stays by itself.
pub(crate) const fn arena(stores: &mut Stores, sdram: StoreId, sram: &[StoreId]) {
    let _ = (stores, sdram, sram);
}

impl Omap1Node {
    /// No translator in this build: anything but off is refused.
    ///
    /// # Errors
    ///
    /// Any mode but [`MpuXlatMode::Off`].
    pub fn set_mpu_xlat(&mut self, mode: MpuXlatMode, setup: MpuXlatSetup) -> Result<(), String> {
        let _ = setup;
        match mode {
            MpuXlatMode::Off => Ok(()),
            _ => Err(String::from("this build has no translator for the MPU")),
        }
    }

    /// How the MPU's code runs: interpreted, in this build.
    #[must_use]
    pub const fn mpu_xlat_mode(&self) -> MpuXlatMode {
        MpuXlatMode::Off
    }

    /// No translator to look at what was loaded.
    pub(crate) const fn mpu_xlat_loaded(&mut self) {}

    /// No translator: no report.
    #[must_use]
    pub const fn mpu_xlat_report(&self) -> Option<String> {
        None
    }

    /// No translator: no run.
    #[must_use]
    pub const fn mpu_xlat_ran(&self) -> Option<u64> {
        None
    }

    /// No lockstep.
    #[must_use]
    pub const fn mpu_xlat_checks(&self) -> Option<(u64, u64)> {
        None
    }

    /// The MPU's instructions to `limit`, interpreted.
    #[inline]
    pub(crate) fn mpu_code(&mut self, limit: Time) -> RunExit {
        RunOn::run(&mut *self.cpu, &mut *self.fab, limit)
    }
}
