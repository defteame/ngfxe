// SPDX-License-Identifier: MPL-2.0

//! LLE mode's DSP I/O on the one fabric: the RHEA dual view attached and its I/O view handed to the fabric.

use super::*;

impl UppNode {
    /// Attaches the RHEA dual view from the die's RHEA facts ([`UppNode::attach_rhea`], with `extra`, the blocks only
    /// the DSP reaches: LLE mode's megacell pages) with the view id [`IO_VIEW`], and hands the I/O view to the fabric.
    /// The Lead3's port accesses then reach the node's blocks at `o = 2p`, and undeclared ports the bus's latch. A
    /// build step before the DSP runs; HLE mode never calls it.
    ///
    /// # Errors
    ///
    /// No one fabric; the I/O view attached already; the RHEA bus's refusal (nothing is attached then).
    pub(crate) fn attach_dsp_io(
        &mut self,
        extra: &[(&'static str, u16, u32, ngfxe_emu_bus::DevId)],
    ) -> Result<(), NodeRefusal> {
        let map = match self.fab.dsp.as_deref() {
            None => {
                return Err(refuse(
                    "no DSP views to hold the I/O view: the node was built on MemoryMap::Hle",
                ));
            }
            Some(d) if d.io_attached() => return Err(refuse("the DSP's I/O view is attached already")),
            Some(d) => ngfxe_desc::RheaMap {
                mcu_base: d.rhea.mcu_base,
                scale: d.rhea.scale,
                ports: d.rhea.ports,
            },
        };
        // the I/O view with the fabric's id, in the I/O space (`RheaBus::io_view`)
        let io = self.attach_rhea(&map, IO_VIEW, extra)?;
        if let Some(d) = self.fab.dsp.as_deref_mut() {
            d.set_io_view(io);
        }
        Ok(())
    }
}
