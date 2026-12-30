// SPDX-License-Identifier: MPL-2.0

//! [`UppBuilder`], the UPP node's builder.

use alloc::boxed::Box;
use alloc::format;

use ngfxe_bts::Network;
use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::build::{Accel, LaidMedia, NodeBuildOptions, NodeRefusal};

use crate::board::{BoardFacts, board_facts};
use crate::build::boot_state;
use crate::config::UppOptions;
use crate::node::UppNode;

/// The UPP node's builder, with the signature every node crate's builder has ([`ngfxe_emu_core::build`]); the
/// assembly's dispatch on the die's SoC line holds them to it.
///
/// It reads the board's facts from the resolved node ([`crate::board::board_facts`]: the board, the node, its silicon,
/// its first companion) and takes the machine's options (the power key held from power-on, the bus trace), its knobs
/// ([`UppOptions`]), the network its radio camps on (`ngfxe_bts::Network`, built by the assembly), the laid media (the
/// NOR's die in the slot [`crate::surface::NOR`]) and the host's executors.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct UppBuilder;

impl UppBuilder {
    /// Builds the UPP node of `node`: its boot state, read off the media by the die's rule ([`boot_state`]), then the
    /// node ([`UppNode::build`]), which opens the bus trace last, before anything the trace records and before the
    /// assembly's flash check at reset.
    ///
    /// # Errors
    ///
    /// A node with no companion or a fact the machine needs unknown, and every refusal of [`UppNode::build`].
    pub fn build(
        node: &ResolvedNode,
        machine: &NodeBuildOptions,
        knobs: &UppOptions,
        net: Box<dyn Network>,
        media: LaidMedia,
        accel: &Accel,
    ) -> Result<UppNode, NodeRefusal> {
        let facts = facts_of(node)?;
        // where it starts: the die's boot contract read off the media (the entry is the node's)
        let boot = boot_state(&facts, &media);
        UppNode::build(&facts, machine, knobs, net, media, boot, accel)
    }
}

/// The node's board facts, boxed (`board_facts`): built in a separate frame, so the build's frame holds a pointer to
/// them and not their copies (clippy's `large_stack_frames`).
#[inline(never)]
pub(crate) fn facts_of(node: &ResolvedNode) -> Result<Box<BoardFacts>, NodeRefusal> {
    let companion = node.node.companion().ok_or_else(|| {
        NodeRefusal(format!(
            "board {}: node {} has no companion",
            node.board.id, node.node.id
        ))
    })?;
    board_facts(node.board, node.node, node.silicon(), companion)
        .map(Box::new)
        .map_err(|m| NodeRefusal(format!("{m}")))
}
