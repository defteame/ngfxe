// SPDX-License-Identifier: MPL-2.0

//! The generic machine: its nodes, the step that runs a phone, the horizon, sync points and snapshots.
//! The step follows `docs/architecture/machine.md#the-step` exactly. The machine names no chip and depends on no model
//! or node crate (`docs/architecture/overview.md#generic-machine-rule`). A node is a [`StepNode`]: `ngfxe-assembly`
//! supplies an enum over the node crates, so dispatch is one `match` per call and the CPU-to-bus path stays
//! monomorphic inside a node.
//!
//! A machine runs one node's step. A board of several nodes runs as a joined machine ([`Machine::joined`],
//! [`joined`]): the step node runs the step and every other node runs beside it ([`NodeRun`]) to bounds the links'
//! latencies give, so what crosses arrives at its exact time and a run does not depend on its slicing. Built with
//! [`Machine::new`], such a board is saved and shown, but not run.
//!
//! # The step
//!
//! [`Machine::run`] runs the machine [`Machine::stepped`] builds, item by item ([`step`]): the top of the step (items
//! 1–3), the switched-off branch (4), the plain batch (5), the step agent (6–16), the node's other agents, such as the
//! DSP beside the MCU (16b), the runner's cadences with `now` not yet advanced (17), the device phase (18), the horizon
//! (19), the tail (20) and the sleep skip (21). [`StepNode`]'s docs map each item to its methods.
//!
//! # The horizon
//!
//! Every cadence of item 17, every top-of-step point (`--snapshot-at`, the rewind capture), every observed step (a
//! fold) and the budget are entries of one list ([`horizon`]), at which the plain batch, the sleep skip and the
//! switched-off jump all stop. The machine decides when a cadence falls due, the session's [`Runner`] what it does. The
//! `runner` section saves the runner's countdowns (sound, frame, screenshots, the key position), but not the host
//! links' countdown: the links are re-plugged at a restore.
//!
//! # Sync points and snapshots
//!
//! `run` returns only at a step's top, an instruction boundary where [`Machine::save`] equals a `--snapshot-at` point.
//! The sections are the nodes', the machine's (`machine`, `runner`) and the caller's extras, in the order [`Layout`]
//! sets. The flat layout puts `runner` between node 0's `power` and `cpu`: the D4SN version 2 layout. [`Machine::load`]
//! checks everything before it touches anything: a refusal restores the running machine, and a failed restore breaks
//! it. A load resets the step's caches.
//!
//! # The surface and the inspectors
//!
//! [`Machine::panel`], the other surface reads and [`Machine::inspectors`] read over the nodes ([`surface`]).
//!
//! # Audit mode
//!
//! [`Audit::Full`] checks each skip against the work it replaces ([`audit`]), so a node whose due function misses a
//! timed behaviour is caught at the step it happened. [`Audit::Sampled`] checks a sample in place, cheaply enough for
//! the `default` tier. [`Machine::set_general_only`] makes every step the general step: the reference the fast
//! variants must equal.
//!
//! `no_std` + `alloc`; no host access, no global state, no floating point.
//!
//! [`StepNode`]: ngfxe_emu_core::StepNode
//! [`NodeRun`]: ngfxe_emu_core::NodeRun

#![no_std]

extern crate alloc;

pub mod audit;
pub mod config;
pub mod horizon;
pub mod joined;
pub mod machine;
pub mod runner;
pub mod step;
pub mod surface;

pub use config::{
    Audit, Cadences, FBUS_SCRIPT_MASK, Layout, MachineConfig, NETWORK_MASK, SCN_POLL, Sampling, StepClock, qualified,
};
pub use horizon::{MAX_POINTS, Point, PointId, RUNNER_STATE_VERSION, RunnerState};
pub use machine::{
    AuditFinding, BuildError, LoadError, Machine, MediumRow, MediumSource, RunStop, SectionOwner, Stats,
};
pub use runner::{Cadence, Fire, Flow, InputEvent, InputFrom, InputQueue, MachineEvent, NoRunner, OffThen, Runner};
