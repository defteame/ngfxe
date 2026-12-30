// SPDX-License-Identifier: MPL-2.0

//! Inspectors: named debugging views (a memory space, a register set, counters, a report, a profile) that a node, a
//! subsystem or a translator registers, and that the app's debug pages and the CLI's probes read without knowing whose
//! they are. They stay apart from [`PhoneIo`](crate::surface::PhoneIo): the user's surface carries no chip's
//! diagnostics, and a new DSP, translator or node kind adds inspectors, never a method to a framework trait.
//!
//! **Paths.** A node lists its inspectors at local paths (an agent, `"dsp"`; a block; a store, `"ram"`), and the board
//! prefixes the node's id. A DSP translator's inspectors sit at its slot's path (`ngfxe-desc`'s `SlotPath`:
//! `upp.dsp`), so TIKU's two DSPs list apart (`tiku.cdsp`, `tiku.adsp`). The machine concatenates its nodes' lists in
//! node order.
//!
//! **Reading** ([`Inspection`]) changes nothing: a report is the process's work, never state. An inspector listed now
//! (a translator's, while one is set) may be gone after a command.
//!
//! **Tracers** (the bus trace DR4T, the instruction stream LST1, the DSP mailbox's transcript) are started and drained
//! by name ([`Inspect::start_trace`], [`names`]); the host appends the bytes to its file. They are not listed among the
//! inspectors: the run's options choose what it traces.

use alloc::string::String;
use alloc::vec::Vec;

/// What an inspector shows.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum InspectorKind {
    /// A memory space's bytes ([`Inspection::Memory`]).
    Memory,
    /// A register set ([`Inspection::Registers`]).
    Registers,
    /// Counters ([`Inspection::Counters`]).
    Counters,
    /// A report's text ([`Inspection::Text`]).
    Report,
    /// A profile's bytes ([`Inspection::Bytes`]).
    Profile,
}

/// An inspector a node lists.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct InspectorInfo {
    /// Where it is on its node: an agent, a block, a store.
    pub at: &'static str,
    /// Its name there ([`names`] for the ones readers look for).
    pub name: &'static str,
    /// What it shows.
    pub kind: InspectorKind,
    /// One line for people.
    pub about: &'static str,
}

/// A register as a register set shows it.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct Register {
    /// Its name.
    pub name: &'static str,
    /// Its width in bits.
    pub bits: u8,
    /// Its value.
    pub value: u64,
}

/// What an inspector read.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub enum Inspection {
    /// A memory space's bytes from `base`.
    Memory {
        /// The address of the first byte.
        base: u64,
        /// The bytes.
        bytes: Vec<u8>,
    },
    /// A register set, in its order.
    Registers(Vec<Register>),
    /// Counters, key → number, in their order.
    Counters(Vec<(&'static str, u64)>),
    /// A report's text, its lines ended by newlines.
    Text(String),
    /// A profile's bytes, opaque to every reader but the one that takes them back (a translator's warm start).
    Bytes(Vec<u8>),
}

/// How a tracer starts ([`Inspect::start_trace`]).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub enum TraceStart {
    /// A window of steps: opened at the top of the first step at or after `from`, `steps` long (0: to the run's end).
    Window {
        /// The first step.
        from: u64,
        /// How many.
        steps: u64,
    },
    /// From now on, under a header naming the firmware by hash and the DSP's mode (from the node's DSP slot).
    Header {
        /// The firmware's hash.
        firmware: u64,
    },
}

/// A tracer's counts so far ([`Inspect::drain_trace`]); 0 where the tracer does not count that thing.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct TraceCounts {
    /// Records (the bus trace's, the instruction stream's data records, the transcript's items).
    pub records: u64,
    /// Steps (the instruction stream's `S` steps).
    pub steps: u64,
    /// Events (the instruction stream's).
    pub events: u64,
}

/// A node's inspectors and tracers; the assembly's `AnyNode` forwards it. The defaults show nothing: no inspector, and
/// `false` or `None` for a tracer the node lacks.
pub trait Inspect {
    /// The inspectors this node has now, appended to `out` in its order.
    fn inspectors(&self, out: &mut Vec<InspectorInfo>) {
        let _ = out;
    }

