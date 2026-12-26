// SPDX-License-Identifier: MPL-2.0

//! The node's blocks for the coverage table (`--coverage`, [`ngfxe_emu_instruments::coverage`]): each row of the map
//! ([`crate::map::BLOCKS`]) with the registers its model dispatches through. A block dispatched by hand has no table; a
//! latch block or a refused one has no registers, so every access to it counts as not modelled.

use alloc::vec::Vec;

use ngfxe_emu_bus::Device;
use ngfxe_emu_instruments::coverage::Block;
use ngfxe_ip_lead3::{api, dspsio, dsptimer, rhea};
use ngfxe_ip_omap::w2fc;
use ngfxe_ip_tiku::{funcif, gprscip, tc};
use ngfxe_ip_upp::{coder, ctsi, dspmif, lead3mmi, mfi, pll, pup, scu, simif, sti, uif};
use ngfxe_ip_wd2::{brain, ccp, dif, gpio, icv, mmc, sdma, timer};

use crate::map::{Answer, BLOCKS};

/// The node's blocks.
#[must_use]
pub fn blocks() -> Vec<Block> {
    BLOCKS.iter().map(block).collect()
}

fn block(b: &crate::map::Block) -> Block {
    let (name, base, size) = (b.name, b.base, b.size);
    match b.answer {
        Answer::Ctsi => Block::of_table(name, base, size, &ctsi::tiku::REGS_TIKU),
        Answer::Pup => Block::of_table(name, base, size, &pup::REGS),
        Answer::Uif => Block::of_rows(name, base, size, uif::REGS.rows().chain(uif::cbus::REGS.rows())),
        Answer::Simif => Block::of_table(name, base, size, &simif::REGS),
        Answer::Pll(_) => Block::of_table(name, base, size, &pll::REGS),
        Answer::Sti => Block::of_table(name, base, size, &sti::tiku::STI_REGS),
        Answer::DspMif(_) => Block::of_table(name, base, size, &dspmif::REGS),
        Answer::Mmi(_) => Block::of_table(name, base, size, &lead3mmi::REGS),
        Answer::Api(_) => Block::of_table(name, base, size, &api::REGS),
        Answer::Rhea(_) => Block::of_table(name, base, size, &rhea::REGS),
        Answer::DspTimer => Block::of_table(name, base, size, &dsptimer::REGS),
        Answer::DspSio | Answer::Pcm => Block::of_table(name, base, size, &dspsio::REGS),
        Answer::Funcif => Block::of_table(name, base, size, &funcif::REGS),
        Answer::Tc => Block::of_table(name, base, size, &tc::REGS),
        Answer::Usb => Block::of_table(name, base, size, &w2fc::REGS),
        Answer::Gprscip => Block::of_table(name, base, size, &gprscip::REGS),
        Answer::Brain => Block::of_table(name, base, size, &brain::REGS),
        Answer::Icv | Answer::Ficv => Block::of_table(name, base, size, &icv::REGS),
        Answer::Sdma => Block::of_table(name, base, size, &sdma::REGS),
        Answer::Counter(_) => Block::of_table(name, base, size, &timer::REGS),
        Answer::Gpio(_) => Block::of_table(name, base, size, &gpio::REGS),
        Answer::Mmc => Block::of_table(name, base, size, &mmc::REGS),
        Answer::Ccp => Block::of_table(name, base, size, &ccp::REGS),
        Answer::Dif => Block::of_table(name, base, size, &dif::REGS),
        Answer::Accif | Answer::C349 => Block::no_table(name, base, size),
        // the UPP's named latches (their LLE side): registers from the latch table, at the model's rung
        Answer::Mfi => Block::of_rows(name, base, size, mfi::BLOCK.rows(<mfi::Mfi as Device>::FIDELITY.rung)),
        Answer::Scu => Block::of_rows(name, base, size, scu::BLOCK.rows(<scu::Scu as Device>::FIDELITY.rung)),
        Answer::Coder => Block::of_rows(
            name,
            base,
            size,
            coder::BLOCK.rows(<coder::Coder as Device>::FIDELITY.rung),
        ),
        Answer::Latches(_) | Answer::Refused(_) => Block::unmodelled(name, base, size),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A modelled block brings its registers, except the two dispatched by hand; a latch or refused block has none.
    #[test]
    fn every_modelled_block_brings_its_registers() {
        for (b, row) in blocks().iter().zip(BLOCKS) {
            match row.answer {
                Answer::Accif | Answer::C349 => assert!(b.registers().is_none(), "{}", row.name),
                Answer::Latches(_) | Answer::Refused(_) => assert_eq!(b.registers(), Some(0), "{}", row.name),
                _ => assert!(b.registers().is_some_and(|n| n > 0), "{}", row.name),
            }
        }
    }
}
