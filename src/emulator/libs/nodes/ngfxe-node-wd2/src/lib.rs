// SPDX-License-Identifier: MPL-2.0

//! The WD2 node: the UPP_WD2 line's SoC composition.
//!
//! Nokia's UPP_WD2 dies hold an ARM9 (TI's TI915T on v3.2E, its main id read on a unit) and one Lead3 DSP, with the
//! UPP's 2G body and DSP-side blocks at new bases beside the PDA generation's blocks. The crate builds the MCU side's
//! machine ([`Wd2Builder`], [`Wd2Node`]) as far as the firmware reaches from reset: the core with the die's identity
//! and its two-level MMU, the NOR banks as dies of the NOR model, the SDRAM and the on-chip RAM, the blocks the boot
//! code and the kernel's start reach as models ([`answer`]), the trace window as the UPP boards' OSMO part at this
//! die's base, whose messages are the run's lines ([`wiring::TRACE`]), every other row of the die's SoC table a
//! catch-all that logs its accesses ([`catchall`]), the on-chip ROM read as a unit reads it, its entries the cellular
//! software reaches declared stand-ins and a call to any other a stop in words ([`rom`]); in LLE mode the DSP a Lead3
//! core over its own views of the node's stores, the SDRAM with the phone's sounds among them, released by the cellular
//! software's DSP start ([`dsp`], [`dsp_views`]), its radio joined to the network's cell or the noise floor
//! (`radio`), its sound heard through the UPP's codec interface and the mixer, and the microphone heard through it
//! ([`codec`]), held without it.
//! The boot runs on at virtual addresses once it turns the MMU on, through its power-on check (the power chip's A/D
//! over CBUS in WD2's form, Timer0 and its interrupt) and its two ROM digests, to its hand-off; the kernel's start
//! runs on WD2's interrupt controllers into its variant and its extensions, and in LLE mode Symbian OS goes on to
//! start S60. The run stops in words where the node lacks what the firmware asks ([`node`]). The panel behind the
//! display port draws what the software sends it, by the CPU or by the DMA's display transfer ([`panel`],
//! [`fabric`]), and is the node's display. The cellular software's power-up self-tests close their loops through the
//! UPP's self-test wiring, made from the board's nets: TESTIF's lines switch PUP's GenIO pins to the power chip's
//! loops ([`devs`]). The board's keys reach the keyboard driver as it scans them: the UIF's matrix, a column on a PDA
//! GPIO line and the five-way key's GPIO lines ([`keys`]). A charger, a headset and the SIM card are put in and pulled
//! out at the power chip's inputs (`plugs`). Its lights are lit as the power chip's outputs stand (`outputs`). The SIM
//! card in the holder talks to the cellular software through the UPP's SIM UART ([`sim`]). The camera module answers on
//! its two GenIO lines and its pictures come in at the camera port, through the DMA to memory (`camera`). The MCU's
//! clock stops in the cellular software's sleeps until an interrupt (`idle`). Beside the machine:
//!
//! - [`board_facts`]: what the assembly reads of a board without building its node, the NOR banks and the SDRAM;
//! - [`NOR_SLOT`]: the boot medium, the NOR banks laid end to end in base order (`wd2.nor` on the board);
//! - [`map`]: the die's SoC table, every block of the boot code's memory map with its evidence, the blocks no code of
//!   the build reaches declared catch-all blocks;
//! - [`capabilities`]: what the crate models, as tables; [`Wd2Options`]: its knobs.

#![no_std]

extern crate alloc;

use ngfxe_emu_core::TimeBase;

pub mod answer;
pub mod api;
pub mod battery;
mod beside;
mod bluetooth;
mod board;
mod builder;
mod camera;
pub mod capabilities;
pub mod card;
pub mod catchall;
#[cfg_attr(not(mcu_xlat), allow(dead_code, reason = "the translator marks the pages"))]
mod code;
pub mod codec;
mod config;
pub mod devs;
mod dma;
pub mod dsp;
mod dsp_bus;
pub mod dsp_views;
#[cfg(dsp_xlat)]
pub mod dsp_xlat;
#[cfg(not(dsp_xlat))]
#[path = "dsp_xlat_none.rs"]
pub mod dsp_xlat;
pub mod fabric;
mod gauge;
mod idle;
mod infrared;
pub mod keys;
mod lead;
pub mod levers;
pub mod map;
#[cfg(mcu_xlat)]
mod mcu_xlat;
#[cfg(not(mcu_xlat))]
#[path = "mcu_xlat_none.rs"]
mod mcu_xlat;
pub mod mcu_xlat_setup;
pub mod mdi;
pub mod node;
mod outputs;
pub mod panel;
mod plugs;
pub mod quiet;
mod radio;
pub mod rom;
mod room;
mod second;
pub mod sim;
mod sounds;
mod usb;
mod voice;
mod wire;
pub mod wiring;
#[cfg(all(feature = "xlat-wasm", any(test, all(target_arch = "wasm32", target_os = "unknown"))))]
pub mod xlat_maker;
#[cfg(dsp_xlat)]
mod xlat_profile;
#[cfg(not(dsp_xlat))]
#[path = "xlat_profile_none.rs"]
mod xlat_profile;

