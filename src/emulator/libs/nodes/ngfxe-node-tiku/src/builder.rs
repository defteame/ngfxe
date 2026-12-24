// SPDX-License-Identifier: MPL-2.0

//! [`TikuBuilder`], the TIKU node's builder.

use alloc::boxed::Box;

use ngfxe_bts::Network;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, NodeBuildOptions, NodeRefusal};
use ngfxe_emu_instruments::trace::Header;

use crate::config::TikuOptions;
use crate::mcu_xlat::McuXlatMode;
use crate::node::TikuNode;

/// The TIKU node's builder, in the shape every node crate's builder has ([`ngfxe_emu_core::build`]). It takes the
/// resolved node, the machine's options, the node's knobs ([`TikuOptions`]), the network its radio camps on
/// (`ngfxe_bts::Network`, built by the assembly) and the laid media (the NOR's die at [`crate::NOR_SLOT`], the NAND's
/// at [`crate::NAND_SLOT`]), builds the [`TikuNode`], opens the bus trace with the machine's identities and, where the
/// build has them, turns the MCU's translator (`crate::mcu_xlat`) and the DSPs' (`crate::dsp_xlat`) on, their blocks compiled
/// on the host's threads, the DSPs' warm from an earlier session's profile where the options hold one.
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
        let mut n = TikuNode::build(node, machine, knobs, net, media)?;
        #[cfg(dsp_xlat)]
        n.spawn.clone_from(&accel.spawn);
        if let Some(b) = n.fab.beside.as_deref_mut() {
            b.core.clone_from(&accel.core);
            b.lender.clone_from(&accel.line);
        }
        // a build or a host without one interprets
        let _ = n.set_mcu_xlat(McuXlatMode::On);
        let _ = n.set_dsp_xlat(true);
        // an earlier session's profile: its blocks made at first meeting; one not this firmware's leaves the start cold
        if let Some(p) = &knobs.dsp_xlat_profile {
            let _ = n.warm_dsp_xlat(p);
        }
        // the version-1 trace (no master in the records): no DSP has a port of its own
        if let Some(ids) = machine.trace {
            n.fab_mut().open_trace(&Header::new(ids.firmware, ids.machine_config));
        }
        Ok(n)
    }
}
