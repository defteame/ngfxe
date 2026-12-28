// SPDX-License-Identifier: MPL-2.0

//! What the node reads of its board ([`board_facts`]).

use alloc::format;
use alloc::string::{String, ToString};

use ngfxe_desc::soc::omap1::Omap1Point;
use ngfxe_desc::{Attach, Fact, Part, PartRef, ResolvedNode};
use ngfxe_emu_core::build::NodeRefusal;
use ngfxe_part_mem::docg3::MODEL_KEY;

/// One floor of a DiskOnChip, data bytes.
const FLOOR: u64 = 64 << 20;

/// A board's facts.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct BoardFacts {
    /// The board's id.
    pub board_id: &'static str,
    /// The SDRAM's size in bytes, at [`crate::SDRAM_BASE`].
    pub sdram_bytes: u32,
    /// The DiskOnChip on chip select 0; `None` when the board has none.
    pub doc: Option<DocFacts>,
}

/// A board's DiskOnChip.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct DocFacts {
    /// Its parts-list name.
    pub part: &'static str,
    /// Its floors of 64 MB.
    pub floors: u8,
    /// The GPIO line its interrupt output is on.
    pub irq_gpio: u8,
}

pub(crate) fn err(what: impl Into<String>) -> NodeRefusal {
    NodeRefusal(what.into())
}

/// The facts of node `n`'s board. Its other parts, the displays among them, have no model yet and are passed over.
///
/// # Errors
///
/// [`NodeRefusal`]: a part at another line's point, no SDRAM or two, a size not known or past what the chip decodes,
/// a DiskOnChip of another kind or place.
pub fn board_facts(n: &ResolvedNode) -> Result<BoardFacts, NodeRefusal> {
    let mut sdram = None;
    let mut doc = None;
    for part in n.node.parts.iter().copied() {
        for a in part.attach {
            let Attach::Omap1(point) = a else {
                return Err(err(format!(
                    "{}: it attaches at another SoC line's point, and the OMAP1 node reads its own",
                    part.refdes.value().unwrap_or("a part")
                )));
            };
            match point {
                Omap1Point::Emiff => {}
                Omap1Point::DiskOnChip { cs, irq_gpio } => {
                    if doc.replace(disk_on_chip(part, cs, irq_gpio)?).is_some() {
                        return Err(err("two DiskOnChips on the board"));
                    }
                    continue;
                }
                _ => continue,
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
        doc,
    })
}

/// The DiskOnChip `part` at chip select `cs`, its interrupt on `irq_gpio`.
fn disk_on_chip(part: &Part, cs: &Fact<u8>, irq_gpio: &Fact<u8>) -> Result<DocFacts, NodeRefusal> {
    let need = |f: &Fact<u8>, what| f.require(what).map_err(|m| err(m.to_string()));
    if need(cs, "the DiskOnChip's chip select")? != 0 {
        return Err(err(
            "the DiskOnChip is not on chip select 0, the one the MPU starts from",
        ));
    }
    let Some(PartRef::Nand(chip)) = part.fit.default_part() else {
        return Err(err("the part at the DiskOnChip's point is no flash with a controller"));
    };
    if chip.model.value().map(|k| k.0) != Some(MODEL_KEY) {
        return Err(err(format!("{}: no model for its key in this build", chip.title)));
    }
    let bytes = chip
        .bytes
        .require("the DiskOnChip's size")
        .map_err(|m| err(m.to_string()))?;
    let floors = bytes / FLOOR;
    if bytes % FLOOR != 0 || !(1..=4).contains(&floors) {
        return Err(err(format!(
            "a DiskOnChip of {bytes} bytes, which is not 1 to 4 floors of 64 MB"
        )));
    }
    Ok(DocFacts {
        part: chip.title,
        floors: floors as u8,
        irq_gpio: need(irq_gpio, "the DiskOnChip's interrupt line")?,
    })
}
