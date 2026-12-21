// SPDX-License-Identifier: MPL-2.0

//! Emulation core types: master time, clocks, the event queue, effects, agents, node and processor traits, seams, the
//! pin kit.
//!
//! Determinism (`docs/architecture/machine.md#determinism`): the same inputs give the same run, step for step, so this
//! crate fixes the order and keeps to integer arithmetic. That covers the event queue (sorted by `(deadline, seq)`,
//! stable callback ids, the loop cut), [`Effects`] and [`Ctx`] with the deferred-action rule and its counters
//! (`docs/architecture/machine.md#effects`), the `ctx` section's bytes, [`ResultCode`] and [`Abort`]. [`Time`],
//! [`ClockDomain`], nets, masters and the traits are shaped for several agents; the one-node machine is their
//! one-agent case.
//!
//! `no_std` + `alloc`; no host access, no global state, no floating point.

#![no_std]

extern crate alloc;

pub mod access;
pub mod build;
pub mod crossing;
pub mod ctx;
pub mod diag;
pub mod dsp_impl;
pub mod effects;
pub mod evidence;
pub mod fidelity;
pub mod inspect;
pub mod internet;
pub mod line;
pub mod link;
pub mod lle;
pub mod mailbox;
pub mod mms;
pub mod net;
pub mod node;
pub mod pins;
pub mod relay;
pub mod result;
pub mod sched;
pub mod section;
pub mod surface;
pub mod sync;
pub mod time;
pub mod trace;
pub mod upload;
pub mod visit;
pub mod xlat;

pub use access::{
    Access, AccessAttrs, AccessCtx, AccessKind, AddrRange, AddrSpace, MasterId, Origin, ResetKind, Width,
};
pub use crossing::StepCrossing;
pub use ctx::{CTX_STATE_VERSION, Ctx, EffectSink};
pub use diag::{Diag, DiagEvent, Stream};
pub use dsp_impl::DspImpl;
pub use effects::{
    BusChange, Callback, Counters, DEFER_CAP, DeferError, Deferred, DirectPost, Effects, EffectsMark, RegionId,
    RegionKind, StoreId, ViewId,
};
pub use fidelity::{Fidelity, Rung};
pub use inspect::{Inspect, Inspection, InspectorInfo, InspectorKind, Register, TraceCounts, TraceStart};
pub use link::{LinkFault, LinkItem, Links, PortId};
pub use net::{IrqInputs, NetId};
/// The bands' carriers (`ngfxe-net-vocab`'s), which the radio and the RF part both keep: the machine's path to them.
pub use ngfxe_net_vocab::band;
/// What a cell broadcast holds (`ngfxe-net-vocab`'s): the machine's path to it.
pub use ngfxe_net_vocab::broadcast;
/// The `--net` options' choices the network takes as they are (`ngfxe-net-vocab`'s): the machine's path to them.
pub use ngfxe_net_vocab::net_options;
/// The push-to-talk link's wire facts (`ngfxe-net-vocab`'s): the machine's path to them.
pub use ngfxe_net_vocab::poc;
/// A position request's notice (`ngfxe-net-vocab`'s): the machine's path to it.
pub use ngfxe_net_vocab::position;
/// What a service message holds (`ngfxe-net-vocab`'s): the machine's path to it.
pub use ngfxe_net_vocab::push;
/// What a special text holds (`ngfxe-net-vocab`'s): the machine's path to it.
pub use ngfxe_net_vocab::smart;
/// A text's alphabets and parts (`ngfxe-net-vocab`'s): the machine's path to them.
pub use ngfxe_net_vocab::sms;
pub use node::{
    AgentId, AgentInfo, Breakpoints, DebugPort, DmaEngine, Jump, Node, NodeClock, NodeId, NodeRun, Plain, PowerMode,
    PowerNote, PowerWake, Processor, ResetNote, RunExit, RunOn, StepNode, Timed,
};
pub use result::{Abort, FaultPolicy, ResultCode};
pub use sched::{CALLBACK_MAX, CallbackId, Event, EventQueue, RUN_DUE_CUT, SCHED_CAP, SchedError};
pub use section::{Leaf, Parts, Place, SectionDecl, SectionError, SectionName, SectionTable, Sections};
pub use surface::{Applied, FrameSource, Input, MediaView, PhoneIo, PlugHow};
pub use time::{CeilEdgeSchedule, ClockDomain, GateReasons, Steps, Time, TimeBase};
pub use trace::TraceRec;
pub use visit::{Fact, Skip, Visit, VisitElem, VisitError, Visitor, WholeBuffer, Wire};
pub use xlat::XlatCaches;
