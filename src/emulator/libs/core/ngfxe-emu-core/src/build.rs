// SPDX-License-Identifier: MPL-2.0

//! What a node is built from besides its descriptors and knobs: the framework's half of the builder shape.
//!
//! Every node crate's builder has one signature, `build(&ResolvedNode, &NodeBuildOptions, &<its knobs>, [<its world's
//! ports>,] LaidMedia, &Accel)`, and the assembly dispatches on the node's SoC line in one `match`. The descriptors are
//! `ngfxe-desc`'s; the knobs and the world's ports a node binds (the network its radio camps on) are each node crate's
//! own. So the shape is no framework trait: the assembly holds every builder to it.
//!
//! The board's time base (`crate::TimeBase`) is no parameter: each node crate holds its own `TIME_BASE`, which its
//! builder runs on and the assembly hands to the machine.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use crate::line::Lines;
use crate::lle::NoLle;

/// Why a node's builder refused a board (`Display`): a fact the machine needs is unknown, the map refuses a block, a
/// medium is not laid. No caller branches on it; the run shows the text.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct NodeRefusal(pub String);

impl fmt::Display for NodeRefusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl core::error::Error for NodeRefusal {}

/// A build without LLE mode asked for the fabric, which only LLE mode builds ([`crate::lle::build`]).
impl From<NoLle> for NodeRefusal {
    fn from(n: NoLle) -> Self {
        NodeRefusal(alloc::format!("the one fabric: {n}"))
    }
}

/// What the machine asks of every node it builds (the assembly's, from the run's request).
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug, Default)]
pub struct NodeBuildOptions {
    /// The power key is held from power-on; the run's script releases it (`--power-hold`, a key event).
    pub power_key_held: bool,
    /// The bus trace (DR4T, `--trace`) to open on the built node with the machine's two identities, before anything
    /// it records (the processor's reset makes no recorded access) and before the image's check at reset.
    pub trace: Option<TraceIds>,
}

/// The identities a bus trace's header carries.
#[derive(Copy, Clone, PartialEq, Eq, Hash, Debug)]
pub struct TraceIds {
    /// The firmware hash.
    pub firmware: u64,
    /// The machine configuration hash.
    pub machine_config: u64,
}

/// One medium laid for a node: its bytes under its slot's local name.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct LaidMedium {
    /// The slot on its node (`"nor"`); with the node's id, the slot a media set supplies it under (`upp.nor`).
    pub slot: &'static str,
    /// The bytes: the medium's whole size, as laid.
    pub bytes: Box<[u8]>,
}

/// The media laid for a node, by slot: one NOR on most boards; the 6230's NOR and NAND (`tiku.nor`, `tiku.nand`).
/// Where the node starts is not here: its builder reads its die's boot contract off the media (the UPP's reset
/// branch, `UppRevFacts::entry`; TIKU's on-chip stage; WD2's vector 0; the RAP's table of contents). The runtime's
/// opener for each image platform lays them (`ngfxe-emu-session::open::<platform>`).
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct LaidMedia {
    /// The media, each by its slot.
    pub media: Vec<LaidMedium>,
}

impl LaidMedia {
    /// One medium, `bytes` laid in `slot`.
    #[must_use]
    pub fn one(slot: &'static str, bytes: Box<[u8]>) -> LaidMedia {
        LaidMedia {
            media: alloc::vec![LaidMedium { slot, bytes }],
        }
    }

    /// The medium laid in `slot`, read in place; `None`: nothing was laid there.
    #[must_use]
    pub fn get(&self, slot: &str) -> Option<&[u8]> {
        self.media.iter().find(|m| m.slot == slot).map(|m| &*m.bytes)
    }

    /// The medium laid in `slot`, taken out of the set; `None`: nothing was laid there.
    pub fn take(&mut self, slot: &str) -> Option<Box<[u8]>> {
        let i = self.media.iter().position(|m| m.slot == slot)?;
        Some(self.media.swap_remove(i).bytes)
    }
}

