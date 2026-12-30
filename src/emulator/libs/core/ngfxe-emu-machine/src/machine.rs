// SPDX-License-Identifier: MPL-2.0

//! The machine: its nodes, its snapshot layout, the state it keeps between runs, the save and the two-phase load.
//!
//! **The `machine` section.** The tree layout writes it at version 1 (the counts, build facts a load compares). From
//! D4SN version 3 ([`D4snVersion::V3`]) it is version 2, first in either layout:
//!
//! | Part | What | On a load |
//! |---|---|---|
//! | the counts | nodes, links ([`Links::count`]: 0 but in a joined machine) | compared |
//! | the node table | per node its kind ([`Node::kind`]) and agent count; per agent its bus master | compared |
//! | … | per agent its clock rate (`num/den`) and gate reasons | read, not compared: the agent's section derives them |
//! | the identity list | its length, then each identity ([`Machine::set_identity`]) | compared, by name |
//! | media rows (version 4) | their count, then each [`MediumRow`] ([`Machine::set_media_rows`]) | compared, by name |
//!
//! **D4SN version 4** ([`D4snVersion::V4`]): a machine with more than one medium writes the section at version 3, with
//! the media's rows. The HLE machine writes D4SN version 2, with no `machine` section.
//!
//! [`Node::kind`]: ngfxe_emu_core::Node::kind
//! [`Links::count`]: ngfxe_emu_core::Links::count

use alloc::boxed::Box;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use ngfxe_emu_core::{
    AgentId, DiagEvent, Links, NodeId, ResultCode, RunExit, SectionDecl, StepNode, VisitError, Visitor,
};
use ngfxe_emu_state::d4sn::{self, D4snVersion, SnapId, SnapInfo};
use ngfxe_emu_state::schema::{self, Schema};
use ngfxe_emu_state::{Packed, Registry, SectionSource};

use crate::config::{Audit, Cadences, Layout, MachineConfig, StepClock};
use crate::horizon::{MAX_POINTS, Point, PointId, RUNNER_STATE_VERSION, RunnerState};
use crate::joined::Joined;
use crate::runner::{InputEvent, InputQueue, Runner};

/// The `machine` section's version in D4SN version 3: the counts, the node table and the identity list.
pub const MACHINE_SECTION_V3: u32 = 2;
/// The `machine` section's version in D4SN version 4: version 2's, then the media's identity rows.
pub const MACHINE_SECTION_V4: u32 = 3;

/// Where a medium's contents come from (a version-4 identity row).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum MediumSource {
    /// Laid by the factory or the image's opener, then written by the phone.
    Laid,
    /// The handset's from the start (a unit's records, a memory card).
    Handset,
    /// Supplied by the person and never written by the phone (a DSP's mask ROM).
    User,
}

impl MediumSource {
    /// Its byte in a row.
    #[must_use]
    pub const fn code(self) -> u8 {
        match self {
            MediumSource::Laid => 1,
            MediumSource::Handset => 2,
            MediumSource::User => 3,
        }
    }

    /// Its name in a row's refusal.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            MediumSource::Laid => "laid",
            MediumSource::Handset => "the handset's",
            MediumSource::User => "the person's",
        }
    }
}

/// One medium's identity row in a version-4 snapshot. A load refuses a snapshot of other media, naming the medium.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct MediumRow {
    /// The media slot as the board names it, `node.slot` (`tiku.nand`).
    pub slot: String,
    /// Where its contents come from.
    pub source: MediumSource,
    /// Its length, bytes.
    pub len: u64,
    /// The FNV-1a-64 of its bytes as the run started (`docs/formats/hash-folds.md`), or what those the phone was made
    /// with are known by, where the medium has them and its section holds only what differs from them; 0 when the run
    /// takes no snapshot.
    pub digest: u64,
}

/// An entry of the `machine` section's identity list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Identity {
    /// A named identity ([`Machine::set_identity`]).
    Named(&'static str, u64),
    /// A medium's row ([`Machine::set_media_rows`]).
    Medium(MediumRow),
    /// Version 4's mark, set at build: the section carries the media's rows even before they are given. A list entry
    /// rather than a field, so the struct the step reads does not grow.
    Version4,
}

/// Why [`Machine::run`] returned. Every stop but [`RunStop::Ended`] is at the top of a step: an instruction boundary
/// where the machine can be saved.
#[derive(Clone, PartialEq, Eq, Debug)]
pub enum RunStop {
    /// Item 1: the top of the target step. The caller applies its commands and runs on.
    Reached,
    /// Item 2: this `--snapshot-at` point is due (one per top); the caller saves and runs on.
    Point(PointId),
    /// Item 3: the rewind capture is due; the caller captures and sets the next due.
    Rewind,
    /// The phone is off and nothing can switch it on inside the target (items 4 and 20b), nor has another node of a
    /// joined machine anything left to do: the run ends.
    PoweredOff,
    /// A runner cadence returned [`Flow::End`](crate::Flow::End). The machine stands mid-step, after item 17.
    Ended,
    /// A model's own stop (item 20e).
    ModelStop,
    /// The step agent returned a stop before its count moved (item 12's halt, a breakpoint, a watchpoint).
    Halted(RunExit),
    /// Another agent of the step node stopped inside item 16b. It stays frozen at that instruction boundary while the
    /// step finishes; the run stops at the next step's top, and running on resumes the agent there.
    AgentHalted {
        /// Which agent.
        agent: AgentId,
        /// How it stopped.
        exit: RunExit,
    },
    /// A node beside the step node (a joined machine, [`Machine::joined`]) stopped: a breakpoint, a watchpoint, a
    /// model's stop, or no progress. It stands where it stopped and the step node at this step's top; running on
    /// resumes it there.
    NodeHalted {
        /// Which node.
        node: NodeId,
        /// How it stopped.
        exit: RunExit,
    },
    /// A load was refused and its undo failed too: the machine must not run.
    Broken,
    /// Audit mode found a skip that changes state.
    Audit(AuditFinding),
    /// [`Machine::run`] on a machine without a step clock: nothing ran.
    WrongRun,
}

