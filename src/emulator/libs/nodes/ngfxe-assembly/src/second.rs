// SPDX-License-Identifier: MPL-2.0

//! A processor of a phone run ahead on a processor core the host lends, in a module of its own
//! (`ngfxe_node_tiku::line`): the service at the far end of the line, over the catalogue's boards.

use ngfxe_desc::ResolvedNode;
use ngfxe_emu_core::line::FarLine;

/// One service at the far end of `l`; false where the phone asked for cannot be served.
pub fn serve(l: &mut dyn FarLine) -> bool {
    ngfxe_node_tiku::line::serve(l, |id| {
        let b = ngfxe_catalogue::CATALOGUE.board(id)?;
        ResolvedNode::of(b, b.step_node.id)
    })
}
