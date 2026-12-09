// SPDX-License-Identifier: MPL-2.0

//! The TIKU node: the TIKU line's SoC composition.
//!
//! Nokia's TIKU and TIKUEDGE dies hold TI's TI925T and two Lead3 DSPs, with the 2G body's blocks beside the PDA
//! generation's and TIKU's own. The node runs the 6230's firmware to its idle screen. In a build with LLE mode both
//! DSPs run their own code; without it both cores are held, and the firmware reaches its scheduler and resets itself
//! at about 5.4 s of machine time, as neither DSP reports.
//!
//! Private modules: `build` (the node from its descriptors, and [`board_facts`]), `builder` ([`TikuBuilder`]), `config`
//! ([`TikuOptions`]), `keys` (the board's keys), `latches` (latch blocks for blocks with no model), `node`
//! ([`TikuNode`]: `Node`, `StepNode`, the sections), `ports` (the adapters between the models), `sounds` (the call's far
//! end from the host's built-in sounds) and `surface` (`PhoneIo` and `Inspect`). The radio is [`radio`]'s: the RF die,
//! MFI's paths and the cell's air, on the network the builder is handed.
//!
//! The boot seam: the core starts at the header's entry ([`ENTRY`]) in Supervisor mode, IRQ and FIQ masked, MMU off,
//! which is what the firmware's reset stub needs of the on-chip boot stage \[C:run\]. The stage's other effects are
//! unread; what it leaves in BRAIN is `crate::fabric`'s `boot_stage`. The MCU's clock is fixed ([`MCU_HZ`]). The ROM
//! entries the firmware has reached return at once ([`bootrom`]).
//!
//! The idle gate (`idle`, known-limitations row `ngfxe-node-tiku::idle-gate`): the firmware has no wait-for-interrupt;
//! its idle routine masks the core's interrupts, enables the CTSI's two cascades in the controllers and stores
//! `CCR.CLEAR` ← bit 23 in BRAIN, where the MCU's clock stops (`ngfxe_ip_wd2::brain::CCR_MCU_STOP`) until an interrupt
//! either controller would deliver. The machine's sleep skip jumps the steps it sleeps through.

#![no_std]

extern crate alloc;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::TimeBase;

pub mod bootrom;
mod build;
mod builder;
pub mod capabilities;
pub mod codec;
mod config;
pub mod coverage;
pub mod devs;
pub mod dsp;
pub mod dsp_bus;
pub mod dsp_views;
pub mod fabric;
mod idle;
mod keys;
mod latches;
pub mod levers;
pub mod mail;
pub mod map;
mod node;
mod outputs;
mod plain;
mod ports;
pub mod radio;
pub mod rhea_latch;
pub mod runner;
mod sounds;
mod surface;
pub mod wiring;

pub use build::{BoardFacts, board_facts};
pub use builder::TikuBuilder;
pub use config::TikuOptions;
pub use node::TikuNode;

/// The node's id on a TIKU board (the descriptors' `Node::id`): the first part of its DSP slots' paths.
pub const NODE: &str = "tiku";

/// The node's agents, in order: the MCU (the TI925T), the cellular DSP and the application DSP, whose slots are
/// `tiku.cdsp` and `tiku.adsp` \[C: the 6230's descriptors' two `DspFacts`, `cdsp` and `adsp`\].
pub const AGENTS: [&str; 3] = ["mcu", "cdsp", "adsp"];

/// The time base of TIKU boards on a 26 MHz reference (every EDGE TIKU phone): the UPP line's, which the 2G body's
/// blocks convert by (`ngfxe_ip_upp::clock`: a 2.34 GHz master, a 26 MHz step, 90 ticks a step). The agents' clocks
/// are rational domains of it \[D: 26 MHz divides 2.34 GHz; a 19.2 MHz board needs another base\].
pub const TIME_BASE: TimeBase = ngfxe_ip_upp::clock::TIME_BASE;

/// The MCU's clock: 123.5 MHz \[S: 19/4 of the 26 MHz reference; nothing in the image programs it\]. Known-limitations
/// row: `ngfxe-node-tiku::mcu-clock`.
pub const MCU_HZ: u64 = 123_500_000;
/// Master ticks an MCU instruction: the numerator of 360/19.
pub const MCU_NUM: u64 = 360;
/// ... and its denominator.
pub const MCU_DEN: u64 = 19;
const _: () = assert!(TIME_BASE.master_hz() * MCU_DEN == MCU_HZ * MCU_NUM);

/// The known-limitations rows for the MCU's clock ([`MCU_HZ`]) and the idle gate; the other `ngfxe-node-tiku::…` rows
/// are in the modules they describe.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the MCU's fixed clock: PLL writes and the firmware's clock switch change nothing
    Fidelity {
        device: "mcu-clock",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // the idle gate: the stop's store derived, the wake at once
    Fidelity {
        device: "idle-gate",
        rung: Rung::L1,
        target: Rung::L2,
    },
];

/// Where the core starts: the word at the image's `+0x1E0` on every build read \[C:fw\].
pub const ENTRY: u32 = 0x200;

/// Where the image holds that word \[C:fw\].
pub const ENTRY_WORD_AT: u32 = 0x1E0;

/// The media slot the image is laid in.
pub const NOR_SLOT: &str = ngfxe_desc::media::slot::NOR;

/// The media slot the NAND behind the adapter is laid in: the node's second medium, erased where the session lays
/// none.
pub const NAND_SLOT: &str = ngfxe_desc::media::slot::NAND;

/// The node's media, in [`PhoneIo::media`](ngfxe_emu_core::surface::PhoneIo::media) order: `ngfxe_desc::media::of`'s
/// list without the card's socket, whose medium comes with the card's model.
pub const MEDIA: [&str; 2] = [NOR_SLOT, NAND_SLOT];

/// The node's bus masters.
pub mod masters {
    use ngfxe_emu_core::MasterId;

    /// The MCU.
    pub const MCU: MasterId = MasterId::MCU;
    /// The C-DSP, agent 1.
    pub const CDSP: MasterId = MasterId(2);
    /// The A-DSP, agent 2.
    pub const ADSP: MasterId = MasterId(3);
    /// The SDMA: the PDA generation's copy engine, a master of the MCU's bus.
    pub const SDMA: MasterId = MasterId(4);
}

/// The machine-behaviour number of TIKU machines. Bump it in the same commit as any change to a TIKU machine's
/// behaviour, so that a die, snapshot, replay log or image made under another number is not taken for this one. Keep it
/// one `pub const` line: `cargo xtask images` reads it as text. What each number changed:
/// `docs/architecture/machine.md#the-tiku-nodes-numbers`.
pub const BEHAVIOUR: u32 = 9;