/// What audit mode found.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct AuditFinding {
    /// The step count where the skip started.
    pub at: u64,
    /// What was checked: `quiet window`, `sleep skip`, `plain batch`, `DSP-only batch`, or a batch's quiet window.
    pub what: &'static str,
    /// The first section that differs, and where.
    pub section: String,
}

impl fmt::Display for AuditFinding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "audit: the {} at {} changes {}", self.what, self.at, self.section)
    }
}

/// Why a machine could not be built.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum BuildError {
    /// No node.
    NoNode,
    /// The flat layout holds one node.
    FlatShape,
    /// [`Machine::new`] was given a step clock (use [`Machine::stepped`]).
    StepClock,
    /// [`Machine::stepped`] needs a step clock in its configuration.
    NoStepClock,
    /// The tree layout names a different number of nodes than the machine has.
    TreeNames,
    /// The registry refused a section (a name too long, twice, too many).
    Registry(String),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildError::NoNode => f.write_str("a machine needs a node"),
            BuildError::FlatShape => f.write_str("the flat layout holds exactly one node"),
            BuildError::StepClock => f.write_str("a machine with a step clock is built with Machine::stepped"),
            BuildError::NoStepClock => f.write_str("Machine::stepped needs a step clock"),
            BuildError::TreeNames => f.write_str("the tree layout names every node once"),
            BuildError::Registry(why) => write!(f, "state registry: {why}"),
        }
    }
}

impl core::error::Error for BuildError {}

/// Why a load failed (its two phases).
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum LoadError {
    /// Refused before any section was touched, or after and undone: the machine is as it was.
    Refused(VisitError),
    /// The current machine could not be kept (it is not at a sync point): nothing was loaded.
    NoUndo(VisitError),
    /// Refused, and the undo failed too: the machine is broken and must not run.
    Broken {
        /// The refusal.
        refused: VisitError,
        /// The undo's failure.
        undo: VisitError,
    },
}

impl fmt::Display for LoadError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LoadError::Refused(e) => write!(f, "refusing snapshot: {}", e.why),
            LoadError::NoUndo(e) => write!(f, "cannot keep the running machine to undo a load: {}", e.why),
            LoadError::Broken { refused, undo } => {
                write!(
                    f,
                    "refusing snapshot: {}; and the undo failed: {}",
                    refused.why, undo.why
                )
            }
        }
    }
}

impl core::error::Error for LoadError {}

/// What the machine did, for reports and tests (not state).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct Stats {
    /// Steps run by the general variant.
    pub general_steps: u64,
    /// Of those, the gated steps the sleeping variant ran between its skips.
    pub sleeping_steps: u64,
    /// Plain batches run.
    pub plain_batches: u64,
    /// Steps run in plain batches.
    pub plain_steps: u64,
    /// DSP-only batches run.
    pub dsp_batches: u64,
    /// Steps run in DSP-only batches.
    pub dsp_batch_steps: u64,
    /// Sleep skips taken.
    pub sleep_skips: u64,
    /// Steps skipped by them.
    pub sleep_skipped: u64,
    /// Runs of other agents in item 16b of general and sleeping steps, one per running agent (batches not counted);
    /// 0 while every other agent is gated, as in HLE mode.
    pub item16b: u64,
    /// Off-branch iterations.
    pub off_iterations: u64,
    /// Steps jumped while off.
    pub off_jumped: u64,
    /// The phone's power-offs.
    pub power_offs: u64,
    /// Resets of the chip the phone's software asked.
    pub resets: u64,
    /// Skips audit mode checked.
    pub audited: u64,
    /// A joined machine's hand-offs: the step node's window ended, the others ran and its next window was set.
    pub handoffs: u64,
    /// Runs of the nodes beside the step node (their `NodeRun::run_to`).
    pub beside_runs: u64,
    /// Items sent over the links.
    pub link_sends: u64,
    /// Items the links delivered.
    pub link_deliveries: u64,
}

/// Who owns a registered section ([`Machine::section_owner`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum SectionOwner {
    /// The machine: `machine` and `runner`.
    Machine,
    /// A node.
    Node {
        /// The node's index.
        node: usize,
        /// The section as the node declared it.
        decl: SectionDecl,
    },
    /// The caller's extra section ([`MachineConfig::extras`]).
    Extra(SectionDecl),
    /// A link's section (a joined machine's [`Links`]).
    Link(SectionDecl),
}

/// Which owner a registered section belongs to.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Slot {
    /// The `machine` section.
    Topology,
    /// Section `index` of node `node`.
    Node { node: usize, index: usize },
    /// The `runner` section: the machine's countdowns, then node 0's part.
    Runner,
    /// The caller's extra section `.0`.
    Extra(usize),
    /// Section `.0` of the links (a joined machine).
    Link(usize),
}

/// The top-of-step cursor: which of items 2 and 3 are done at the step whose count is `steps`.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Top {
    pub(crate) steps: u64,
    /// 0: nothing done; 1: item 2 (the points) done; 2: item 3 (the rewind) done.
    pub(crate) phase: u8,
}

impl Top {
    pub(crate) const NONE: Top = Top {
        steps: u64::MAX,
        phase: 0,
    };
}

/// Reused buffers: nothing on the run's path allocates once they have grown.
#[derive(Clone, Debug, Default)]
pub(crate) struct Scratch {
    pub(crate) diags: Vec<DiagEvent>,
    pub(crate) events: Vec<u16>,
    /// Lines a checked way printed that the audit kept, handed on at the next drain.
    pub(crate) pending_diags: Vec<DiagEvent>,
}

