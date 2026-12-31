// SPDX-License-Identifier: MPL-2.0

//! A quiet network for the node's tests: the radio layer's port (`ngfxe_bts::Network`) with nothing on it. The
//! virtual network (`ngfxe-vnet`) is out of this layer's reach. This one gives:
//!
//! - the default cell's carrier (ARFCN 62 of GSM900, BSIC 13, −62 dBm, channels on timeslots 1 and 2, no GPRS), on the
//!   air or not, which LLE mode's burst front end lays out its air by;
//! - a frame clock at the machine's 26 MHz (see [`AirL2::clock`]) with no block, synchronisation, call or far end;
//! - the sections it is told, each saved empty, in order.

// the crate's own tests take this file too (`src/beside/tests.rs`), where the prelude is `core`'s
extern crate alloc;
use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use ngfxe_bts::speech::{FarForm, Plan};
use ngfxe_bts::{Engine, Layout, Network};
use ngfxe_emu_core::surface::SoundContent;
use ngfxe_emu_core::{Effects, Leaf, leaf};
use ngfxe_emu_state::Visitor;
use ngfxe_gsm::tdma;
use ngfxe_um::{AirClock, AirL2, L2Block, NOISE_DBM, UmBlock};

/// The machine's clock the tests' boards run at.
const HZ: u64 = 26_000_000;

/// The network's sections with no option on: `net` alone.
pub(crate) const PLAIN: &[Leaf] = &[leaf!("net", 4)];

/// The network's sections with every option on (a GPRS cell, the internet through the host, push-to-talk, the relay, the
/// subscriber's services, cell broadcast, the mail service), in the network's order.
pub(crate) const EVERY: &[Leaf] = &[
    leaf!("net", 4),
    leaf!("net.ota", 1),
    leaf!("net.ip", 3),
    leaf!("net.inet", 1),
    leaf!("net.poc", 2),
    leaf!("net.mms", 1),
    leaf!("net.relay", 1),
    leaf!("net.stream", 1),
    leaf!("net.services", 2),
    leaf!("net.broadcast", 1),
    leaf!("net.mail", 1),
    leaf!("net.sync", 1),
    leaf!("net.position", 1),
];

/// A quiet network: a carrier and a frame clock with nothing on them.
pub(crate) struct Quiet {
    /// The cell is on the air for the radio.
    on_air: bool,
    /// The sections it registers.
    sections: &'static [Leaf],
}

impl Quiet {
    /// The default cell on the air, the plain sections.
    pub(crate) fn on() -> Box<Quiet> {
        Box::new(Quiet {
            on_air: true,
            sections: PLAIN,
        })
    }

    /// No cell on the air (`--net off`), the plain sections.
    pub(crate) fn off() -> Box<Quiet> {
        Box::new(Quiet {
            on_air: false,
            sections: PLAIN,
        })
    }

    /// The default cell on the air, registering `sections`.
    pub(crate) fn with(sections: &'static [Leaf]) -> Box<Quiet> {
        Box::new(Quiet { on_air: true, sections })
    }
}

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
        self.on_air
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
        out.extend(self.sections.iter().enumerate().map(|(k, l)| (k as u8, *l)));
    }
    fn visit_section(&mut self, _: u8, _: &mut dyn Visitor) {}
    fn twin(&self) -> Option<Box<dyn Network>> {
        Some(Box::new(Quiet { ..*self }))
    }
    fn facts(&self) -> Option<Vec<u8>> {
        Some(vec![u8::from(self.on_air)])
    }
    fn report(&self, _: &mut dyn core::fmt::Write) -> core::fmt::Result {
        Ok(())
    }
}
