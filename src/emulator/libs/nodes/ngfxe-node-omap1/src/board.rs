// SPDX-License-Identifier: MPL-2.0

//! What the node reads of its board ([`board_facts`]).

use alloc::format;
use alloc::string::{String, ToString};

use ngfxe_desc::soc::omap1::Omap1Point;
use ngfxe_desc::{Attach, PartRef, ResolvedNode};
use ngfxe_emu_core::build::NodeRefusal;

/// A board's facts.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BoardFacts {
    /// The board's id.
    pub board_id: &'static str,
    /// The SDRAM's size in bytes, at [`crate::SDRAM_BASE`].
    pub sdram_bytes: u32,
}

pub(crate) fn err(what: impl Into<String>) -> NodeRefusal {
    NodeRefusal(what.into())
}

/// The facts of node `n`'s board. Its other parts, the DiskOnChip and the displays, have no model yet and are passed
/// over.
///
/// # Errors
///
/// [`NodeRefusal`]: a part at another line's point, no SDRAM or two, a size not known or past what the chip decodes.
pub fn board_facts(n: &ResolvedNode) -> Result<BoardFacts, NodeRefusal> {
    let mut sdram = None;
    for part in n.node.parts.iter().copied() {
        for a in part.attach {
            let Attach::Omap1(point) = a else {
                return Err(err(format!(
                    "{}: it attaches at another SoC line's point, and the OMAP1 node reads its own",
                    part.refdes.value().unwrap_or("a part")
                )));
            };
            if !matches!(point, Omap1Point::Emiff) {
                continue;
            }
            let Some(PartRef::Mem(pkg)) = part.fit.default_part() else {
                return Err(err("the part on the SDRAM interface is no memory package"));
            };
            let ram = pkg
                .ram
                .ok_or_else(|| err("the package on the SDRAM interface carries no RAM die"))?;
            let bytes = ram.bytes.require("the SDRAM's size").map_err(|m| err(m.to_string()))?;
            if sdram.replace(bytes).is_some() {
                return Err(err("two parts attach at the SDRAM interface"));
            }
        }
    }
    let sdram_bytes = sdram.ok_or_else(|| err("no SDRAM attaches at the SDRAM interface"))?;
    if !sdram_bytes.is_power_of_two() || sdram_bytes > crate::SDRAM_MOST {
        return Err(err(format!(
            "an SDRAM of {sdram_bytes} bytes, which the chip does not decode"
        )));
    }
    Ok(BoardFacts {
        board_id: n.board.id,
        sdram_bytes,
    })
}
