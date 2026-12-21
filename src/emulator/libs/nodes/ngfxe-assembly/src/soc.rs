// SPDX-License-Identifier: MPL-2.0

//! A die's SoC table as its node crate holds it ([`soc_table`]), cut down here to plain rows so no node crate's type
//! leaves the assembly: each block's place on the MCU's bus with its evidence, what it is, how its name is known, the
//! access widths the build's code uses and the units that reach it. The WD2 node crate (`node-wd2`) holds one, the
//! v3.2E die's (`ngfxe_node_wd2::map`), read before its machine is built; the UPP's and TIKU's node crates read their
//! blocks from their IP crates' register maps as they build their machines, and hold no such table.

use alloc::vec::Vec;

use ngfxe_desc::{Ev, ResolvedNode, SocKind};

use crate::assemble::AssemblyError;

/// What a row is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum RowKind {
    /// Memory: a NOR die, the SDRAM, on-chip ROM or RAM, RAM shared with a DSP.
    Memory,
    /// A register block code reaches, or whose place the build's tables name.
    Block,
    /// A window onto another agent's memory, or a port array.
    Window,
    /// A chip on a chip select.
    Chip,
    /// A declared catch-all: a block no code of the build reaches, or a span between blocks none reaches.
    CatchAll,
    /// A block the build names (its interrupt sources) whose registers no code reaches: declared, with no place.
    Unplaced,
}

/// One row of a die's SoC table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SocRow {
    /// Its name.
    pub name: &'static str,
    /// What it is, and how its extent is known.
    pub what: &'static str,
    /// Where it sits on the MCU's bus, `[base, size]`; `None` where its place is not known (an unplaced block).
    pub place: Option<[u32; 2]>,
    /// The evidence of its place, or of its having none; `None` for a place the table holds as unknown.
    pub ev: Option<Ev>,
    /// What it is, as a kind.
    pub kind: RowKind,
    /// How its name is known, in words: the die's own, inferred (and from what), named for its use, or none.
    pub basis: &'static str,
    /// The access widths the build's code uses (`ngfxe_emu_bus::widths`'s bits); 0 where no code reaches it.
    pub widths: u8,
    /// The units of the build whose code reaches it, each with its distinct sites; empty for memory and where no code
    /// reaches it.
    pub reach: &'static [(&'static str, u16)],
}

/// The SoC table of the die `node`'s silicon, as its node crate holds it: its rows by base, then the blocks it declares
/// with no place. `Ok(None)` for a line whose node crate holds no table (its machine reads its blocks as it is built).
///
/// # Errors
///
/// [`AssemblyError::NoNodeCrate`] for a line without a node crate in this build. [`AssemblyError::Node`] where the
/// board's memory windows cannot be resolved.
pub fn soc_table(node: &ResolvedNode) -> Result<Option<Vec<SocRow>>, AssemblyError> {
    let silicon = node.silicon();
    match silicon.soc {
        #[cfg(feature = "node-upp")]
        SocKind::Upp => Ok(None),
        #[cfg(feature = "node-tiku")]
        SocKind::Tiku => Ok(None),
        #[cfg(feature = "node-wd2")]
        SocKind::Wd2 => {
            let board = ngfxe_node_wd2::board_facts(node).map_err(AssemblyError::Node)?;
            Ok(Some(wd2::table(&board)))
        }
        #[cfg(not(feature = "node-upp"))]
        soc @ SocKind::Upp => Err(crate::build::refused(silicon.id, soc)),
        #[cfg(not(feature = "node-tiku"))]
        soc @ SocKind::Tiku => Err(crate::build::refused(silicon.id, soc)),
        #[cfg(not(feature = "node-wd2"))]
        soc @ SocKind::Wd2 => Err(crate::build::refused(silicon.id, soc)),
        soc @ (SocKind::Omap1 | SocKind::Mad | SocKind::Rap) => Err(crate::build::refused(silicon.id, soc)),
    }
}

/// The WD2 node crate's table.
#[cfg(feature = "node-wd2")]
mod wd2 {
    use alloc::vec::Vec;

    use ngfxe_node_wd2::map::{Block, Kind, NameBasis, UNPLACED, Unplaced, blocks_for};

    use super::{RowKind, SocRow};

    fn kind(k: Kind) -> RowKind {
        match k {
            Kind::Memory => RowKind::Memory,
            Kind::Block => RowKind::Block,
            Kind::Window => RowKind::Window,
            Kind::Chip => RowKind::Chip,
            Kind::CatchAll => RowKind::CatchAll,
        }
    }

