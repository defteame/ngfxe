// SPDX-License-Identifier: MPL-2.0

//! How a machine is built: its step clock, which runner cadences run, its snapshot layout and its audit mode.

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use ngfxe_emu_core::{SectionDecl, TimeBase};
use ngfxe_emu_state::d4sn::D4snVersion;

/// The board's step clock: the public step is one tick of the ungated reference clock, and the runner's cadences are
/// counted in it ([`StepClock::of`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct StepClock {
    /// Master ticks per step ([`TimeBase::ticks_per_step`]).
    pub ticks_per_step: u64,
    /// Steps per guest second ([`TimeBase::step_hz`]). The runner's periods follow from it.
    pub hz: u64,
}

impl StepClock {
    /// The step clock of a board's time base.
    #[must_use]
    pub const fn of(time: TimeBase) -> StepClock {
        StepClock {
            ticks_per_step: time.ticks_per_step(),
            hz: time.step_hz(),
        }
    }

    /// The host links' pump period, 1 ms.
    #[must_use]
    pub const fn link_step(&self) -> u64 {
        self.hz / 1000
    }

    /// The outputs' and the sound's period, 10 ms.
    #[must_use]
    pub const fn audio_step(&self) -> u64 {
        self.hz / 100
    }

    /// The frame period, 1/60 s.
    #[must_use]
    pub const fn frame_steps(&self) -> u64 {
        self.hz / 60
    }
}

/// The scenario's poll period in steps (`docs/architecture/machine.md#the-step`).
pub const SCN_POLL: u64 = 262_144;
/// The FBUS script pumps when the step count is a multiple of 256.
pub const FBUS_SCRIPT_MASK: u64 = 0xFF;
/// The network's host script and the speed report run when the step count is a multiple of 4,096, network or not.
pub const NETWORK_MASK: u64 = 0xFFF;

/// Which of item 17's cadences run: the run-time switches. The input queue, the outputs and sound (10 ms) and the
/// network pump (4,096 steps) always run.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Cadences {
    /// A host link is plugged (`--fbus-tcp`, `--ir-tcp`): the 1 ms pump (item 17b).
    pub links: bool,
    /// A scenario is loaded, running or ended: the 262,144-step poll (item 17d).
    pub scenario: bool,
    /// An interactive session: its 1/60 s frame (item 17e): while the phone is off each iteration of the off branch
    /// jumps a frame at most and the session waits for the power key; while on, only its countdown, kept on its grid.
    pub window: bool,
    /// An FBUS script: its 256-step pump (item 17f).
    pub fbus_script: bool,
    /// `--shot-every`: the screenshots' countdown starts and reloads at it. The countdown is saved in `runner`, so it
    /// starts here even with [`Cadences::shots`] off, and then never moves.
    pub shot_every: u64,
    /// Screenshots are taken (a panel and a `--screenshot` path); see [`Cadences::shots_on`].
    pub shots: bool,
}

impl Cadences {
    /// Whether the screenshots' countdown runs and item 17h fires.
    #[must_use]
    pub const fn shots_on(&self) -> bool {
        self.shots && self.shot_every > 0
    }
}

/// A machine's snapshot layout.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum Layout {
    /// One node, its sections under their own names (the HLE machine's layout): the UPP node's fixed names on a
    /// one-node board (`ngfxe_emu_core::section`), else its local names. The machine's sections (`runner`, then the
    /// extras) go before the node's section [`Node::machine_sections_at`]; from D4SN version 3 the `machine` section
    /// comes first.
    ///
    /// [`Node::machine_sections_at`]: ngfxe_emu_core::Node::machine_sections_at
    Flat,
    /// Several nodes, or one with no fixed section names: the `machine` section, each node's sections under its id
    /// ([`qualified`]), then the machine's own and the extras.
    ///
    /// A node composes local names (`[<agent>.]<leaf>[.<instance>][.<sub>]`) without its id; the snapshot names the
    /// section `<node id>.<local name>` (`cmt.ctsi`, `tiku.dspmif.adsp`, `tiku.cdsp.c55x`). The registry refuses two
    /// nodes under one id.
    Tree {
        /// Each node's id on its board (`ngfxe_desc::Node::id`).
        node_prefixes: Vec<String>,
    },
}

