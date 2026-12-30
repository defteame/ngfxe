// SPDX-License-Identifier: MPL-2.0

//! The UPP node: SoC blocks, companion and attached parts composed statically; nets, power, reset, boot ROM (the README
//! has the whole account).
//!
//! Private modules:
//!
//! - `beside`: LLE mode's DSP on a processor core of its own, as the machine's node has it
//! - `build`: [`UppNode::build`], the models, then the MCU's view in registration order, then the CPU
//! - `builder`: [`UppBuilder`]
//! - `census`: why each of agent 1's run-ahead runs began (a diagnostic)
//! - `coverage`: the node's blocks for the coverage table (`--coverage`)
//! - `dsp_batch`: LLE mode's DSP-only batch, the MCU gated
//! - `inspect` (public, hidden from these docs): the node's insides for tests, the lab and the bench
//! - `mcu_lead`: LLE mode's interleaved batch with the MCU run ahead over its pure stretches ([`McuLeadStats`])
//! - `mcu_wait`: LLE mode's interleaved batch past the MCU's waiting loops ([`McuWaitStats`])
//! - `mcu_xlat_setup`: the MCU translator's switch and setup, the same with or without an executor
//! - `phases`: the DSP-only batch's runs past quiet device phases ([`PhaseStats`])
//! - `plain`: the plain variant (item 5)
//! - `power`: the `power` section
//! - `quiet`: LLE mode's quiet ports
//! - `report`: the end-of-run report lines
//! - `runner`: the node's part of the `runner` section
//! - `second`: the DSP's own node on that core
//! - `sounds`: the built-in sounds on the node
//! - `telephone`: whether a two-node phone's telephone is on, by what the modem tells the other processor
//! - `wire`: what crosses between the two nodes as bytes ([`serve_second`])

#![no_std]

extern crate alloc;

pub mod accline;
mod beside;
pub mod board;
pub mod bootrom;
mod build;
mod builder;
pub mod capabilities;
mod census;
pub mod config;
mod coverage;
pub mod devs;
mod dsp_batch;
pub mod fabric;
pub mod headset;
#[doc(hidden)]
pub mod inspect;
pub mod line;
pub mod lle;
mod mcu_lead;
mod mcu_wait;
// the translator where the build has an executor for it (`build.rs`), the stand-in elsewhere
#[cfg(mcu_xlat)]
pub mod mcu_xlat;
#[cfg(not(mcu_xlat))]
#[path = "mcu_xlat_none.rs"]
pub mod mcu_xlat;
mod mcu_xlat_setup;
pub mod node;
pub mod outputs;
mod phases;
mod plain;
pub mod ports;
mod power;
mod quiet;
mod report;
mod runner;
pub mod scratch;
mod second;
pub mod sections;
pub mod slot;
mod sounds;
pub mod surface;
mod telephone;
mod wire;
pub mod wiring;
pub mod xbus;
mod xlat_caches;

pub use build::boot_state;
pub use builder::UppBuilder;
pub use mcu_lead::McuLeadStats;
pub use mcu_wait::McuWaitStats;
pub use ngfxe_subsys_lead3::beside::TwoCoresStats;
pub use ngfxe_subsys_lead3::line::MAKE_UPP;
#[cfg(not(target_arch = "wasm32"))]
pub use ngfxe_subsys_lead3::pipe;
pub use node::{BLOCKS, TIME_BASE, UppNode};
pub use phases::PhaseStats;
pub use slot::DspSlot;
pub use wire::serve as serve_second;

/// The machine-behaviour number of machines built around this node. Raise it in the same commit as every golden move
/// of such a machine (a deliberate change of behaviour): a cached die made by another behaviour is rebuilt
/// (`ngfxe-emu-factory`'s stamp), a version-3 snapshot or a replay log of another is refused (the D4SN v3 identity
/// list, the log's header), and a published image of another does not match. Each node crate declares its own
/// `BEHAVIOUR` on one `pub const` line, which `cargo xtask images` reads as text; the assembly gives it per node kind
/// (`ngfxe_assembly::behaviour`), and the session's `MACHINE_BEHAVIOUR` is this one. What each number changed:
/// `docs/architecture/machine.md#the-upp-nodes-numbers`.
pub const BEHAVIOUR: u32 = 38;

/// The node's bus masters (`ngfxe-emu-core`'s `MasterId` is an index into this table): what `Access::master` names on
/// this node, and a DR4T v2 record's master column.
pub mod masters {
    use ngfxe_emu_core::MasterId;

    /// The MCU (the ARM7TDMI): the step agent, agent 0.
    pub const MCU: MasterId = MasterId::MCU;
    /// BRAIN's DMA units (`crate::fabric`'s BRAIN tick).
    pub const BRAIN_DMA: MasterId = MasterId(1);
    /// The DSP agent, agent 1: permanently gated in HLE mode, the Lead3 in LLE mode. Its name `cdsp`, the cellular
    /// DSP, is \[S\], as TIKU's two Lead3s are told apart.
    pub const DSP: MasterId = MasterId(2);

    /// The table: each master and its name, in index order.
    pub const TABLE: [(MasterId, &str); 3] = [(MCU, "mcu"), (BRAIN_DMA, "brain.dma"), (DSP, "cdsp")];

    /// A master's name on this node (`"?"` for none of its masters, e.g. a test's).
    #[must_use]
    pub fn name(m: MasterId) -> &'static str {
        TABLE.iter().find(|x| x.0 == m).map_or("?", |x| x.1)
    }

    /// The node's masters as the Lead3 fabric names them (its bank windows' count of BRAIN's DMA and their report).
    #[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
    pub struct Named;

    impl ngfxe_subsys_lead3::fabric::banks::Masters for Named {
        const DMA: MasterId = BRAIN_DMA;
        fn name(m: MasterId) -> &'static str {
            name(m)
        }
    }
}

/// A one-node board's sections no device phase moves, by their saved names ([`sections`]): the sampled audit's
/// exclusions (`ngfxe_emu_machine::Sampling::exclude`), so a check saves ~200 KB, not ~2.7 MB. On a board of several
/// nodes the names differ and nothing is left out: slower, never wrong. They are memory (`space`; a DMA unit's or the
/// DSP's moves there also move those models' sections), the NOR (moved by CPU accesses only), the processor, and what
/// only the CPU or the runner reaches (the boot ROM's observer, the scratch blocks, OSMO, the panic interception, the
/// poll detector, whose reads by a DMA unit also move BRAIN's section). The one fabric's two sections are like `space`:
/// `lead3.space` (the DSP's RAM and the banks; a DMA unit's moves also move BRAIN's section) and `lead3.io` (the I/O
/// view's counters, moved only by DSP accesses). The `MemoryMap::Hle` map registers neither.
pub const AUDIT_UNTICKED: &[&str] = &[
    "space",
    "nor",
    "cpu",
    "upp.bootrom",
    "upp.scratch",
    "osmo",
    "panic",
    "polldet",
    "lead3.space",
    "lead3.io",
];
