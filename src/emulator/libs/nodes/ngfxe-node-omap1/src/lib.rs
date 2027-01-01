// SPDX-License-Identifier: MPL-2.0

//! The OMAP1 node: the composition of TI's application processors, being brought up.
//!
//! The first die is the OMAP1510, the application engine of the two-node DCT-4 phones.
//!
//! The chip holds a TI925T, the MPU, and a C55x DSP with TI's megacell around it. The crate builds the MPU's machine
//! ([`Omap1Builder`], [`Omap1Node`]): the core on its page MMU, the SDRAM, the internal SRAM and the DSP's memory as
//! the MPU sees it, and the chip's register blocks by TI's documents, each a model of `ngfxe-ip-omap` or a catch-all
//! that logs its accesses ([`map`], [`catchall`]). The MPU's code can run translated ([`mpu_xlat_setup`]), by one of
//! the node's speed switches ([`levers`]). The DSP is the C55x core of the modems' DSPs in its second revision, with
//! the memories, the management unit and the blocks TI puts around it here ([`mod@dsp`], [`dsp_bus`], [`dsp_run`]).
//!
//! **Time.** The node's tick is the master's: the MPU runs in batches that end where a device is next due or right
//! after an instruction that reached one, whose accesses carry that instruction's own time ([`fabric`], [`node`]). The
//! clock manager's registers give every block its clock ([`clocks`]). The SDRAM's waits are the MPU's alone ([`sdram`]).
//!
//! **The board's side.** UART2 and the lines beside it join the board's other node ([`links`]). Of the board's parts the
//! DiskOnChip, the keys ([`mod@keys`]), the displays ([`screens`]), the touch screen's controller, a memory card in its
//! slot ([`card`]) and, on I²C, the audio codec, the keyboard's controller and the camera module answer. The codec is on
//! the serial port McBSP1 too, and what it plays is the node's sound ([`mod@sound`]); the camera's pictures come in at
//! the camera interface ([`mod@camera`]). The Bluetooth chip is on UART1 ([`mod@bluetooth`]), the controller of a
//! wireless network on the external bus ([`mod@wlan`]), the infrared's transceiver on UART3 ([`mod@infrared`]). What
//! software writes to UART3 outside the infrared's mode, as the boards' debug port, is the run's lines ([`console`]).
//! The chip's USB function controller leads to the board's connector and a PC behind it ([`mod@usb`]).
//!
//! **Start.** The MPU enters at [`ENTRY`], where a boot device's first bytes decode, or where the build's
//! [`Start`](config::Start) says, with memory laid as a loader would leave it. The first code of the boards'
//! DiskOnChip is not at hand; [`boot`] has a start in its place, which finds the maker's loader among the chip's images
//! ([`images`]). A reset of the chip, by its software, its watchdog or the board's other node, begins there again.

#![no_std]

extern crate alloc;

use ngfxe_emu_core::{ClockDomain, TimeBase};

mod ahead;
mod beside;
pub mod bluetooth;
mod board;
pub mod boot;
mod builder;
pub mod camera;
pub mod capabilities;
pub mod card;
pub mod catchall;
pub mod clocks;
#[cfg_attr(not(mpu_xlat), allow(dead_code, reason = "the translator marks the pages"))]
mod code;
pub mod config;
pub mod console;
pub mod devs;
pub mod dsp;
pub mod dsp_bus;
pub mod dsp_run;
#[cfg(mpu_xlat)]
mod dsp_xlat;
#[cfg(not(mpu_xlat))]
#[path = "dsp_xlat_none.rs"]
mod dsp_xlat;
pub mod fabric;
mod far;
pub mod flash_host;
pub mod images;
pub mod infrared;
pub mod keys;
mod late_rows;
mod late_words;
pub mod levers;
pub mod line;
pub mod links;
pub mod map;
#[cfg(mpu_xlat)]
mod mpu_xlat;
#[cfg(not(mpu_xlat))]
#[path = "mpu_xlat_none.rs"]
mod mpu_xlat;
pub mod mpu_xlat_setup;
pub mod node;
mod quiet;
pub mod screens;
pub mod sdram;
pub mod sound;
mod static_bus;
pub mod usb;
pub mod wiring;
pub mod wlan;
#[cfg(mpu_xlat)]
mod xlat_carry;
#[cfg(all(
    feature = "mcu-xlat-wasm",
    any(test, all(target_arch = "wasm32", target_os = "unknown"))
))]
pub mod xlat_maker;
#[cfg(mpu_xlat)]
mod xlat_profile;
#[cfg(not(mpu_xlat))]
#[path = "xlat_profile_none.rs"]
mod xlat_profile;

