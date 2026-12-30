// SPDX-License-Identifier: MPL-2.0

//! Builds a machine from a resolved board: node instances, parts at their attachment points, links.
//!
//! * [`assemble()`](fn@assemble): a resolved board, its laid media and the knobs → a running
//!   [`Machine`](ngfxe_emu_machine::Machine) of [`AnyNode`]s, with the four identities. One dispatch on `SocKind`
//!   ([`mod@build`]) picks the node crate. The image is the opener's (`ngfxe-emu-session::open::<platform>`).
//! * [`BasicRunner`]: the item-17 cadences for a machine with no host attached.
//! * [`BoardSurface`]: which node answers each part of the user's surface, and the board's names for its nodes' media
//!   and inspectors.
//! * [`World`]: the virtual network outside the phone, from the host's side, never through `PhoneIo`.
//! * [`behaviour`]: a SoC line's machine-behaviour number, which keys its dies and snapshots.
//! * [`dsp_slots`]: a resolved board's DSP slots, each with its default and what this build can run.
//! * [`media`]: a phone's media out of a snapshot, without a machine.
//! * [`soc_table`]: a die's SoC table as its node crate holds it, each row with its evidence, without a machine.
//! * [`lst1`]: an LST1 trace replayed on the machine's ARM core, and two traces compared (`ngfxe trace`).
//!
//! Features: each node crate is a feature, `node-<slug>`, with its arm in [`AnyNode`], [`NodeKnobs`] and each dispatch
//! on `SocKind`; `node-upp` also carries `config`, `knobs`, the image flow of [`mod@assemble`], the lines and the trace
//! window. A family's feature (`upp`, default; `tiku`; `wd2`; `upp-omap1`) bundles its boards' node crates and turns on
//! the catalogue's family of that name. `joined` (off by default, turned on by `upp-omap1`) is for boards of several
//! nodes: with it a machine holds the nodes beside the step node, each built ([`BesideNode`]) or declared absent
//! ([`Request::absent`]).
//! The WD2 node crate's machine runs the boot code as far as its hand-off to the kernel, where its node stops the run
//! in words. Without a family the crate builds and refuses every line (`cargo xtask check-features` builds it with no
//! family and with `tiku` alone).
//!
//! `no_std` + `alloc`; no host access: the caller reads the files.

#![no_std]

extern crate alloc;

#[cfg(feature = "joined")]
pub mod absent;
pub mod any;
pub mod assemble;
pub mod build;
#[cfg(feature = "node-omap1")]
pub mod chip;
pub mod dsp;
mod facts;
mod joined;
#[cfg(feature = "node-upp")]
pub mod knobs;
#[cfg(feature = "node-upp")]
pub mod lines;
pub mod lst1;
pub mod media;
mod profile;
pub mod runner;
pub mod soc;
pub mod surface;
pub mod world;

/// The UPP node's option types, re-exported so the session reaches the machine through this crate alone (the
/// generic-machine rule).
#[cfg(feature = "node-upp")]
pub mod config {
    pub use ngfxe_node_upp::accline::AccessoryFit;
    pub use ngfxe_node_upp::config::{CameraChoice, CoverSuite, DspSetup, MemoryMap, PanelChoice, UppOptions};
    pub use ngfxe_node_upp::lle::one_fabric::DspFabricConfig;
    pub use ngfxe_part_camera::{ImageScene, Scene};
    pub use ngfxe_part_mem::nor::NorJedec;
    pub use ngfxe_part_sim::Holder;
    pub use ngfxe_part_sim::minisim::kept_reads;
    pub use ngfxe_pmic_uem::RtcState;
    pub use ngfxe_vnet::{AirConfig, Handset, HostEv, SettingsFormat, SyncService, Takes, VnetCell};
}

pub use any::AnyNode;
#[cfg(feature = "node-upp")]
pub use assemble::{Assembled, BesideNode, Request, assemble};
pub use assemble::{
    AssemblyError, LaidImage, OPTIONS_TEXT_MAX, OptionsText, Spellings, blank_machine, keypad_of, options_text,
    start_hold,
};
#[cfg(feature = "node-upp")]
pub use build::BEHAVIOUR_OF_RECORD;
pub use build::{
    NodeKnobs, behaviour, board_behaviour, board_goes_on, boot_medium, card_medium, node_crate_builds, plain_profile,
    runs_beside,
};
pub use dsp::{DspSlotInfo, dsp_slots, dsp_slots_on};
pub use facts::MachineFacts;
#[cfg(feature = "node-upp")]
pub use knobs::{CellFields, air_config, nor_jedec, panel_catalogue, replay_setup, rtc_state, vnet_cell};
pub use profile::{warm_xlat, xlat_profile};
pub use soc::{RowKind, SocRow, soc_table};
pub use surface::{BoardSurface, Connector, HostLink, Plug, TwoAnswers};
pub use world::{World, WorldOptions};

#[cfg(feature = "second-core")]
pub mod second;

/// The SoC's OSMO trace window, decoded but silent on an LST1 replay bus.
#[cfg(feature = "node-upp")]
#[must_use]
pub(crate) fn lst1_silent_windows() -> [(u32, u32); 1] {
    [ngfxe_node_upp::devs::OSMO_TRACE_WINDOW]
}

pub use runner::{BasicRunner, Line, machine_event_line};

/// The translators' block maker for a second browser worker (`xlat-wasm`), reached through this crate so the app links no
/// node crate: each job to the maker of the node whose guest its tag names (the TIKU node's DSPs and TI925T, the WD2
/// node's DSP and TI915T, the OMAP1's TI925T, the UPP's DSP and ARM7TDMI). It touches no machine: a job in, a block out.
#[cfg(all(feature = "xlat-wasm", target_arch = "wasm32", target_os = "unknown"))]
#[derive(Default)]
pub struct XlatMaker {
    #[cfg(feature = "node-upp")]
    upp: ngfxe_node_upp::lle::crates::xlat::XlatMaker,
    #[cfg(feature = "node-tiku")]
    tiku: ngfxe_node_tiku::xlat_maker::XlatMaker,
    #[cfg(feature = "node-wd2")]
    wd2: ngfxe_node_wd2::xlat_maker::XlatMaker,
    #[cfg(all(feature = "node-omap1", feature = "mcu-xlat-wasm"))]
    omap1: ngfxe_node_omap1::xlat_maker::XlatMaker,
}

#[cfg(all(feature = "xlat-wasm", target_arch = "wasm32", target_os = "unknown"))]
impl XlatMaker {
    /// Makes the block a job asks for (both byte forms are the executor's).
    pub fn make(&mut self, job: &[u8]) -> alloc::vec::Vec<u8> {
        #[cfg(feature = "node-tiku")]
        if ngfxe_node_tiku::xlat_maker::XlatMaker::takes(job) {
            return self.tiku.make(job);
        }
        #[cfg(feature = "node-wd2")]
        if ngfxe_node_wd2::xlat_maker::XlatMaker::takes(job) {
            return self.wd2.make(job);
        }
        #[cfg(all(feature = "node-omap1", feature = "mcu-xlat-wasm"))]
        if ngfxe_node_omap1::xlat_maker::XlatMaker::takes(job) {
            return self.omap1.make(job);
        }
        #[cfg(feature = "node-upp")]
        return self.upp.make(job);
        #[cfg(not(feature = "node-upp"))]
        {
            let _ = job;
            alloc::vec::Vec::new()
        }
    }
}
