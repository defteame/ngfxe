// SPDX-License-Identifier: MPL-2.0

//! The TIKU node: the TIKU line's SoC composition.
//!
//! Nokia's TIKU and TIKUEDGE dies hold TI's TI925T and two Lead3 DSPs, with the 2G body's blocks beside the PDA
//! generation's and TIKU's own. The node runs the 6230's firmware to its idle screen. In a build with LLE mode both
//! DSPs run their own code; without it both cores are held, and the firmware reaches its scheduler and resets itself
//! at about 5.7 s of machine time, as neither DSP reports.
//!
//! Private modules: `battery` (the pack the converter and the gauge read), `build` (the node from its descriptors, and
//! [`board_facts`]), `builder` ([`TikuBuilder`]), `camera` (the sensor and its pictures), `clock` (the MCU's clock and
//! its memory's cost), `config` ([`TikuOptions`]), `fm` (the radio heard), `keys` (the board's keys), `latches` (latch
//! blocks for blocks with no model), `node` ([`TikuNode`]: `Node`, `StepNode`, the sections), `plugs` (the charger, a
//! headset, the SIM holder), `ports` (the adapters between the models), `sounds` (the host's built-in sounds),
//! `surface` (`PhoneIo` and `Inspect`) and `tearing` (the panel's frame pulse). The radio is [`radio`]'s: the RF die,
//! MFI's paths and the cell's air, on the network the builder is handed.
//!
//! The boot seam: the core starts at the header's entry ([`ENTRY`]) in Supervisor mode, IRQ and FIQ masked, MMU off,
//! which is what the firmware's reset stub needs of the on-chip boot stage \[C:run\]. The stage's other effects are
//! unread; what it leaves in BRAIN is `crate::fabric`'s `boot_stage`. The MCU starts on its reset clock
//! ([`MCU_RESET_HZ`]) and runs on its PLL's ([`MCU_HZ`]) once the firmware selects it (`clock`); each instruction
//! takes the ARM9TDMI's cycles and, fetched from the NOR or the SDRAM, the memory's fold ([`MEMORY_FOLD`]). The ROM
//! entries the firmware has reached return at once ([`bootrom`]).
//!
//! The idle gate (`idle`, known-limitations row `ngfxe-node-tiku::idle-gate`): the firmware has no wait-for-interrupt;
//! its idle routine masks the core's interrupts, enables the CTSI's two cascades in the controllers and stores
//! `CCR.CLEAR` ← bit 23 in BRAIN, where the MCU's clock stops (`ngfxe_ip_wd2::brain::CCR_MCU_STOP`) until an interrupt
//! either controller would deliver. The machine's sleep skip jumps the steps it sleeps through.
//!
//! The MCU's waiting loops ([`mcu_wait`]): where the firmware may not stop the MCU's clock (a sleep veto holds), it spins,
//! and its calibrated delays count a register down. Both are passed over, the core set where the instructions would leave
//! it: in the MCU's stretch, and beside an awake DSP the DSP's batch takes the steps with the MCU virtual. A speed switch
//! ([`levers::MCU_WAIT`]), not state.

#![no_std]

extern crate alloc;

use ngfxe_emu_bus::{Fidelity, Rung};
use ngfxe_emu_core::TimeBase;

pub mod accline;
mod battery;
mod beside;
pub mod bluetooth;
pub mod bootrom;
mod build;
mod builder;
mod camera;
pub mod capabilities;
mod card;
mod clock;
pub mod code;
pub mod codec;
mod config;
pub mod coverage;
pub mod devs;
pub mod dsp;
mod dsp_batch;
pub mod dsp_bus;
pub mod dsp_views;
#[cfg(dsp_xlat)]
pub mod dsp_xlat;
#[cfg(not(dsp_xlat))]
#[path = "dsp_xlat_none.rs"]
pub mod dsp_xlat;
pub mod dsps_apart;
pub mod dues;
mod ears;
pub mod fabric;
mod fm;
mod gain;
mod idle;
mod infrared;
mod keys;
mod latches;
mod lead_device;
mod lead_window;
pub mod levers;
pub mod line;
#[cfg(not(target_arch = "wasm32"))]
mod link;
pub mod mail;
pub mod map;
pub mod marks;
pub mod mcu_lead;
pub mod mcu_quiet;
pub mod mcu_wait;
#[cfg(mcu_xlat)]
pub mod mcu_xlat;
#[cfg(not(mcu_xlat))]
#[path = "mcu_xlat_none.rs"]
pub mod mcu_xlat;
mod mcu_xlat_setup;
mod node;
mod outputs;
mod plain;
mod plugs;
mod ports;
pub mod quiet;
pub mod quiet_writes;
pub mod radio;
pub mod rhea_latch;
pub mod run_ends;
pub mod runner;
mod second;
mod sounds;
mod stretch;
mod surface;
mod tearing;
mod usb;
pub mod voice;
pub mod watch;
mod wire;
pub mod wiring;
mod xfer;
mod xlat_caches;
#[cfg(all(feature = "xlat-wasm", any(test, all(target_arch = "wasm32", target_os = "unknown"))))]
pub mod xlat_maker;

pub use beside::TwoCoresStats;
pub use build::{BoardFacts, board_facts};
pub use builder::TikuBuilder;
pub use config::TikuOptions;
pub use node::TikuNode;
pub use usb::USB_PORT;