pub use beside::TwoCoresStats;
pub use board::{
    BluetoothFacts, BoardFacts, CameraFacts, CameraSensor, KeyboardFacts, LinkPins, TouchFacts, WlanFacts, board_facts,
};
pub use builder::Omap1Builder;
pub use config::Omap1Options;
pub use far::{MAKE, serve};
pub use node::Omap1Node;
pub use xlat_profile::plain_profile;

/// The node's id on a board (the descriptors' `Node::id`): the application engine.
pub const NODE: &str = "ape";

/// The node's agents, in order: the MPU and the DSP.
pub const AGENTS: [&str; 2] = ["mpu", "dsp"];

/// The time base of the boards the chip shares with a UPP: a 2.34 GHz master, whose 90 ticks are the step node's step.
pub const TIME_BASE: TimeBase = match TimeBase::new(2_340_000_000, 26_000_000) {
    Some(t) => t,
    None => panic!("26 MHz divides 2.34 GHz"),
};

/// Master ticks a clock of the 12 MHz reference, the chip's crystal.
pub const REFERENCE_TICKS: u64 = 195;
const _: () = assert!(TIME_BASE.master_hz() == 12_000_000 * REFERENCE_TICKS);

/// The 12 MHz reference.
pub const REFERENCE: ClockDomain = match ClockDomain::new(REFERENCE_TICKS, 1) {
    Some(d) => d,
    None => panic!("195 ticks is a clock"),
};

/// The 32,768 Hz sleep clock.
pub const SLEEP: ClockDomain = match ClockDomain::new(9_140_625, 128) {
    Some(d) => d,
    None => panic!("9,140,625/128 ticks is a clock"),
};
const _: () = assert!(TIME_BASE.master_hz() * 128 == 32_768 * 9_140_625);

/// Where the MPU starts out of reset: address 0, on the chip select a boot device sits on \[C:doc: SPRS197 §3.2.1\].
pub const ENTRY: u32 = 0;

/// The medium of the board's DiskOnChip: its cells one after another, data and spare bytes.
pub const DOC_SLOT: &str = ngfxe_desc::media::slot::NAND;

/// The host port of the infrared's light, where the board fits a transceiver, by the name the other nodes give theirs.
pub const IR_PORT: &str = "ir";
/// The host port of the Bluetooth chip's air, where the board fits one, by the name the other nodes give theirs.
pub const BT_PORT: &str = "bt";
/// The host port of the USB connector, a PC at the far end of its cable, by the name the other nodes give theirs.
pub const USB_PORT: &str = "usb";
/// A memory card in the board's slot ([`card`]).
pub const MMC_SLOT: &str = ngfxe_desc::media::slot::MMC;

/// The SDRAM's base \[C:doc: SPRS197 table 3-1\].
pub const SDRAM_BASE: u32 = 0x1000_0000;
/// The most SDRAM the chip decodes \[C:doc: SPRS197 table 3-1\].
pub const SDRAM_MOST: u32 = 64 << 20;

/// The node's bus masters.
pub mod masters {
    use ngfxe_emu_core::MasterId;

    /// The MPU.
    pub const MPU: MasterId = MasterId::MCU;
    /// The DSP, agent 1.
    pub const DSP: MasterId = MasterId(2);
    /// The system DMA.
    pub const DMA: MasterId = MasterId(3);
}

/// The machine-behaviour number of machines with this node. Raise it in the same commit as any change to such a
/// machine's behaviour once a phone of the line is in a build people use: before that nobody keeps a snapshot, a log or
/// an image of one. Keep it one `pub const` line: `cargo xtask images` reads it as text. What each number changed:
/// `docs/architecture/machine.md`.
pub const BEHAVIOUR: u32 = 4;

/// The oldest [`BEHAVIOUR`] whose phones go on under today's, and the number of the UPP node beside this one they were
/// kept under. A kept phone or a snapshot from this one on is continued, unasked; a die is made anew all the same. With
/// another number of the UPP node none is. Raise it to [`BEHAVIOUR`] with a change a phone kept before can't go on over.
pub const GOES_ON_FROM: (u32, u32) = (2, 38);