/// The generic machine: its nodes, the step, the horizon, sync points and snapshots. It names no chip: a node's work is
/// behind [`StepNode`] and [`Node`](ngfxe_emu_core::Node).
pub struct Machine<N: StepNode> {
    pub(crate) nodes: Vec<N>,
    pub(crate) step: Option<StepClock>,
    pub(crate) cad: Cadences,
    pub(crate) audit: Audit,
    pub(crate) slots: Vec<Slot>,
    pub(crate) registry: Registry,
    /// The caller's extra sections ([`Slot::Extra`] indexes them).
    pub(crate) extras: Vec<SectionDecl>,
    /// Whose each section of an option is that a snapshot may hold and the machine is without, in the registry's order:
    /// the node, and its key there ([`Node::gone_sections`](ngfxe_emu_core::Node::gone_sections)).
    pub(crate) gone: Vec<(usize, u8)>,
    /// D4SN version 3 or 4: the `machine` section has the node table and the identity list. Version 4's mark is
    /// [`Identity::Version4`].
    pub(crate) v3: bool,
    /// The `machine` section's identity list, then (version 4) the media's rows. Not state.
    pub(crate) identity: Vec<Identity>,
    /// The node sections alone (and the `runner`), for the audit's save and restore.
    pub(crate) audit_registry: Registry,
    pub(crate) audit_slots: Vec<Slot>,
    /// The node count, a build fact of the `machine` section.
    pub(crate) topology: u64,
    pub(crate) rs: RunnerState,
    pub(crate) inputs: InputQueue,
    pub(crate) points: Vec<Point>,
    pub(crate) rewind_due: Option<u64>,
    /// Where the `--steps` budget ends ([`Machine::set_run_end`]). Not state.
    pub(crate) run_end: Option<u64>,
    /// The watchdog's starvation count item 20a last saw (not state).
    pub(crate) wd_seen: u64,
    /// Item 19's horizon (a cache: 0 after a load, an off-branch iteration or a change of the horizon's entries).
    pub(crate) plain_until: u64,
    pub(crate) top: Top,
    /// A stop another agent raised inside item 16b, reported at the next step's top ([`RunStop::AgentHalted`]). Not
    /// state: the agent's frozen position is, so a save between the stop and its report resumes the agent there. A
    /// load clears it.
    pub(crate) halt: Option<(AgentId, RunExit)>,
    /// Every step the general step ([`Machine::set_general_only`]; not state).
    pub(crate) general_only: bool,
    pub(crate) finished: Option<RunStop>,
    pub(crate) broken: Option<String>,
    /// A load or a new rewind ring: re-read the watchdog's count at the next run.
    pub(crate) resync: bool,
    /// A load: also re-derive the key position and the points behind at the next run.
    pub(crate) reloaded: bool,
    pub(crate) scratch: Scratch,
    pub(crate) stats: Stats,
    /// The sampled audit's bookkeeping (not state).
    pub(crate) sampler: crate::audit::Sampler,
    /// A joined machine's other nodes' entry points and its links ([`Machine::joined`]); `None` for one node.
    pub(crate) joined: Option<Box<Joined<N>>>,
    /// The step count at whose top a joined machine's step node hands off ([`crate::joined`]): the batches, the sleep
    /// skip and the sleeping loop stop there. `u64::MAX` for one node, so it never binds. Not state.
    pub(crate) window: u64,
}

impl<N: StepNode> fmt::Debug for Machine<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Machine")
            .field("nodes", &self.nodes.len())
            .field("step", &self.step)
            .field("runner", &self.rs)
            .field("plain_until", &self.plain_until)
            .field("stats", &self.stats)
            .finish_non_exhaustive()
    }
}

impl<N: StepNode> Machine<N> {
    /// Builds a machine that saves, loads and shows its nodes but does not run ([`RunStop::WrongRun`]);
    /// [`Machine::stepped`] builds one that runs.
    ///
    /// # Errors
    ///
    /// A shape the layout does not allow, a step clock, or a section the registry refuses ([`BuildError`]).
    pub fn new(nodes: Vec<N>, cfg: MachineConfig) -> Result<Self, BuildError> {
        if cfg.step.is_some() {
            return Err(BuildError::StepClock);
        }
        Self::build(nodes, cfg, None)
    }