/// A node's section name under its id, `<node id>.<local name>` ([`Layout::Tree`]): the only place a node's id joins a
/// section name. An empty id leaves the local name.
#[must_use]
pub fn qualified(node: &str, local: &str) -> String {
    if node.is_empty() {
        local.to_string()
    } else {
        format!("{node}.{local}")
    }
}

/// Audit mode: the machine checks that what it skips changes nothing.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub enum Audit {
    /// No audit (the default).
    #[default]
    Off,
    /// Every skip is checked: each quiet device phase against a forced one, each sleep skip, each plain batch and each
    /// DSP-only batch against the general steps it replaces. Slow: for tests and the audit tier.
    Full,
    /// A sample of the skips, checked in place and per model (the `default` tier's audit): a skipped tick runs forced
    /// where it was skipped and must change none of the node's ticked sections ([`Sampling`]).
    Sampled(Sampling),
}

/// Which skips the sampled audit checks ([`Audit::Sampled`]). Deterministic: a run audits the same ticks every time.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Sampling {
    /// One skip in this many is checked (1: every one): a quiet stretch at its first and its last skipped phase, a
    /// sleep skip at its first and last skipped tick and [`Sampling::extra`] more, a plain batch's last skipped
    /// phase.
    pub every: u32,
    /// Ticks checked inside a sleep skip besides its first and last, at steps drawn from [`Sampling::seed`].
    pub extra: u32,
    /// One batch in this many (plain and DSP-only together; 0: none) also reruns as general steps and is compared
    /// whole.
    pub batch_every: u32,
    /// The draws' seed.
    pub seed: u64,
    /// Sections the checks neither save nor compare: what no tick moves (a node's memory and processor, its
    /// observers). A tick that moves memory (a DMA unit) also moves its own model's state, which is compared.
    pub exclude: &'static [&'static str],
}

impl Sampling {
    /// The `default` tier's sampling. It excludes nothing: a node's assembly names what its ticks cannot move.
    pub const DEFAULT: Sampling = Sampling {
        every: 64,
        extra: 1,
        batch_every: 4096,
        seed: 0x5EED_A0D1_7000_0001,
        exclude: &[],
    };
}

/// Everything a machine is built from beside its nodes.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct MachineConfig {
    /// The snapshot layout.
    pub layout: Layout,
    /// The board's step clock: `Some` for a machine that runs ([`Machine::stepped`]), `None` for one that does not
    /// ([`Machine::new`]). There is no default: a step never uses a clock the board did not give.
    ///
    /// [`Machine::new`]: crate::Machine::new
    /// [`Machine::stepped`]: crate::Machine::stepped
    pub step: Option<StepClock>,
    /// The runner's cadences (with a step clock).
    pub cadences: Cadences,
    /// Sections the caller keeps (the optional `scenario`): registered after the `runner`, visited through the
    /// caller's [`SectionSource`](ngfxe_emu_state::SectionSource) at save and load.
    pub extras: Vec<SectionDecl>,
    /// Audit mode.
    pub audit: Audit,
    /// The D4SN version of its snapshots ([`crate::machine`]): [`D4snVersion::V2`] for the HLE machine,
    /// [`D4snVersion::V4`] for a machine with more than one medium, else [`D4snVersion::V3`].
    pub snapshot: D4snVersion,
}

impl MachineConfig {
    /// A stepped machine on its board's time base: one node, the flat layout, D4SN version 2, no optional cadence.
    #[must_use]
    pub fn stepped(time: TimeBase) -> MachineConfig {
        MachineConfig {
            layout: Layout::Flat,
            step: Some(StepClock::of(time)),
            cadences: Cadences::default(),
            extras: Vec::new(),
            audit: Audit::Off,
            snapshot: D4snVersion::V2,
        }
    }
}