    /// Reads the inspector `name` at `at`; `None` when this node has none there now.
    fn inspect(&self, at: &str, name: &str) -> Option<Inspection> {
        let _ = (at, name);
        None
    }

    /// Starts tracer `name` ([`names`]) as `how` says.
    fn start_trace(&mut self, name: &str, how: TraceStart) -> bool {
        let _ = (name, how);
        false
    }

    /// Appends to `out` the bytes tracer `name` wrote since the last drain (its header first) and returns its counts
    /// so far.
    fn drain_trace(&mut self, name: &str, out: &mut Vec<u8>) -> Option<TraceCounts> {
        let _ = (name, out);
        None
    }

    /// Tracer `name`'s counts so far, without draining.
    fn trace_counts(&self, name: &str) -> Option<TraceCounts> {
        let _ = name;
        None
    }
}

/// The names readers look an inspector up by, wherever it is.
pub mod names {
    /// A translator's report (blocks entered, instructions run translated, blocks made, its warm start),
    /// [`Inspection::Text`](super::Inspection::Text).
    pub const XLAT_REPORT: &str = "xlat.report";
    /// The MCU translator's report (runs and steps, blocks made, lockstep checks),
    /// [`Inspection::Text`](super::Inspection::Text), at the MCU slot (`upp.mcu`) while a translator is set;
    /// [`XLAT_REPORT`] is each DSP slot's.
    pub const MCU_XLAT_REPORT: &str = "mcu-xlat.report";
    /// Why the host refused a translator that was asked for, so its code is interpreted,
    /// [`Inspection::Text`](super::Inspection::Text), at the MCU slot; listed only then.
    pub const XLAT_REFUSED: &str = "xlat.refused";
    /// A translator's profile: what it translated, for a later session's warm start,
    /// [`Inspection::Bytes`](super::Inspection::Bytes).
    pub const XLAT_PROFILE: &str = "xlat.profile";
    /// The bus trace (DR4T, `--trace`): every access the node's masters make; opened when the node is built.
    pub const BUS_TRACE: &str = "trace.bus";
    /// The processor's instruction stream (LST1, `--lstrace`): a window of steps
    /// ([`TraceStart::Window`](super::TraceStart::Window)).
    pub const CORE_TRACE: &str = "trace.core";
    /// The DSP mailbox's transcript (`--mdi-transcript`): every record the DSP takes and posts, from its start
    /// ([`TraceStart::Header`](super::TraceStart::Header)).
    pub const DSP_TRANSCRIPT: &str = "trace.dsp";
    /// A sound model's current pitch: the loudest voice's frequency in hertz, as
    /// [`Inspection::Counters`](super::Inspection::Counters) `hz` (0 when silent). Not part of the user's surface.
    pub const SOUND_PITCH: &str = "sound.pitch";
    /// [`SOUND_PITCH`]'s counter, hertz.
    pub const PITCH_HZ: &str = "hz";
    /// A compass part's current activity, as [`Inspection::Counters`](super::Inspection::Counters):
    /// [`COMPASS_ACTIVITY`] (0 off, 1 calibrating, when the phone asks to be turned, 2 measuring) and
    /// [`COMPASS_MEASUREMENTS`]. Not part of the user's surface.
    pub const COMPASS: &str = "compass.activity";
    /// [`COMPASS`]'s activity counter.
    pub const COMPASS_ACTIVITY: &str = "activity";
    /// [`COMPASS`]'s measurements since the part's last reset.
    pub const COMPASS_MEASUREMENTS: &str = "measurements";
    /// A processor of the phone that runs on a second core of the host's, as
    /// [`Inspection::Counters`](super::Inspection::Counters) [`SECOND_CORE_MS`]; listed once it ran there. Not part of
    /// the user's surface.
    pub const SECOND_CORE: &str = "second-core";
    /// [`SECOND_CORE`]'s counter: how long it ran there so far, machine time in milliseconds.
    pub const SECOND_CORE_MS: &str = "ms";
    /// ... whether that core went with it: 1, and it stays on the machine's thread from then on.
    pub const SECOND_CORE_LOST: &str = "lost";
}