    /// Builds the machine; `links` registers a joined machine's link sections after the nodes'.
    pub(crate) fn build(mut nodes: Vec<N>, cfg: MachineConfig, links: Option<&dyn Links>) -> Result<Self, BuildError> {
        if nodes.is_empty() {
            return Err(BuildError::NoNode);
        }
        let mut slots = Vec::new();
        let mut names: Vec<(String, u32, u32, bool)> = Vec::new();
        // version 2's tree layout writes `machine` at version 1
        let machine_section = match cfg.snapshot {
            D4snVersion::V2 => None,
            D4snVersion::V3 => Some(MACHINE_SECTION_V3),
            D4snVersion::V4 => Some(MACHINE_SECTION_V4),
        };
        let runner = cfg.step.is_some();
        let push_machine_own = |slots: &mut Vec<Slot>, names: &mut Vec<(String, u32, u32, bool)>| {
            if runner {
                slots.push(Slot::Runner);
                names.push(("runner".to_string(), RUNNER_STATE_VERSION, RUNNER_STATE_VERSION, false));
            }
            for (k, d) in cfg.extras.iter().enumerate() {
                slots.push(Slot::Extra(k));
                names.push((d.name.to_string(), d.version, d.reads_from, d.optional));
            }
        };
        // a joined machine's links, after its nodes' sections
        let push_links = |slots: &mut Vec<Slot>, names: &mut Vec<(String, u32, u32, bool)>| {
            for (k, d) in links.map_or(&[][..], |l| l.sections()).iter().enumerate() {
                slots.push(Slot::Link(k));
                names.push((d.name.to_string(), d.version, d.reads_from, d.optional));
            }
        };
        match &cfg.layout {
            Layout::Flat => {
                if nodes.len() != 1 {
                    return Err(BuildError::FlatShape);
                }
                if let Some(version) = machine_section {
                    slots.push(Slot::Topology);
                    names.push(("machine".to_string(), version, version, false));
                }
                let decls: Vec<SectionDecl> = nodes[0].sections().to_vec();
                let at = nodes[0].machine_sections_at().min(decls.len());
                for (i, d) in decls.iter().enumerate() {
                    if i == at {
                        push_machine_own(&mut slots, &mut names);
                    }
                    slots.push(Slot::Node { node: 0, index: i });
                    names.push((d.name.to_string(), d.version, d.reads_from, d.optional));
                }
                if at == decls.len() {
                    push_machine_own(&mut slots, &mut names);
                }
                push_links(&mut slots, &mut names);
            }
            Layout::Tree { node_prefixes } => {
                if node_prefixes.len() != nodes.len() {
                    return Err(BuildError::TreeNames);
                }
                slots.push(Slot::Topology);
                let v = machine_section.unwrap_or(1);
                names.push(("machine".to_string(), v, v, false));
                for (ni, (n, prefix)) in nodes.iter().zip(node_prefixes).enumerate() {
                    for (i, d) in n.sections().iter().enumerate() {
                        slots.push(Slot::Node { node: ni, index: i });
                        // the only place a node's id goes on a section's name
                        names.push((
                            crate::config::qualified(prefix, &d.name),
                            d.version,
                            d.reads_from,
                            d.optional,
                        ));
                    }
                }
                push_links(&mut slots, &mut names);
                push_machine_own(&mut slots, &mut names);
            }
        }
        let mut registry = Registry::new();
        let mut audit_registry = Registry::new();
        let mut audit_slots = Vec::new();
        for ((name, version, reads_from, optional), slot) in names.iter().zip(&slots) {
            let r = registry.register_reading(name, *version, *reads_from, *optional);
            r.map_err(|e| BuildError::Registry(e.why))?;
            // the audit saves and restores what its ways move: the nodes and `runner`'s node part (delivery counters,
            // observers); neither way moves the runner's countdowns
            if matches!(slot, Slot::Node { .. } | Slot::Runner) {
                audit_registry
                    .register(name, *version)
                    .map_err(|e| BuildError::Registry(e.why))?;
                audit_slots.push(*slot);
            }
        }
        let mut gone = Vec::new();
        for (ni, n) in nodes.iter().enumerate() {
            for (key, leaf) in n.gone_sections() {
                let name = match &cfg.layout {
                    Layout::Flat => leaf.name.to_string(),
                    Layout::Tree { node_prefixes } => crate::config::qualified(&node_prefixes[ni], leaf.name),
                };
                registry
                    .register_gone(&name, leaf.version, leaf.reads_from)
                    .map_err(|e| BuildError::Registry(e.why))?;
                gone.push((ni, key));
            }
        }
        let rs = match &cfg.step {
            Some(clock) => RunnerState::new(clock, &cfg.cadences),
            None => RunnerState::new(
                &StepClock {
                    ticks_per_step: 1,
                    hz: 0,
                },
                &Cadences::default(),
            ),
        };
        let topology = nodes.len() as u64;
        for n in &mut nodes {
            n.keep_whole(cfg.audit != Audit::Off);
        }
        Ok(Machine {
            nodes,
            step: cfg.step,
            cad: cfg.cadences,
            audit: cfg.audit,
            slots,
            registry,
            extras: cfg.extras,
            gone,
            v3: cfg.snapshot != D4snVersion::V2,
            identity: if cfg.snapshot == D4snVersion::V4 {
                alloc::vec![Identity::Version4]
            } else {
                Vec::new()
            },
            audit_registry,
            audit_slots,
            topology,
            rs,
            inputs: InputQueue::default(),
            points: Vec::new(),
            rewind_due: None,
            run_end: None,
            wd_seen: 0,
            plain_until: 0,
            top: Top::NONE,
            halt: None,
            general_only: false,
            finished: None,
            broken: None,
            resync: true,
            reloaded: false,
            scratch: Scratch::default(),
            stats: Stats::default(),
            sampler: crate::audit::Sampler::default(),
            joined: None,
            window: u64::MAX,
        })
    }

    // --- the parts ------------------------------------------------------------------------------------------------

    /// The nodes.
    #[must_use]
    pub fn nodes(&self) -> &[N] {
        &self.nodes
    }

    /// Node `i`, mutably, between runs.
    pub fn node_mut(&mut self, i: usize) -> &mut N {
        &mut self.nodes[i]
    }

    /// The nodes, mutably, between runs.
    pub fn nodes_mut(&mut self) -> &mut [N] {
        &mut self.nodes
    }

    /// The registry: every section in the layout's order.
    #[must_use]
    pub fn registry(&self) -> &Registry {
        &self.registry
    }

    /// Who owns section `index` of [`Machine::registry`]; `None` past its end.
    #[must_use]
    pub fn section_owner(&self, index: usize) -> Option<SectionOwner> {
        Some(match *self.slots.get(index)? {
            Slot::Topology | Slot::Runner => SectionOwner::Machine,
            Slot::Node { node, index } => SectionOwner::Node {
                node,
                decl: *self.nodes.get(node)?.sections().get(index)?,
            },
            Slot::Extra(k) => SectionOwner::Extra(*self.extras.get(k)?),
            Slot::Link(k) => SectionOwner::Link(*self.joined.as_ref()?.links.sections().get(k)?),
        })
    }

    /// The runner's countdowns and key position.
    #[must_use]
    pub fn runner_state(&self) -> &RunnerState {
        &self.rs
    }