pub use board::{BoardFacts, NorBank, RamWindow, board_facts};
pub use builder::Wd2Builder;
pub use config::Wd2Options;
pub use lead::LeadStats;
pub use ngfxe_subsys_lead3::beside::TwoCoresStats;
pub use ngfxe_subsys_lead3::line::MAKE;
#[cfg(not(target_arch = "wasm32"))]
pub use ngfxe_subsys_lead3::pipe;
pub use node::Wd2Node;
pub use radio::MFI_FSM;
pub use usb::USB_PORT;
pub use wire::serve;
pub use xlat_profile::plain_profile;

/// The node's id on a WD2 board (the descriptors' `Node::id`): the first part of its media slots' and DSP slot's paths.
pub const NODE: &str = "wd2";

/// The node's agents, in order: the MCU (the ARM9) and the DSP, whose slot is `wd2.dsp` \[C: the die's one
/// `DspFacts`, `dsp`\].
pub const AGENTS: [&str; 2] = ["mcu", "dsp"];

/// The media slot the boot image is laid in: the NOR banks end to end in base order ([`BoardFacts::banks`]).
pub const NOR_SLOT: &str = ngfxe_desc::media::slot::NOR;

/// The node's media: the NOR alone; the card's medium comes with the card's model.
pub const MEDIA: [&str; 1] = [NOR_SLOT];

/// The media slot a memory card is laid in ([`card`]): the card's file or a raw image of it (`ngfxe_card::Image`). Nothing
/// laid there, the slot is empty. A card in the slot comes after [`MEDIA`] among the node's media.
pub const MMC_SLOT: &str = ngfxe_desc::media::slot::MMC;

/// The FBUS cable's host port, port 0: the accessory interface's F-UART, the UPP's, which the cellular software drives
/// as its FBUS port (its driver's FIQs before the kernel's first switch, `tests/tests/wd2_boot.rs`) \[C:run\], on the
/// board's test pads, where Phoenix flashes the phone (the product catalog's connector fact) \[C:fw\].
pub const FBUS_PORT: &str = "fbus";
/// The Bluetooth module's air, port 1 where the board fits a module: the frames of the devices around the phone.
pub const BT_PORT: &str = "bt";

/// The infrared's host port, port 1, on a board with a transceiver (`infrared`): what stands in front of the phone's
/// window.
pub const IR_PORT: &str = "ir";

/// The time base of WD2 boards on a 26 MHz reference: the UPP line's, which the 2G body's blocks convert by
/// (`ngfxe_ip_upp::clock`: a 2.34 GHz master, a 26 MHz step, 90 ticks a step) \[D: as TIKU's\].
pub const TIME_BASE: TimeBase = ngfxe_ip_upp::clock::TIME_BASE;

/// The default MCU clock for boards with no explicit [`ngfxe_desc::ClockRole::Mcu`]. The 7610's boot writes
/// `0x69F0` for 26 MHz × 19/4 \[C:fw, D: PLLCR decode\]. Rates are fixed from reset
/// (known-limitations row `ngfxe-node-wd2::mcu-clock`).
pub const MCU_HZ: u64 = 123_500_000;
/// Master ticks an MCU cycle at the default rate, the numerator of 360/19.
pub const MCU_NUM: u64 = 360;
/// ... and its denominator.
pub const MCU_DEN: u64 = 19;
const _: () = assert!(TIME_BASE.master_hz() * MCU_DEN == MCU_HZ * MCU_NUM);

/// The wait states of the regions the MCU runs its code from, the NOR and the SDRAM: none. An instruction fetched there
/// takes the ARM9TDMI's cycles alone (the core reads the first, `seq16`, as the eighths it adds): no fold stands for the
/// caches' misses, which no 7610 run has measured (known-limitations row `ngfxe-node-wd2::mcu-memory`).
pub(crate) const FOLD_WS: [[u8; 2]; 2] = [[0, 0], [0, 0]];

/// Where the core starts: the reset vector, the image's first word \[C:fw\].
pub const ENTRY: u32 = 0;

/// The node's bus masters.
pub mod masters {
    use ngfxe_emu_core::MasterId;

    /// The MCU.
    pub const MCU: MasterId = MasterId::MCU;
    /// The DSP, agent 1.
    pub const DSP: MasterId = MasterId(2);
    /// The SDMA: the PDA generation's copy engine, a master of the MCU's bus.
    pub const SDMA: MasterId = MasterId(3);
}

/// The machine-behaviour number of WD2 machines. Raise it in the same commit as any change to a WD2 machine's behaviour
/// while the family is brought up, so that a die, snapshot, replay log or image made under another number is not taken
/// for this one. Keep it one `pub const` line: `cargo xtask images` reads it as text. What each number changed:
/// `docs/architecture/machine.md#the-wd2-nodes-numbers`.
pub const BEHAVIOUR: u32 = 45;
