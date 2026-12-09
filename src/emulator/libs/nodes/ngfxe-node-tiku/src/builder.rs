// SPDX-License-Identifier: MPL-2.0

//! [`TikuBuilder`], the TIKU node's builder.

use alloc::boxed::Box;

use ngfxe_bts::Network;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, NodeBuildOptions, NodeRefusal};
use ngfxe_emu_instruments::trace::Header;

use crate::config::TikuOptions;
use crate::node::TikuNode;

/// The TIKU node's builder, in the shape every node crate's builder has ([`ngfxe_emu_core::build`]). It takes the
/// resolved node, the machine's options, the node's knobs ([`TikuOptions`]), the network its radio camps on
/// (`ngfxe_bts::Network`, built by the assembly) and the laid media (the NOR's die at [`crate::NOR_SLOT`], the NAND's
/// at [`crate::NAND_SLOT`]), builds the [`TikuNode`] and opens the bus trace with the machine's identities. The host's
/// executors are not read.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct TikuBuilder;

impl TikuBuilder {
    /// The TIKU node of `node`.
    ///
    /// # Errors
    ///
    /// [`NodeRefusal`]: a fact the machine needs is unknown, or no die is laid.
    pub fn build(
        node: &ResolvedNode,
        machine: &NodeBuildOptions,
        knobs: &TikuOptions,
        net: Box<dyn Network>,
        media: LaidMedia,
        accel: &Accel,
    ) -> Result<TikuNode, NodeRefusal> {
        let _ = accel;
        let mut n = TikuNode::build(node, machine, knobs, net, media)?;
        // the version-1 trace (no master in the records): no DSP has a port of its own
        if let Some(ids) = machine.trace {
            n.fab_mut().open_trace(&Header::new(ids.firmware, ids.machine_config));
        }
        Ok(n)
    }
}