    /// The panel generation the screenshots start from.
    pub fn set_shot_gen(&mut self, g: u64) {
        self.rs.shot_gen = g;
    }

    /// The step clock, if the machine has one.
    #[must_use]
    pub fn step_clock(&self) -> Option<StepClock> {
        self.step
    }

    /// The runner's switches.
    #[must_use]
    pub fn cadences(&self) -> &Cadences {
        &self.cad
    }

    /// What the machine did (not state).
    #[must_use]
    pub fn stats(&self) -> &Stats {
        &self.stats
    }

    /// Item 19's current horizon (`plain_until`).
    #[must_use]
    pub fn plain_until(&self) -> u64 {
        self.plain_until
    }

    /// Why the machine is broken, if a load's undo failed.
    #[must_use]
    pub fn broken(&self) -> Option<&str> {
        self.broken.as_deref()
    }

    /// Sets audit mode ([`Audit`]). Under it the nodes keep nothing outside their sections
    /// ([`Node::keep_whole`](ngfxe_emu_core::Node::keep_whole)).
    pub fn audit_mode(&mut self, a: Audit) {
        for n in &mut self.nodes {
            n.keep_whole(a != Audit::Off);
        }
        self.audit = a;
    }

    /// The reference run: with `on`, every step is the general step, which the fast variants must match in state and
    /// cadences. Slow; for tests and bisections. Not state.
    pub fn set_general_only(&mut self, on: bool) {
        self.general_only = on;
        self.plain_until = 0;
    }

