// SPDX-License-Identifier: MPL-2.0

//! The DSP itself, as it goes between the machine's node and the second one: its core, its own memory, the counts of its
//! side of the bus, the blocks its translator made.

use alloc::vec::Vec;

use ngfxe_emu_bus::{SpaceCounters, Stores};
use ngfxe_emu_core::StoreId;

use crate::agent::AgentSave;
use crate::instance::{Foreign, IO, Lead3Instance, MEM};

/// A page of memory that is compared and copied at a time, in bytes.
pub const PAGE: u32 = 256;

/// The counts of the DSP's side of the bus, which go with it.
#[derive(Clone)]
pub struct Counts {
    pub(super) mem: SpaceCounters,
    pub(super) io: SpaceCounters,
    pub(super) foreign: [Foreign; 16],
    pub(super) announced: u32,
    pub(super) n_stalled: u64,
    pub(super) fetch_busy: u64,
    pub(super) read_busy: u64,
}

impl Counts {
    /// `d`'s now.
    #[must_use]
    pub fn of(d: &Lead3Instance) -> Counts {
        Counts {
            mem: *d.views[MEM].counters(),
            io: *d.views[IO].counters(),
            foreign: d.foreign,
            announced: d.announced,
            n_stalled: d.n_stalled,
            fetch_busy: d.n_flash_fetch_busy,
            read_busy: d.n_flash_read_busy,
        }
    }

    /// `d` has these from now on.
    pub fn put(&self, d: &mut Lead3Instance) {
        *d.views[MEM].counters_mut() = self.mem;
        *d.views[IO].counters_mut() = self.io;
        d.foreign = self.foreign;
        d.announced = self.announced;
        d.n_stalled = self.n_stalled;
        d.n_flash_fetch_busy = self.fetch_busy;
        d.n_flash_read_busy = self.read_busy;
    }
}

/// What the DSP's translator took in the second node.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Taken {
    /// The most places at once.
    pub most: u32,
    /// The times it began anew.
    pub anew: u32,
}

/// The DSP: its core, its memory, its counts.
pub struct Body {
    /// The core.
    pub agent: AgentSave,
    /// The bytes of its own memory's parts, in the node's order; none for one it does not hold.
    pub memory: Vec<Vec<u8>>,
    /// The counts.
    pub counts: Counts,
    /// What its translator took so far.
    pub taken: Taken,
    /// The blocks its translator made, as the DSP's part of a profile: as it first goes out those the phone kept from
    /// earlier sessions, as it comes home those made out there since it last did.
    pub blocks: Vec<u8>,
}

impl Body {
    /// Its memory over the parts `own`, each a store and where the part begins there, where they differ; returns the pages
    /// that did, by the part's place among them and the offset in it.
    pub fn put_memory(&self, stores: &mut Stores, own: &[(StoreId, u32)]) -> Vec<(usize, u32)> {
        let mut pages = Vec::new();
        for (k, (&part, bytes)) in own.iter().zip(&self.memory).enumerate() {
            put(stores, part, bytes, |off| pages.push((k, off)));
        }
        pages
    }
}

/// What a kept point holds of the DSP's beside its core.
pub struct Kept {
    /// Its internal RAM.
    pub iram: Vec<u8>,
    /// Its counts.
    pub counts: Counts,
}

/// Copies `new` over store `id` from the offset `at` on, page by page where they differ; `f` takes each differing page's
/// offset in `new`.
pub fn put(stores: &mut Stores, (id, at): (StoreId, u32), new: &[u8], mut f: impl FnMut(u32)) {
    let old = &mut stores.bytes_mut(id)[at as usize..];
    for (k, (o, n)) in old.chunks_mut(PAGE as usize).zip(new.chunks(PAGE as usize)).enumerate() {
        if o[..n.len()] != *n {
            o[..n.len()].copy_from_slice(n);
            f(k as u32 * PAGE);
        }
    }
}
