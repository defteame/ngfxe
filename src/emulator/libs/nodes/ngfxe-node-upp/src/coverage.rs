// SPDX-License-Identifier: MPL-2.0

//! The node's blocks as the coverage table reads them (`--coverage`, [`ngfxe_emu_instruments::coverage`]): each row of
//! the access-control table ([`crate::BLOCKS`]) with the registers its model dispatches through.
//!
//! A block dispatched through a table brings it ([`Block::of_table`]); the UIF brings its two (with the CBUS master's,
//! [`ngfxe_ip_upp::uif`]), and LLE mode's latch blocks their register lists at the block's rung. The ACCIF, dispatched
//! by hand, has no table ([`Block::no_table`]). A scratch block has no registers ([`Block::unmodelled`]): every access
//! to it is unmodelled.
//!
//! Only the MCU's accesses are counted: the probes sit on the MCU's bus, and the DSP reaches these blocks through the
//! RHEA bus, which has its own observer.

use alloc::vec::Vec;

use ngfxe_emu_bus::Device;
use ngfxe_emu_instruments::coverage::Block;
use ngfxe_ip_upp::{
    brain, cdma, coder, ctsi, dspmif, ebusc, lead3mmi, mfi, pll, pup, rxm, scu, simif, sti, testif, uif,
};

use crate::build::is_scratch;
use crate::lle::block_name;
use crate::lle::crates::megacell::rhea as megarhea;
use crate::node::{Answer, BLOCKS, BlockRow};

/// The node's blocks: `wiring`, the board wires the test interface; `lle`, LLE mode's map.
#[must_use]
pub(crate) fn blocks(wiring: bool, lle: bool) -> Vec<Block> {
    BLOCKS.iter().map(|b| block(b, wiring, lle)).collect()
}

/// One block, by the name its map gives it.
fn block(b: &BlockRow, wiring: bool, lle: bool) -> Block {
    let (base, size) = (b.base, b.size);
    let name = if lle { block_name(base, b.name) } else { b.name };
    if is_scratch(b.answer, wiring, lle) {
        return Block::unmodelled(name, base, size);
    }
    match b.answer {
        Answer::Rhea => Block::of_table(name, base, size, &megarhea::REGS),
        Answer::Lead3mmi => Block::of_table(name, base, size, &lead3mmi::REGS),
        Answer::Pll(_) => Block::of_table(name, base, size, &pll::REGS),
        Answer::Dspmif => Block::of_table(name, base, size, &dspmif::REGS),
        Answer::Ebusc => Block::of_table(name, base, size, &ebusc::REGS),
        Answer::Sti => Block::of_table(name, base, size, &sti::STI_REGS),
        // the MCU's accesses go straight to the latches the DSP's table names
        Answer::Testif => Block::of_table(name, base, size, &testif::DSP_REGS),
        Answer::Ctsi if lle => Block::of_table(name, base, size, &ctsi::dsp::REGS_LLE),
        Answer::Ctsi => Block::of_table(name, base, size, &ctsi::REGS),
        Answer::Pup => Block::of_table(name, base, size, &pup::REGS),
        Answer::Uif => Block::of_rows(name, base, size, uif::REGS.rows().chain(uif::cbus::REGS.rows())),
        Answer::Simif => Block::of_table(name, base, size, &simif::REGS),
        Answer::Brain => Block::of_table(name, base, size, &brain::REGS),
        Answer::Coder => Block::of_rows(
            name,
            base,
            size,
            coder::BLOCK.rows(<coder::Coder as Device>::FIDELITY.rung),
        ),
        Answer::Mfi => Block::of_rows(name, base, size, mfi::BLOCK.rows(<mfi::Mfi as Device>::FIDELITY.rung)),
        Answer::Cdma => Block::of_rows(
            name,
            base,
            size,
            cdma::BLOCK.rows(<cdma::Cdma as Device>::FIDELITY.rung),
        ),
        Answer::Rxm => Block::of_rows(name, base, size, rxm::BLOCK.rows(<rxm::Rxm as Device>::FIDELITY.rung)),
        Answer::Scu => Block::of_rows(name, base, size, scu::BLOCK.rows(<scu::Scu as Device>::FIDELITY.rung)),
        // the ACCIF, dispatched by hand: what it touches is listed, unclassed (a scratch block is unmodelled, above)
        Answer::Accif | Answer::Scratch => Block::no_table(name, base, size),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every modelled block lists its registers, except the ACCIF, dispatched by hand; an unmodelled block lists none.
    /// A forgotten list would report a modelled register as not modelled.
    #[test]
    fn every_modelled_block_brings_its_registers() {
        for (wiring, lle) in [(false, false), (false, true), (true, false), (true, true)] {
            for (b, r) in blocks(wiring, lle).iter().zip(&BLOCKS) {
                let name = b.name();
                let scratch = is_scratch(r.answer, wiring, lle);
                match b.registers() {
                    None => assert_eq!(name, "ACCIF", "dispatched by hand (wiring {wiring}, LLE {lle})"),
                    Some(0) => assert!(scratch, "{name}: a model answers it (wiring {wiring}, LLE {lle})"),
                    Some(_) => assert!(!scratch, "{name}: no model answers it (wiring {wiring}, LLE {lle})"),
                }
            }
        }
    }

    #[test]
    fn the_list_is_the_access_control_table() {
        assert_eq!(blocks(false, false).len(), BLOCKS.len());
    }
}