    fn basis(b: NameBasis) -> &'static str {
        match b {
            NameBasis::Wd2 => "the die's own: its documents, its boot code's memory map or its code name it [C:fw]",
            NameBasis::Tiku => {
                "inferred: TIKU's register rows' name for the block at the same offset, of the same shape [D]"
            }
            NameBasis::Upp => "inferred: the UPP's name for the block at the same offset or of the same layout [D]",
            NameBasis::Use => "named for its use: no table names it [D]",
            NameBasis::None => "none: a span no code reaches, or a place no table names [U]",
        }
    }

    pub(super) fn row(b: &Block) -> SocRow {
        SocRow {
            name: b.name,
            what: b.what,
            place: b.span().map(|s| [s.base, s.size]),
            ev: b.place.ev().copied(),
            kind: kind(b.kind),
            basis: basis(b.basis),
            widths: b.widths,
            reach: b.reach,
        }
    }

    fn unplaced(u: &Unplaced) -> SocRow {
        SocRow {
            name: u.name,
            what: u.what,
            place: None,
            ev: Some(u.ev),
            kind: RowKind::Unplaced,
            basis: basis(NameBasis::Wd2),
            widths: 0,
            reach: &[],
        }
    }

    /// The v3.2E die's rows, then its unplaced blocks.
    pub(super) fn table(board: &ngfxe_node_wd2::BoardFacts) -> Vec<SocRow> {
        blocks_for(board)
            .map(|b| row(&b))
            .chain(UNPLACED.iter().map(unplaced))
            .collect()
    }
}

#[cfg(all(test, feature = "wd2"))]
mod tests {
    use super::*;

    /// Each WD2 board has its own chip selects and the same die rows, in address order with evidence.
    /// Unplaced blocks follow, and no code reaches a catch-all.
    #[test]
    fn a_wd2_die_s_table_is_its_node_crate_s() {
        let family = ngfxe_catalogue::CATALOGUE
            .families
            .iter()
            .find(|f| f.name == "wd2")
            .expect("registered under the feature wd2");
        for board in family.products.iter().flat_map(|p| p.boards.iter().copied()) {
            check_board_table(board);
        }
    }

    fn check_board_table(board: &'static ngfxe_desc::Board) {
        let r = ResolvedNode::of(board, board.step_node.id).expect("its node");
        let rows = soc_table(&r).expect("its node crate").expect("a table");
        let facts = ngfxe_node_wd2::board_facts(&r).unwrap();
        for (k, bank) in facts.banks.iter().enumerate() {
            let name = alloc::format!("NOR.CS{k}");
            let row = rows.iter().find(|r| r.name == name).expect("each flash bank");
            assert_eq!(row.kind, RowKind::Memory);
            assert_eq!(row.place, Some([bank.base, bank.bytes]));
        }
        if facts.banks.len() == 3 {
            let reference = ngfxe_node_wd2::map::BLOCKS.iter().map(wd2::row);
            assert!(rows.iter().copied().take(reference.len()).eq(reference));
        } else {
            assert!(!rows.iter().any(|r| r.name == "USB"));
        }
        let placed: Vec<&SocRow> = rows.iter().filter(|x| x.place.is_some()).collect();
        assert_eq!(placed.len(), ngfxe_node_wd2::map::BLOCKS.len());
        assert_eq!(rows.len() - placed.len(), ngfxe_node_wd2::map::UNPLACED.len());
        for w in placed.windows(2) {
            let ([a, sa], [b, _]) = (w[0].place.unwrap(), w[1].place.unwrap());
            assert!(
                u64::from(a) + u64::from(sa) <= u64::from(b),
                "{} reaches {}",
                w[0].name,
                w[1].name
            );
        }
        for x in &rows {
            let ev = x.ev.unwrap_or_else(|| panic!("{}: its evidence", x.name));
            assert!(ev.cite().names_source(), "{}: {}", x.name, ev.src());
            assert!(!x.what.is_empty() && !x.basis.is_empty(), "{}", x.name);
            if matches!(x.kind, RowKind::CatchAll | RowKind::Unplaced) {
                assert!(x.reach.is_empty() && x.widths == 0, "{}: no code reaches it", x.name);
            }
        }
        assert!(rows[placed.len()..].iter().all(|x| x.kind == RowKind::Unplaced));
    }

    /// The UPP's die holds no table of its own: its machine reads its blocks as it is built.
    #[cfg(feature = "upp")]
    #[test]
    fn a_upp_die_holds_none() {
        let board = ngfxe_catalogue::CATALOGUE
            .reference()
            .boards()
            .next()
            .expect("a reference board");
        let r = ResolvedNode::of(board, board.step_node.id).expect("its node");
        assert_eq!(soc_table(&r).map(|t| t.is_none()), Ok(true));
    }
}