    /// Sets the `machine` section's identity list (versions 3 and 4): each value with the words a refusal names it by.
    /// Give it before the first save; a load compares each entry. Not state.
    pub fn set_identity(&mut self, list: Vec<(&'static str, u64)>) {
        // the media's rows and version 4's mark stay, after the list
        let rows = self.identity.drain(..).filter(|e| !matches!(e, Identity::Named(..)));
        let rows: Vec<Identity> = rows.collect();
        self.identity = list.into_iter().map(|(what, id)| Identity::Named(what, id)).collect();
        self.identity.extend(rows);
    }

    /// Sets the media's identity rows in the machine's media order (version 4, after the identity list). Give them
    /// before the first save; a load compares each row. Not state.
    pub fn set_media_rows(&mut self, rows: Vec<MediumRow>) {
        self.identity.retain(|e| !matches!(e, Identity::Medium(_)));
        self.identity.extend(rows.into_iter().map(Identity::Medium));
    }

    /// The media's identity rows ([`Machine::set_media_rows`]), in order.
    pub fn media_rows(&self) -> impl Iterator<Item = &MediumRow> {
        self.identity.iter().filter_map(|e| match e {
            Identity::Medium(r) => Some(r),
            Identity::Named(..) | Identity::Version4 => None,
        })
    }

    /// Whether the machine writes D4SN version 4 (its mark in the identity list). Read at a save or a load, never by
    /// the step.
    fn v4(&self) -> bool {
        self.identity.iter().any(|e| matches!(e, Identity::Version4))
    }

    /// The D4SN version of this machine's snapshots ([`d4sn::VERSION_2`], [`d4sn::VERSION_3`] or
    /// [`d4sn::VERSION_4`]).
    #[must_use]
    pub fn d4sn_version(&self) -> u32 {
        if !self.v3 {
            d4sn::VERSION_2
        } else if self.v4() {
            d4sn::VERSION_4
        } else {
            d4sn::VERSION_3
        }
    }

    /// Sets where the `--steps` budget ends, for a caller that runs the machine in slices. The off jump, the
    /// switch-off's wake and the sleep skip measure against this end, not a slice's `until`: a jump or skip that
    /// crosses `until` is taken whole, and [`Machine::run`] returns at the step it lands on. So the run and its skip
    /// counts do not depend on the slicing. With `None` (the default), or past the end, the slice's `until` is the end.
    pub fn set_run_end(&mut self, end: Option<u64>) {
        self.run_end = end;
    }

    /// Where the budget ends for a run to `until` ([`Machine::set_run_end`]).
    pub(crate) fn run_end_or(&self, until: u64) -> u64 {
        self.run_end.map_or(until, |e| e.max(until))
    }

    // --- the horizon's inputs (each change drops item 19's cache: the next step is general) ------------------------

    /// Queues an input for item 17a of the step that makes the count `e.at`.
    pub fn push_input(&mut self, e: InputEvent) {
        self.inputs.push(e);
        self.plain_until = 0;
    }

    /// Keeps only the pending inputs `keep` accepts ([`InputQueue::retain_pending`]). After a load the key position is
    /// re-derived first, as the next run would ([`InputQueue::rewind`]): the pending inputs are then the loaded state's,
    /// those after its step among them, so a session that drops its own after a load drops what would come again.
    pub fn retain_inputs(&mut self, keep: impl FnMut(&InputEvent) -> bool) {
        if self.reloaded {
            self.inputs.rewind(self.rs.keys_through);
        }
        self.inputs.retain_pending(keep);
        self.plain_until = 0;
    }

    /// Adds a `--snapshot-at` point.
    ///
    /// # Errors
    ///
    /// More than [`MAX_POINTS`] points.
    pub fn add_point(&mut self, at: u64, event: Option<u16>) -> Result<PointId, BuildError> {
        if self.points.len() >= MAX_POINTS {
            return Err(BuildError::Registry(format!(
                "{MAX_POINTS} --snapshot-at points at most"
            )));
        }
        self.points.push(Point { at, event, done: false });
        self.plain_until = 0;
        Ok(PointId((self.points.len() - 1) as u16))
    }

    /// The points.
    #[must_use]
    pub fn points(&self) -> &[Point] {
        &self.points
    }

    /// Plugs the host links in mid-run: item 17b's 1 ms pump ([`Cadences::links`]) runs from here, its countdown
    /// starting now as at a restore. Not state; a run that plugs at the same step pumps at the same steps.
    pub fn plug_links(&mut self) {
        if self.cad.links {
            return;
        }
        self.cad.links = true;
        if let Some(clock) = &self.step {
            self.rs.link_left = i64::try_from(clock.link_step()).unwrap_or(i64::MAX);
        }
        self.plain_until = 0;
    }

    /// Arms the rewind ring's next capture at step `due` (`None`: no ring). The machine stops there
    /// ([`RunStop::Rewind`]) and item 20a's watchdog trigger is live while armed.
    pub fn set_rewind_due(&mut self, due: Option<u64>) {
        if self.rewind_due.is_none() && due.is_some() {
            self.resync = true; // the starvation count is measured from here
        }
        self.rewind_due = due;
        self.plain_until = 0;
    }

    // --- diagnostics ------------------------------------------------------------------------------------------------

    /// Hands node `ni`'s diagnostics to [`Runner::diag`] in order. Called several times a step and almost always
    /// empty, so the check is inlined and the hand-on is not.
    #[inline]
    pub(crate) fn drain_diags<R: Runner<N> + ?Sized>(&mut self, ni: usize, runner: &mut R) {
        if !self.scratch.pending_diags.is_empty() {
            // the lines the audit kept: the step node's (`crate::audit` takes them from node 0)
            Self::hand_on(&mut self.scratch.pending_diags, NodeId(0), runner);
        }
        self.nodes[ni].take_diags(&mut self.scratch.diags);
        if !self.scratch.diags.is_empty() {
            Self::hand_on(&mut self.scratch.diags, NodeId(ni as u8), runner);
        }
    }

    #[inline(never)]
    fn hand_on<R: Runner<N> + ?Sized>(diags: &mut Vec<DiagEvent>, node: NodeId, runner: &mut R) {
        for d in diags.iter() {
            runner.diag(node, d);
        }
        diags.clear();
    }

    // --- sections ---------------------------------------------------------------------------------------------------

    pub(crate) fn visit_slot(&mut self, slot: Slot, v: &mut dyn Visitor) {
        match slot {
            Slot::Topology => {
                v.field("topology.nodes");
                v.fact(self.topology, "the node count");
                // 0 but in a joined machine
                v.field("topology.links");
                v.fact(self.link_count(), "the link count");
                if self.v3 {
                    self.visit_node_table(v);
                    self.visit_identity(v);
                    if self.v4() {
                        self.visit_media(v);
                    }
                }
            }
            Slot::Node { node, index } => self.nodes[node].visit_section(index, v),
            Slot::Runner => self.visit_runner(v),
            Slot::Extra(k) => v.fail(
                ResultCode::ErrInval,
                format!("extra section {k} is the caller's: save and load it with save_with and load_with"),
            ),
            Slot::Link(k) => match self.joined.as_deref_mut() {
                Some(j) => j.links.visit_section(k, v),
                None => v.fail(ResultCode::ErrInval, format!("no link section {k}")),
            },
        }
    }

    /// The node table: kinds, agent counts and masters are compared; rates and gates are only read.
    fn visit_node_table(&self, v: &mut dyn Visitor) {
        for n in &self.nodes {
            v.field("node.kind");
            v.fact_bytes(n.kind().as_bytes(), "a node's kind");
            v.field("node.agents");
            v.fact(n.agents().len() as u64, "a node's agent count");
            for a in n.agents() {
                v.field("agent.master");
                v.fact(u64::from(a.master.0), "an agent's bus master");
                let (mut num, mut den) = a.domain.ratio();
                let mut gate = a.gate().0;
                v.field("agent.rate.num");
                v.u64(&mut num);
                v.field("agent.rate.den");
                v.u64(&mut den);
                v.field("agent.gate");
                v.u16(&mut gate);
            }
        }
    }

    /// The identity list: its length and each identity, compared; a refusal names the identity.
    fn visit_identity(&self, v: &mut dyn Visitor) {
        let named = || {
            self.identity.iter().filter_map(|e| match e {
                Identity::Named(what, id) => Some((*what, *id)),
                Identity::Medium(_) | Identity::Version4 => None,
            })
        };
        v.field("identity.len");
        v.fact(named().count() as u64, "the identity list's length");
        for (what, id) in named() {
            v.field("identity[i]");
            v.fact(id, what);
        }
    }

    /// The media's rows, all compared; a refusal names the medium.
    fn visit_media(&self, v: &mut dyn Visitor) {
        let rows: Vec<&MediumRow> = self.media_rows().collect();
        v.field("media.len");
        v.fact(rows.len() as u64, "the media's count");
        for (k, r) in rows.into_iter().enumerate() {
            if !v.ok() {
                return;
            }
            v.field("medium.slot");
            v.fact_bytes(r.slot.as_bytes(), &format!("medium {k}'s slot (here {})", r.slot));
            v.field("medium.source");
            v.fact(
                u64::from(r.source.code()),
                &format!("where {}'s contents come from (here {})", r.slot, r.source.name()),
            );
            v.field("medium.len");
            v.fact(r.len, &format!("{}'s length", r.slot));
            v.field("medium.digest");
            v.fact(
                r.digest,
                &format!("{}'s bytes as the run started (their FNV-1a-64)", r.slot),
            );
        }
    }

    /// The `runner` section (stepped machines only).
    fn visit_runner(&mut self, v: &mut dyn Visitor) {
        self.rs.visit_head(v);
        if let Some(n) = self.nodes.first_mut() {
            n.visit_runner_part(v);
        }
    }

    /// After every section loaded: the nodes re-derive, the step's caches start over as in a `--snapshot-in` run, the
    /// host links' countdown restarts, and the key position and the points behind re-derive at the next run.
    pub(crate) fn after_load(&mut self) {
        for n in &mut self.nodes {
            n.loaded();
        }
        if let Some(j) = self.joined.as_deref_mut() {
            j.links.loaded();
            j.loaded(self.nodes[0].clock().steps);
            // the first top hands off
            self.window = 0;
        }
        self.plain_until = 0;
        self.top = Top::NONE;
        self.halt = None;
        self.finished = None;
        self.broken = None;
        self.resync = true;
        self.reloaded = true;
        if let Some(clock) = &self.step {
            self.rs.link_left = i64::try_from(clock.link_step()).unwrap_or(i64::MAX);
        }
    }

    fn with_registry<T>(&mut self, f: impl FnOnce(&Registry, &mut Self) -> T) -> T {
        let reg = core::mem::take(&mut self.registry);
        let r = f(&reg, self);
        self.registry = reg;
        r
    }

    /// The registry buffer of every section (the D4SN payload), at a sync point.
    ///
    /// # Errors
    ///
    /// A section refuses: the node off an instruction boundary, or an extra section (use [`Machine::save_with`]).
    pub fn save(&mut self) -> Result<Vec<u8>, VisitError> {
        self.save_with(&mut NoExtras)
    }

    /// [`Machine::save`] with the caller's extra sections, `extras` visiting extra section `k` as its section `k`.
    ///
    /// # Errors
    ///
    /// As [`Machine::save`].
    pub fn save_with(&mut self, extras: &mut dyn SectionSource) -> Result<Vec<u8>, VisitError> {
        // its room asked for once: a buffer that grows as it fills takes three times a large machine while it moves
        let len = self.measure(extras)?;
        self.save_into(extras, Vec::with_capacity(len))
    }

    /// How long [`Machine::save_with`]'s buffer would be, nothing written: a machine that refuses the save refuses here.
    ///
    /// # Errors
    ///
    /// As [`Machine::save`].
    pub fn measure(&mut self, extras: &mut dyn SectionSource) -> Result<usize, VisitError> {
        for n in &mut self.nodes {
            n.settle();
        }
        self.with_registry(|reg, m| reg.measure(&mut With { m, x: extras }))
    }

    /// [`Machine::save_with`] in `buf`'s room: the same bytes, in place of those it held. A refusal drops the buffer.
    ///
    /// # Errors
    ///
    /// As [`Machine::save`].
    pub fn save_into(&mut self, extras: &mut dyn SectionSource, buf: Vec<u8>) -> Result<Vec<u8>, VisitError> {
        for n in &mut self.nodes {
            n.settle();
        }
        self.with_registry(|reg, m| reg.save_into(&mut With { m, x: extras }, buf))
    }

    /// [`Machine::save_with`] into `out`, in place of what it held, empty pages kept as one byte: a capture of the rewind
    /// ring. A refusal drops it.
    ///
    /// # Errors
    ///
    /// As [`Machine::save`].
    pub fn save_packed(&mut self, extras: &mut dyn SectionSource, out: Packed) -> Result<Packed, VisitError> {
        for n in &mut self.nodes {
            n.settle();
        }
        self.with_registry(|reg, m| reg.save_packed(&mut With { m, x: extras }, out))
    }

    /// Loads a registry buffer in two phases. The whole buffer is checked before any section is touched (unknown,
    /// missing, duplicated or other-version sections, a bad frame). A refusal while loading restores the kept machine;
    /// if that fails too, the machine is broken ([`RunStop::Broken`]). A load resets the step's caches.
    ///
    /// # Errors
    ///
    /// [`LoadError`].
    pub fn load(&mut self, buf: &[u8]) -> Result<(), LoadError> {
        self.load_with(buf, &mut NoExtras)
    }

    /// [`Machine::load`] with the caller's extra sections.
    ///
    /// # Errors
    ///
    /// [`LoadError`].
    pub fn load_with(&mut self, buf: &[u8], extras: &mut dyn SectionSource) -> Result<(), LoadError> {
        self.registry.index(buf).map_err(LoadError::Refused)?;
        let keep = self.save_with(extras).map_err(LoadError::NoUndo)?;
        // not state, so kept here: an undo leaves the run exactly where it stood (a refused load re-plugs nothing)
        let (top, halt, finished, resync, reloaded, link_left) = (
            self.top,
            self.halt,
            self.finished.clone(),
            self.resync,
            self.reloaded,
            self.rs.link_left,
        );
        let first = self.with_registry(|reg, m| reg.load(&mut With { m, x: extras }, buf));
        let Err(refused) = first else { return Ok(()) };
        match self.with_registry(|reg, m| reg.load(&mut With { m, x: extras }, &keep)) {
            Ok(()) => {
                (
                    self.top,
                    self.halt,
                    self.finished,
                    self.resync,
                    self.reloaded,
                    self.rs.link_left,
                ) = (top, halt, finished, resync, reloaded, link_left);
                Err(LoadError::Refused(refused))
            }
            Err(undo) => {
                self.broken = Some(undo.why.clone());
                Err(LoadError::Broken { refused, undo })
            }
        }
    }

    /// The node sections alone (the audit's compare and restore).
    pub(crate) fn audit_save(&mut self) -> Result<Vec<u8>, VisitError> {
        let reg = core::mem::take(&mut self.audit_registry);
        let r = reg.save(&mut AuditView { m: self });
        self.audit_registry = reg;
        r
    }

    pub(crate) fn audit_restore(&mut self, buf: &[u8]) -> Result<(), VisitError> {
        let reg = core::mem::take(&mut self.audit_registry);
        let r = reg.load(&mut AuditView { m: self }, buf);
        self.audit_registry = reg;
        r
    }
}

/// No extra sections: visiting one fails.
struct NoExtras;

impl SectionSource for NoExtras {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        v.fail(
            ResultCode::ErrInval,
            format!("extra section {index} is the caller's: save and load it with save_with and load_with"),
        );
    }
}

