// SPDX-License-Identifier: MPL-2.0

//! [`MachineFacts`] from each node crate's board facts. Each dispatch arm (`crate::build`) cuts its crate's facts down
//! to these, so no node crate's own facts leave the assembly.

use alloc::vec::Vec;

use ngfxe_part_mem::nor::NorJedec;

/// What a built machine's header lines, identities and cadences read of its board.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MachineFacts {
    /// The board id (`--board`).
    pub board_id: &'static str,
    /// The board's reference clock, one machine tick per period.
    pub machine_hz: u64,
    /// The JEDEC triple the NOR answers.
    pub nor_jedec: NorJedec,
    /// The panels the board fits, the default first; empty where its node crate reads none.
    pub panels: Vec<&'static str>,
    /// The IrDA transceiver's part name (printed on the `ir-tcp` line); `None` if none is fitted or the node crate
    /// reads none.
    pub ir: Option<&'static str>,
    /// Where chip select 0 decodes the NOR.
    pub flash_base: u32,
    /// The decrypt-bypass alias of the NOR (0: none).
    pub flash_raw_alias: u32,
    /// The address of the word the entry is decoded from.
    pub entry_branch_at: u32,
}

/// A UPP board's facts as a machine keeps them; `flash_id`: the triple its NOR was told to answer, if any.
#[cfg(feature = "node-upp")]
pub(crate) fn upp_facts(
    f: &ngfxe_node_upp::board::BoardFacts,
    flash_id: Option<NorJedec>,
) -> alloc::boxed::Box<MachineFacts> {
    alloc::boxed::Box::new(MachineFacts {
        board_id: f.board_id,
        machine_hz: f.machine_hz,
        nor_jedec: flash_id.unwrap_or(f.nor_jedec),
        panels: f.panels.clone(),
        ir: f.ir.map(|ir| ir.part),
        flash_base: f.flash_base,
        flash_raw_alias: f.flash_raw_alias,
        entry_branch_at: f.entry_branch_at,
    })
}

/// A TIKU board's facts on the step clock `machine_hz`. `ngfxe_node_tiku::board_facts` reads no panel, so the options
/// identity names no panel unless `--lcd` does; adding it would change what such a run is. The NOR has no raw alias; the
/// entry is read off the image's header word ([`ngfxe_node_tiku::ENTRY_WORD_AT`]).
#[cfg(feature = "node-tiku")]
pub(crate) fn tiku_facts(f: &ngfxe_node_tiku::BoardFacts, machine_hz: u64) -> alloc::boxed::Box<MachineFacts> {
    alloc::boxed::Box::new(MachineFacts {
        board_id: f.board_id,
        machine_hz,
        nor_jedec: f.nor_jedec,
        panels: Vec::new(),
        ir: f.ir,
        flash_base: f.flash_base,
        flash_raw_alias: 0,
        entry_branch_at: ngfxe_node_tiku::ENTRY_WORD_AT,
    })
}

/// A WD2 board's facts on the step clock `machine_hz`: the first NOR die's id triple as its model answers it, no panel
/// read, no raw alias of the NOR; the entry is the reset vector, the image's first word
/// ([`ngfxe_node_wd2::ENTRY`]).
#[cfg(feature = "node-wd2")]
pub(crate) fn wd2_facts(
    f: &ngfxe_node_wd2::BoardFacts,
    nor_jedec: NorJedec,
    machine_hz: u64,
) -> alloc::boxed::Box<MachineFacts> {
    alloc::boxed::Box::new(MachineFacts {
        board_id: f.board_id,
        machine_hz,
        nor_jedec,
        panels: Vec::new(),
        ir: f.ir,
        flash_base: f.flash_base,
        flash_raw_alias: 0,
        entry_branch_at: ngfxe_node_wd2::ENTRY,
    })
}
