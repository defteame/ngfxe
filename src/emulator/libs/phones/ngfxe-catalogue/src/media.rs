// SPDX-License-Identifier: MPL-2.0

//! A board's flash dies, each at its bus base, read from the board's parts: what the factory lays a build's image on.
//! A die's base is where its package attaches (the UPP's chip select 0 decodes at the silicon's `flash_cs0`; a WD2
//! bank, a TIKU or MAD2 flash interface names its base); its size comes from its NOR die's sector map.
//!
//! A die's erase sectors come from the same map ([`flash_sectors`]): what a phone's own store of records is laid in.
//!
//! The order is the board's: nodes, each node's parts, each part's points. A point whose base the descriptors do not
//! give (an OMAP1 EMIFS chip select, a RAP memory interface, an unknown fact) is an error, never guessed.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use ngfxe_desc::{Attach, Board, FlashBase, Node, NorDie, Part, PartRef};

/// One flash die as it decodes on its node's bus.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FlashDie {
    /// The node's id (`"upp"`).
    pub node: &'static str,
    /// The part's position (`"D450"`), where known.
    pub refdes: Option<&'static str>,
    /// Where the die decodes.
    pub base: u32,
    /// Its size in bytes.
    pub bytes: u32,
}

/// The base a flash point decodes at on `node` ([`Attach::flash_base`]); `Ok(None)` for a point that is not a flash
/// point.
fn flash_base(node: &Node, at: &Attach) -> Result<Option<u32>, String> {
    match at.flash_base(node.silicon) {
        FlashBase::NotFlash => Ok(None),
        FlashBase::At { base, name } => base
            .value()
            .map(Some)
            .ok_or_else(|| format!("node '{}': the base of {name} is not known", node.id)),
        FlashBase::NotDescribed { name } => Err(format!("node '{}': {name} is not in the descriptors", node.id)),
    }
}

/// Every flash die the board fits, each at its bus base; `Err` names a die whose base or size the descriptors do not
/// give.
pub fn flash_dies(board: &Board) -> Result<Vec<FlashDie>, String> {
    let mut out = Vec::new();
    for node in board.nodes {
        out.extend(node_flash_dies(board, node)?);
    }
    Ok(out)
}

/// The flash dies `node` of `board` fits, as [`flash_dies`] gives the board's: what a board another node of which is
/// declared absent is read by.
pub fn node_flash_dies(board: &Board, node: &Node) -> Result<Vec<FlashDie>, String> {
    let mut out = Vec::new();
    for (part, base, nor) in node_nors(node)? {
        let bytes = nor.geometry.total_bytes.value().ok_or_else(|| {
            format!(
                "board {}: the size of the NOR die at 0x{base:08X} is not known",
                board.id
            )
        })?;
        out.push(FlashDie {
            node: node.id,
            refdes: part.refdes.value(),
            base,
            bytes,
        });
    }
    Ok(out)
}

/// The NOR dies `node` fits, each with its part and its bus base.
fn node_nors(node: &Node) -> Result<Vec<(&'static Part, u32, &'static NorDie)>, String> {
    let mut out = Vec::new();
    for &part in node.parts {
        for at in part.attach {
            let Some(base) = flash_base(node, at)? else { continue };
            let Some(PartRef::Mem(package)) = part.fit.default_part() else {
                continue;
            };
            let Some(nor) = package.nor else { continue };
            out.push((part, base, nor));
        }
    }
    Ok(out)
}

/// The erase sectors of every flash die the board fits, each one's bus address and length, by the die's sector map;
/// `Err` names a die whose base or map the descriptors do not give.
pub fn flash_sectors(board: &Board) -> Result<Vec<(u32, u32)>, String> {
    let mut out = Vec::new();
    for node in board.nodes {
        for (_, base, nor) in node_nors(node)? {
            let regions = nor.geometry.regions.value().ok_or_else(|| {
                format!(
                    "board {}: the sectors of the NOR die at 0x{base:08X} are not known",
                    board.id
                )
            })?;
            for r in regions {
                out.extend((0..r.count).map(|n| (base + r.first_off + n * r.sector_bytes, r.sector_bytes)));
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The sectors of a registered board tile its dies: they follow each other from each die's base to its end.
    #[test]
    fn a_board_s_sectors_tile_its_dies() {
        let mut boards = 0;
        for b in crate::CATALOGUE.boards() {
            let (Ok(dies), Ok(sectors)) = (flash_dies(b), flash_sectors(b)) else {
                continue;
            };
            boards += 1;
            let mut left = sectors.as_slice();
            for d in &dies {
                let mut at = d.base;
                while at < d.base + d.bytes {
                    let ((base, len), rest) = left.split_first().expect("a sector");
                    assert_eq!((*base, *len > 0), (at, true), "{}: {d:?}", b.id);
                    at += len;
                    left = rest;
                }
                assert_eq!(at, d.base + d.bytes, "{}: {d:?}", b.id);
            }
            assert!(left.is_empty(), "{}: {left:x?}", b.id);
        }
        assert!(boards > 0, "a board with its sectors");
    }

    /// Every registered board, of any family, has a die, each at a base its point gives ([`Attach::flash_base`]); a node
    /// its pairings declare absent is passed over.
    #[test]
    fn every_registered_board_has_its_dies_at_their_points_bases() {
        let absent = crate::dsp::absent_nodes(&crate::CATALOGUE);
        for b in crate::CATALOGUE.boards() {
            let mut dies = Vec::new();
            for n in b.nodes.iter().filter(|n| !absent.contains(&(b.id, n.id))) {
                dies.extend(node_flash_dies(b, n).expect("its dies"));
            }
            assert!(!dies.is_empty(), "{}: a die to lay a build on", b.id);
            for d in &dies {
                let node = b.nodes.iter().find(|n| n.id == d.node).expect("a node of the board");
                let answered: Vec<u32> = node
                    .parts
                    .iter()
                    .filter(|p| p.refdes.value() == d.refdes)
                    .flat_map(|p| p.attach.iter())
                    .filter_map(|a| match a.flash_base(node.silicon) {
                        FlashBase::At { base, .. } => base.value(),
                        FlashBase::NotFlash | FlashBase::NotDescribed { .. } => None,
                    })
                    .collect();
                assert!(answered.contains(&d.base), "{}: {d:?} against {answered:x?}", b.id);
                assert!(d.bytes > 0, "{}: {d:?}", b.id);
            }
        }
    }

    /// Each reference board has one 16 MiB die at `0x01000000` on its step node.
    #[test]
    fn the_reference_boards_lay_one_16_mib_die_at_0x01000000() {
        let mut n = 0;
        for b in crate::CATALOGUE.reference().boards() {
            let dies = flash_dies(b).expect("its dies");
            assert_eq!(dies.len(), 1, "{}", b.id);
            assert_eq!((dies[0].base, dies[0].bytes), (0x0100_0000, 0x0100_0000), "{}", b.id);
            assert_eq!(dies[0].node, b.step_node.id, "{}", b.id);
            n += 1;
        }
        assert_eq!(n, crate::REFERENCE_BOARDS.len());
    }
}