/// The machine as [`SectionSource`], with the caller's extras.
struct With<'a, N: StepNode> {
    m: &'a mut Machine<N>,
    x: &'a mut dyn SectionSource,
}

impl<N: StepNode> SectionSource for With<'_, N> {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        match self.m.slots.get(index).copied() {
            Some(Slot::Extra(k)) => self.x.visit_section(k, v),
            Some(s) => self.m.visit_slot(s, v),
            None => v.fail(ResultCode::ErrInval, format!("no section {index}")),
        }
    }
    fn visit_gone(&mut self, index: usize, v: &mut dyn Visitor) {
        self.m.visit_gone(index, v);
    }
    fn loaded(&mut self) {
        self.x.loaded();
        self.m.after_load();
    }
}

impl<N: StepNode> SectionSource for Machine<N> {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        match self.slots.get(index).copied() {
            Some(s) => self.visit_slot(s, v),
            None => v.fail(ResultCode::ErrInval, format!("no section {index}")),
        }
    }
    fn visit_gone(&mut self, index: usize, v: &mut dyn Visitor) {
        match self.gone.get(index) {
            Some(&(node, key)) => self.nodes[node].visit_gone(key, v),
            None => v.fail(ResultCode::ErrInval, format!("no section {index} of an option")),
        }
    }
    fn loaded(&mut self) {
        self.after_load();
    }
}

