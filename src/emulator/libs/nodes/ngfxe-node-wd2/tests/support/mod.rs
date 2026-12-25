// SPDX-License-Identifier: MPL-2.0

//! A quiet network for the node's tests, as TIKU's node's tests have one: the radio layer's port
//! (`ngfxe_bts::Network`) with nothing on it, the virtual network (`ngfxe-vnet`) being out of this layer's reach. No
//! cell is on the air (`--net off`); a frame clock at the machine's 26 MHz with no block, synchronisation, call or far
//! end; and one section, `net`, saved empty.

#![allow(dead_code, reason = "each test file uses its own part")]

pub(crate) mod asm;
pub(crate) mod board;
pub(crate) mod mcu;
pub(crate) mod two;

use ngfxe_bts::speech::{FarForm, Plan};
use ngfxe_bts::{Engine, Layout, Network};
use ngfxe_emu_core::surface::SoundContent;
use ngfxe_emu_core::{Effects, Leaf, leaf};
use ngfxe_emu_state::Visitor;
use ngfxe_gsm::tdma;
use ngfxe_um::{AirClock, AirL2, L2Block, NOISE_DBM, UmBlock};

/// The machine's clock.
const HZ: u64 = 26_000_000;

/// A quiet network: a frame clock with nothing on it, no cell on the air.
pub(crate) struct Quiet;

impl AirL2 for Quiet {
    fn rxlev(&self, _: u16) -> i32 {
        NOISE_DBM
    }
    fn sync(&self, _: u16) -> Option<u8> {
        None
    }
    fn clock(&mut self, now: u64) -> AirClock {
        let tpf = tdma::ticks_per_frame(HZ);
        let k = now / tpf;
        AirClock {
            frame: (k % u64::from(tdma::HYPERFRAME)) as u32,
            start: k * tpf,
        }
    }
    fn dl(&mut self, _: &mut Effects, _: &UmBlock, _: &mut L2Block) -> bool {
        false
    }
    fn ul(&mut self, _: &mut Effects, _: &UmBlock, _: &L2Block) {}
    fn rach(&mut self, _: &mut Effects, _: u16, _: u32, _: u8) {}
}

impl Engine for Quiet {
    fn layout(&self) -> Layout {
        Layout {
            arfcn: 62,
            bsic: (1 << 3) | 5,
            sdcch_tn: 1,
            tch_tn: 2,
            pdch_tn: None,
            pdch_more: 0,
            rxlev_dbm: -62,
            ticks_per_frame: tdma::ticks_per_frame(HZ),
        }
    }
    fn tch_active(&self) -> bool {
        false
    }
}

impl Network for Quiet {
    fn on_air(&self) -> bool {
        false
    }
    fn call_active(&self) -> bool {
        false
    }
    fn call_active_at(&self) -> u64 {
        0
    }
    fn far_plan(&self) -> Option<Plan> {
        None
    }
    fn far_wants(&self, _: FarForm, _: &mut Vec<[u8; 32]>) {}
    fn far_give(&mut self, _: [u8; 32], _: &SoundContent) {}
    fn far_content(&self, _: &[u8; 32]) -> Option<&SoundContent> {
        None
    }
    fn sections(&self, out: &mut Vec<(u8, Leaf)>) {
        out.push((0, leaf!("net", 4)));
    }
    fn visit_section(&mut self, _: u8, _: &mut dyn Visitor) {}
    fn twin(&self) -> Option<Box<dyn Network>> {
        Some(Box::new(Quiet))
    }
    fn facts(&self) -> Option<Vec<u8>> {
        Some(Vec::new())
    }
    fn report(&self, _: &mut dyn core::fmt::Write) -> core::fmt::Result {
        Ok(())
    }
}