/// The node's id on a TIKU board (the descriptors' `Node::id`): the first part of its DSP slots' paths.
pub const NODE: &str = "tiku";

/// The node's agents, in order: the MCU (the TI925T), the cellular DSP and the application DSP, whose slots are
/// `tiku.cdsp` and `tiku.adsp` \[C: the 6230's descriptors' two `DspFacts`, `cdsp` and `adsp`\].
pub const AGENTS: [&str; 3] = ["mcu", "cdsp", "adsp"];

/// The time base of TIKU boards on a 26 MHz reference (every EDGE TIKU phone): the UPP line's, which the 2G body's
/// blocks convert by (`ngfxe_ip_upp::clock`: a 2.34 GHz master, a 26 MHz step, 90 ticks a step). The agents' clocks
/// are rational domains of it \[D: 26 MHz divides 2.34 GHz; a 19.2 MHz board needs another base\].
pub const TIME_BASE: TimeBase = ngfxe_ip_upp::clock::TIME_BASE;

/// The MCU's clock on its PLL: 123.5 MHz \[S: 19/4 of the 26 MHz reference; nothing in the image programs it; the
/// siblings' service manuals give 123.5 to 124.8 MHz\]. Known-limitations row: `ngfxe-node-tiku::mcu-clock`.
pub const MCU_HZ: u64 = 123_500_000;
/// Master ticks of the MCU's cycle on its PLL: the numerator of 360/19.
pub const MCU_NUM: u64 = 360;
/// ... and its denominator.
pub const MCU_DEN: u64 = 19;
const _: () = assert!(TIME_BASE.master_hz() * MCU_DEN == MCU_HZ * MCU_NUM);

/// The MCU's reset clock, until the firmware selects the PLL (`clock`): the 26 MHz reference \[S: the service
/// manuals of the generation whose brain TIKU shares, of 2003 and 2004 (the 6600's, 3600's, N-Gage's and 7610's), say
/// that as reset is released the MCU uses the 26 MHz clock; the 7650's of 2002 says 13 MHz; no TIKU document says\].
pub const MCU_RESET_HZ: u64 = 26_000_000;
/// Master ticks of the MCU's cycle on its reset clock: one step.
pub const MCU_RESET_NUM: u64 = 90;
/// ... and its denominator.
pub const MCU_RESET_DEN: u64 = 1;
const _: () = assert!(TIME_BASE.master_hz() * MCU_RESET_DEN == MCU_RESET_HZ * MCU_RESET_NUM);

/// The memory's fold: the eighths of a cycle each instruction the MCU fetches from the NOR or the SDRAM costs beyond its
/// cycles, the TI925T's caches' misses spread over every instruction run there (`clock`). Known-limitations row:
/// `ngfxe-node-tiku::mcu-memory`.
///
/// \[S\] Three quarters of a cycle, set by the period benchmark JBenchmark 1.0 (1.0.4), whose frames a real 6230 drew
/// are published: with it 05.50 draws 468 frames of 2D shapes and 390 of 3D shapes in the benchmark's ten seconds, where
/// the best published 6230 drew 470 and 385 (on 05.24); half a cycle drew 571 and 426, seven eighths 458 and 362
/// \[C:run\]. The caches alone (16 KiB for instructions, 8 KiB for data, two-way, 16-byte lines) give less on the
/// firmware's own code: about 0.8 instruction lines and 0.9 data lines missed per 100 instructions on the menus, at about
/// 38 and 21 cycles a line with the NOR at a third of the clock, 0.49 cycle an instruction (0.27 on the start); the Java
/// machine's interpreter and heap miss more.
pub const MEMORY_FOLD: u8 = 6;

/// The known-limitations rows for the MCU's clock ([`MCU_HZ`], [`MCU_RESET_HZ`]), its memory's cost ([`MEMORY_FOLD`]),
/// the idle gate and the core's CP15 waits; the other `ngfxe-node-tiku::…` rows are in the modules they describe.
#[expect(dead_code, reason = "cargo xtask check-debt reads the rows from the source")]
const DEBT: &[Fidelity] = &[
    // the MCU's clocks: the PLL's rate fixed, its writes change nothing; the reset clock until BRAIN selects the PLL
    Fidelity {
        device: "mcu-clock",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // the caches' misses folded into every instruction from the NOR or the SDRAM; uncached accesses cost nothing more
    Fidelity {
        device: "mcu-memory",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // the idle gate: the stop's store derived, the wake at once
    Fidelity {
        device: "idle-gate",
        rung: Rung::L1,
        target: Rung::L2,
    },
    // the TI925T's CP15 (`ngfxe_cpu_arm::cp::ti925t`): QEMU's wait on a `c15, c8, 0` write, not TI's table's two waits;
    // the status read as 0
    Fidelity {
        device: "mcu-cp15",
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

/// The media slot a memory card is laid in (`crate::card`): the card's file or a raw image of it (`ngfxe_card::Image`). Nothing
/// laid is an empty slot.
pub const MMC_SLOT: &str = ngfxe_desc::media::slot::MMC;

/// The node's media, in [`PhoneIo::media`](ngfxe_emu_core::surface::PhoneIo::media) order, as `ngfxe_desc::media::of`
/// lists them. A card in the slot ([`MMC_SLOT`]) comes after them.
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
pub const BEHAVIOUR: u32 = 27;