/// The node sections, restored without touching the machine's caches (the audit).
struct AuditView<'a, N: StepNode> {
    m: &'a mut Machine<N>,
}

impl<N: StepNode> SectionSource for AuditView<'_, N> {
    fn visit_section(&mut self, index: usize, v: &mut dyn Visitor) {
        match self.m.audit_slots.get(index).copied() {
            Some(s) => self.m.visit_slot(s, v),
            None => v.fail(ResultCode::ErrInval, format!("no section {index}")),
        }
    }
    fn loaded(&mut self) {
        for n in &mut self.m.nodes {
            n.loaded();
        }
    }
}

impl<N: StepNode> Machine<N> {
    /// Builds the machine that runs a phone: one node with the step clock, the runner's cadences and the `runner`
    /// section.
    ///
    /// # Errors
    ///
    /// No step clock in `cfg`, or as [`Machine::new`].
    pub fn stepped(node: N, cfg: MachineConfig) -> Result<Self, BuildError> {
        if cfg.step.is_none() {
            return Err(BuildError::NoStepClock);
        }
        Self::build(alloc::vec![node], cfg, None)
    }

    /// The D4SN file of the machine at this sync point under `id`; the header's tick and steps are [`Machine::tick`]
    /// and [`Machine::steps`].
    ///
    /// # Errors
    ///
    /// As [`Machine::save`].
    pub fn snapshot(&mut self, id: SnapId) -> Result<Vec<u8>, VisitError> {
        let info = self.snap_info(id);
        let payload = self.save()?;
        Ok(d4sn::write_v(self.d4sn_version(), &info, &payload))
    }

    /// [`Machine::snapshot`] with the caller's extra sections.
    ///
    /// # Errors
    ///
    /// As [`Machine::save`].
    pub fn snapshot_with(&mut self, id: SnapId, extras: &mut dyn SectionSource) -> Result<Vec<u8>, VisitError> {
        let info = self.snap_info(id);
        let payload = self.save_with(extras)?;
        Ok(d4sn::write_v(self.d4sn_version(), &info, &payload))
    }

    /// The same D4SN file as [`Machine::snapshot_with`], and its schema: a row per primitive call of each section's
    /// visit ([`ngfxe_emu_state::schema::record`]).
    ///
    /// # Errors
    ///
    /// As [`Machine::save`].
    pub fn schema_with(&mut self, id: SnapId, extras: &mut dyn SectionSource) -> Result<(Vec<u8>, Schema), VisitError> {
        let info = self.snap_info(id);
        let base = d4sn::HEADER_BYTES as u64;
        for n in &mut self.nodes {
            n.settle();
        }
        let (payload, schema) = self.with_registry(|reg, m| schema::record(reg, &mut With { m, x: extras }, base))?;
        Ok((d4sn::write_v(self.d4sn_version(), &info, &payload), schema))
    }

    fn snap_info(&self, id: SnapId) -> SnapInfo {
        SnapInfo {
            id,
            tick: self.tick(),
            steps: self.nodes[0].clock().steps,
            payload_len: 0,
        }
    }

    /// Restores a D4SN file in two phases: the header and the four identities are refused before anything is touched,
    /// then the payload loads as [`Machine::load`].
    ///
    /// # Errors
    ///
    /// [`LoadError`].
    pub fn restore(&mut self, file: &[u8], expect: &SnapId, label: &str) -> Result<SnapInfo, LoadError> {
        self.restore_with(file, expect, label, &mut NoExtras)
    }

    /// [`Machine::restore`] with the caller's extra sections.
    ///
    /// # Errors
    ///
    /// [`LoadError`].
    pub fn restore_with(
        &mut self,
        file: &[u8],
        expect: &SnapId,
        label: &str,
        extras: &mut dyn SectionSource,
    ) -> Result<SnapInfo, LoadError> {
        let (info, payload) = d4sn::open(file, expect, label).map_err(LoadError::Refused)?;
        // another version's file holds another registry: refused before a section is read
        if let Some(v) = d4sn::version_of(file)
            && v != self.d4sn_version()
        {
            return Err(LoadError::Refused(VisitError {
                code: ResultCode::ErrMismatch,
                why: format!(
                    "{label} is a version {v} snapshot; this machine's are version {}",
                    self.d4sn_version()
                ),
            }));
        }
        self.load_with(payload, extras)?;
        Ok(info)
    }
}
