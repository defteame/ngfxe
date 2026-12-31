// SPDX-License-Identifier: MPL-2.0

//! The DSP translator's stand-in for a build without an executor: the DSP's code is interpreted.

use alloc::boxed::Box;
use alloc::string::String;

use ngfxe_cpu_c55x::xlat::Blocks;

use crate::fabric::Fab;
use crate::node::Omap1Node;

/// A translator's place in the fabric: always empty here.
pub(crate) type DspXlat = Box<dyn Blocks<Fab> + Send>;

/// No translator for the second fabric's DSP either.
pub(crate) fn second_xlat(_: &mut Fab, _: Option<&ngfxe_emu_core::build::Spawner>, _: bool) {}

/// No blocks to tell of.
pub(crate) const fn blocks_since(_: &Fab, _: &mut Option<usize>, _: usize) -> alloc::vec::Vec<u8> {
    alloc::vec::Vec::new()
}

/// Nor any to make.
pub(crate) const fn blocks_told(_: &mut Fab, _: &[u8]) {}

/// Nor any to count.
pub(crate) const fn blocks_anew(_: &mut Fab) {}

/// None ran.
pub(crate) fn blocks_ran(_: &Fab, _: usize) -> ngfxe_cpu_c55x::xlat::Ran {
    ngfxe_cpu_c55x::xlat::Ran::default()
}

/// Nor one that is made.
pub(crate) const fn blocks_here(_: &Fab) -> u32 {
    0
}

/// Nor more to make.
pub(crate) const fn blocks_made(_: &mut Fab) -> bool {
    false
}

impl Omap1Node {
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

    /// No translator: no report.
    #[must_use]
    pub const fn dsp_xlat_report(&self) -> Option<String> {
        None
    }
}