/// Where a node starts: the address its CPU starts at, read off its media by its die's boot contract, and the word
/// the contract read. Each node crate has its rule (the UPP's reset branch, TIKU's header word); the assembly prints
/// both in the `entry` line.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub struct BootState {
    /// Where the CPU starts (the node's sections keep it: the UPP `power` section's `m->entry`).
    pub entry: u32,
    /// The word the die's rule read; 0 when none was (a node built at a chosen address, or no medium laid).
    pub word: u32,
}

impl BootState {
    /// The CPU at `entry`, no rule read: a node built at a chosen address (a composition test's program).
    #[must_use]
    pub const fn at(entry: u32) -> BootState {
        BootState { entry, word: 0 }
    }
}

/// The host's executors: what a host offers a node to run faster on (a way to start a thread, where LLE mode's
/// translator compiles blocks). Not knobs and not state: the machine runs the same with or without them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Accel {
    /// The host's way to start a thread; `None`: the machine's own thread does everything.
    pub spawn: Option<Spawner>,
    /// The host's way to lend a part of the machine a processor core of its own: a thread that ranks with the
    /// machine's. `None`: every part runs on the machine's thread.
    pub core: Option<Spawner>,
    /// The host's way to lend such a part a line to a processor core with memory of its own; `None`: there is none.
    pub line: Option<Lines>,
}

impl Accel {
    /// The host's executors: `spawn`, its way to start a thread.
    #[must_use]
    pub const fn new(spawn: Option<Spawner>) -> Accel {
        Accel {
            spawn,
            core: None,
            line: None,
        }
    }

    /// These executors with `core`, the host's way to lend a processor core.
    #[must_use]
    pub fn with_core(self, core: Option<Spawner>) -> Accel {
        Accel { core, ..self }
    }

    /// These executors with `line`, the host's way to lend a line.
    #[must_use]
    pub fn with_line(self, line: Option<Lines>) -> Accel {
        Accel { line, ..self }
    }
}

/// A job a [`Spawner`] runs on its own thread.
pub type Job = Box<dyn FnOnce() + Send>;

/// The host's way to start a thread, passed in [`Accel`] by a frontend that has threads. LLE mode's translator compiles
/// blocks there while the interpreter runs; a model never starts a thread itself.
#[derive(Clone)]
pub struct Spawner(alloc::sync::Arc<Starts>);

/// What a [`Spawner`] holds (one pointer wide, so the session's inputs travel by value).
struct Starts {
    start: Box<dyn Fn(Job) + Send + Sync>,
    room: Option<Box<dyn Fn() -> Option<bool> + Send + Sync>>,
}

impl Spawner {
    /// A spawner that runs each job by calling `f` (the host's thread start).
    pub fn new(f: impl Fn(Job) + Send + Sync + 'static) -> Spawner {
        Spawner(alloc::sync::Arc::new(Starts {
            start: Box::new(f),
            room: None,
        }))
    }

    /// A spawner that runs each job by calling `f`, on a host whose processors have time to spare for one where `room`
    /// says so ([`Spawner::room`]).
    pub fn with_room(
        f: impl Fn(Job) + Send + Sync + 'static,
        room: impl Fn() -> Option<bool> + Send + Sync + 'static,
    ) -> Spawner {
        Spawner(alloc::sync::Arc::new(Starts {
            start: Box::new(f),
            room: Some(Box::new(room)),
        }))
    }

    /// Runs `job` on its own thread.
    pub fn spawn(&self, job: Job) {
        (self.0.start)(job);
    }

    /// Whether the host's processors have time to spare for a job that works without a pause; none where that is not
    /// known yet and has to be asked again. Without a word about it they have.
    #[must_use]
    pub fn room(&self) -> Option<bool> {
        self.0.room.as_ref().map_or(Some(true), |room| room())
    }
}

impl fmt::Debug for Spawner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Spawner")
    }
}

/// Two spawners are equal when one is a clone of the other.
impl PartialEq for Spawner {
    fn eq(&self, other: &Spawner) -> bool {
        alloc::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Spawner {}
